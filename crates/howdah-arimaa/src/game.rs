//! A game: the sequence of moves from the empty board, or from a set
//! position, with positions cached per ply.
//!
//! Ply `n` is the position after `n` moves. Ply 0 is the empty board with
//! gold to set up, and ply 2 is the first position with both sides placed.
//! A game from a set position starts at a later ply (2 for `2g`, 3 for
//! `2s`, and so on), its [`Game::start_ply`]: plies passed to and returned
//! by its methods still count from its first position, and only move
//! labels and the setup rule use the absolute ply.

use crate::error::{GameError, RecordError};
use crate::notation::{self, MoveBody, RecordStep};
use crate::outcome::{GameResult, limit_score_winner, outcome_with_history};
use crate::position::Position;
use crate::setup::{Placement, apply_setup};
use crate::step::StepEffect;
use crate::turn::{Turn, TurnBuilder};
use crate::types::Color;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Move {
    Setup(Vec<Placement>),
    Steps(Vec<StepEffect>),
    /// The side to move gives its turn to the other. Not a legal move: it's
    /// for trying out the other side's options in analysis.
    Pass,
}

impl Move {
    /// The move's tokens in standard notation, without the move number.
    pub fn notation(&self) -> String {
        match self {
            Move::Setup(p) => notation::format_placements(p),
            Move::Steps(s) => notation::format_steps(s),
            Move::Pass => "pass".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    moves: Vec<Move>,
    /// `positions[n]` is the position at ply `n`; always `moves.len() + 1` long.
    positions: Vec<Position>,
    /// The absolute ply of `positions[0]`: 0 from the empty board.
    start: usize,
    result: Option<GameResult>,
    /// End marker from a loaded record, such as `resigns`. Not interpreted.
    end_marker: Option<String>,
}

impl Default for Game {
    fn default() -> Self {
        Game::new()
    }
}

impl Game {
    pub fn new() -> Game {
        Game {
            moves: Vec::new(),
            positions: vec![Position::empty(Color::Gold)],
            start: 0,
            result: None,
            end_marker: None,
        }
    }

    /// A game from a set position, `position` standing before move
    /// `move_number` of its side to move (see [`start_ply`]). The position
    /// isn't checked; [`crate::check_start_position`] does that.
    pub fn from_position(position: Position, move_number: u32) -> Result<Game, GameError> {
        let start = start_ply(move_number, position.side_to_move())?;
        Ok(Game { moves: Vec::new(), positions: vec![position], start, result: None, end_marker: None })
    }

    /// The absolute ply of the first position: 0 from the empty board.
    pub fn start_ply(&self) -> usize {
        self.start
    }

    /// The set position the game starts from, or `None` from the empty board.
    pub fn start_position(&self) -> Option<&Position> {
        (self.start > 0).then(|| &self.positions[0])
    }

    /// The label of the move made from `ply`, such as `2g`.
    pub fn move_label(&self, ply: usize) -> String {
        notation::move_label(self.start + ply)
    }

    /// True if the move made from `ply` (counted from the first position)
    /// is a setup.
    pub fn is_setup_at(&self, ply: usize) -> bool {
        Game::is_setup_ply(self.start + ply)
    }

    /// The first ply whose position counts for repetition: the first with
    /// both sides placed.
    fn first_counted(&self) -> usize {
        2usize.saturating_sub(self.start)
    }

    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    /// Number of moves played, which is also the last ply.
    pub fn ply_count(&self) -> usize {
        self.moves.len()
    }

    pub fn position_at(&self, ply: usize) -> Option<&Position> {
        self.positions.get(ply)
    }

    pub fn current_position(&self) -> &Position {
        self.positions.last().expect("positions is never empty")
    }

    /// Who wins by score if a game or turn limit ends the game now
    /// ([`limit_score_winner`]).
    pub fn score_winner(&self) -> Color {
        limit_score_winner(self.positions.iter().skip(self.first_counted()).rev())
    }

    /// True if the move made from absolute ply `ply` is a setup move.
    pub fn is_setup_ply(ply: usize) -> bool {
        ply < 2
    }

    pub fn result(&self) -> Option<GameResult> {
        self.result
    }

    pub fn end_marker(&self) -> Option<&str> {
        self.end_marker.as_deref()
    }

    /// Drops every move after `ply` (for playing a new line from an earlier position).
    pub fn truncate(&mut self, ply: usize) {
        if ply < self.moves.len() {
            self.moves.truncate(ply);
            self.positions.truncate(ply + 1);
            self.result = None;
            self.end_marker = None;
        }
    }

    /// Drops a result decided outside the board (resignation, timeout), so
    /// moves can follow it as analysis. A result on the board stays.
    pub fn reopen(&mut self) {
        if self.result.is_some_and(|r| !r.reason.is_on_board()) {
            self.result = None;
            self.end_marker = None;
        }
    }

    fn check_can_move(&self) -> Result<(), GameError> {
        if self.result.is_some() { Err(GameError::GameOver) } else { Ok(()) }
    }

    pub fn play_setup(&mut self, placements: Vec<Placement>) -> Result<(), GameError> {
        self.check_can_move()?;
        if !self.is_setup_at(self.ply_count()) {
            return Err(GameError::ExpectedTurn);
        }
        let next = apply_setup(self.current_position(), &placements)?;
        self.moves.push(Move::Setup(placements));
        self.positions.push(next);
        Ok(())
    }

    /// Starts a turn from the current position.
    pub fn begin_turn(&self) -> Result<TurnBuilder, GameError> {
        self.check_can_move()?;
        if self.is_setup_at(self.ply_count()) {
            return Err(GameError::ExpectedSetup);
        }
        Ok(TurnBuilder::new(self.current_position()))
    }

    /// True if a turn from the position at `ply` ending in `end` would repeat
    /// a position (same pieces, same side to move) for the third time.
    /// Only positions from `ply` back are counted, so this also answers
    /// "what if I play this instead of the moves after `ply`?".
    pub fn is_third_repetition(&self, ply: usize, end: &Position) -> bool {
        self.earlier_occurrences(ply, end).len() >= 2
    }

    /// The plies (counted from the first position) at which `end` already
    /// stood, counted as [`Game::is_third_repetition`] does. Ply `n > 0`
    /// is the position after the move labelled `move_label(n - 1)`; ply 0
    /// is a set starting position.
    pub fn earlier_occurrences(&self, ply: usize, end: &Position) -> Vec<usize> {
        (self.first_counted()..=ply).filter(|&i| self.positions.get(i) == Some(end)).collect()
    }

    /// How the game ends after `turn` from the position at `ply`, if it
    /// does: the position's results, and the opponent left with only third
    /// repetitions. Like [`Game::is_third_repetition`], only positions from
    /// `ply` back count.
    pub fn outcome_after(&self, ply: usize, turn: &Turn) -> Option<GameResult> {
        let history = self.positions.get(self.first_counted()..=ply).unwrap_or(&[]).iter().chain([&turn.end]);
        outcome_with_history(&turn.end, turn.start.side_to_move(), history)
    }

    /// Adds a turn built with [`Game::begin_turn`].
    pub fn play_turn(&mut self, turn: Turn) -> Result<Option<GameResult>, GameError> {
        self.check_can_move()?;
        if self.is_setup_at(self.ply_count()) {
            return Err(GameError::ExpectedSetup);
        }
        if &turn.start != self.current_position() {
            return Err(GameError::StaleTurn);
        }
        if self.is_third_repetition(self.ply_count(), &turn.end) {
            return Err(GameError::Repetition);
        }
        self.result = self.outcome_after(self.ply_count(), &turn);
        self.moves.push(Move::Steps(turn.effects()));
        self.positions.push(turn.end);
        Ok(self.result)
    }

    /// Ends the game for a reason outside the rules (timeout, resignation,
    /// illegal move, ...).
    pub fn end_game(&mut self, result: GameResult) -> Result<(), GameError> {
        self.check_can_move()?;
        self.result = Some(result);
        Ok(())
    }

    /// Plays one move given in notation without a move number: a setup
    /// (`Ra1 Rb1 ...`) or steps with optional capture tokens (`Ed2n Ed3n`).
    /// This is how moves from engines and servers enter the game.
    pub fn play_notation(&mut self, text: &str) -> Result<Option<GameResult>, GameError> {
        let (body, _marker) = notation::parse_move_body(text)?;
        match body {
            MoveBody::Empty => Err(GameError::EmptyMove),
            MoveBody::Pass => Err(GameError::Pass),
            MoveBody::Setup(p) => self.play_setup(p).map(|_| None),
            MoveBody::Steps(steps) => self.play_steps(&steps),
        }
    }

    fn play_steps(&mut self, steps: &[RecordStep]) -> Result<Option<GameResult>, GameError> {
        let tb = self.begin_turn()?;
        self.play_turn(build_turn(tb, steps)?)
    }

    /// Parses and validates a game record: one move per line, e.g.
    /// `1g Ra1 Rb1 ...`, `2g Ed2n Ed3n`, and keeps its main line. Records
    /// with tags, comments and variations are read too; see
    /// [`crate::GameRecord`].
    pub fn parse(record: &str) -> Result<Game, RecordError> {
        Ok(crate::GameRecord::parse(record)?.tree.main_game())
    }

    /// Builds a game from parts already checked by a [`crate::GameTree`]:
    /// `positions` is one longer than `moves`.
    pub(crate) fn from_parts(
        moves: Vec<Move>,
        positions: Vec<Position>,
        start: usize,
        result: Option<GameResult>,
        end_marker: Option<String>,
    ) -> Game {
        debug_assert_eq!(positions.len(), moves.len() + 1);
        Game { moves, positions, start, result, end_marker }
    }

    /// Formats the game as a record, one move per line, each ending in `\n`.
    /// A game from a set position starts with its `Position` tag.
    pub fn to_record(&self) -> String {
        let mut out = String::new();
        if let Some(p) = self.start_position() {
            out.push_str(&format!("[Position \"{}\"]\n\n", crate::record::position_tag(p)));
        }
        for (ply, m) in self.moves.iter().enumerate() {
            out.push_str(&self.move_label(ply));
            out.push(' ');
            out.push_str(&m.notation());
            out.push('\n');
        }
        out
    }
}

/// The absolute ply of a set position before move `move_number` of `side`
/// (`2g` is ply 2). Set positions come after the setups, so the move number
/// is at least 2.
pub fn start_ply(move_number: u32, side: Color) -> Result<usize, GameError> {
    if move_number < 2 {
        return Err(GameError::SetPositionInSetup);
    }
    Ok(2 * (move_number as usize - 1) + side.index())
}

/// Plays record steps on `tb` and finishes the turn. Missing capture
/// tokens are tolerated; wrong ones are not.
pub(crate) fn build_turn(mut tb: TurnBuilder, steps: &[RecordStep]) -> Result<Turn, GameError> {
    for rs in steps {
        let effect = tb
            .try_step(rs.step)
            .map_err(|source| GameError::Step { step: rs.step.to_string(), source })?
            .effect;
        if let Some(written) = rs.capture
            && effect.capture != Some(written)
        {
            return Err(GameError::CaptureMismatch(written.to_string()));
        }
    }
    Ok(tb.finish()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::standard_setup;

    fn started() -> Game {
        let mut g = Game::new();
        g.play_setup(standard_setup(Color::Gold)).unwrap();
        g.play_setup(standard_setup(Color::Silver)).unwrap();
        g
    }

    #[test]
    fn score_looks_back_past_equal_counts() {
        let mut g = Game::parse(
            "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ca2 Db2 Hc2 Md2 Ee2 Hf2 Dg2 Ch2\n\
             1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 ca7 db7 hc7 ed7 me7 hf7 dg7 ch7\n\
             2g Ee2n Ee3n\n2s hc7s hc6x",
        )
        .unwrap();
        assert_eq!(g.score_winner(), Color::Gold);
        // Equal again, but gold was ahead last.
        g.play_notation("Hc2n Hc3x").unwrap();
        assert_eq!(g.score_winner(), Color::Gold);
        assert_eq!(started().score_winner(), Color::Silver, "never different");
    }

    #[test]
    fn setup_then_turns() {
        let mut g = started();
        assert_eq!(g.ply_count(), 2);
        assert!(matches!(g.play_setup(standard_setup(Color::Gold)), Err(GameError::ExpectedTurn)));
        let mut tb = g.begin_turn().unwrap();
        tb.try_move("e2".parse().unwrap(), "e3".parse().unwrap()).unwrap();
        g.play_turn(tb.finish().unwrap()).unwrap();
        assert_eq!(g.current_position().side_to_move(), Color::Silver);
        assert!(g.to_record().ends_with("2g Ee2n\n"));
    }

    #[test]
    fn left_with_only_third_repetitions_loses() {
        use crate::outcome::WinReason;
        use crate::outcome::tests::{WANDERING_CAT, turn_ends};
        use crate::position::tests::{pos, step};
        // Gold's elephant steps to b1, freezing silver's rabbit. Every turn
        // silver could answer with already ended a silver turn twice.
        let end = pos(Color::Silver, WANDERING_CAT);
        let ends: Vec<Position> = turn_ends(&end).into_iter().collect();
        let start = pos(Color::Gold, "ch8 Cg8 rb2 Ec1 Ra1");
        let mut positions = vec![Position::empty(Color::Gold), Position::empty(Color::Silver)];
        positions.extend(ends.iter().chain(&ends).cloned());
        positions.push(start.clone());
        let moves = vec![Move::Setup(Vec::new()); positions.len() - 1];
        let mut g = Game::from_parts(moves, positions, 0, None, None);
        let mut tb = g.begin_turn().unwrap();
        tb.try_step(step("Ec1w")).unwrap();
        let turn = tb.finish().unwrap();
        assert_eq!(turn.end, end);
        let r = Some(GameResult { winner: Color::Gold, reason: WinReason::Immobilization });
        assert_eq!(g.outcome_after(g.ply_count(), &turn), r);
        // Counting only up to an earlier ply leaves silver a move.
        assert_eq!(g.outcome_after(2 + ends.len(), &turn), None);
        assert_eq!(g.play_turn(turn).unwrap(), r);
        assert_eq!(g.result(), r);
    }

    #[test]
    fn third_repetition_is_illegal() {
        let mut g = started();
        // A gold horse and a silver horse shuffle back and forth. The
        // position after 2s (gold to move) first occurs at ply 2 (after the
        // setups) and again after each 4 plies.
        for (i, m) in ["Ha2n", "ha7s", "Ha3s", "ha6n"].iter().cycle().take(4).enumerate() {
            assert_eq!(g.play_notation(m).unwrap(), None, "move {i}");
        }
        // Back at the post-setup position for the second time; one more cycle
        // would make it the third.
        for m in ["Ha2n", "ha7s", "Ha3s"] {
            g.play_notation(m).unwrap();
        }
        let before = g.ply_count();
        let start = g.position_at(2).unwrap().clone();
        assert_eq!(g.earlier_occurrences(before, &start), [2, 6], "after 1s and 3s");
        assert_eq!(g.play_notation("ha6n"), Err(GameError::Repetition));
        assert_eq!(g.ply_count(), before, "rejected move isn't added");
        // A different move is fine.
        g.play_notation("ha6e").unwrap();
    }

    #[test]
    fn play_notation_and_end_game() {
        let mut g = Game::new();
        g.play_notation(&notation::format_placements(&standard_setup(Color::Gold))).unwrap();
        g.play_notation(&notation::format_placements(&standard_setup(Color::Silver))).unwrap();
        assert!(matches!(g.play_notation("Ee2n Ee3x"), Err(GameError::CaptureMismatch(_))));
        assert!(matches!(g.play_notation("Ra1n"), Err(GameError::Step { .. })));
        assert_eq!(g.play_notation(""), Err(GameError::EmptyMove));
        g.play_notation("Ee2n Ee3n").unwrap();
        let resign = GameResult { winner: Color::Gold, reason: crate::WinReason::Resignation };
        g.end_game(resign).unwrap();
        assert_eq!(g.result(), Some(resign));
        assert_eq!(g.play_notation("ee7s"), Err(GameError::GameOver));
        assert_eq!(g.end_game(resign), Err(GameError::GameOver));
        g.reopen();
        assert_eq!(g.result(), None);
        g.play_notation("ee7s").unwrap();
    }

    #[test]
    fn turn_before_setup_rejected() {
        assert!(matches!(Game::new().begin_turn(), Err(GameError::ExpectedSetup)));
    }

    #[test]
    fn stale_turn_rejected() {
        let mut g = started();
        let mut tb = g.begin_turn().unwrap();
        tb.try_move("e2".parse().unwrap(), "e3".parse().unwrap()).unwrap();
        let turn = tb.finish().unwrap();
        g.play_turn(turn.clone()).unwrap();
        assert!(matches!(g.play_turn(turn), Err(GameError::StaleTurn)));
    }

    #[test]
    fn truncate_rewinds() {
        let mut g = started();
        g.truncate(1);
        assert_eq!(g.ply_count(), 1);
        assert_eq!(g.current_position().side_to_move(), Color::Silver);
    }

    #[test]
    fn parse_rejects_out_of_sequence() {
        let rec = "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2\n1g Ra7\n";
        let err = Game::parse(rec).unwrap_err();
        assert_eq!(err.line, 2);
        assert!(matches!(err.error, GameError::OutOfSequence { .. }));
    }

    #[test]
    fn parse_reports_illegal_step_line() {
        let mut rec = started().to_record();
        rec.push_str("2g Ra1n\n"); // a2 is occupied
        let err = Game::parse(&rec).unwrap_err();
        assert_eq!(err.line, 3);
        assert!(matches!(err.error, GameError::Step { .. }));
    }

    #[test]
    fn parse_rejects_wrong_capture_token() {
        let mut rec = started().to_record();
        rec.push_str("2g Ee2n Ee3x\n");
        let err = Game::parse(&rec).unwrap_err();
        assert!(matches!(err.error, GameError::CaptureMismatch(_)));
    }

    #[test]
    fn parse_accepts_trailing_empty_move_and_marker() {
        let mut rec = started().to_record();
        rec.push_str("2g Ee2n\n2s resigns\n");
        let g = Game::parse(&rec).unwrap();
        assert_eq!(g.ply_count(), 3);
        assert_eq!(g.end_marker(), Some("resigns"));
        rec.push_str("3g Ee3n\n");
        assert!(Game::parse(&rec).is_err());
    }
}
