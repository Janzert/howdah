//! The game being viewed and edited in a window: pure state logic with no
//! Tauri types, so it can be unit tested (and reused by other front ends).
//!
//! The game is a [`GameTree`]: entering a move anywhere adds a branch, and
//! nothing is lost without an explicit delete. The session shows one line of
//! the tree at a time (the root, then one node per ply), with a cursor on it.
//!
//! A session is either free play (anyone may enter moves for either side,
//! at any ply) or a match: each side has a human or engine player, and
//! optionally a clock. A match plays one line, ending at its live node. A
//! human's move at the live node on their turn is played; any other move
//! (earlier, or while the opponent is to move) is a variation for planning
//! and is never sent. Engine moves arrive via `apply_engine_move` from the
//! controller.
//!
//! A remote player's moves are played elsewhere (a gameroom game) and
//! arrive through `sync_remote` as the full move list the server reports.
//! In local games the session is the authority on the game; when either
//! side is remote, the server is. The played moves are exactly the
//! server's, the clocks show the times it reports (`set_remote_clock`),
//! and only it ends the game on time or the turn limit (`finish_remote`).
//! Nothing played here goes into the game directly. A human's move at the
//! live node is *sent* instead ([`Session::outgoing_move`]): it's added
//! to the tree as the main continuation and shown, and played only when
//! the server's list has it. If the server refuses it
//! ([`Session::move_refused`]), it stays as a plan. Takebacks there are
//! requests the other side answers ([`Session::request_takeback`],
//! [`Session::answer_takeback`]). No engine is asked to move in such a
//! game yet.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use howdah_arimaa::{
    Annotation, Color, DEFAULT_SETUP_MINIMUM, Game, GameError, GameRecord, GameResult, GameTree, Glyph, Move,
    NodeId, Placement, Position, Rounding, Route, SETUP_MINIMUM_TAG, Square, StartPosition, Step, StepEffect,
    StepKind, TimeControl, Turn, TurnBuilder, ViewerGame, WinReason, check_start_position, is_viewer_vars,
    parse_setup_key, starting_setup, validate_setup,
};

use howdah_arimaa::notation;

use crate::sweep;

use crate::analysis_file::{AnalysisFile, FileLine};
use crate::dto::{
    AnalysisLine, AnalysisMode, AnalysisSourceView, AnimPiece, AnimStep, ApiError, CapturedView, ClockView,
    EVAL_BAR_SCALE, EngineOption, EngineOutput, Eval, GameInfoView, LastMoveView, LastStepView, MoveMark,
    MoveNodeView, MoveReplay, MoveView, Phase, PieceAt, PieceId, PieceView, PlayerKind, PlayerView,
    PlayersView, PositionView, PriorAnalysis, PuzzleStatus, PuzzleView, PvTurn, QueuedMove, RunEnd,
    SessionView, SideClockView, StartSetupView, StepTarget, SweepPhase, SweepView, TakebackView, TestGameTag,
    TurnStepView, TurnView,
};
use crate::library::StoredEval;

mod retro;

pub use retro::Probe;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Player {
    Human,
    Engine {
        id: String,
        name: String,
        /// Options for this game only, over the engine's saved ones.
        options: Vec<EngineOption>,
    },
    /// Plays elsewhere, such as an arimaa.com player; the name is theirs.
    Remote {
        name: String,
    },
}

impl Player {
    fn view(&self) -> PlayerView {
        match self {
            Player::Human => {
                PlayerView { kind: PlayerKind::Human, name: "Human".into(), engine_id: None, options: vec![] }
            }
            Player::Engine { id, name, options } => PlayerView {
                kind: PlayerKind::Engine,
                name: name.clone(),
                engine_id: Some(id.clone()),
                options: options.clone(),
            },
            Player::Remote { name } => {
                PlayerView { kind: PlayerKind::Remote, name: name.clone(), engine_id: None, options: vec![] }
            }
        }
    }
}

#[derive(Clone, Debug)]
struct Clock {
    /// Time control per side (gold, silver); `None` means that side is untimed.
    tcs: [Option<TimeControl>; 2],
    reserves: [Duration; 2],
    game_started: Instant,
}

impl Clock {
    fn tc(&self, side: Color) -> Option<TimeControl> {
        self.tcs[side.index()]
    }

    /// When the game time limit (`G`) runs out: the earliest of the sides'.
    fn game_deadline(&self) -> Option<Instant> {
        self.tcs
            .iter()
            .flatten()
            .filter(|tc| tc.time_limit_ms > 0)
            .map(|tc| self.game_started + tc.time_limit())
            .min()
    }

    /// The turn limit: the smaller of the sides' nonzero limits.
    fn turn_limit(&self) -> Option<u32> {
        self.tcs.iter().flatten().map(|tc| tc.turn_limit).filter(|&t| t > 0).min()
    }
}

#[derive(Clone, Debug)]
struct Match {
    players: [Player; 2],
    /// The end of the game being played. It's always on the main line.
    live: NodeId,
    clock: Option<Clock>,
    thinking: Option<Color>,
    /// When the current turn (at the live end of the game) started. Kept
    /// even without a clock, to time moves.
    turn_started: Instant,
    /// How long the most recent move took.
    last_move_time: Option<Duration>,
    /// Whether played moves can be taken back ([`Session::take_back`]).
    takebacks: bool,
    /// The clocks when each live node's turn began, so a takeback can
    /// restore them.
    turn_starts: HashMap<NodeId, TurnStart>,
    /// In a game with a remote side, the human's move sent to the server
    /// and not yet in its list: a child of the live node.
    outgoing: Option<NodeId>,
    /// In a game with a remote side, a takeback request: the user's or
    /// the opponent's.
    takeback: Option<Takeback>,
    /// Whether the user may ask for takebacks in a game with a remote side
    /// (not in rated games).
    takeback_requests: bool,
    /// In a game with a remote side, whether the server has stopped the
    /// clock (before the game starts).
    clock_stopped: bool,
    /// In a game with a remote side, each side's reserve as last reported
    /// while it wasn't moving. On a side's turn arimaa.com reports only
    /// the reserve the turn can use under a maximum turn time, so this
    /// keeps the whole reserve for the clock's display.
    idle_reserves: [Option<Duration>; 2],
}

/// A takeback request in a game on a server, as far as it got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Takeback {
    /// The side asking.
    by: Color,
    state: TakebackState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TakebackState {
    /// The user's request, not yet sent.
    Asking,
    /// The user's request, sent; the server doesn't show it yet.
    Sent,
    /// The server shows the request, and the other side hasn't answered.
    Pending,
    /// The user's answer to the opponent's request, sent or not yet.
    Answer { accept: bool, sent: bool },
}

/// The clocks at the start of a turn.
#[derive(Clone, Copy, Debug)]
struct TurnStart {
    /// Game time used so far (for the game time limit).
    elapsed: Duration,
    reserves: Option<[Duration; 2]>,
}

impl Match {
    /// Whether a server keeps the clock and decides results (a remote side
    /// plays).
    fn server_clock(&self) -> bool {
        self.players.iter().any(|p| matches!(p, Player::Remote { .. }))
    }

    /// Puts the time a move took on it as `%emt`, to the millisecond (a
    /// server's whole seconds are written as whole seconds).
    fn record_move_time(&self, annotation: &mut Annotation, used: Duration) {
        annotation.set_elapsed_ms(used);
    }

    fn turn_start(&self, now: Instant) -> TurnStart {
        TurnStart {
            elapsed: self
                .clock
                .as_ref()
                .map_or(Duration::ZERO, |c| now.saturating_duration_since(c.game_started)),
            reserves: self.clock.as_ref().map(|c| c.reserves),
        }
    }
}

/// The clocks as a server reports them, for a match with a remote side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteClock {
    /// Reserves (gold, silver).
    pub reserves: [Duration; 2],
    /// Time the side to move has used on this turn.
    pub turn_elapsed: Duration,
    /// Time since the game started, when the game has a time limit.
    pub game_elapsed: Option<Duration>,
    /// Whether the side to move's clock runs (not before the game starts).
    pub running: bool,
    /// When the turn and the game started on the local clock, if the
    /// server's clock has been estimated; otherwise the elapsed times
    /// above count back from now.
    pub turn_started: Option<Instant>,
    pub game_started: Option<Instant>,
}

/// A human's move waiting to be sent to (or confirmed by) the server, in a
/// game with a remote side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingMove {
    pub generation: u64,
    pub node: NodeId,
    /// The ply the move is played at (the live node's).
    pub ply: usize,
    /// The move in notation, captures included, as the server wants it.
    pub text: String,
}

/// Something to tell the server about a takeback, in a game with a
/// remote side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakebackAction {
    /// Ask for the user's last move back.
    Request,
    /// Answer the opponent's request (accept or decline).
    Reply(bool),
}

/// A [`TakebackAction`] waiting to be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutgoingTakeback {
    pub generation: u64,
    pub action: TakebackAction,
}

/// What came of a takeback request when the server stopped showing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakebackEnd {
    /// The user's request was declined (the moves stayed).
    Declined,
}

/// What the controller needs to ask an engine for a move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineTurn {
    pub generation: u64,
    pub side: Color,
    pub engine_id: String,
    pub ply: usize,
    /// The set position the game starts from, if any.
    pub start: Option<Position>,
    /// Every move so far, in notation.
    pub moves: Vec<String>,
    pub time_control: Option<TimeControl>,
    /// Reserves (gold, silver) at the start of this turn.
    pub reserves: Option<[Duration; 2]>,
    pub deadline: Option<Instant>,
}

/// The engine chosen for analysis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnalysisEngine {
    pub id: String,
    pub name: String,
    /// Options for analysis in this session, over the engine's saved ones.
    pub options: Vec<EngineOption>,
}

/// What analysis should search now: the shown node, or the next one of a
/// run over the whole game.
#[derive(Clone, Debug)]
pub struct AnalysisTarget {
    pub generation: u64,
    pub node: NodeId,
    /// The move being searched for, e.g. `12s`.
    pub label: String,
    /// The set position the game starts from, if any.
    pub start: Option<Position>,
    /// Every move up to the node, in notation.
    pub moves: Vec<String>,
    /// The game up to the node, open for more moves (an outside result
    /// such as a resignation is dropped), to check the engine's lines.
    pub game: Game,
    /// In a run over the whole game, how long to search; otherwise until
    /// the target changes. The time in all, with what an engine's kept
    /// tree already holds of the line, unless `added`.
    pub time: Option<Duration>,
    /// `time` is to be searched on top of what a kept tree holds: a run's
    /// search capped at a game's pace (`sweep::Run::capped_search`).
    pub added: bool,
    /// The search judges a move for "Learn from your mistakes": its result
    /// goes to [`Session::retro_searched`], not among the game's evals.
    pub probe: Option<Probe>,
}

impl AnalysisTarget {
    /// Whether two targets are the same search.
    pub fn same(&self, other: &AnalysisTarget) -> bool {
        (self.generation, self.node, self.time, self.added, self.probe)
            == (other.generation, other.node, other.time, other.added, other.probe)
    }
}

/// What the board animates of a server's new moves
/// ([`Session::sync_remote`]): the last one's steps, after the moves that
/// came with it (`SessionUpdate.earlier`). Nothing in either: a snap.
#[derive(Debug, Default)]
pub struct RemoteMoves {
    pub earlier: Vec<QueuedMove>,
    pub animation: Vec<AnimStep>,
}

impl RemoteMoves {
    /// Whether the board snaps to the new position.
    pub fn is_snap(&self) -> bool {
        self.earlier.is_empty() && self.animation.is_empty()
    }
}

/// How many of the side to move's last moves a game in progress's pace
/// is the median of ([`Session::median_move_time`]).
const PACE_MOVES: usize = 5;

/// How much of the eval bar's share a move must lose to be marked, worst
/// first (`sweep::DROP_THRESHOLDS`). A rabbit from an even position is
/// about 0.08. Share rather than rabbits, since the same drop matters less
/// the further ahead a side is.
const MARK_DROPS: [(f64, Glyph); 3] = [
    (sweep::DROP_THRESHOLDS[2], Glyph::BLUNDER),
    (sweep::DROP_THRESHOLDS[1], Glyph::MISTAKE),
    (sweep::DROP_THRESHOLDS[0], Glyph::DUBIOUS),
];

/// How much better than the engine's own choice a move must turn out (the
/// eval after it against the eval before) to be marked, best first
/// (`sweep::GAIN_THRESHOLDS`).
const MARK_GAINS: [(f64, Glyph); 3] = [
    (sweep::GAIN_THRESHOLDS[2], Glyph::BRILLIANT),
    (sweep::GAIN_THRESHOLDS[1], Glyph::GOOD),
    (sweep::GAIN_THRESHOLDS[0], Glyph::INTERESTING),
];

/// Whether a mark's glyph praises the move (`!!`, `!`, `!?`) rather than
/// faulting it.
fn is_gain(glyph: Glyph) -> bool {
    MARK_GAINS.iter().any(|&(_, g)| g == glyph)
}

/// How many turns of an engine's line `annotate_game` adds.
const ANNOTATED_TURNS: usize = 8;

/// Gold's share of the eval bar, 0..1 (`goldShare` in `analysis.ts`): its
/// chance of winning when the engine gave one.
fn gold_share(eval: Eval) -> f64 {
    match eval {
        Eval::Decided { winner, .. } => (winner == Color::Gold).into(),
        Eval::CentiRabbits { chance: Some(c), .. } => f64::from(c) / 1000.0,
        Eval::CentiRabbits { value, chance: None } => {
            1.0 / (1.0 + (-f64::from(value) / EVAL_BAR_SCALE).exp())
        }
    }
}

/// An eval from gold's side (`formatEval` in `analysis.ts`): its chance of
/// winning when the engine gave one (`Gold 63%`), otherwise rabbits
/// (`+0.35`), or who has a proven win and in how many of its turns
/// (`Gold wins in 2`).
/// An eval as a record's `[%eval]` arguments, from gold's side as the PGN
/// supplement writes them: rabbits with two decimals (`0.35`, `-1.20`), or
/// `#N` for a proven win in `N` of the winner's turns (`#-N` for silver;
/// `#` and `#-` when the engine didn't say how soon).
fn eval_command(eval: Eval) -> String {
    match eval {
        Eval::CentiRabbits { value, .. } => format!("{:.2}", f64::from(value) / 100.0),
        Eval::Decided { winner, turns } => {
            let sign = if winner == Color::Gold { "" } else { "-" };
            format!("#{sign}{}", turns.map_or_else(String::new, |n| n.to_string()))
        }
    }
}

/// Gold's chance of winning as a record's `[%win]` arguments, in percent
/// with one decimal (`62.3`), when the engine gave one (`info winrate`); a
/// proven win is `100.0` or `0.0`.
fn win_command(eval: Eval) -> Option<String> {
    match eval {
        Eval::CentiRabbits { chance, .. } => chance.map(|c| format!("{:.1}", f64::from(c) / 10.0)),
        Eval::Decided { winner, .. } => Some(if winner == Color::Gold { "100.0" } else { "0.0" }.into()),
    }
}

fn format_eval(eval: Eval) -> String {
    match eval {
        Eval::Decided { winner, turns } => {
            let side = if winner == Color::Gold { "Gold" } else { "Silver" };
            match turns {
                Some(n) => format!("{side} wins in {n}"),
                None => format!("{side} wins"),
            }
        }
        Eval::CentiRabbits { chance: Some(c), .. } => format!("Gold {}", format_chance(c)),
        Eval::CentiRabbits { value, chance: None } => format!("{:+.2}", f64::from(value) / 100.0),
    }
}

/// A chance in tenths of a percent as a percentage: whole percents, with a
/// tenth near the ends (`63%`, `99.6%`, `0.4%`), where whole ones would
/// round to certainty.
pub(crate) fn format_chance(tenths: u16) -> String {
    if (10..=990).contains(&tenths) {
        format!("{}%", (f64::from(tenths) / 10.0).round())
    } else {
        format!("{:.1}%", f64::from(tenths) / 10.0)
    }
}

/// Whether `turn` from `parent` is the move to `child`: it leaves the same
/// position, however its steps go (like pieces swapped, or another order).
/// A turn that doesn't play from there is compared by its steps.
fn same_move(tree: &GameTree, parent: NodeId, turn: &str, child: NodeId) -> bool {
    match tree.position_after(parent, turn) {
        Ok(end) => end == *tree[child].position(),
        Err(_) => tree[child].mv().is_some_and(|m| same_turn(turn, &m.notation())),
    }
}

/// Whether two turns are the same steps, perhaps in another order.
fn same_turn(a: &str, b: &str) -> bool {
    let steps = |t: &str| {
        let mut s: Vec<String> = t.split_whitespace().map(str::to_string).collect();
        s.sort();
        s
    };
    steps(a) == steps(b)
}

/// Whether `a` came from more search than `b`, by what compares across
/// machines (both are one source's: the same engine and version): more
/// nodes when both give them (an MCTS engine's depth is an average that
/// can fall, and an alpha-beta engine's revisit may reach the same depth
/// with a new eval), else a greater depth, else a longer time when both
/// give one (comparable only on one machine). `howdah-db`'s merge keeps
/// lines by the same rule (`better`).
pub fn more_search(a: &AnalysisLine, b: &AnalysisLine) -> bool {
    if let (Some(x), Some(y)) = (a.nodes, b.nodes)
        && x != y
    {
        return x > y;
    }
    let (da, db) = (depth_key(a.depth.as_deref()), depth_key(b.depth.as_deref()));
    if da != db {
        return da > db;
    }
    matches!((a.time_ms, b.time_ms), (Some(x), Some(y)) if x > y)
}

/// Orders analysis depths as engines write them (`12`, `12+`, `12.4+`):
/// by number, then an unfinished iteration after a finished one. A line
/// without a depth comes first.
pub fn depth_key(depth: Option<&str>) -> (f64, bool) {
    let Some(d) = depth else { return (-1.0, false) };
    (d.trim_matches('+').parse().unwrap_or(0.0), d.contains('+'))
}

/// A move's steps, for drawing (`None` for a setup). `color` is the mover.
pub fn steps_view(color: Color, mv: &Move) -> Option<LastMoveView> {
    let Move::Steps(steps) = mv else { return None };
    let steps = steps
        .iter()
        .map(|e| LastStepView {
            piece: e.step.piece,
            from: e.step.from,
            to: e.to,
            captured: e.capture.map(|c| PieceAt { piece: c.piece, square: c.square }),
        })
        .collect();
    Some(LastMoveView { color, steps })
}

type IdMap = [Option<PieceId>; 64];

fn id_base(color: Color) -> PieceId {
    match color {
        Color::Gold => 0,
        Color::Silver => 16,
    }
}

/// Moves ids through one applied step and describes it for animation.
fn apply_ids(map: &mut IdMap, e: &StepEffect, mover: Color) -> AnimStep {
    let id = map[e.step.from.index() as usize].take().unwrap_or(PieceId::MAX);
    map[e.to.index() as usize] = Some(id);
    let captured = e.capture.map(|c| AnimPiece {
        id: map[c.square.index() as usize].take().unwrap_or(PieceId::MAX),
        piece: c.piece,
        square: c.square,
    });
    AnimStep { id, from: e.step.from, to: e.to, captured, restored: None, mover }
}

/// Piece ids for every ply. Setup placements get `base + index`, and ids
/// then follow pieces through their steps.
/// A tree from a set position, if the position can start a game.
fn start_tree(start: &StartPosition) -> Result<GameTree, ApiError> {
    if let Some(problem) = check_start_position(&start.position).first() {
        return Err(ApiError::illegal(format!("this position can't start a game: {problem}")));
    }
    GameTree::from_position(start.position.clone(), start.move_number)
        .map_err(|e| ApiError::illegal(e.to_string()))
}

fn compute_ids(game: &Game) -> Vec<IdMap> {
    // A set position's pieces are numbered per side in board order.
    let mut first = [None; 64];
    let mut next = [0; 2];
    for (sq, piece) in game.position_at(0).expect("a game has a first position").pieces() {
        first[sq.index() as usize] = Some(id_base(piece.color) + next[piece.color.index()]);
        next[piece.color.index()] += 1;
    }
    let mut maps = vec![first];
    for m in game.moves() {
        let mut map = *maps.last().unwrap();
        match m {
            Move::Setup(placements) => {
                for (i, p) in placements.iter().enumerate() {
                    map[p.square.index() as usize] = Some(id_base(p.piece.color) + i as PieceId);
                }
            }
            Move::Steps(effects) => {
                for e in effects {
                    // Only the ids are kept, so the mover doesn't matter.
                    apply_ids(&mut map, e, Color::Gold);
                }
            }
            Move::Pass => {}
        }
        maps.push(map);
    }
    maps
}

pub struct Session {
    tree: GameTree,
    /// Tags of a loaded record, kept for export.
    tags: Vec<(String, String)>,
    /// The line being shown: the root, then one node per ply.
    line: Vec<NodeId>,
    /// The child last shown after each node, so that coming back to a node
    /// follows the line the user was in rather than its main continuation.
    followed: HashMap<NodeId, NodeId>,
    /// First moves of variations shown folded.
    collapsed: HashSet<NodeId>,
    /// The line being shown as a plain game.
    game: Game,
    /// Ply being shown (an index into `line`).
    cursor: usize,
    /// Turn being entered from the position at `cursor`.
    turn: Option<TurnBuilder>,
    /// Setup being arranged, present when `cursor` is the last ply and a setup is due.
    setup_draft: Option<Vec<Placement>>,
    /// The setup a draft starts from (a key, `parse_setup_key`), the
    /// user's choice; `None` is arimaa.com's default (`starting_setup`).
    default_setup: Option<String>,
    ids: Vec<IdMap>,
    matchup: Option<Match>,
    end_detail: Option<String>,
    /// Bumped whenever the game is replaced or the match changes, so
    /// background work for an old game can tell it's stale.
    generation: u64,
    /// The engine analysing the shown position, while one runs.
    analysis: Option<AnalysisEngine>,
    /// Whether analysis is open on this board (the panel, the eval bar,
    /// the graph), with an engine running or not; kept across games.
    analysis_open: bool,
    /// What a running engine searches, and a run over the game's budget
    /// (`None`: until stopped); both kept across games.
    analysis_mode: AnalysisMode,
    analysis_budget: Option<Duration>,
    /// Why the last run over the game stopped its engine by itself.
    run_end: Option<RunEnd>,
    /// The user left an online game they were playing (the match ended
    /// while the game went on at the server): analysis stays refused
    /// until another game is loaded, which resets the session.
    left_online: bool,
    /// The line from the most search at each node, by source: the author
    /// the database keeps them under (`id name` and `id version`), or
    /// [`UNNAMED`] and the engine id until a running engine's author is
    /// known. Depths and evals don't compare across sources.
    evals: HashMap<String, HashMap<NodeId, AnalysisLine>>,
    /// The source the user last chose (`analysisSource`) and the engine
    /// they last analysed with (`analysisEngine`), for
    /// [`Session::shown_source`]; kept across games.
    preferred_source: Option<String>,
    preferred_engine: Option<String>,
    /// The run of analysis over the whole game, while there is one.
    /// A run of analysis over the whole game (`sweep.rs`); what it finds
    /// goes in `evals` like any other analysis.
    sweep: Option<sweep::Run>,
    /// Whether a step after a full turn finishes it and starts the next
    /// side's (see [`Session::try_step`]). A preference, kept across games.
    continue_turns: bool,
    /// The puzzle being solved, if the game is one.
    puzzle: Option<Puzzle>,
    /// Going through a side's mistakes, while the mode is open.
    retro: Option<retro::Retro>,
    /// The engine test game shown, if the game is one.
    test_game: Option<TestGameTag>,
    /// Each side's latest engine output in the match (gold, silver), for
    /// an engine panel that opens after it was sent.
    engine_output: [VecDeque<EngineOutput>; 2],
    /// The last number given to engine output, counting across games.
    output_seq: u64,
    /// The game in the database this one is saved as, once it is.
    db_id: Option<i64>,
    /// Lines in `evals` found since they were last written to the
    /// database, by source and node.
    evals_unsaved: HashSet<(String, NodeId)>,
    /// Nodes whose positions the database has been asked about.
    evals_looked_up: HashSet<NodeId>,
    /// The author each engine's evals are kept under in the database (its
    /// `id name` and `id version`), learned as it starts; kept across
    /// games.
    engine_authors: HashMap<String, String>,
}

/// Starts the source of a running engine's lines until its author is
/// known (then the engine id follows); never written to the database.
const UNNAMED: &str = "\u{0}engine:";

/// How many of each side's engine output lines a session keeps.
const OUTPUT_KEPT: usize = 150;

/// Where a puzzle came from, and what its page says about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PuzzleMeta {
    /// arimaa.com's id (`p4`).
    pub id: Option<String>,
    pub title: Option<String>,
}

/// A puzzle being solved (`Session::load_puzzle`): its solution is kept
/// out of the tree until found or shown, and each move the solver makes
/// at the frontier is checked against it.
#[derive(Clone, Debug)]
struct Puzzle {
    meta: PuzzleMeta,
    question: Option<String>,
    solver: Color,
    /// The solution from the puzzle's start, both sides' moves, in notation.
    solution: Vec<String>,
    /// How many of them are in the tree (found, or played as replies).
    progress: usize,
    /// The node the solver's next move is expected from.
    frontier: NodeId,
    status: PuzzleStatus,
    hint: Option<String>,
    author: Option<String>,
    wrong_move: Option<String>,
    /// The reply's animation, for the update that follows a found move.
    animation: Vec<AnimStep>,
}

impl Default for Session {
    fn default() -> Self {
        Session::new()
    }
}

impl Session {
    pub fn new() -> Session {
        Session::with_tree(GameTree::new(), Vec::new(), GameTree::ROOT)
    }

    /// A session showing the line through `at`, with the cursor on it.
    fn with_tree(tree: GameTree, tags: Vec<(String, String)>, at: NodeId) -> Session {
        let cursor = tree[at].ply();
        let line = tree.line_through(at);
        let game = tree.to_game(*line.last().expect("the line has the root")).expect("the line exists");
        let mut s = Session {
            tree,
            tags,
            line,
            followed: HashMap::new(),
            collapsed: HashSet::new(),
            game,
            cursor,
            turn: None,
            setup_draft: None,
            default_setup: None,
            ids: Vec::new(),
            matchup: None,
            end_detail: None,
            generation: 0,
            analysis: None,
            analysis_open: false,
            analysis_mode: AnalysisMode::default(),
            analysis_budget: None,
            run_end: None,
            left_online: false,
            evals: HashMap::new(),
            preferred_source: None,
            preferred_engine: None,
            sweep: None,
            continue_turns: true,
            puzzle: None,
            retro: None,
            test_game: None,
            engine_output: Default::default(),
            output_seq: 0,
            db_id: None,
            evals_unsaved: HashSet::new(),
            evals_looked_up: HashSet::new(),
            engine_authors: HashMap::new(),
        };
        s.refresh();
        s
    }

    /// Replaces the game, keeping the generation counter moving forward.
    /// Analysis stays on.
    fn replace(&mut self, tree: GameTree, tags: Vec<(String, String)>, at: NodeId, matchup: Option<Match>) {
        let generation = self.generation + 1;
        let (analysis, analysis_open, continue_turns, output_seq) =
            (self.analysis.take(), self.analysis_open, self.continue_turns, self.output_seq);
        let engine_authors = std::mem::take(&mut self.engine_authors);
        let preferred = (self.preferred_source.take(), self.preferred_engine.take());
        let (mode, budget) = (self.analysis_mode, self.analysis_budget);
        let default_setup = self.default_setup.take();
        // In a server's game, the server's results are the game's.
        let mut tree = tree;
        tree.set_repetition_immobilization(!matchup.as_ref().is_some_and(Match::server_clock));
        *self = Session::with_tree(tree, tags, at);
        self.generation = generation;
        self.analysis = analysis;
        self.analysis_open = analysis_open;
        self.continue_turns = continue_turns;
        self.output_seq = output_seq;
        self.engine_authors = engine_authors;
        (self.preferred_source, self.preferred_engine) = preferred;
        (self.analysis_mode, self.analysis_budget) = (mode, budget);
        self.matchup = matchup;
        self.default_setup = default_setup;
        self.setup_draft = None;
        self.refresh();
        // A run over the game ends with its game; the new game gets one
        // of its own (not into an online game the user plays, where
        // analysis stops).
        if self.analysis.is_some() && self.analysis_allowed() {
            self.begin_game_run(false);
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Replaces the record's tags (players, event and so on).
    pub fn set_tags(&mut self, tags: Vec<(String, String)>) {
        self.tags = tags;
    }

    /// The game in the database this one is saved as.
    pub fn db_id(&self) -> Option<i64> {
        self.db_id
    }

    /// Links the game to its copy in the database, until it's replaced.
    pub fn set_db_id(&mut self, id: Option<i64>) {
        self.db_id = id;
    }

    /// Takes in what the database's copy of this game (`db_id`) has
    /// beyond this one, after an import joined into it: its other moves
    /// as variations and the annotations missing here
    /// ([`GameTree::join`]), so the next save keeps them. Nothing here
    /// changes place, and the user's own edits stay. Returns whether
    /// anything was added.
    pub fn join_stored(&mut self, id: i64, stored: &GameTree) -> bool {
        if self.db_id != Some(id) || self.tree.join(stored) == 0 {
            return false;
        }
        self.refresh();
        true
    }

    /// Takes in the database's copy of this game (`db_id`) after an import
    /// joined into it: its other moves as variations and the annotations
    /// missing here, as [`Session::join_stored`] does. When `unedited`
    /// (nothing changed here since the save before the import), the
    /// stored annotations also replace these where they differ (a newer
    /// analysis's comments), and with `replaced` the lines the import
    /// removed go here too. Returns whether anything changed.
    pub fn take_stored(&mut self, id: i64, stored: &GameTree, unedited: bool, replaced: bool) -> bool {
        if self.db_id != Some(id) {
            return false;
        }
        let mut changed = self.tree.join(stored) > 0;
        if unedited {
            let mut gone = Vec::new();
            let mut stack = vec![(GameTree::ROOT, GameTree::ROOT)];
            while let Some((mine, theirs)) = stack.pop() {
                if self.tree[mine].annotation() != stored[theirs].annotation()
                    && let Ok(a) = self.tree.annotation_mut(mine)
                {
                    *a = stored[theirs].annotation().clone();
                    changed = true;
                }
                for &c in self.tree[mine].children() {
                    // As the tree adds moves: a setup by its position, since it
                    // can list its pieces in any order; a turn by its steps.
                    let twin = stored[theirs].children().iter().copied().find(|&t| {
                        match (stored[t].mv(), self.tree[c].mv()) {
                            (Some(Move::Setup(_)), Some(Move::Setup(_))) => {
                                stored[t].position() == self.tree[c].position()
                            }
                            (a, b) => a == b,
                        }
                    });
                    match twin {
                        Some(t) => stack.push((c, t)),
                        None if replaced => gone.push(c),
                        None => {}
                    }
                }
            }
            if !gone.is_empty()
                && self
                    .edit_lines(|t| {
                        for &n in &gone {
                            t.delete(n)?;
                        }
                        Ok(())
                    })
                    .is_ok()
            {
                changed = true;
            }
        }
        if changed {
            self.refresh();
        }
        changed
    }

    /// The game as a record to save in the database, or `None` when it
    /// isn't saved: an empty board, a puzzle (its solution stays out of
    /// the tree until found), or an engine test's game (tests keep their
    /// own games).
    pub fn saveable(&self) -> Option<GameRecord> {
        if self.puzzle.is_some()
            || self.test_game.is_some()
            || self.tree[GameTree::ROOT].children().is_empty()
        {
            return None;
        }
        Some(GameRecord { tags: self.tags.clone(), tree: self.tree.clone() })
    }

    /// Marks the game as an engine test's game, until it's replaced.
    pub fn set_test_game(&mut self, tag: TestGameTag) {
        self.test_game = Some(tag);
    }

    /// Keeps a line of a match engine's output, numbered, for the engine
    /// panels; returns it numbered, to send.
    pub fn record_engine_output(&mut self, mut out: EngineOutput) -> EngineOutput {
        self.output_seq += 1;
        out.seq = self.output_seq;
        let kept = &mut self.engine_output[out.side.index()];
        if kept.len() == OUTPUT_KEPT {
            kept.pop_front();
        }
        kept.push_back(out.clone());
        out
    }

    /// The engine output kept for this game, oldest first.
    pub fn engine_output(&self) -> Vec<EngineOutput> {
        let [gold, silver] = &self.engine_output;
        let mut all: Vec<EngineOutput> = gold.iter().chain(silver).cloned().collect();
        all.sort_by_key(|o| o.seq);
        all
    }

    /// The engine test game shown, if the game is one.
    pub fn test_game(&self) -> Option<&TestGameTag> {
        self.test_game.as_ref()
    }

    /// A tag's value, unless it's missing or blank.
    fn tag(&self, name: &str) -> Option<String> {
        self.tags.iter().find(|(n, v)| n == name && !v.trim().is_empty()).map(|(_, v)| v.clone())
    }

    /// The game as its record's tags describe it.
    fn game_info(&self) -> GameInfoView {
        let shared = self.tag("TimeControl");
        GameInfoView {
            time_controls: ["GoldTimeControl", "SilverTimeControl"].map(|t| self.tag(t).or(shared.clone())),
            arimaa_com: self.is_arimaa_com_game(),
            event: self.tag("Event"),
            date: self.tag("Date"),
            rated: self.tag("Rated").and_then(|r| match r.trim() {
                "1" => Some(true),
                "0" => Some(false),
                _ => None,
            }),
            // Another server's ids aren't arimaa.com's games.
            game_id: self
                .tag("GameId")
                .filter(|_| howdah_db::source_for_site(self.tag("Site").as_deref()) == howdah_db::ARIMAA_COM),
        }
    }

    /// Whether a side's clock shows fractions of a second (under 10 s):
    /// when its move time is under 10 s, so every turn starts in that form
    /// and the clock doesn't switch form partway through, and never in an
    /// arimaa.com game (its `Site`), whose times are whole seconds.
    fn shows_fractions(&self, tc: &TimeControl) -> bool {
        tc.move_time() < Duration::from_secs(10) && !self.is_arimaa_com_game()
    }

    /// Whether the game is arimaa.com's, by its `Site`.
    fn is_arimaa_com_game(&self) -> bool {
        self.tag("Site")
            .and_then(|s| howdah_db::site_host(&s))
            .is_some_and(|h| howdah_db::ARIMAA_COM_SITES.contains(&h.as_str()))
    }

    /// Sets one tag, replacing any earlier value.
    pub fn set_tag(&mut self, name: &str, value: &str) {
        match self.tags.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => *v = value.to_string(),
            None => self.tags.push((name.to_string(), value.to_string())),
        }
    }

    fn player(&self, side: Color) -> &Player {
        self.matchup.as_ref().map_or(&Player::Human, |m| &m.players[side.index()])
    }

    fn cursor_node(&self) -> NodeId {
        self.line[self.cursor]
    }

    fn line_end(&self) -> NodeId {
        *self.line.last().expect("the line has the root")
    }

    /// The end of the game: the match's live node, or in free play the end
    /// of the line being shown.
    fn live(&self) -> NodeId {
        self.matchup.as_ref().map_or_else(|| self.line_end(), |m| m.live)
    }

    /// The side to move at the live node of a server's game, if every move
    /// it has would be a third repetition.
    fn stuck(&self) -> Option<Color> {
        let live = self.live();
        (self.server_game() && self.live_result().is_none() && self.tree.only_repetitions(live))
            .then(|| self.tree[live].position().side_to_move())
    }

    fn live_result(&self) -> Option<GameResult> {
        self.tree[self.live()].result()
    }

    /// Side to move at the live end of the game.
    fn live_side(&self) -> Color {
        self.tree[self.live()].position().side_to_move()
    }

    /// Whether `side` still has its setup to make in the match.
    fn setup_pending(&self, side: Color) -> bool {
        self.tree.start_ply() + self.tree[self.live()].ply() <= side.index()
    }

    /// Longest the side to move may take for its turn at the live node.
    fn live_allowance(&self, tc: TimeControl, reserve: Duration) -> Duration {
        self.allowance(self.live_side(), tc, reserve)
    }

    /// Longest `side` may take for its next turn, given its reserve.
    fn allowance(&self, side: Color, tc: TimeControl, reserve: Duration) -> Duration {
        if self.setup_pending(side) { tc.setup_allowance(reserve) } else { tc.turn_allowance(reserve) }
    }

    /// Whether committing now plays a move in the match (a human's turn at
    /// the live node), rather than adding a variation. In a game with a
    /// remote side the move is sent to the server instead, and only one
    /// can be on its way.
    pub fn plays_live(&self) -> bool {
        self.matchup.as_ref().is_some_and(|m| m.outgoing.is_none())
            && self.cursor_node() == self.live()
            && self.live_result().is_none()
            && *self.player(self.live_side()) == Player::Human
    }

    /// Whether board input is accepted now. In a match, moves can be
    /// entered anywhere to plan (they become variations), but a setup only
    /// on a human's turn at the live node.
    pub fn can_input(&self) -> bool {
        self.matchup.is_none() || !self.game.is_setup_at(self.cursor) || self.plays_live()
    }

    fn require_input(&self) -> Result<(), ApiError> {
        if self.can_input() {
            Ok(())
        } else {
            Err(ApiError::state("a setup can only be entered on your own turn"))
        }
    }

    /// Shows `node`: on the current line if it's there, otherwise on the
    /// line through it.
    fn show(&mut self, node: NodeId) {
        match self.line.iter().position(|&n| n == node) {
            Some(i) => self.cursor = i,
            None => {
                self.line = self.line_through(node);
                self.cursor = self.tree[node].ply();
            }
        }
        self.refresh();
    }

    /// The path to `node`, then on to the end of a line: the line last
    /// shown after each node where there is one, otherwise the main
    /// continuation.
    fn line_through(&self, node: NodeId) -> Vec<NodeId> {
        let mut line = self.tree.path(node);
        let mut at = node;
        loop {
            let n = &self.tree[at];
            let followed = self.followed.get(&at).filter(|c| n.children().contains(c));
            let next = match followed {
                Some(&c) => c,
                None if n.result().is_some() => break,
                None => match n.children().first() {
                    Some(&c) => c,
                    None => break,
                },
            };
            line.push(next);
            at = next;
        }
        line
    }

    /// Brings the shown line up to date with the tree (it grows when moves
    /// are added at its end) and recomputes what depends on it.
    fn refresh(&mut self) {
        self.line = self.line_through(self.line_end());
        for pair in self.line.windows(2) {
            self.followed.insert(pair[0], pair[1]);
        }
        self.game = self.tree.to_game(self.line_end()).expect("the line exists");
        self.ids = compute_ids(&self.game);
        let setup_due = self.game.is_setup_at(self.cursor)
            && self.tree[self.cursor_node()].result().is_none()
            && match &self.matchup {
                None => self.cursor_node() == self.line_end(),
                Some(_) => self.plays_live(),
            };
        if !setup_due {
            self.setup_draft = None;
        } else if self.setup_draft.is_none() {
            let side = self.game.current_position().side_to_move();
            self.setup_draft = Some(self.draft_start(side));
        }
    }

    fn cursor_position(&self) -> &Position {
        self.tree[self.cursor_node()].position()
    }

    pub fn new_game(&mut self) {
        self.replace(GameTree::new(), Vec::new(), GameTree::ROOT, None);
    }

    /// A new game from a set position, refused if the position can't start
    /// one ([`check_start_position`]).
    pub fn new_game_from(&mut self, start: &StartPosition) -> Result<(), ApiError> {
        let tree = start_tree(start)?;
        self.replace(tree, Vec::new(), GameTree::ROOT, None);
        Ok(())
    }

    /// The shown position as a set position, for the position editor:
    /// with its move number, or gold to move at `2g` during the setups.
    pub fn shown_start(&self) -> StartPosition {
        let node = self.cursor_node();
        let mut position = self.cursor_position().clone();
        let ply = self.tree.start_ply() + self.tree[node].ply();
        if Game::is_setup_ply(ply) {
            position.set_side_to_move(Color::Gold);
            return StartPosition::new(position);
        }
        StartPosition { position, move_number: (ply / 2 + 1) as u32 }
    }

    /// Loads a record, showing the end of its main line.
    pub fn load(&mut self, record: &str) -> Result<(), ApiError> {
        if is_viewer_vars(record) {
            self.load_puzzle(ViewerGame::parse(record)?, PuzzleMeta::default());
            return Ok(());
        }
        self.load_record(GameRecord::parse(record)?);
        Ok(())
    }

    /// Loads arimaa.com's viewer variables (a puzzle page's answer file,
    /// or a game). With moves after its `startmove`, it's a puzzle: those
    /// moves are its solution, kept out of the tree until found or shown,
    /// and the puzzle's position is shown. Without, it's an ordinary game
    /// shown from that position, still with its question.
    pub fn load_puzzle(&mut self, game: ViewerGame, meta: PuzzleMeta) {
        let ViewerGame { mut record, start, solver, .. } = game;
        let line = record.tree.line_through(start);
        let at = line.iter().position(|&n| n == start).expect("on its own line");
        let solution: Vec<String> =
            line[at + 1..].iter().filter_map(|&n| record.tree[n].mv().map(Move::notation)).collect();
        for c in record.tree[start].children().to_vec() {
            record.tree.delete(c).expect("a child");
        }
        let question = record.tree[GameTree::ROOT].annotation().comment.clone();
        let side = record.tree[start].position().side_to_move();
        // The answer files' own title is just "Arimaa Puzzle" (and the
        // question pages' adds the id): then the question names it.
        let event = record.tag("Event").filter(|e| !e.starts_with("Arimaa Puzzle")).map(str::to_string);
        let title = meta.title.clone().or(event).or_else(|| question.clone());
        self.replace(record.tree, record.tags, start, None);
        self.puzzle = Some(Puzzle {
            meta: PuzzleMeta { title, ..meta },
            question,
            solver: solver.unwrap_or(side),
            status: if solution.is_empty() { PuzzleStatus::Open } else { PuzzleStatus::Solving },
            solution,
            progress: 0,
            frontier: start,
            hint: None,
            author: None,
            wrong_move: None,
            animation: Vec::new(),
        });
    }

    /// Checks a move just added from `parent`: at the puzzle's frontier, a
    /// move reaching the solution's position (or winning outright) is
    /// found, and the solution's reply is played after it; any other is
    /// wrong, and stays in the tree as a variation to look at.
    fn check_puzzle_move(&mut self, parent: NodeId, node: NodeId) {
        let Some(p) = self.puzzle.as_ref() else { return };
        let solving = matches!(p.status, PuzzleStatus::Solving | PuzzleStatus::Wrong);
        if !solving || parent != p.frontier || self.tree[parent].position().side_to_move() != p.solver {
            return;
        }
        let expected = p.solution.get(p.progress).cloned();
        let solver = p.solver;
        let mut game = self.tree.to_game(parent).expect("the node exists");
        game.reopen();
        let found = expected.is_some_and(|m| {
            game.play_notation(&m).is_ok() && game.current_position() == self.tree[node].position()
        });
        let won = self.tree[node].result().is_some_and(|r| r.winner == solver);
        let p = self.puzzle.as_mut().expect("checked");
        if !found && !won {
            p.status = PuzzleStatus::Wrong;
            let mv = self.tree[node].mv().map(Move::notation).unwrap_or_default();
            p.wrong_move = Some(format!("{} {mv}", self.tree.label_of(node).unwrap_or_default()));
            return;
        }
        p.wrong_move = None;
        p.progress += 1;
        p.frontier = node;
        if won || p.progress >= p.solution.len() {
            p.status = PuzzleStatus::Solved;
            return;
        }
        p.status = PuzzleStatus::Solving;
        // The other side answers as the solution does.
        let reply = p.solution[p.progress].clone();
        let Ok(r) = self.tree.add_notation(node, &reply) else {
            // A solution that doesn't play on from here: count it solved.
            self.puzzle.as_mut().expect("checked").status = PuzzleStatus::Solved;
            return;
        };
        self.show(r);
        let animation = self.move_animation(self.cursor - 1);
        let p = self.puzzle.as_mut().expect("checked");
        p.progress += 1;
        p.frontier = r;
        p.animation = animation;
        if p.progress >= p.solution.len() || self.tree[r].is_terminal() {
            p.status = PuzzleStatus::Solved;
        }
    }

    /// The reply played after a found puzzle move, to animate, once.
    pub fn take_puzzle_animation(&mut self) -> Vec<AnimStep> {
        self.puzzle.as_mut().map(|p| std::mem::take(&mut p.animation)).unwrap_or_default()
    }

    /// Adds the rest of the puzzle's solution from its frontier (as the main
    /// line there) and shows the position it starts from.
    pub fn show_puzzle_answer(&mut self) -> Result<(), ApiError> {
        let p = self.puzzle.as_mut().ok_or_else(|| ApiError::state("no puzzle"))?;
        if p.status == PuzzleStatus::Open {
            return Err(ApiError::state("this puzzle came without its answer"));
        }
        let (frontier, rest) = (p.frontier, p.solution[p.progress.min(p.solution.len())..].to_vec());
        if p.status != PuzzleStatus::Solved {
            p.status = PuzzleStatus::Shown;
        }
        p.progress = p.solution.len();
        let mut at = frontier;
        for m in &rest {
            at = self.tree.add_notation(at, m).map_err(|e| ApiError::illegal(format!("{m}: {e}")))?;
        }
        if !rest.is_empty() {
            self.tree.make_main_line(at).map_err(ApiError::illegal)?;
            // Stepping forward follows the answer, not a move tried before.
            self.followed.insert(frontier, self.tree[frontier].children()[0]);
            self.line = self.line_through(frontier);
        }
        self.turn = None;
        self.show(frontier);
        Ok(())
    }

    /// Shows the position the solver's next move is expected from, for
    /// another try after a wrong move.
    pub fn puzzle_retry(&mut self) -> Result<(), ApiError> {
        let p = self.puzzle.as_mut().ok_or_else(|| ApiError::state("no puzzle"))?;
        if p.status == PuzzleStatus::Wrong {
            p.status = PuzzleStatus::Solving;
            p.wrong_move = None;
        }
        let frontier = p.frontier;
        self.turn = None;
        self.show(frontier);
        Ok(())
    }

    /// The puzzle's arimaa.com id, if it has one and no hint was fetched yet.
    pub fn puzzle_needs_hint(&self) -> Option<String> {
        self.puzzle.as_ref().filter(|p| p.hint.is_none()).and_then(|p| p.meta.id.clone())
    }

    /// Keeps what the puzzle's page says: its hint (empty for none) and author.
    pub fn set_puzzle_page(&mut self, hint: String, author: Option<String>) {
        if let Some(p) = self.puzzle.as_mut() {
            p.hint = Some(hint);
            p.author = p.author.take().or(author);
        }
    }

    fn puzzle_view(&self) -> Option<PuzzleView> {
        let p = self.puzzle.as_ref()?;
        let left = p.solution.get(p.progress..).unwrap_or(&[]);
        // The solver moves at the frontier, then every other move.
        let moves_left = left.len().div_ceil(2) as u32;
        Some(PuzzleView {
            id: p.meta.id.clone(),
            title: p.meta.title.clone(),
            question: p.question.clone(),
            solver: p.solver,
            status: p.status,
            has_solution: !p.solution.is_empty(),
            moves_left,
            at_frontier: self.cursor_node() == p.frontier && self.turn.is_none(),
            hint: p.hint.clone(),
            hint_available: p.meta.id.is_some() && p.hint.is_none(),
            author: p.author.clone(),
            wrong_move: p.wrong_move.clone(),
        })
    }

    /// Makes `record` the game, showing the end of its main line.
    pub fn load_record(&mut self, record: GameRecord) {
        let end = record.tree.line_end(GameTree::ROOT);
        self.replace(record.tree, record.tags, end, None);
    }

    /// Makes `record` the game, showing its main line from the start: the
    /// position after both setups, so the next step forward is the first
    /// move.
    pub fn load_record_from_start(&mut self, record: GameRecord) {
        let main = record.tree.main_line();
        let setups = 2usize.saturating_sub(record.tree.start_ply());
        let at = main[main.len().min(setups + 1) - 1];
        self.replace(record.tree, record.tags, at, None);
    }

    /// Starts a new game between the given players, with a time control per
    /// side (gold, silver); `None` leaves that side untimed.
    /// With `takebacks`, played moves can be taken back.
    pub fn start_match(
        &mut self,
        players: [Player; 2],
        time_controls: [Option<TimeControl>; 2],
        takebacks: bool,
    ) {
        self.start_match_from(players, time_controls, takebacks, None).expect("no position to refuse");
    }

    /// [`Session::start_match`] from a set position, or from the empty board
    /// with `None`. A position that can't start a game is refused.
    pub fn start_match_from(
        &mut self,
        players: [Player; 2],
        time_controls: [Option<TimeControl>; 2],
        takebacks: bool,
        start: Option<&StartPosition>,
    ) -> Result<(), ApiError> {
        let tree = match start {
            Some(start) => start_tree(start)?,
            None => GameTree::new(),
        };
        // arimaa.com's setup minute is for humans: engines playing each
        // other get the plain move time.
        let time_controls = if players.iter().all(|p| matches!(p, Player::Engine { .. })) {
            time_controls.map(|tc| tc.map(|t| t.with_setup_minimum(Duration::ZERO)))
        } else {
            time_controls
        };
        let now = Instant::now();
        let clock = time_controls.iter().any(Option::is_some).then(|| Clock {
            tcs: time_controls,
            reserves: time_controls.map(|tc| tc.map_or(Duration::ZERO, |t| t.starting_reserve())),
            game_started: now,
        });
        let mut matchup = Match {
            players,
            live: GameTree::ROOT,
            clock,
            thinking: None,
            turn_started: Instant::now(),
            last_move_time: None,
            takebacks,
            turn_starts: HashMap::new(),
            outgoing: None,
            takeback: None,
            takeback_requests: true,
            clock_stopped: false,
            idle_reserves: [None; 2],
        };
        matchup.turn_starts.insert(GameTree::ROOT, matchup.turn_start(now));
        // The record keeps the time controls, so the clocks can be worked
        // out again from the move times once it's loaded: `TimeControl`
        // when both sides share one, otherwise one tag per timed side (as
        // cutechess writes `WhiteTimeControl`).
        let mut tags: Vec<(String, String)> = match time_controls {
            [Some(gold), Some(silver)] if gold == silver => vec![("TimeControl".into(), gold.to_string())],
            tcs => Color::ALL
                .into_iter()
                .zip(tcs)
                .filter_map(|(side, tc)| Some((format!("{side:?}TimeControl"), tc?.to_string())))
                .collect(),
        };
        // The setup minimum isn't in the time control's text; a record
        // without the tag means arimaa.com's minute.
        if let Some(minimum) = time_controls.iter().flatten().map(TimeControl::setup_minimum).next()
            && minimum != DEFAULT_SETUP_MINIMUM
        {
            tags.push((SETUP_MINIMUM_TAG.into(), TimeControl::format_time(minimum)));
        }
        self.replace(tree, tags, GameTree::ROOT, Some(matchup));
        // Analysis stays on across games, but not into an online game the
        // user plays.
        if self.plays_online() {
            self.analysis = None;
        }
        Ok(())
    }

    /// Stops the match: the game stays as it is, and both sides become free
    /// play again.
    pub fn end_match(&mut self) {
        if self.plays_online() {
            self.left_online = true;
        }
        if self.matchup.take().is_some() {
            self.generation += 1;
            self.refresh();
        }
    }

    pub fn set_thinking(&mut self, side: Option<Color>) {
        if let Some(m) = &mut self.matchup {
            m.thinking = side;
        }
    }

    /// Replaces the options for this game of the engine playing `side`.
    /// They reach the engine before its next search.
    pub fn set_engine_options(&mut self, side: Color, options: Vec<EngineOption>) -> Result<(), ApiError> {
        let player = self.matchup.as_mut().map(|m| &mut m.players[side.index()]);
        let Some(Player::Engine { options: current, .. }) = player else {
            return Err(ApiError::state(format!("{side:?} isn't an engine in this game")));
        };
        *current = options;
        self.refresh();
        Ok(())
    }

    /// The engine turn to request now, if an engine is to move.
    pub fn engine_turn(&self) -> Option<EngineTurn> {
        let m = self.matchup.as_ref().filter(|m| !m.server_clock())?;
        if self.live_result().is_some() {
            return None;
        }
        let side = self.live_side();
        let Player::Engine { id, .. } = &m.players[side.index()] else { return None };
        let (start, moves) = self.tree.engine_line(m.live);
        Some(EngineTurn {
            generation: self.generation,
            side,
            engine_id: id.clone(),
            ply: self.tree[m.live].ply(),
            start,
            moves,
            time_control: m.clock.as_ref().and_then(|c| c.tc(side)),
            reserves: m.clock.as_ref().map(|c| c.reserves),
            deadline: self.turn_deadline(),
        })
    }

    /// When the side to move runs out of time (its turn allowance or the
    /// game time limit, whichever comes first), in a timed match.
    pub fn turn_deadline(&self) -> Option<Instant> {
        let m = self.matchup.as_ref()?;
        let clock = m.clock.as_ref()?;
        if self.live_result().is_some() {
            return None;
        }
        let side = self.live_side();
        let turn =
            clock.tc(side).map(|tc| m.turn_started + self.live_allowance(tc, clock.reserves[side.index()]));
        match (turn, clock.game_deadline()) {
            (Some(t), Some(g)) => Some(t.min(g)),
            (t, g) => t.or(g),
        }
    }

    /// Ends the game if time has run out: the side to move loses on time, or
    /// if the game time limit passed, the game is decided by score. Returns
    /// whether it ended.
    /// With a remote side the server flags time, so this never ends it.
    pub fn check_timeout(&mut self, now: Instant) -> bool {
        if self.matchup.as_ref().is_some_and(Match::server_clock) {
            return false;
        }
        if !self.turn_deadline().is_some_and(|d| now >= d) {
            return false;
        }
        let game_limit = self.matchup.as_ref().and_then(|m| m.clock.as_ref()).and_then(Clock::game_deadline);
        if game_limit.is_some_and(|g| now >= g) {
            let winner = self.tree.score_winner(self.live());
            self.finish(
                GameResult { winner, reason: WinReason::Score },
                Some("game time limit reached".into()),
            );
        } else {
            let side = self.live_side();
            self.finish(GameResult { winner: side.opponent(), reason: WinReason::Timeout }, None);
        }
        true
    }

    /// Ends the game with a result decided outside the board. Plans made
    /// after the live position stay, as analysis after the end.
    fn finish(&mut self, result: GameResult, detail: Option<String>) {
        let live = self.live();
        let at_live = self.cursor_node() == live;
        if self.tree.end_line(live, result).is_ok() {
            self.end_detail = detail;
            if at_live {
                self.turn = None;
            }
            if let Some(m) = &mut self.matchup {
                m.thinking = None;
            }
        }
        self.refresh();
    }

    /// The engines playing (gold, silver) in the current match: their ids
    /// and options for this game.
    pub fn engine_players(&self) -> [Option<(String, Vec<EngineOption>)>; 2] {
        let id = |p: &Player| match p {
            Player::Engine { id, options, .. } => Some((id.clone(), options.clone())),
            Player::Human | Player::Remote { .. } => None,
        };
        match &self.matchup {
            Some(m) => [id(&m.players[0]), id(&m.players[1])],
            None => [None, None],
        }
    }

    /// Ends the game because the engine for `side` failed (crashed, didn't
    /// start, ...), at any point of the game.
    pub fn engine_failed(&mut self, generation: u64, side: Color, detail: String) {
        if generation == self.generation && self.live_result().is_none() {
            self.finish(GameResult { winner: side.opponent(), reason: WinReason::Forfeit }, Some(detail));
        }
    }

    /// Timing and clock bookkeeping for a move by the side to move, before
    /// it's added. Returns false (and ends the game) if the move came too
    /// late. A server keeping the clock sets the reserves itself.
    fn clock_move(&mut self, now: Instant) -> bool {
        let setup = self.tree.setup_due(self.live());
        let side = self.live_side();
        let Some(m) = self.matchup.as_mut() else { return true };
        let used = now.saturating_duration_since(m.turn_started);
        m.last_move_time = Some(used);
        m.turn_started = now;
        if m.server_clock() {
            return true;
        }
        let Some(clock) = m.clock.as_mut() else { return true };
        let Some(tc) = clock.tc(side) else { return true };
        let reserve = clock.reserves[side.index()];
        let allowance = if setup { tc.setup_allowance(reserve) } else { tc.turn_allowance(reserve) };
        if used > allowance {
            self.finish(GameResult { winner: side.opponent(), reason: WinReason::Timeout }, None);
            return false;
        }
        clock.reserves[side.index()] = if setup {
            tc.reserve_after_setup(reserve, used)
        } else {
            tc.reserve_after(reserve, used, Rounding::Exact)
        };
        true
    }

    /// How long the most recent move in the match took. Once a later move
    /// waits behind its live animation, the rest fits into this.
    pub fn last_move_time(&self) -> Option<Duration> {
        self.matchup.as_ref().and_then(|m| m.last_move_time)
    }

    /// End-of-turn checks that depend on the match (the turn limit). A
    /// server keeping the clock applies them itself.
    fn after_move(&mut self, mover: Color, ply: usize) {
        let limit = self
            .matchup
            .as_ref()
            .filter(|m| !m.server_clock())
            .and_then(|m| m.clock.as_ref())
            .and_then(Clock::turn_limit);
        if let Some(limit) = limit
            && mover == Color::Silver
            && (ply / 2 + 1) as u32 >= limit
        {
            let winner = self.tree.score_winner(self.live());
            self.finish(
                GameResult { winner, reason: WinReason::Score },
                Some(format!("turn limit of {limit} reached")),
            );
        }
    }

    /// Plays a move from the engine for `side` on turn `ply`. A stale reply
    /// (the game moved on) is ignored. An illegal move loses the game. The
    /// board follows the new move if the user was watching the live position.
    pub fn apply_engine_move(
        &mut self,
        generation: u64,
        side: Color,
        ply: usize,
        text: &str,
    ) -> Result<Vec<AnimStep>, ApiError> {
        let Some(live) = self.matchup.as_ref().map(|m| m.live) else {
            return Err(ApiError::state("no match"));
        };
        if generation != self.generation
            || ply != self.tree[live].ply()
            || side != self.live_side()
            || self.live_result().is_some()
        {
            return Err(ApiError::state("stale engine move"));
        }
        if let Some(m) = &mut self.matchup {
            m.thinking = None;
        }
        if !self.clock_move(Instant::now()) {
            return Ok(Vec::new());
        }
        let following = self.cursor_node() == live;
        if text.trim().eq_ignore_ascii_case("resign") {
            self.finish(GameResult { winner: side.opponent(), reason: WinReason::Resignation }, None);
            return Ok(Vec::new());
        }
        let node = match self.tree.add_notation(live, text) {
            Ok(node) => node,
            Err(e) => {
                let detail = format!("{side:?} engine played {text:?}: {e}");
                self.finish(
                    GameResult { winner: side.opponent(), reason: WinReason::IllegalMove },
                    Some(detail),
                );
                return Ok(Vec::new());
            }
        };
        self.play_live(node);
        self.after_move(side, ply);
        if following {
            self.turn = None;
            self.show(node);
            return Ok(self.move_animation(ply));
        }
        self.refresh();
        Ok(Vec::new())
    }

    /// Brings the match's played moves in line with `moves`, every move a
    /// server reports for a game with a remote side (in notation, setups
    /// included). Moves past the live node are played. If the server's list
    /// is shorter or differs (a takeback), the live node goes back to where
    /// they agree first, and the moves dropped stay as the continuation, as
    /// with [`Session::take_back`]. The board follows if the user was
    /// watching the live position, animating the new moves one after
    /// another (a long poll can bring a move and a quick reply together,
    /// and a reconnect what was missed), unless a setup is among them
    /// (joining the game).
    ///
    /// A move the rules refuse is an error; the moves before it are still
    /// played.
    ///
    /// `last_used` is the server's time for its last move, which replaces
    /// the local measure when that move is new. Other moves arriving
    /// together get no time: they were made while nobody was watching.
    pub fn sync_remote(
        &mut self,
        generation: u64,
        moves: &[String],
        last_used: Option<Duration>,
    ) -> Result<RemoteMoves, ApiError> {
        let Some(m) = self.matchup.as_ref().filter(|m| m.server_clock()) else {
            return Err(ApiError::state("no game with a remote player"));
        };
        if generation != self.generation {
            return Err(ApiError::state("stale remote moves"));
        }
        let old_live = m.live;
        let path = self.tree.path(old_live);
        // Showing the live position, or the user's move on its way there.
        let shown = self.cursor_node();
        let following = shown == old_live || m.outgoing == Some(shown);
        let refuse = |i: usize, e: GameError| ApiError::state(format!("server move {}: {e}", i + 1));
        // How many of the server's moves the played line already has.
        let mut agree = 0;
        while agree + 1 < path.len() && agree < moves.len() {
            let node = self.tree.add_notation(path[agree], &moves[agree]).map_err(|e| refuse(agree, e))?;
            if node != path[agree + 1] {
                break;
            }
            agree += 1;
        }
        if agree + 1 == path.len() && agree == moves.len() {
            return Ok(RemoteMoves::default());
        }
        if self.live_result().is_some() {
            return Err(ApiError::state("the server's moves changed after the game ended"));
        }
        if agree + 1 < path.len() {
            let Some(m) = &mut self.matchup else { unreachable!("checked above") };
            m.live = path[agree];
            m.thinking = None;
            // A takeback: any request has its answer.
            m.takeback = None;
        }
        let mut added = 0;
        let mut refused = None;
        let catching_up = moves.len() > agree + 1;
        for (i, text) in moves.iter().enumerate().skip(agree) {
            let live = self.live();
            let node = match self.tree.add_notation(live, text) {
                Ok(node) => node,
                Err(e) => {
                    refused = Some(refuse(i, e));
                    break;
                }
            };
            let (mover, ply) = (self.live_side(), self.tree[live].ply());
            self.clock_move(Instant::now());
            if catching_up && let Some(m) = &mut self.matchup {
                // Moves made while we weren't following: how long each
                // took isn't known.
                m.last_move_time = None;
            }
            self.play_live(node);
            self.after_move(mover, ply);
            added += 1;
        }
        if added > 0
            && refused.is_none()
            && let Some(used) = last_used
            && let Some(m) = &self.matchup
            && let Ok(annotation) = self.tree.annotation_mut(m.live)
        {
            m.record_move_time(annotation, used);
        }
        let live = self.live();
        let finished = self.live_result().is_some();
        if let Some(m) = &mut self.matchup
            && m.outgoing.is_some_and(|o| finished || self.tree[o].parent() != Some(live))
        {
            m.outgoing = None;
        }
        let mut anim = RemoteMoves::default();
        if following && live == shown {
            // The user's own move came back: the board already shows it.
            self.refresh();
        } else if following {
            self.turn = None;
            self.show(live);
            if added > 0 && refused.is_none() {
                anim = self.catch_up(shown, live);
            }
        } else {
            self.refresh();
        }
        refused.map_or(Ok(anim), Err)
    }

    /// Whether the match has a remote side, so the server plays the moves.
    fn server_game(&self) -> bool {
        self.matchup.as_ref().is_some_and(Match::server_clock)
    }

    /// Marks `node`, the human's move after the live node, as sent to the
    /// server, and makes it the main continuation.
    fn send(&mut self, node: NodeId) {
        self.tree.make_first(node).expect("the node exists");
        if let Some(m) = &mut self.matchup {
            m.outgoing = Some(node);
        }
    }

    /// Renames `side`'s remote player (an opponent who sat down after the
    /// game was opened). Returns whether the name changed.
    pub fn set_remote_name(&mut self, side: Color, name: &str) -> bool {
        match self.matchup.as_mut().map(|m| &mut m.players[side.index()]) {
            Some(Player::Remote { name: n }) if n != name => {
                *n = name.to_string();
                true
            }
            _ => false,
        }
    }

    /// The human's move to send to the server, in a game with a remote
    /// side, until the server's list has it.
    pub fn outgoing_move(&self) -> Option<OutgoingMove> {
        let node = self.matchup.as_ref()?.outgoing?;
        Some(OutgoingMove {
            generation: self.generation,
            node,
            ply: self.tree[node].ply() - 1,
            text: self.tree[node].mv()?.notation(),
        })
    }

    /// The server refused the outgoing move `node`: it's no longer on its
    /// way, and stays in the tree as a plan (Enter sends it again).
    pub fn move_refused(&mut self, generation: u64, node: NodeId) -> Result<(), ApiError> {
        let Some(m) = self.matchup.as_mut().filter(|m| m.outgoing == Some(node)) else {
            return Err(ApiError::state("no such move on its way to the server"));
        };
        if generation != self.generation {
            return Err(ApiError::state("stale move"));
        }
        m.outgoing = None;
        self.refresh();
        Ok(())
    }

    /// Sets the clocks to what the server reports, in a game with a remote
    /// side.
    pub fn set_remote_clock(&mut self, generation: u64, reported: RemoteClock) -> Result<(), ApiError> {
        if generation != self.generation {
            return Err(ApiError::state("stale remote clock"));
        }
        let live_side = self.live_side();
        let Some(m) = self.matchup.as_mut().filter(|m| m.server_clock()) else {
            return Err(ApiError::state("no game with a remote player"));
        };
        let now = Instant::now();
        let back = |d: Duration| now.checked_sub(d).unwrap_or(now);
        for side in Color::ALL.into_iter().filter(|&s| !reported.running || s != live_side) {
            m.idle_reserves[side.index()] = Some(reported.reserves[side.index()]);
        }
        m.turn_started = reported.turn_started.unwrap_or_else(|| back(reported.turn_elapsed));
        m.clock_stopped = !reported.running;
        if let Some(clock) = &mut m.clock {
            clock.reserves = reported.reserves;
            if let Some(started) = reported.game_started.or_else(|| reported.game_elapsed.map(back)) {
                clock.game_started = started;
            }
        }
        Ok(())
    }

    /// Ends a game with a remote side with the result the server reports.
    /// A result the rules already gave the last move (a goal, say) must be
    /// the same one; a different one is an error, since the server decides.
    pub fn finish_remote(
        &mut self,
        generation: u64,
        result: GameResult,
        detail: Option<String>,
    ) -> Result<(), ApiError> {
        if generation != self.generation || !self.matchup.as_ref().is_some_and(Match::server_clock) {
            return Err(ApiError::state("no game with a remote player"));
        }
        if let Some(m) = &mut self.matchup {
            m.outgoing = None;
            m.takeback = None;
        }
        match self.live_result() {
            None => self.finish(result, detail),
            Some(r) if r == result => {}
            Some(r) => {
                return Err(ApiError::state(format!(
                    "the server's result {result:?} differs from the rules' {r:?}"
                )));
            }
        }
        Ok(())
    }

    /// Ends a game with a remote side that the server ended without a
    /// winner (abandoned): the result can't go in the tree, so the match
    /// stops, as [`Session::end_match`] stops it, but the user hasn't left
    /// a game being played.
    pub fn abandon_remote(&mut self, generation: u64) -> Result<(), ApiError> {
        if generation != self.generation || !self.server_game() {
            return Err(ApiError::state("no game with a remote player"));
        }
        self.matchup = None;
        self.generation += 1;
        self.refresh();
        Ok(())
    }

    /// Plays the moves an ended game with a remote side is missing, from
    /// its full list (`moves`, a finished game's record), and ends it again
    /// with the same result. The server can report a game's result before
    /// its last moves (bots move fast), and the game was ended where it
    /// stood. Returns the animation, as [`Session::sync_remote`] does; a
    /// list that doesn't continue the played line changes nothing.
    pub fn complete_remote(&mut self, generation: u64, moves: &[String]) -> Result<RemoteMoves, ApiError> {
        if generation != self.generation || !self.server_game() {
            return Err(ApiError::state("no game with a remote player"));
        }
        let Some(result) = self.live_result() else {
            return Err(ApiError::state("the game hasn't ended"));
        };
        let path = self.tree.path(self.live());
        if moves.len() < path.len() {
            return Ok(RemoteMoves::default());
        }
        // Only a continuation of the line played (checked on a copy, so a
        // different move leaves no variation).
        let mut probe = self.tree.clone();
        let continues =
            path.windows(2).zip(moves).all(|(pair, text)| probe.add_notation(pair[0], text) == Ok(pair[1]));
        if !continues {
            return Ok(RemoteMoves::default());
        }
        let live = self.live();
        if self.tree.unend_line(live).is_err() {
            // The rules ended the game there: nothing can follow.
            return Ok(RemoteMoves::default());
        }
        let detail = self.end_detail.take();
        let played = self.sync_remote(generation, moves, None);
        if self.live_result().is_none() {
            self.finish(result, detail);
        }
        played
    }

    /// The user's side in a game with a remote side.
    fn user_side(&self) -> Option<Color> {
        let m = self.matchup.as_ref().filter(|m| m.server_clock())?;
        [Color::Gold, Color::Silver].into_iter().find(|c| m.players[c.index()] == Player::Human)
    }

    /// Why the user can't ask for a takeback now, in a game with a remote
    /// side, or `None` if they can.
    fn takeback_blocker(&self) -> Option<&'static str> {
        let Some(m) = self.matchup.as_ref().filter(|_| self.user_side().is_some()) else {
            return Some("takebacks are asked only in a game you play on a server");
        };
        if !m.takeback_requests {
            Some("arimaa.com doesn't allow takebacks in rated games")
        } else if self.live_result().is_some() {
            Some("the game is over")
        } else if m.takeback.is_some() {
            Some("a takeback request is already open")
        } else if m.outgoing.is_some() {
            Some("your move is on its way to the server")
        } else if self.back_to_human(m).is_none() {
            Some("there's no move to take back")
        } else {
            None
        }
    }

    /// Stops the user asking for takebacks in this match (a rated game on
    /// a server). The opponent's requests can still be answered.
    pub fn forbid_takeback_requests(&mut self) {
        if let Some(m) = &mut self.matchup {
            m.takeback_requests = false;
        }
    }

    /// Asks the opponent to take back the user's last move, in a game with
    /// a remote side: on the user's turn the server takes back two plies
    /// (the opponent's move too), on the opponent's turn one. The request
    /// goes out through [`Session::outgoing_takeback`]; if it's accepted,
    /// the server's list goes back ([`Session::sync_remote`]).
    pub fn request_takeback(&mut self) -> Result<(), ApiError> {
        if let Some(why) = self.takeback_blocker() {
            return Err(ApiError::state(why));
        }
        let by = self.user_side().expect("checked above");
        if let Some(m) = &mut self.matchup {
            m.takeback = Some(Takeback { by, state: TakebackState::Asking });
        }
        Ok(())
    }

    /// Answers the opponent's takeback request, in a game with a remote
    /// side. The answer goes out through [`Session::outgoing_takeback`].
    pub fn answer_takeback(&mut self, accept: bool) -> Result<(), ApiError> {
        let user = self.user_side();
        let Some(t) = self.matchup.as_mut().and_then(|m| m.takeback.as_mut()) else {
            return Err(ApiError::state("there's no takeback request to answer"));
        };
        if user.is_none_or(|u| u == t.by) || t.state != TakebackState::Pending {
            return Err(ApiError::state("there's no takeback request to answer"));
        }
        t.state = TakebackState::Answer { accept, sent: false };
        Ok(())
    }

    /// The takeback request or answer to send to the server, if any.
    pub fn outgoing_takeback(&self) -> Option<OutgoingTakeback> {
        let action = match self.matchup.as_ref()?.takeback?.state {
            TakebackState::Asking => TakebackAction::Request,
            TakebackState::Answer { accept, sent: false } => TakebackAction::Reply(accept),
            _ => return None,
        };
        Some(OutgoingTakeback { generation: self.generation, action })
    }

    /// The server took `action` (answered `ok`).
    pub fn takeback_sent(&mut self, generation: u64, action: TakebackAction) -> Result<(), ApiError> {
        let t = self.takeback_mut(generation)?;
        match (action, t.state) {
            (TakebackAction::Request, TakebackState::Asking) => t.state = TakebackState::Sent,
            (TakebackAction::Reply(a), TakebackState::Answer { accept, sent: false }) if a == accept => {
                t.state = TakebackState::Answer { accept, sent: true };
            }
            _ => return Err(ApiError::state("no such takeback action on its way")),
        }
        Ok(())
    }

    /// `action` didn't reach the server, or the server refused it or never
    /// showed it: a request is dropped, and an answer can be given again.
    pub fn takeback_failed(&mut self, generation: u64, action: TakebackAction) -> Result<(), ApiError> {
        let t = self.takeback_mut(generation)?;
        match (action, t.state) {
            (TakebackAction::Request, TakebackState::Asking | TakebackState::Sent) => {
                self.matchup.as_mut().expect("checked above").takeback = None;
            }
            (TakebackAction::Reply(_), TakebackState::Answer { .. }) => t.state = TakebackState::Pending,
            _ => return Err(ApiError::state("no such takeback action on its way")),
        }
        Ok(())
    }

    /// Whether the user's takeback request was sent and the server hasn't
    /// shown it yet.
    pub fn takeback_unconfirmed(&self) -> bool {
        self.matchup.as_ref().and_then(|m| m.takeback).is_some_and(|t| t.state == TakebackState::Sent)
    }

    fn takeback_mut(&mut self, generation: u64) -> Result<&mut Takeback, ApiError> {
        if generation != self.generation {
            return Err(ApiError::state("stale takeback"));
        }
        self.matchup
            .as_mut()
            .and_then(|m| m.takeback.as_mut())
            .ok_or_else(|| ApiError::state("there's no takeback request"))
    }

    /// Brings the takeback request in line with the server's: `by` is the
    /// side whose request it shows, if any. Call it after
    /// [`Session::sync_remote`], which settles an accepted request; a
    /// request of the user's that the server stops showing without going
    /// back was declined.
    pub fn sync_takeback(
        &mut self,
        generation: u64,
        by: Option<Color>,
    ) -> Result<Option<TakebackEnd>, ApiError> {
        if generation != self.generation || !self.server_game() {
            return Err(ApiError::state("no game with a remote player"));
        }
        let user = self.user_side();
        let Some(m) = &mut self.matchup else { unreachable!("checked above") };
        let mut end = None;
        m.takeback = match (by, m.takeback) {
            // Shown: the user's request reached the server; an answer on
            // its way stays until the server takes it.
            (Some(by), Some(t)) if t.by == by => Some(match t.state {
                TakebackState::Asking | TakebackState::Sent => Takeback { by, state: TakebackState::Pending },
                _ => t,
            }),
            (Some(by), _) => Some(Takeback { by, state: TakebackState::Pending }),
            // Not shown: a request not yet sent, or one the server may not
            // have shown yet, stays.
            (None, Some(t)) if matches!(t.state, TakebackState::Asking | TakebackState::Sent) => Some(t),
            (None, Some(t)) => {
                if Some(t.by) == user && t.state == TakebackState::Pending {
                    end = Some(TakebackEnd::Declined);
                }
                None
            }
            (None, None) => None,
        };
        Ok(end)
    }

    /// Makes `node`, a child of the live node, the match's new live node
    /// and the main continuation (a plan for the same move becomes it).
    /// The time the move took (from `clock_move`) goes on it as `%emt`.
    fn play_live(&mut self, node: NodeId) {
        self.tree.make_first(node).expect("the node exists");
        if let Some(m) = &mut self.matchup {
            if let Some(used) = m.last_move_time
                && let Ok(annotation) = self.tree.annotation_mut(node)
            {
                m.record_move_time(annotation, used);
            }
            m.live = node;
            let start = m.turn_start(m.turn_started);
            m.turn_starts.insert(node, start);
        }
    }

    /// Sets the times of the match's played line, one per move from the
    /// first setup, as a finished game's record gives them. Does nothing
    /// (and returns false) if the count doesn't match the moves played.
    pub fn fill_move_times(&mut self, generation: u64, times: &[Duration]) -> bool {
        let Some(m) = self.matchup.as_ref().filter(|_| generation == self.generation) else {
            return false;
        };
        let path = self.tree.path(m.live);
        if path.len() != times.len() + 1 {
            return false;
        }
        for (&node, &time) in path[1..].iter().zip(times) {
            if let Ok(annotation) = self.tree.annotation_mut(node) {
                m.record_move_time(annotation, time);
            }
        }
        self.refresh();
        true
    }

    /// The game as a record: a plain record when it's one line without
    /// comments or tags (or `main_line_only` is set), otherwise the full
    /// record with variations.
    pub fn export(&self, main_line_only: bool) -> String {
        self.export_record(main_line_only, false, false)
    }

    /// The game as a record, as [`Session::export`] writes it, with what the
    /// shown engine found about each move it analysed in the move's comment:
    /// with `evals` its eval as `[%eval]` (see [`eval_command`]), with
    /// `chances` gold's chance of winning as `[%win]` (see [`win_command`]).
    /// The flags decide what the record has: a command the game's comments
    /// already hold (from a record loaded earlier) is kept only when its
    /// flag is on, and the engine's value replaces it. A main-line-only
    /// record has no comments, so it has neither.
    pub fn export_record(&self, main_line_only: bool, evals: bool, chances: bool) -> String {
        if main_line_only {
            return self.tree.main_game().to_record();
        }
        let mut tree = self.tree.clone();
        let ids: Vec<NodeId> = self.tree.node_ids().collect();
        for &id in &ids {
            let Ok(a) = tree.annotation_mut(id) else { continue };
            if !evals {
                a.remove_command("eval");
            }
            if !chances {
                a.remove_command("win");
            }
        }
        if let Some(lines) = self.shown_evals().filter(|_| evals || chances) {
            for (&id, line) in lines {
                if id == GameTree::ROOT || !self.tree.contains(id) {
                    continue;
                }
                let Some(eval) = line.eval else { continue };
                let Ok(a) = tree.annotation_mut(id) else { continue };
                if evals {
                    a.set_command("eval", &eval_command(eval));
                }
                if let Some(win) = win_command(eval).filter(|_| chances) {
                    a.set_command("win", &win);
                }
            }
        }
        if self.tags.is_empty() && tree.is_plain() {
            return tree.main_game().to_record();
        }
        GameRecord { tags: self.tags.clone(), tree }.to_record()
    }

    /// The shown source's lines by node; none while analysis isn't allowed.
    fn shown_evals(&self) -> Option<&HashMap<NodeId, AnalysisLine>> {
        if !self.analysis_allowed() {
            return None;
        }
        self.evals.get(self.shown_source()?.as_ref())
    }

    /// The source whose lines are shown (the eval bar, the graph, the move
    /// list's evals and marks, the record's `%eval`, a run's priorities):
    /// the running engine's; else the one the user chose last, when the
    /// game has lines from it; else that of the engine they analysed with
    /// last (once its author is known), which opening analysis runs.
    fn shown_source(&self) -> Option<Cow<'_, str>> {
        if let Some(a) = &self.analysis {
            return Some(self.source_of(&a.id));
        }
        if let Some(s) = self.preferred_source.as_deref().filter(|s| self.game_lines(s) > 0) {
            return Some(Cow::Borrowed(s));
        }
        let engine = self.preferred_engine.as_deref()?;
        self.engine_authors.get(engine).map(|a| Cow::Borrowed(a.as_str()))
    }

    /// The shown source as the view gives it (`shown_source`): none while
    /// analysis isn't allowed or for an engine whose author isn't known.
    pub fn view_source(&self) -> Option<String> {
        self.shown_source()
            .filter(|s| self.analysis_allowed() && !s.starts_with(UNNAMED))
            .map(Cow::into_owned)
    }

    /// The source `engine` (its id in the engine list) keeps its lines
    /// under: its author once known.
    fn source_of(&self, engine: &str) -> Cow<'_, str> {
        match self.engine_authors.get(engine) {
            Some(a) => Cow::Borrowed(a),
            None => Cow::Owned(format!("{UNNAMED}{engine}")),
        }
    }

    /// The source the user chose (`analysisSource`) and the engine they
    /// analysed with last (`analysisEngine`, if it's still installed), so
    /// a game without a running engine shows what they last looked at.
    pub fn set_preferred_source(&mut self, source: Option<String>, engine: Option<String>) {
        self.preferred_source = source;
        self.preferred_engine = engine;
    }

    /// What the record could carry, for the Record dialog's options: evals
    /// (`[%eval]`) and win chances (`[%win]`), from the shown engine or from
    /// the game's own comments.
    fn record_analysis(&self) -> (bool, bool) {
        let lines = self.shown_evals().into_iter().flat_map(|l| l.values());
        let engine = lines.filter(|l| l.node != GameTree::ROOT).filter_map(|l| l.eval);
        let (mut evals, mut chances) = (false, false);
        for eval in engine {
            evals = true;
            chances |= matches!(eval, Eval::CentiRabbits { chance: Some(_), .. });
        }
        for id in self.tree.node_ids().filter(|&id| id != GameTree::ROOT) {
            let a = self.tree[id].annotation();
            evals |= a.command("eval").is_some();
            chances |= a.command("win").is_some();
        }
        (evals, chances)
    }

    /// Shows the live position of a match (or the end of the line in free
    /// play), discarding any turn in progress.
    pub fn goto_live(&mut self) {
        self.turn = None;
        let live = self.live();
        self.show(live);
    }

    /// Shows `node`, discarding any turn in progress: on the current line if
    /// it's there, otherwise on the line through it. A move forward or back
    /// from the shown node is animated.
    pub fn goto_node(&mut self, node: NodeId) -> Result<Vec<AnimStep>, ApiError> {
        if !self.tree.contains(node) {
            return Err(ApiError::state("that move no longer exists"));
        }
        if let Some(ply) = self.line.iter().position(|&n| n == node) {
            return self.goto(ply);
        }
        let from = self.cursor_node();
        let had_turn = self.turn.take().is_some();
        self.show(node);
        // Off the line, only a step forward can be next to the old cursor.
        let forward = self.tree[node].parent() == Some(from);
        Ok(if forward && !had_turn { self.move_animation(self.cursor - 1) } else { Vec::new() })
    }

    /// Shows the move `offset` places away among the alternatives for the
    /// shown move (the previous or next variation), if there is one.
    pub fn goto_sibling(&mut self, offset: isize) -> Result<Vec<AnimStep>, ApiError> {
        let node = self.cursor_node();
        let Some(parent) = self.tree[node].parent() else { return Ok(Vec::new()) };
        let siblings = self.tree[parent].children();
        let i = siblings.iter().position(|&c| c == node).expect("a child of its parent");
        match i.checked_add_signed(offset).and_then(|j| siblings.get(j)) {
            Some(&other) => self.goto_node(other),
            None => Ok(Vec::new()),
        }
    }

    /// Shows the next (or previous) move on the shown line that has
    /// alternatives, or the end (or start) of the line if there's none.
    pub fn goto_branch(&mut self, forward: bool) -> Result<Vec<AnimStep>, ApiError> {
        let branches = |ply: &usize| {
            let node = &self.tree[self.line[*ply]];
            node.parent().is_some_and(|p| self.tree[p].children().len() > 1)
        };
        let ply = if forward {
            (self.cursor + 1..self.line.len()).find(branches).unwrap_or(self.line.len() - 1)
        } else {
            (1..self.cursor).rev().find(branches).unwrap_or(0)
        };
        if ply == self.cursor { Ok(Vec::new()) } else { self.goto(ply) }
    }

    /// Sets the comment after `node` (the game comment for the root). An
    /// empty comment removes it.
    pub fn set_comment(&mut self, node: NodeId, text: &str) -> Result<Vec<AnimStep>, ApiError> {
        let text = text.trim_end();
        let annotation = self.tree.annotation_mut(node).map_err(ApiError::illegal)?;
        annotation.set_comment_text(text);
        Ok(Vec::new())
    }

    /// Adds a glyph to `node`'s move, replacing one of the same kind, or
    /// removes it if the move has it already.
    pub fn toggle_glyph(&mut self, node: NodeId, glyph: Glyph) -> Result<Vec<AnimStep>, ApiError> {
        if node == GameTree::ROOT {
            return Err(ApiError::state("glyphs go on moves"));
        }
        let annotation = self.tree.annotation_mut(node).map_err(ApiError::illegal)?;
        if annotation.glyphs.contains(&glyph) {
            annotation.remove_glyph(glyph);
        } else {
            annotation.set_glyph(glyph);
        }
        Ok(Vec::new())
    }

    /// True if `node` is the first move of a variation: not its parent's
    /// main continuation, or after the end of the game.
    fn starts_variation(&self, node: NodeId) -> bool {
        self.tree[node].parent().is_some_and(|p| {
            let parent = &self.tree[p];
            parent.result().is_some() || parent.children().first() != Some(&node)
        })
    }

    /// Folds the variation starting at `node` to its first move, or unfolds it.
    pub fn toggle_collapsed(&mut self, node: NodeId) -> Result<Vec<AnimStep>, ApiError> {
        if !self.tree.contains(node) || !self.starts_variation(node) {
            return Err(ApiError::state("only variations can be folded"));
        }
        if !self.collapsed.remove(&node) {
            self.collapsed.insert(node);
        }
        Ok(Vec::new())
    }

    /// Runs `engine` for analysis (opening analysis), or stops the one
    /// running with `None`, leaving analysis open on what it found.
    /// Running one is refused while the user plays an online game
    /// ([`Session::plays_online`]).
    pub fn set_analysis(&mut self, engine: Option<AnalysisEngine>) -> Result<(), ApiError> {
        if engine.is_some() {
            self.check_analysis_allowed()?;
            self.analysis_open = true;
        }
        // Choosing the same engine again keeps its options.
        let options = match (&self.analysis, &engine) {
            (Some(old), Some(new)) if old.id == new.id => old.options.clone(),
            _ => Vec::new(),
        };
        // A run over the game is one engine's.
        if self.analysis.as_ref().map(|a| &a.id) != engine.as_ref().map(|e| &e.id) {
            self.sweep = None;
        }
        if let Some(e) = &engine {
            self.preferred_engine = Some(e.id.clone());
            if let Some(author) = self.engine_authors.get(&e.id) {
                self.preferred_source = Some(author.clone());
            }
            self.run_end = None;
        }
        self.analysis = engine.map(|e| AnalysisEngine { options, ..e });
        if let Some(a) = self.analysis.clone() {
            self.set_retro_engine(a);
        }
        self.begin_game_run(false);
        Ok(())
    }

    /// Sets what a running engine searches and a run over the game's
    /// budget. Switching while an engine runs moves it at once: to the
    /// shown position, or into a run over the game (which stops it if
    /// there's nothing to do). A new budget applies from the next run.
    /// `chosen`: the user picked the mode, rather than the board starting
    /// with the remembered one (which a game with no moves turns to
    /// position mode, see [`Session::begin_game_run`]).
    pub fn set_analysis_mode(&mut self, mode: AnalysisMode, budget: Option<Duration>, chosen: bool) {
        self.analysis_budget = budget;
        if mode == self.analysis_mode {
            return;
        }
        self.analysis_mode = mode;
        match mode {
            AnalysisMode::Position => self.sweep = None,
            AnalysisMode::Game => self.begin_game_run(chosen),
        }
    }

    /// In game mode with an engine running and no run yet, starts a run
    /// over the game with the budget; with nothing to do in it, stops
    /// the engine instead ([`RunEnd::Settled`]). A game with no moves (an
    /// analysis board, a set position) has nothing to run over, so unless
    /// the user `chose` game mode just now, the board turns to position
    /// mode and the engine stays on the shown position; a game in
    /// progress is run over as its moves come.
    fn begin_game_run(&mut self, chose: bool) {
        if self.analysis_mode != AnalysisMode::Game || self.analysis.is_none() || self.sweep.is_some() {
            return;
        }
        if !chose && !self.sweep_live() && self.tree.main_line().len() <= 1 {
            self.analysis_mode = AnalysisMode::Position;
            return;
        }
        if self.start_sweep(self.analysis_budget).is_err() {
            self.analysis = None;
            self.run_end = Some(RunEnd::Settled);
        }
    }

    /// Opens analysis on this board, with no engine running, or closes
    /// it, stopping the engine. Opening is refused while the user plays
    /// an online game.
    pub fn set_analysis_open(&mut self, open: bool) -> Result<(), ApiError> {
        if open {
            self.check_analysis_allowed()?;
        } else {
            self.set_analysis(None)?;
        }
        self.analysis_open = open;
        Ok(())
    }

    fn check_analysis_allowed(&self) -> Result<(), ApiError> {
        if self.analysis_allowed() {
            return Ok(());
        }
        Err(ApiError::state(if self.left_online {
            "analysis is off for a game you left while it was being played; load another game"
        } else {
            "analysis is off while you play a game on arimaa.com"
        }))
    }

    /// The shown source's lines on the main line with the game, for an
    /// analysis file. Refused while analysis isn't allowed, and with
    /// nothing to export.
    pub fn export_analysis(&self) -> Result<AnalysisFile, ApiError> {
        self.check_analysis_allowed()?;
        let source = self
            .shown_source()
            .filter(|s| !s.starts_with(UNNAMED))
            .ok_or_else(|| ApiError::state("no analysis to export: pick a source first"))?
            .into_owned();
        let evals = self.evals.get(&source);
        let lines: Vec<FileLine> = self
            .tree
            .main_line()
            .iter()
            .enumerate()
            .filter_map(|(ply, n)| Some(FileLine::from_stored(ply, StoredEval::from_line(evals?.get(n)?))))
            .collect();
        if lines.is_empty() {
            return Err(ApiError::state(format!("{source} has no lines on this game's main line")));
        }
        Ok(AnalysisFile::new(source, self.export_record(false, false, false), lines))
    }

    /// How many of the game's positions `source` has a line for, leaving
    /// out the empty board every game starts from: lines are looked up by
    /// position, so any engine that ever analysed a game has one there.
    fn game_lines(&self, source: &str) -> usize {
        let shared_root = self.tree.start_position().is_none();
        self.evals
            .get(source)
            .map_or(0, |l| l.keys().filter(|&&n| !(shared_root && n == GameTree::ROOT)).count())
    }

    /// The sources with lines in this game, most lines first, each with
    /// the engines (ids in the engine list) known to write as it; none
    /// while analysis isn't allowed. Lines are counted by
    /// [`Session::game_lines`].
    fn analysis_sources(&self) -> Vec<AnalysisSourceView> {
        if !self.analysis_allowed() {
            return Vec::new();
        }
        let mut out: Vec<AnalysisSourceView> = self
            .evals
            .keys()
            .filter(|s| !s.starts_with(UNNAMED))
            .map(|source| (source, self.game_lines(source)))
            .filter(|(_, lines)| *lines > 0)
            .map(|(source, lines)| {
                let mut engines: Vec<String> = self
                    .engine_authors
                    .iter()
                    .filter(|(_, a)| *a == source)
                    .map(|(e, _)| e.clone())
                    .collect();
                engines.sort();
                AnalysisSourceView { source: source.clone(), lines: lines as u32, engines }
            })
            .collect();
        out.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.source.cmp(&b.source)));
        out
    }

    /// Starts a run of analysis over the main line with `budget` in all,
    /// or until stopped (`None`) (`sweep.rs`): a quick pass, then more search where it's most likely
    /// to change the evals or the marks. Setups get their quick look but
    /// aren't refined (they get no marks), and time already spent on a position counts, so a run
    /// started again goes on refining. In a game in progress it follows
    /// the new moves with no budget, keeping up with the game's pace, and
    /// the budget starts when the game ends.
    pub fn start_sweep(&mut self, budget: Option<Duration>) -> Result<(), ApiError> {
        if self.analysis.is_none() {
            return Err(ApiError::state("analysis is off"));
        }
        let entries = self.sweep_entries();
        if !entries.iter().any(|e| e.searchable) {
            return Err(ApiError::state("no positions to analyse"));
        }
        let mut run = sweep::Run::new(&entries, budget);
        if self.sweep_live() {
            run = run.for_live_game();
        }
        self.pace_sweep(&mut run);
        if !run.refresh(&entries, self.sweep_live()) {
            return Err(ApiError::state("the evals are settled; nothing to analyse in that time"));
        }
        self.sweep = Some(run);
        Ok(())
    }

    /// Ends the run over the game; analysis goes back to the shown node.
    pub fn stop_sweep(&mut self) {
        self.sweep = None;
    }

    /// The run's search of `node` is over after `elapsed`, `total` in all
    /// with what an engine's kept tree already held of it (`ended`: the
    /// engine ended it by itself): on to the next position.
    pub fn sweep_done(
        &mut self,
        generation: u64,
        node: NodeId,
        elapsed: Duration,
        total: Duration,
        ended: bool,
    ) {
        if generation != self.generation {
            return;
        }
        let Some(run) = &mut self.sweep else { return };
        run.done(node, elapsed, total, ended);
        self.refresh_sweep();
    }

    /// The run's search of `node` was cut short after `elapsed` (`total`
    /// in all, as for [`Session::sweep_done`]; a new move in a game in
    /// progress, or a match engine's turn): charges it, and the run comes
    /// back to it.
    pub fn sweep_cut(&mut self, generation: u64, node: NodeId, elapsed: Duration, total: Duration) {
        if generation != self.generation {
            return;
        }
        let Some(run) = &mut self.sweep else { return };
        run.cut(node, elapsed, total);
    }

    /// Has the run refine `node` and the position before it next.
    pub fn focus_sweep(&mut self, node: NodeId) -> Result<(), ApiError> {
        if !self.tree.contains(node) {
            return Err(ApiError::state("no such move"));
        }
        let Some(run) = &mut self.sweep else {
            return Err(ApiError::state("no game analysis running"));
        };
        run.focus(node);
        self.refresh_sweep();
        Ok(())
    }

    /// Brings the run up to date with the game (new moves in a game in
    /// progress, the next batch), ending it when nothing is left, which
    /// stops its engine ([`RunEnd::Done`]). True if it ended.
    pub fn refresh_sweep(&mut self) -> bool {
        let entries = self.sweep_entries();
        let live = self.sweep_live();
        let Some(mut run) = self.sweep.take() else { return false };
        self.pace_sweep(&mut run);
        if run.refresh(&entries, live) {
            self.sweep = Some(run);
            return false;
        }
        self.analysis = None;
        self.run_end = Some(RunEnd::Done);
        true
    }

    /// In a game in progress, tells the run how long the next move is
    /// likely to take, so it plans searches that fit between moves: the
    /// side to move's median time over its last moves ([`PACE_MOVES`]),
    /// since the two players may move at very different speeds (a person
    /// against a quick bot), else the last move's time.
    fn pace_sweep(&self, run: &mut sweep::Run) {
        if !self.sweep_live() {
            return;
        }
        if let Some(gap) = self.median_move_time(self.live_side()).or_else(|| self.last_move_time()) {
            run.set_pace(gap);
        }
    }

    /// The median time `side`'s last [`PACE_MOVES`] moves up to the live
    /// node took (their `%emt`), leaving out setups; `None` before it has
    /// a timed move.
    fn median_move_time(&self, side: Color) -> Option<Duration> {
        let mut times = Vec::new();
        let mut node = self.live();
        while let Some(parent) = self.tree[node].parent() {
            if times.len() == PACE_MOVES {
                break;
            }
            if self.tree[parent].position().side_to_move() == side
                && !self.tree.setup_due(parent)
                && let Some(t) = self.tree[node].annotation().elapsed()
            {
                times.push(t);
            }
            node = parent;
        }
        times.sort();
        let n = times.len();
        match n {
            0 => None,
            _ if n % 2 == 1 => Some(times[n / 2]),
            _ => Some((times[n / 2 - 1] + times[n / 2]) / 2),
        }
    }

    /// Whether a run follows a game in progress: a match without a result.
    fn sweep_live(&self) -> bool {
        self.matchup.is_some() && self.live_result().is_none()
    }

    /// The main line as a run sees it, up to the live node in a match
    /// (plans after it aren't the game).
    fn played_line(&self) -> Vec<NodeId> {
        let mut line = self.tree.main_line();
        if self.matchup.is_some()
            && let Some(i) = line.iter().position(|&n| n == self.live())
        {
            line.truncate(i + 1);
        }
        line
    }

    /// The played line's positions, for a run over the game.
    fn sweep_entries(&self) -> Vec<sweep::Entry> {
        let line = self.played_line();
        let shown = self.shown_evals();
        (0..line.len())
            .map(|i| {
                let n = line[i];
                let node = &self.tree[n];
                let setup = self.tree.setup_due(n);
                let stored = shown.and_then(|l| l.get(&n));
                let share = match node.result() {
                    Some(r) if node.is_terminal() => Some(f64::from(u8::from(r.winner == Color::Gold))),
                    _ => stored.and_then(|l| l.eval).map(gold_share),
                };
                let child = line.get(i + 1).copied();
                let first = stored.and_then(|l| l.pv.first());
                sweep::Entry {
                    node: n,
                    searchable: !node.is_terminal(),
                    setup,
                    share,
                    gold_to_move: node.position().side_to_move() == Color::Gold,
                    next_is_choice: child
                        .zip(first)
                        .is_some_and(|(c, t)| same_move(&self.tree, n, &t.notation, c)),
                    searched: Duration::from_millis(stored.and_then(|l| l.time_ms).unwrap_or(0)),
                    open: stored.and_then(|l| Some(sweep::choice_open(l.runner_up_lead?, l.nodes?))),
                }
            })
            .collect()
    }

    /// What the run searches now, and for how long (`None`: until the
    /// game moves on). While a match engine thinks, only the live position,
    /// so the run doesn't take its time.
    fn sweep_node(&self) -> Option<(NodeId, Option<Duration>)> {
        let run = self.sweep.as_ref()?;
        let entries = self.sweep_entries();
        let live = self.sweep_live();
        if live && self.engine_turn().is_some() {
            let last = entries.last().filter(|e| e.searchable)?;
            return Some((last.node, None));
        }
        match run.next(&entries, live) {
            sweep::Next::Search(n, t) => Some((n, Some(t))),
            sweep::Next::Follow(n) => Some((n, None)),
            sweep::Next::Done => None,
        }
    }

    fn sweep_view(&self) -> Option<SweepView> {
        let run = self.sweep.as_ref()?;
        let entries = self.sweep_entries();
        let live = self.sweep_live();
        let (done, total) = run.quick_progress(&entries);
        let phase = match run.phase(&entries, live) {
            sweep::Phase::Quick => SweepPhase::Quick,
            sweep::Phase::Refining => SweepPhase::Refining,
            sweep::Phase::Following => SweepPhase::Following,
        };
        Some(SweepView {
            phase,
            done,
            total,
            queued: run.queued(),
            remaining_ms: run.remaining().map(|d| d.as_millis() as u64),
            after_game_ms: run.after_game().map(|d| d.as_millis() as u64),
            spent_ms: run.spent().as_millis() as u64,
            settled: run.settled_all(),
            live,
        })
    }

    /// Whether the mark on `id`'s move may still change with more search.
    fn mark_provisional(&self, id: NodeId) -> bool {
        let Some(parent) = self.tree[id].parent() else { return false };
        let entries = self.sweep_entries();
        let Some(i) = entries.iter().position(|e| e.node == parent) else { return false };
        if entries.get(i + 1).is_none_or(|e| e.node != id) {
            return false;
        }
        match &self.sweep {
            Some(run) => run.unsettled(&entries, i),
            None => sweep::unsettled(&entries, i, |e| e.searched, sweep::DEFAULT_QUICK, |_| false),
        }
    }

    /// Replaces the analysis engine's options for this session. The search
    /// starts again with them.
    pub fn set_analysis_options(&mut self, options: Vec<EngineOption>) -> Result<(), ApiError> {
        let Some(a) = &mut self.analysis else {
            return Err(ApiError::state("analysis is off"));
        };
        a.options = options;
        let engine = a.clone();
        self.set_retro_engine(engine);
        Ok(())
    }

    /// Whether analysis may be turned on: not while the user plays an
    /// online game, nor after they left one mid-game, until another game
    /// is loaded.
    pub fn analysis_allowed(&self) -> bool {
        !self.plays_online() && !self.left_online
    }

    /// Whether the user plays a game on a server that hasn't ended: no
    /// analysis then (`docs/ANALYSIS.md`). Watching one is fine.
    pub fn plays_online(&self) -> bool {
        self.matchup.as_ref().is_some_and(|m| m.server_clock() && m.players.contains(&Player::Human))
            && self.live_result().is_none()
    }

    /// The engine to keep running: the one analysing, or one that only
    /// judges tries at the game's mistakes.
    pub fn analysis_engine(&self) -> Option<&AnalysisEngine> {
        self.analysis.as_ref().or_else(|| self.retro_engine())
    }

    /// What analysis should search now: the run over the game's position
    /// if there's a run, otherwise the shown node, unless analysis is off
    /// or the node's position has a result on the board. A turn being
    /// entered is ignored (AEI can't hand an engine a partial turn), so the
    /// search stays on the turn's start.
    /// The shown node's position for the game database's explorer, with
    /// its absolute ply; `None` while the user plays an online game
    /// (as for analysis).
    pub fn explorer_position(&self) -> Option<(NodeId, howdah_arimaa::Position, usize)> {
        if !self.analysis_allowed() {
            return None;
        }
        let node = self.cursor_node();
        Some((node, self.tree[node].position().clone(), self.tree.start_ply() + self.tree[node].ply()))
    }

    pub fn analysis_target(&self) -> Option<AnalysisTarget> {
        if let Some(t) = self.retro_target() {
            return Some(t);
        }
        self.game_target().or_else(|| self.retro_ahead())
    }

    /// [`Session::analysis_target`], apart from what judging tries needs.
    fn game_target(&self) -> Option<AnalysisTarget> {
        self.analysis.as_ref()?;
        let sweep = self.sweep_node();
        // The shown position's answer isn't wanted while looking for it.
        if sweep.is_none() && self.concealed() {
            return None;
        }
        let node = sweep.map_or_else(|| self.cursor_node(), |(n, _)| n);
        if self.tree[node].is_terminal() {
            return None;
        }
        let mut game = self.tree.to_game(node).expect("the node exists");
        game.reopen();
        let (start, moves) = self.tree.engine_line(node);
        Some(AnalysisTarget {
            generation: self.generation,
            node,
            label: self.tree.label_after(node),
            start,
            moves,
            game,
            time: sweep.and_then(|(_, time)| time),
            added: sweep.is_some_and(|(n, time)| {
                time.is_some() && self.sweep.as_ref().is_some_and(|r| r.capped_search(n))
            }),
            probe: None,
        })
    }

    /// Keeps `line` as what `engine` (its id in the engine list) found at
    /// its node, under the engine's source, unless a line from more search
    /// is kept already. Lines for an old game are ignored.
    pub fn store_analysis(&mut self, generation: u64, engine: &str, line: &AnalysisLine) {
        if generation != self.generation || !self.tree.contains(line.node) {
            return;
        }
        let source = self.source_of(engine).into_owned();
        let evals = self.evals.entry(source.clone()).or_default();
        if !evals.get(&line.node).is_some_and(|old| more_search(old, line)) {
            evals.insert(line.node, line.clone());
            self.evals_unsaved.insert((source, line.node));
        }
    }

    /// Records the author engine `engine` (its id in the engine list)
    /// keeps its evals under in the database, as it starts. Lines it found
    /// before then move to the author's, and the running engine's author
    /// becomes the source chosen.
    pub fn set_engine_author(&mut self, engine: &str, author: String) {
        let unnamed = format!("{UNNAMED}{engine}");
        if let Some(lines) = self.evals.remove(&unnamed) {
            let evals = self.evals.entry(author.clone()).or_default();
            for (node, line) in lines {
                if !evals.get(&node).is_some_and(|old| more_search(old, &line)) {
                    evals.insert(node, line);
                    self.evals_unsaved.insert((author.clone(), node));
                }
            }
            self.evals_unsaved.retain(|(s, _)| *s != unnamed);
        }
        if self.analysis.as_ref().is_some_and(|a| a.id == engine) {
            self.preferred_source = Some(author.clone());
        }
        self.engine_authors.insert(engine.to_string(), author);
    }

    /// Learns the authors of engines that haven't started in this session
    /// (from the database's `local_engines`), so the engine used last can
    /// show its lines before it runs. Returns whether any was new.
    pub fn know_engine_authors(&mut self, known: &HashMap<String, String>) -> bool {
        let mut new = false;
        for (engine, author) in known {
            if !self.engine_authors.contains_key(engine) {
                self.set_engine_author(engine, author.clone());
                new = true;
            }
        }
        new
    }

    pub fn engine_authors(&self) -> &HashMap<String, String> {
        &self.engine_authors
    }

    /// The lines found since the last call, to write to the database: each
    /// with its author and its position's hash. Lines from engines whose
    /// author isn't known yet wait.
    pub fn take_unsaved_evals(&mut self) -> Vec<(String, u64, AnalysisLine)> {
        let mut out = Vec::new();
        let unsaved = std::mem::take(&mut self.evals_unsaved);
        for (source, node) in unsaved {
            let Some(line) = self.evals.get(&source).and_then(|e| e.get(&node)) else { continue };
            if source.starts_with(UNNAMED) || !self.tree.contains(node) {
                self.evals_unsaved.insert((source, node));
                continue;
            }
            out.push((source, self.tree[node].position().hash(), line.clone()));
        }
        out
    }

    /// Nodes whose positions haven't been looked up in the database yet,
    /// with their positions' hashes; they count as looked up from now on.
    /// None while
    /// analysis isn't allowed (the user plays an online game): earlier
    /// analysis of a position must not show in a game being played. They
    /// are looked up once the game is over.
    pub fn take_eval_lookups(&mut self) -> Vec<(NodeId, u64)> {
        let mut out = Vec::new();
        if !self.analysis_allowed() {
            return out;
        }
        let mut stack = vec![GameTree::ROOT];
        while let Some(n) = stack.pop() {
            stack.extend(self.tree[n].children().iter().copied());
            if !self.evals_looked_up.insert(n) {
                continue;
            }
            out.push((n, self.tree[n].position().hash()));
        }
        out
    }

    /// Looks every position up in the database again, as an import may
    /// have added lines for positions already looked up; the lines found
    /// are merged in as before, keeping those from more search.
    pub fn look_up_evals_again(&mut self) {
        self.evals_looked_up.clear();
    }

    /// A line for `node` from the database by `author`, whether or not
    /// its engine is installed: its PV checked from the node, and kept
    /// unless the session has one from more search. Returns whether it
    /// was kept.
    pub fn merge_stored_eval(&mut self, author: &str, node: NodeId, stored: &StoredEval) -> bool {
        if !self.analysis_allowed() {
            return false;
        }
        let Ok(game) = self.tree.to_game(node) else { return false };
        let (pv, _) = crate::controller::validate_pv(&game, &stored.pv);
        let line = stored.line(node, pv);
        let evals = self.evals.entry(author.to_string()).or_default();
        if evals.get(&node).is_some_and(|old| !more_search(&line, old)) {
            return false;
        }
        evals.insert(node, line);
        true
    }

    /// The line kept for `node` under `engine`'s source (see
    /// [`Session::store_analysis`]).
    pub fn stored_analysis(&self, generation: u64, engine: &str, node: NodeId) -> Option<&AnalysisLine> {
        (generation == self.generation)
            .then(|| self.evals.get(self.source_of(engine).as_ref())?.get(&node))
            .flatten()
    }

    /// The line the shown engine has for `node`; none while analysis isn't
    /// allowed (a game the user plays online shows no evals).
    fn shown_eval(&self, node: NodeId) -> Option<&AnalysisLine> {
        self.shown_evals()?.get(&node)
    }

    /// Whether `node` already has `turn` as one of its moves.
    fn has_child_move(&self, node: NodeId, turn: Option<&PvTurn>) -> bool {
        let Some(turn) = turn else { return false };
        self.tree[node].children().iter().any(|&c| same_move(&self.tree, node, &turn.notation, c))
    }

    /// The shown engine's line for the position before the shown move.
    fn prior_analysis(&self) -> Option<PriorAnalysis> {
        let id = self.cursor_node();
        let node = &self.tree[id];
        let parent = node.parent()?;
        if self.tree.setup_due(parent) {
            return None;
        }
        let line = self.shown_eval(parent);
        node.mv()?;
        Some(PriorAnalysis {
            label: self.tree.label_of(id)?,
            agrees: line
                .and_then(|l| l.pv.first())
                .is_some_and(|t| same_move(&self.tree, parent, &t.notation, id)),
            line: line.cloned(),
        })
    }

    /// How analysis judges `id`'s move, from the shown engine's evals
    /// before and after it: the glyph, and the line it preferred. A move
    /// that loses ground is faulted (`MARK_DROPS`); one that turns out
    /// better than the engine's own choice is praised (`MARK_GAINS`).
    /// Nothing if the move already has a glyph, or is the engine's own
    /// choice (its eval just changed its mind). Setups aren't judged.
    fn judge_move(&self, id: NodeId) -> Option<(Glyph, &AnalysisLine)> {
        if self.tree[id].annotation().glyphs.iter().any(|g| g.symbol().is_some()) {
            return None;
        }
        let (drop, line) = self.drop_of(id)?;
        let &(_, glyph) = (MARK_DROPS.iter().find(|(d, _)| drop >= *d))
            .or_else(|| MARK_GAINS.iter().find(|(g, _)| -drop >= *g))?;
        Some((glyph, line))
    }

    /// How much of the eval bar's share `id`'s move lost its mover, by the
    /// shown engine's evals before and after it (less than 0: gained), and
    /// the line the engine preferred. Nothing for its own choice, a setup,
    /// or without both evals.
    fn drop_of(&self, id: NodeId) -> Option<(f64, &AnalysisLine)> {
        let node = &self.tree[id];
        let parent = node.parent()?;
        if self.tree.setup_due(parent) {
            return None;
        }
        let line = self.shown_eval(parent)?;
        let (before, after) = (gold_share(line.eval?), gold_share(self.shown_eval(id)?.eval?));
        let drop = match self.tree[parent].position().side_to_move() {
            Color::Gold => before - after,
            Color::Silver => after - before,
        };
        node.mv()?;
        if line.pv.first().is_some_and(|t| same_move(&self.tree, parent, &t.notation, id)) {
            return None;
        }
        Some((drop, line))
    }

    /// Adds analysis's marks on the main line to the game: each move's
    /// glyph, and for a move that lost ground the engine's line as a
    /// folded variation.
    pub fn annotate_game(&mut self) -> Result<(), ApiError> {
        // The running engine's name, else the stored lines' source.
        let engine = match &self.analysis {
            Some(a) => a.name.clone(),
            None if self.analysis_open => match self.shown_source() {
                Some(source) => source.into_owned(),
                None => return Err(ApiError::state("no analysis to mark from")),
            },
            None => return Err(ApiError::state("analysis is off")),
        };
        let marks: Vec<(NodeId, Glyph, AnalysisLine)> = (self.tree.main_line().into_iter())
            .filter_map(|n| self.judge_move(n).map(|(g, l)| (n, g, l.clone())))
            .collect();
        if marks.is_empty() {
            return Err(ApiError::state("no moves to mark"));
        }
        let mut tree = self.tree.clone();
        let mut firsts = Vec::new();
        for (node, glyph, line) in marks {
            tree.annotation_mut(node).map_err(ApiError::illegal)?.set_glyph(glyph);
            if is_gain(glyph) {
                // The engine's line is the worse one here: nothing to add.
                continue;
            }
            let parent = line.node;
            let known = tree[parent].children().len();
            let mut at = parent;
            let mut first = None;
            for turn in line.pv.iter().take(ANNOTATED_TURNS) {
                let Ok(next) = tree.add_notation(at, &turn.notation) else { break };
                first.get_or_insert(next);
                at = next;
            }
            let Some(first) = first else { continue };
            if tree[parent].children().len() > known {
                let eval = line.eval.map_or_else(String::new, format_eval);
                tree.annotation_mut(first).map_err(ApiError::illegal)?.intro =
                    Some(format!("{engine} {eval}"));
            }
            if at != first {
                self.collapsed.insert(first);
            }
            firsts.push(first);
        }
        self.tree = tree;
        for first in firsts {
            self.carry_eval(first);
        }
        Ok(())
    }

    /// Gives `node` the line each engine found for its parent when the
    /// line starts with `node`'s move: its eval, and the rest of its PV,
    /// as if `node` had been searched (an engine's line from a PV chip, or
    /// a mark's variation). Kept like any other line, so a search of
    /// `node` with more time replaces it. Nothing for a node that ends the
    /// game, which isn't searched.
    fn carry_eval(&mut self, node: NodeId) {
        let Some(parent) = self.tree[node].parent() else { return };
        if self.tree[node].mv().is_none() || self.tree[node].is_terminal() {
            return;
        }
        let mover = self.tree[parent].position().side_to_move();
        for (source, evals) in &mut self.evals {
            let Some(line) = evals.get(&parent) else { continue };
            if !line.pv.first().is_some_and(|t| same_move(&self.tree, parent, &t.notation, node)) {
                continue;
            }
            let eval = line.eval.map(|e| match e {
                // The winner's next turn is one later once it has moved.
                Eval::Decided { winner, turns } if winner == mover => {
                    Eval::Decided { winner, turns: turns.map(|t| t.saturating_sub(1).max(1)) }
                }
                e => e,
            });
            let carried = AnalysisLine { node, eval, pv: line.pv[1..].to_vec(), ..line.clone() };
            if evals.get(&node).is_some_and(|old| !more_search(&carried, old)) {
                continue;
            }
            evals.insert(node, carried);
            self.evals_unsaved.insert((source.clone(), node));
        }
    }

    /// Adds `moves` (in notation) as a line from `from`, reusing moves that
    /// are there already, and shows its last move. Nothing is added if a
    /// move is illegal. In a match this never plays the live move: a line
    /// from the live node is a plan, like any move entered there.
    pub fn add_line(&mut self, from: NodeId, moves: &[String]) -> Result<Vec<AnimStep>, ApiError> {
        if !self.tree.contains(from) {
            return Err(ApiError::state("that move no longer exists"));
        }
        if moves.is_empty() {
            return Err(ApiError::state("no moves to add"));
        }
        let mut tree = self.tree.clone();
        let mut at = from;
        let mut first = None;
        for m in moves {
            if self.matchup.is_some() && tree.setup_due(at) {
                return Err(ApiError::state("a setup can't be planned during a match"));
            }
            at = tree.add_notation(at, m).map_err(|e| ApiError::illegal(format!("{m}: {e}")))?;
            first.get_or_insert(at);
        }
        self.tree = tree;
        if let Some(first) = first {
            self.carry_eval(first);
        }
        let shown = self.cursor_node();
        let had_turn = self.turn.take().is_some();
        self.show(at);
        if from != shown || had_turn {
            return Ok(Vec::new());
        }
        let start = self.tree[from].ply();
        Ok((start..self.cursor).flat_map(|ply| self.move_animation(ply)).collect())
    }

    /// The position after playing `moves` (in notation) from `from`, for
    /// previewing a line.
    pub fn preview_line(&self, from: NodeId, moves: &[String]) -> Result<PositionView, ApiError> {
        let mut game = self.tree.to_game(from).map_err(|_| ApiError::state("that move no longer exists"))?;
        game.reopen();
        for m in moves {
            game.play_notation(m).map_err(|e| ApiError::illegal(format!("{m}: {e}")))?;
        }
        Ok(position_view(game.current_position(), &[None; 64]))
    }

    /// Applies an edit to the tree's lines (promote, delete, ...). While a
    /// match is being played its line stays the main line, so an edit that
    /// would change or remove it is refused.
    fn edit_lines(
        &mut self,
        f: impl FnOnce(&mut GameTree) -> Result<(), GameError>,
    ) -> Result<Vec<AnimStep>, ApiError> {
        let mut tree = self.tree.clone();
        f(&mut tree).map_err(ApiError::illegal)?;
        if let Some(m) = &self.matchup {
            if !tree.contains(m.live) {
                return Err(ApiError::illegal("the match's moves can't be deleted"));
            }
            if self.tree[m.live].result().is_none() && !tree.is_main_line(m.live) {
                return Err(ApiError::illegal("the game being played stays the main line"));
            }
        }
        self.tree = tree;
        for evals in self.evals.values_mut() {
            evals.retain(|&n, _| self.tree.contains(n));
        }
        // Keep the shown line if it still exists; otherwise fall back to
        // the deepest part of it that does.
        let keep = self.line.iter().take_while(|&&n| self.tree.contains(n)).count();
        if keep < self.line.len() {
            self.line.truncate(keep);
            if self.cursor >= keep {
                self.cursor = keep - 1;
                self.turn = None;
            }
        }
        self.refresh();
        self.retro_tree_changed();
        Ok(Vec::new())
    }

    /// Moves `node` one place earlier among the alternatives for its ply.
    pub fn promote(&mut self, node: NodeId) -> Result<Vec<AnimStep>, ApiError> {
        self.edit_lines(|t| t.promote(node))
    }

    /// Moves `node` one place later among the alternatives for its ply.
    pub fn demote(&mut self, node: NodeId) -> Result<Vec<AnimStep>, ApiError> {
        self.edit_lines(|t| t.demote(node))
    }

    /// Makes the line through `node` the main line.
    pub fn make_main_line(&mut self, node: NodeId) -> Result<Vec<AnimStep>, ApiError> {
        self.edit_lines(|t| t.make_main_line(node))
    }

    /// Deletes `node` and every move after it.
    pub fn delete_from(&mut self, node: NodeId) -> Result<Vec<AnimStep>, ApiError> {
        self.edit_lines(|t| t.delete(node))
    }

    /// Shows `ply` on the current line, discarding any turn in progress.
    /// Moving one ply forward or back animates that move.
    pub fn goto(&mut self, ply: usize) -> Result<Vec<AnimStep>, ApiError> {
        if ply > self.game.ply_count() {
            return Err(ApiError::state(format!("ply {ply} is past the end of the game")));
        }
        let mut anim = Vec::new();
        if self.turn.take().is_none() {
            if ply == self.cursor + 1 {
                anim = self.move_animation(self.cursor);
            } else if ply + 1 == self.cursor {
                anim = self.move_animation(ply).into_iter().rev().map(AnimStep::reversed).collect();
            }
        }
        self.cursor = ply;
        self.refresh();
        Ok(anim)
    }

    /// The move that produced the position at the cursor, for replaying it:
    /// the pieces before it and its animation. `None` at the start and after
    /// a setup.
    pub fn move_replay(&self) -> Option<MoveReplay> {
        let ply = self.cursor.checked_sub(1)?;
        let animation = self.move_animation(ply);
        if animation.is_empty() {
            return None;
        }
        let before = self.game.position_at(ply)?;
        Some(MoveReplay { before: position_view(before, &self.ids[ply]).pieces, animation })
    }

    /// Forward animation of the move made from `ply`.
    /// The animation of the shown line's moves from `from` to `to`, its
    /// descendant, one move after another: none (a snap) if a setup is
    /// among them.
    fn catch_up(&self, from: NodeId, to: NodeId) -> RemoteMoves {
        let (start, end) = (self.tree[from].ply(), self.tree[to].ply());
        if end <= start
            || self.line.get(start) != Some(&from)
            || (start..end).any(|ply| !matches!(self.game.moves()[ply], Move::Steps(_)))
        {
            return RemoteMoves::default();
        }
        let earlier = (start..end - 1)
            .filter_map(|ply| {
                let after = self.game.position_at(ply + 1)?;
                let pieces = position_view(after, &self.ids[ply + 1]).pieces;
                Some(QueuedMove { pieces, animation: self.move_animation(ply) })
            })
            .collect();
        RemoteMoves { earlier, animation: self.move_animation(end - 1) }
    }

    fn move_animation(&self, ply: usize) -> Vec<AnimStep> {
        match &self.game.moves()[ply] {
            Move::Steps(effects) => {
                let mut map = self.ids[ply];
                let mover = self.game.position_at(ply).map_or(Color::Gold, Position::side_to_move);
                effects.iter().map(|e| apply_ids(&mut map, e, mover)).collect()
            }
            Move::Setup(_) | Move::Pass => Vec::new(),
        }
    }

    /// Animation of the in-progress turn's steps so far, plus the resulting ids.
    fn turn_animation(&self) -> (Vec<AnimStep>, IdMap) {
        let mut map = self.ids[self.cursor];
        let mover = self.cursor_position().side_to_move();
        let anim = match &self.turn {
            Some(tb) => tb.steps().iter().map(|s| apply_ids(&mut map, &s.effect, mover)).collect(),
            None => Vec::new(),
        };
        (anim, map)
    }

    fn turn_builder(&self) -> Result<TurnBuilder, ApiError> {
        if let Some(tb) = &self.turn {
            return Ok(tb.clone());
        }
        if self.game.is_setup_at(self.cursor) {
            return Err(ApiError::state("the setup must be made first"));
        }
        if self.tree[self.cursor_node()].is_terminal() {
            return Err(ApiError::state("the game is over"));
        }
        Ok(TurnBuilder::new(self.cursor_position()))
    }

    pub fn set_continue_turns(&mut self, on: bool) {
        self.continue_turns = on;
    }

    /// The in-progress turn, finished, when the next step starts the other
    /// side's turn: it has used all its steps, it could be committed, and
    /// it doesn't end the game.
    fn full_turn(&self) -> Option<Turn> {
        let tb = self.turn.as_ref().filter(|tb| self.continue_turns && tb.steps_left() == 0)?;
        // A puzzle's move, or a try at a mistake, is checked when it's
        // played, not run into.
        if self.puzzle.as_ref().is_some_and(|p| p.frontier == self.cursor_node()) || self.at_mistake() {
            return None;
        }
        let turn = tb.clone().finish().ok()?;
        if self.game.is_third_repetition(self.cursor, &turn.end)
            || self.tree.outcome_after(self.cursor_node(), &turn).is_some()
        {
            return None;
        }
        Some(turn)
    }

    /// The turn the next step goes into, and the full turn that has to be
    /// finished first if it starts the other side's turn.
    fn input_builder(&self) -> Result<(TurnBuilder, Option<Turn>), ApiError> {
        match self.full_turn() {
            Some(turn) => Ok((TurnBuilder::new(&turn.end), Some(turn))),
            None => Ok((self.turn_builder()?, None)),
        }
    }

    /// Adds a full turn to the tree before the next turn starts. It never
    /// plays a move in a match: at the live node it's a plan.
    fn finish_full_turn(&mut self, turn: Turn) -> Result<(), ApiError> {
        let parent = self.cursor_node();
        let node = self.tree.add_turn(parent, turn).map_err(ApiError::illegal)?;
        self.turn = None;
        self.show(node);
        self.check_puzzle_move(parent, node);
        Ok(())
    }

    /// Takes one step. With `continue_turns` on, a step after a full turn
    /// finishes it (as a plan when it's the user's move in a match, which
    /// only `commit_turn` plays) and starts the other side's turn.
    pub fn try_step(&mut self, from: Square, to: Square) -> Result<Vec<AnimStep>, ApiError> {
        self.require_input()?;
        let (mut tb, full) = self.input_builder()?;
        tb.try_move(from, to).map_err(ApiError::illegal)?;
        if let Some(turn) = full {
            self.finish_full_turn(turn)?;
        }
        self.turn = Some(tb);
        let (anim, _) = self.turn_animation();
        Ok(anim.last().copied().into_iter().collect())
    }

    /// The route a drop from `from` on `to` would take: the shortest walk of
    /// that piece (see [`TurnBuilder::shortest_routes`]), following as many
    /// squares of the dragged `path` as it can. A drop on an adjacent square
    /// is a single step of any kind (including pushes and pulls), as in
    /// [`Session::try_step`].
    fn route(&self, tb: &TurnBuilder, from: Square, to: Square, path: &[Square]) -> Option<Vec<Step>> {
        if from.direction_to(to).is_some() {
            let piece = tb.position().piece_at(from)?;
            let step = Step::new(piece, from, from.direction_to(to)?);
            return tb.classify(step).is_ok().then(|| vec![step]);
        }
        Route::best_along(tb.shortest_routes(from, to), path).map(|r| r.steps)
    }

    /// Squares the piece would enter if dropped on `to` (see [`Session::try_route`]).
    pub fn plan_route(&self, from: Square, to: Square, path: &[Square]) -> Option<Vec<Square>> {
        if !self.can_input() || self.setup_draft.is_some() {
            return None;
        }
        let (tb, _) = self.input_builder().ok()?;
        let steps = self.route(&tb, from, to, path)?;
        Some(steps.iter().filter_map(Step::to).collect())
    }

    /// Moves the piece on `from` to `to` by the route [`Session::plan_route`] shows.
    pub fn try_route(
        &mut self,
        from: Square,
        to: Square,
        path: &[Square],
    ) -> Result<Vec<AnimStep>, ApiError> {
        self.require_input()?;
        let (mut tb, full) = self.input_builder()?;
        let Some(steps) = self.route(&tb, from, to, path) else {
            return Err(ApiError::illegal("that piece can't get there this turn"));
        };
        for &step in &steps {
            tb.try_step(step).map_err(ApiError::illegal)?;
        }
        if let Some(turn) = full {
            self.finish_full_turn(turn)?;
        }
        self.turn = Some(tb);
        let (anim, _) = self.turn_animation();
        Ok(anim[anim.len() - steps.len()..].to_vec())
    }

    /// Undoes the last step. With no step to undo, it reopens the move that
    /// led to the shown position (the move stays in the tree) and undoes its
    /// last step; at the live node of a match that's a takeback.
    pub fn undo_step(&mut self) -> Result<Vec<AnimStep>, ApiError> {
        if self.turn.is_none() {
            if self.matchup.is_none() || self.cursor_node() != self.live() {
                return self.reopen();
            }
            let target = self.check_take_back()?;
            if !self.matchup.as_ref().is_some_and(|m| m.players.contains(&Player::Human)) {
                return Ok(self.take_back_to(target));
            }
            // Land in the human's move at `target`, minus its last step.
            let mut anim = self.back_animation(target + 1);
            self.make_live_again(target);
            self.cursor = target + 1;
            anim.extend(self.reopen()?);
            return Ok(anim);
        }
        let (anim, _) = self.turn_animation();
        let tb = self.turn.as_mut().unwrap();
        tb.undo();
        if tb.steps().is_empty() {
            self.turn = None;
        }
        Ok(anim.last().map(|a| a.reversed()).into_iter().collect())
    }

    /// The move into the shown position as a turn in progress from the
    /// position before it, minus its last step; the cursor moves back to
    /// that position. The move stays in the tree.
    fn reopen(&mut self) -> Result<Vec<AnimStep>, ApiError> {
        if self.tree[self.cursor_node()].mv() == Some(&Move::Pass) {
            self.show(self.line[self.cursor - 1]);
            return Ok(Vec::new());
        }
        let Some(Move::Steps(effects)) = self.tree[self.cursor_node()].mv().cloned() else {
            return Err(ApiError::state("no step to undo"));
        };
        let ply = self.cursor - 1;
        let anim: Vec<AnimStep> = self.move_animation(ply).last().map(|a| a.reversed()).into_iter().collect();
        let mut tb = TurnBuilder::new(self.tree[self.line[ply]].position());
        for e in &effects[..effects.len() - 1] {
            tb.try_step(e.step).map_err(ApiError::illegal)?;
        }
        self.show(self.line[ply]);
        self.turn = (!tb.steps().is_empty()).then_some(tb);
        Ok(anim)
    }

    /// Whether `undo_step` has something to undo.
    fn can_undo(&self) -> bool {
        if self.turn.is_some() {
            return true;
        }
        if !matches!(self.tree[self.cursor_node()].mv(), Some(Move::Steps(_) | Move::Pass)) {
            return false;
        }
        self.matchup.is_none() || self.cursor_node() != self.live() || self.take_back_target().is_some()
    }

    /// The ply a takeback goes back to: the latest position before the live
    /// one with a human to move (skipping engine moves), or one ply back
    /// when engines play both sides. Never into the setups.
    fn take_back_target(&self) -> Option<usize> {
        let m = self.matchup.as_ref().filter(|m| m.takebacks)?;
        if self.live_result().is_some() || self.cursor_node() != m.live {
            return None;
        }
        self.back_to_human(m)
    }

    /// The latest ply before the live one with a human to move, after the
    /// setups; any ply back when no human plays.
    fn back_to_human(&self, m: &Match) -> Option<usize> {
        let live_ply = self.tree[m.live].ply();
        let human = m.players.contains(&Player::Human);
        let start = self.tree.start_ply();
        let side = |ply: usize| if (start + ply).is_multiple_of(2) { Color::Gold } else { Color::Silver };
        (2usize.saturating_sub(start)..live_ply)
            .rev()
            .find(|&p| !human || *self.player(side(p)) == Player::Human)
    }

    fn check_take_back(&self) -> Result<usize, ApiError> {
        if !self.matchup.as_ref().is_some_and(|m| m.takebacks) {
            return Err(ApiError::state("takebacks are off in this game"));
        }
        self.take_back_target().ok_or_else(|| ApiError::state("there's no move to take back"))
    }

    /// Takes back played moves to [`Session::take_back_target`]: the whole
    /// move, with no turn in progress. They stay in the tree, as a
    /// variation once a different move is played.
    pub fn take_back(&mut self) -> Result<Vec<AnimStep>, ApiError> {
        let target = self.check_take_back()?;
        Ok(self.take_back_to(target))
    }

    /// Makes the node at `target` on the shown line live and shows it,
    /// returning the animation back to it.
    fn take_back_to(&mut self, target: usize) -> Vec<AnimStep> {
        self.turn = None;
        let anim = self.back_animation(target);
        self.make_live_again(target);
        self.show(self.line[target]);
        anim
    }

    /// The moves from the cursor back to ply `target`, played backward.
    fn back_animation(&self, target: usize) -> Vec<AnimStep> {
        (target..self.cursor)
            .rev()
            .flat_map(|p| self.move_animation(p).into_iter().rev().map(AnimStep::reversed))
            .collect()
    }

    /// Makes the node at `target` on the shown line the live one again, with
    /// the clocks as they were when its turn began.
    fn make_live_again(&mut self, target: usize) {
        let node = self.line[target];
        let Some(m) = &mut self.matchup else { return };
        let now = Instant::now();
        m.live = node;
        m.thinking = None;
        m.turn_started = now;
        let Some(start) = m.turn_starts.get(&node).copied() else { return };
        if let (Some(clock), Some(reserves)) = (&mut m.clock, start.reserves) {
            clock.reserves = reserves;
            clock.game_started = now.checked_sub(start.elapsed).unwrap_or(now);
        }
    }

    pub fn cancel_turn(&mut self) -> Vec<AnimStep> {
        let (anim, _) = self.turn_animation();
        self.turn = None;
        anim.into_iter().rev().map(AnimStep::reversed).collect()
    }

    /// Adds the in-progress turn to the game: as a played move at the live
    /// node of a match on a human's turn (unless `plan` is set), otherwise
    /// as a new branch (or the existing move, if it's already there). With
    /// no turn in progress, plays the next move of the shown line when it's
    /// a plan for the user's move.
    pub fn commit_turn(&mut self, plan: bool) -> Result<(), ApiError> {
        let Some(tb) = self.turn.take() else {
            if plan {
                return Err(ApiError::state("no turn in progress"));
            }
            return self.play_plan();
        };
        if let Err(e) = tb.can_finish() {
            self.turn = Some(tb);
            return Err(ApiError::illegal(e));
        }
        let turn = tb.clone().finish().expect("checked above");
        if let Some(why) = self.repetition(&turn.end) {
            self.turn = Some(tb);
            return Err(ApiError::illegal(why));
        }
        if let Err(e) = self.require_input() {
            self.turn = Some(tb);
            return Err(e);
        }
        let (mover, ply, parent) = (turn.start.side_to_move(), self.cursor, self.cursor_node());
        if plan || !self.plays_live() || self.server_game() {
            let known = self.tree[parent].children().len();
            let node = self.tree.add_turn(parent, turn).map_err(ApiError::illegal)?;
            let new = self.tree[parent].children().len() > known;
            if !plan && self.plays_live() {
                self.send(node);
            }
            self.show(node);
            if !plan {
                self.check_puzzle_move(parent, node);
            }
            self.check_retro_move(parent, node, new);
            return Ok(());
        }
        if self.clock_move(Instant::now()) {
            let node = self.tree.add_turn(parent, turn).map_err(ApiError::illegal)?;
            self.play_live(node);
            self.after_move(mover, ply);
            self.show(node);
        }
        Ok(())
    }

    /// Whether the side to move can pass here: on a board for analysis, or
    /// after a game has ended, with no turn being entered.
    fn can_pass(&self) -> bool {
        let node = self.cursor_node();
        self.turn.is_none()
            && self.puzzle.is_none()
            && !self.concealed()
            && (self.matchup.is_none() || self.live_result().is_some())
            && !self.tree.setup_due(node)
            && !self.tree[node].is_terminal()
    }

    /// Passes from the shown position, as a new branch (or the existing
    /// pass, if it's already there), leaving the other side to move.
    pub fn pass(&mut self) -> Result<(), ApiError> {
        if !self.can_pass() {
            return Err(ApiError::state("passing is only for analysis"));
        }
        let node = self.tree.add_pass(self.cursor_node()).map_err(ApiError::illegal)?;
        self.show(node);
        Ok(())
    }

    /// The move `commit_turn` would play with no turn in progress: the one
    /// after the live node on the shown line, when the cursor is past it
    /// and it's the user's move (a plan entered earlier).
    fn plan_to_play(&self) -> Option<NodeId> {
        let live = self.live();
        let ply = self.tree[live].ply();
        if self.matchup.as_ref().is_none_or(|m| m.outgoing.is_some())
            || self.cursor <= ply
            || self.tree.setup_due(live)
            || self.live_result().is_some()
            || *self.player(self.live_side()) != Player::Human
        {
            return None;
        }
        self.line.get(ply + 1).copied().filter(|_| self.line.get(ply) == Some(&live))
    }

    /// Plays [`Session::plan_to_play`].
    fn play_plan(&mut self) -> Result<(), ApiError> {
        let Some(node) = self.plan_to_play() else { return Err(ApiError::state("no turn in progress")) };
        let (mover, ply) = (self.live_side(), self.tree[self.live()].ply());
        if self.server_game() {
            self.send(node);
            self.refresh();
        } else if self.clock_move(Instant::now()) {
            self.play_live(node);
            self.after_move(mover, ply);
            self.refresh();
        }
        Ok(())
    }

    /// Where a setup draft for `side` starts: the chosen default, else
    /// arimaa.com's.
    fn draft_start(&self, side: Color) -> Vec<Placement> {
        self.default_setup
            .as_deref()
            .and_then(|key| parse_setup_key(side, key))
            .filter(|p| validate_setup(side, p).is_ok())
            .unwrap_or_else(|| starting_setup(side))
    }

    /// Sets the setup drafts start from (`None`: arimaa.com's default). A
    /// draft still as it started takes the new one; gives whether it did.
    pub fn set_default_setup(&mut self, key: Option<String>) -> Result<bool, ApiError> {
        if let Some(key) = &key {
            check_setup_key(key)?;
        }
        let untouched = self.setup_draft.as_ref().and_then(|d| {
            let side = d.first()?.piece.color;
            same_placements(d, &self.draft_start(side)).then_some(side)
        });
        self.default_setup = key;
        match untouched {
            Some(side) => {
                self.setup_draft = Some(self.draft_start(side));
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Swaps two pieces in the setup draft.
    pub fn setup_swap(&mut self, a: Square, b: Square) -> Result<Vec<AnimStep>, ApiError> {
        self.require_input()?;
        let Some(draft) = &mut self.setup_draft else {
            return Err(ApiError::state("no setup is being arranged"));
        };
        let ia = draft.iter().position(|p| p.square == a);
        let ib = draft.iter().position(|p| p.square == b);
        let (Some(ia), Some(ib)) = (ia, ib) else {
            return Err(ApiError::illegal("pieces can only be placed on your two home ranks"));
        };
        if ia == ib {
            return Ok(Vec::new());
        }
        draft[ia].square = b;
        draft[ib].square = a;
        let base = id_base(draft[ia].piece.color);
        let slide = |i: usize, from, to| AnimStep {
            id: base + i as PieceId,
            from,
            to,
            captured: None,
            restored: None,
            mover: draft[ia].piece.color,
        };
        Ok(vec![slide(ia, a, b), slide(ib, b, a)])
    }

    /// Rearranges the setup draft as `key` (16 letters from gold's side,
    /// as [`parse_setup_key`] reads them), for a preset. A piece already on
    /// a square its kind keeps stays; the rest slide to their new squares,
    /// keeping their ids.
    pub fn setup_set(&mut self, key: &str) -> Result<Vec<AnimStep>, ApiError> {
        self.require_input()?;
        let Some(draft) = &mut self.setup_draft else {
            return Err(ApiError::state("no setup is being arranged"));
        };
        let color = draft[0].piece.color;
        let mut free =
            parse_setup_key(color, key).ok_or_else(|| ApiError::illegal(format!("not a setup: {key:?}")))?;
        validate_setup(color, &free).map_err(ApiError::illegal)?;
        let mut moving = Vec::new();
        for (i, p) in draft.iter().enumerate() {
            match free.iter().position(|t| *t == *p) {
                Some(j) => {
                    free.swap_remove(j);
                }
                None => moving.push(i),
            }
        }
        let base = id_base(color);
        let mut anim = Vec::with_capacity(moving.len());
        for i in moving {
            let j = free.iter().position(|t| t.piece == draft[i].piece).expect("validated counts match");
            let to = free.swap_remove(j).square;
            anim.push(AnimStep {
                id: base + i as PieceId,
                from: draft[i].square,
                to,
                captured: None,
                restored: None,
                mover: color,
            });
            draft[i].square = to;
        }
        Ok(anim)
    }

    pub fn commit_setup(&mut self) -> Result<(), ApiError> {
        self.require_input()?;
        let Some(draft) = self.setup_draft.take() else {
            return Err(ApiError::state("no setup is being arranged"));
        };
        let parent = self.cursor_node();
        if !self.plays_live() || self.server_game() {
            let node = self.tree.add_setup(parent, draft).map_err(ApiError::illegal)?;
            if self.plays_live() {
                self.send(node);
            }
            self.show(node);
        } else if self.clock_move(Instant::now()) {
            let node = self.tree.add_setup(parent, draft).map_err(ApiError::illegal)?;
            self.play_live(node);
            self.show(node);
        }
        Ok(())
    }

    /// Where the piece on `from` may go next, for drag hints. The core still
    /// validates the actual step.
    pub fn legal_targets(&self, from: Square) -> Vec<StepTarget> {
        if !self.can_input() {
            return Vec::new();
        }
        if let Some(draft) = &self.setup_draft {
            if !draft.iter().any(|p| p.square == from) {
                return Vec::new();
            }
            return draft
                .iter()
                .filter(|p| p.square != from)
                .map(|p| StepTarget { to: p.square, kind: None, steps: 1 })
                .collect();
        }
        let Ok((tb, _)) = self.input_builder() else { return Vec::new() };
        let mut targets: Vec<StepTarget> = tb
            .legal_steps_from(from)
            .into_iter()
            .filter_map(|(step, kind)| step.to().map(|to| StepTarget { to, kind: Some(kind), steps: 1 }))
            .collect();
        // An enemy piece's longer route ends by starting a push.
        let enemy = tb.position().piece_at(from).is_some_and(|p| p.color != tb.position().side_to_move());
        let far_kind = if enemy { StepKind::PushStart } else { StepKind::Simple };
        for (to, steps) in tb.reachable(from) {
            if steps > 1 {
                targets.push(StepTarget { to, kind: Some(far_kind), steps: steps as u8 });
            }
        }
        targets
    }

    /// Why the in-progress turn can't be committed, if it can't.
    fn commit_blocker(&self, tb: &TurnBuilder) -> Option<String> {
        if let Err(e) = tb.can_finish() {
            return Some(e.to_string());
        }
        let mut end = tb.position().clone();
        end.set_side_to_move(end.side_to_move().opponent());
        self.repetition(&end)
    }

    /// Why a turn from the shown position ending in `end` can't be played,
    /// if it would be a third repetition: naming the moves after which the
    /// position stood before, as arimaa.com does.
    fn repetition(&self, end: &Position) -> Option<String> {
        let earlier = self.game.earlier_occurrences(self.cursor, end);
        (earlier.len() >= 2).then(|| {
            let labels: Vec<String> = earlier
                .into_iter()
                .map(|ply| match ply {
                    0 => "the start".to_string(),
                    _ => self.game.move_label(ply - 1),
                })
                .collect();
            format!("{} (as after {})", GameError::Repetition, labels.join(" and "))
        })
    }

    fn phase(&self) -> Phase {
        if self.game.is_setup_at(self.cursor) {
            Phase::Setup
        } else if self.tree[self.cursor_node()].is_terminal() {
            Phase::Over
        } else {
            Phase::Play
        }
    }

    pub fn view(&self) -> SessionView {
        let (record_evals, record_chances) = self.record_analysis();
        let moves = self
            .game
            .moves()
            .iter()
            .enumerate()
            .map(|(ply, m)| MoveView {
                ply: ply + 1,
                label: self.game.move_label(ply),
                notation: m.notation(),
            })
            .collect();

        let (position, ids) = match (&self.turn, &self.setup_draft) {
            (Some(tb), _) => (tb.position().clone(), self.turn_animation().1),
            (None, Some(draft)) => {
                let mut pos = self.cursor_position().clone();
                let mut ids = self.ids[self.cursor];
                for (i, p) in draft.iter().enumerate() {
                    pos.set(p.square, Some(p.piece));
                    ids[p.square.index() as usize] = Some(id_base(p.piece.color) + i as PieceId);
                }
                (pos, ids)
            }
            (None, None) => (self.cursor_position().clone(), self.ids[self.cursor]),
        };

        let turn = self.turn.as_ref().map(|tb| TurnView {
            steps: tb
                .steps()
                .iter()
                .map(|s| TurnStepView { notation: s.effect.to_string(), kind: s.kind })
                .collect(),
            steps_left: tb.steps_left(),
            push_pending: tb.push_pending(),
            commit_blocker: self.commit_blocker(tb),
        });

        SessionView {
            moves,
            tree: self.tree_view(),
            game_comment: self.tree[GameTree::ROOT].annotation().comment_text(),
            start_setups: start_setups(&self.tree),
            cursor: self.cursor_node(),
            live: self.matchup.as_ref().map(|m| m.live),
            sent: self.matchup.as_ref().and_then(|m| m.outgoing),
            live_label: self
                .matchup
                .as_ref()
                .filter(|m| m.outgoing.is_none() && self.tree[m.live].result().is_none())
                .map(|m| self.tree.label_after(m.live)),
            takeback: self.matchup.as_ref().and_then(|m| m.takeback).map(|t| TakebackView {
                by: t.by,
                shown: matches!(t.state, TakebackState::Pending | TakebackState::Answer { .. }),
                answer: match t.state {
                    TakebackState::Answer { accept, .. } => Some(accept),
                    _ => None,
                },
            }),
            takeback_blocker: self.takeback_blocker().map(str::to_string),
            ply: self.cursor,
            phase: self.phase(),
            position: position_view(&position, &ids),
            turn,
            last_move: self.last_move_view(),
            captured: self.captured_view(),
            moves_after_cursor: self.game.ply_count() - self.cursor,
            result: self.tree[self.cursor_node()].result(),
            end_marker: self.tree[self.line_end()].end_marker().map(str::to_string),
            end_detail: self.end_detail.clone(),
            players: self.matchup.as_ref().map(|m| {
                // On a server, the user plays under their username (the
                // record's tag), not as "Human".
                let view = |i: usize, tag: &str| {
                    let mut v = m.players[i].view();
                    if m.server_clock()
                        && m.players[i] == Player::Human
                        && let Some(name) = self.tag(tag)
                    {
                        v.name = name;
                    }
                    v
                };
                PlayersView { gold: view(0, "Gold"), silver: view(1, "Silver") }
            }),
            tag_names: ["Gold", "Silver"].map(|name| self.tag(name)),
            tag_ratings: ["GoldRating", "SilverRating"].map(|name| self.tag(name)),
            game_info: self.game_info(),
            clock: self.clock_view(),
            shown_clock: self.shown_clock_view(),
            fractional_times: self.time_controls().iter().flatten().any(|tc| self.shows_fractions(tc)),
            thinking: self.matchup.as_ref().and_then(|m| m.thinking),
            can_input: self.can_input(),
            plays_live: self.plays_live(),
            live_move: self.matchup.as_ref().and_then(|m| {
                let n = &self.tree[m.live];
                Some(format!("{} {}", self.tree.label_of(m.live)?, n.mv()?.notation()))
            }),
            can_undo: self.can_undo(),
            can_pass: self.can_pass(),
            can_take_back: self.take_back_target().is_some(),
            plan_move: self.plan_to_play().and_then(|n| {
                let mv = self.tree[n].mv()?;
                Some(format!("{} {}", self.tree.label_of(n)?, mv.notation()))
            }),
            live_ply: self.matchup.as_ref().and_then(|m| self.line.iter().position(|&n| n == m.live)),
            analysis_engine: self.analysis.as_ref().map(|a| a.id.clone()),
            analysis_open: self.analysis_open && self.analysis_allowed(),
            analysis_sources: self.analysis_sources(),
            analysis_mode: self.analysis_mode,
            run_end: self.run_end,
            shown_source: self.view_source(),
            db_id: self.db_id,
            puzzle: self.puzzle_view(),
            retro: self.retro_view(),
            mistakes: self.mistake_counts(),
            analysis_options: self.analysis.as_ref().map(|a| a.options.clone()).unwrap_or_default(),
            analysis_allowed: self.analysis_allowed(),
            record_evals,
            record_chances,
            stuck: self.stuck(),
            stored_analysis: self.shown_eval(self.cursor_node()).filter(|_| !self.concealed()).cloned(),
            prior_analysis: self.prior_analysis().filter(|_| !self.concealed()),
            sweep: self.sweep_view(),
            test_game: self.test_game.clone(),
        }
    }

    /// The game tree in display order, as the record format writes it.
    fn tree_view(&self) -> Vec<MoveNodeView> {
        let mut out = Vec::new();
        self.tree_view_from(GameTree::ROOT, 0, &self.retro_hidden(), &mut out);
        out
    }

    /// Adds the moves after `node` on its line, each followed by the
    /// variations that replace it. Those `hidden` may hold an answer the
    /// user is looking for, so only one being shown is listed.
    fn tree_view_from(
        &self,
        mut node: NodeId,
        depth: usize,
        hidden: &retro::Hidden,
        out: &mut Vec<MoveNodeView>,
    ) {
        let tree = &self.tree;
        let shown = |n: NodeId| self.line[..=self.cursor].contains(&n);
        loop {
            let children = tree[node].children();
            if tree[node].result().is_some() {
                // After the game's end, every move is a continuation.
                for &c in children.iter().filter(|&&c| !hidden.beside(node) || shown(c)) {
                    self.variation_view(c, depth + 1, hidden, out);
                }
                return;
            }
            let Some(&main) = children.first() else { return };
            out.push(self.node_view(main, depth, hidden));
            for &v in &children[1..] {
                if hidden.beside(main) && !shown(v) {
                    continue;
                }
                self.variation_view(v, depth + 1, hidden, out);
            }
            node = main;
        }
    }

    fn variation_view(
        &self,
        first: NodeId,
        depth: usize,
        hidden: &retro::Hidden,
        out: &mut Vec<MoveNodeView>,
    ) {
        let start = out.len();
        out.push(self.node_view(first, depth, hidden));
        out[start].starts_variation = true;
        self.tree_view_from(first, depth, hidden, out);
        let rest = (out.len() - start - 1) as u32;
        out[start].collapsible = rest > 0;
        // A folded variation still opens while the board shows a move inside it.
        let inside = self.line[..self.cursor].contains(&first);
        if rest > 0 && self.collapsed.contains(&first) && !inside {
            out.truncate(start + 1);
            out[start].folded = rest;
        }
        out.last_mut().expect("the first move").closes += 1;
    }

    /// Time from the start of the game to the end of move `id`: the sum
    /// of the move times on its line, if every move has one.
    fn game_time(&self, id: NodeId) -> Option<Duration> {
        self.tree.path(id)[1..].iter().map(|&n| self.tree[n].annotation().elapsed()).sum()
    }

    fn node_view(&self, id: NodeId, depth: usize, hidden: &retro::Hidden) -> MoveNodeView {
        let hidden = hidden.beside(id);
        let node = &self.tree[id];
        let annotation = node.annotation();
        MoveNodeView {
            id,
            parent: node.parent().expect("only the root has no parent"),
            ply: node.ply(),
            depth,
            starts_variation: false,
            closes: 0,
            label: self.tree.label_of(id).unwrap_or_default(),
            notation: node.mv().map(Move::notation).unwrap_or_default(),
            elapsed_ms: annotation.elapsed().map(|t| t.as_millis() as u64),
            game_time_ms: self.game_time(id).map(|t| t.as_millis() as u64),
            glyphs: annotation.glyphs.iter().map(ToString::to_string).collect(),
            comment: annotation.comment_text(),
            intro: annotation.intro.clone(),
            on_line: self.line.contains(&id),
            result: node.result(),
            collapsible: false,
            folded: 0,
            eval: self.shown_eval(id).and_then(|l| l.eval),
            mark: self.judge_move(id).map(|(glyph, line)| MoveMark {
                glyph: glyph.to_string(),
                best: line.pv.first().filter(|_| !hidden).map(|t| t.notation.clone()),
                provisional: self.mark_provisional(id),
                eval: line.eval,
                line: if hidden || is_gain(glyph) || self.has_child_move(line.node, line.pv.first()) {
                    Vec::new()
                } else {
                    line.pv.iter().take(ANNOTATED_TURNS).cloned().collect()
                },
            }),
        }
    }

    fn last_move_view(&self) -> Option<LastMoveView> {
        let ply = self.cursor.checked_sub(1)?;
        let color = self.game.position_at(ply)?.side_to_move();
        steps_view(color, &self.game.moves()[ply])
    }

    fn captured_view(&self) -> CapturedView {
        let played = self.game.moves()[..self.cursor].iter().flat_map(|m| match m {
            Move::Steps(steps) => steps.as_slice(),
            Move::Setup(_) | Move::Pass => &[],
        });
        let entering = self.turn.iter().flat_map(|tb| tb.steps().iter().map(|s| &s.effect));
        let mut view = CapturedView::default();
        for c in played.chain(entering).filter_map(|e| e.capture) {
            match c.piece.color {
                Color::Gold => view.gold.push(c.piece.kind),
                Color::Silver => view.silver.push(c.piece.kind),
            }
        }
        view.gold.sort_by(|a, b| b.cmp(a));
        view.silver.sort_by(|a, b| b.cmp(a));
        view
    }

    fn clock_view(&self) -> Option<ClockView> {
        let m = self.matchup.as_ref()?;
        let clock = m.clock.as_ref()?;
        let ms = |d: Duration| d.as_millis() as u64;
        let running = (self.live_result().is_none() && !m.clock_stopped)
            .then(|| self.live_side())
            .filter(|s| clock.tc(*s).is_some());
        let (elapsed, allowance) = match running {
            Some(side) => {
                let tc = clock.tc(side).expect("running side is timed");
                (m.turn_started.elapsed(), self.live_allowance(tc, clock.reserves[side.index()]))
            }
            None => (Duration::ZERO, Duration::ZERO),
        };
        // The time the live move took, for the side that made it.
        let live = m.live;
        let mover = self.tree[live].parent().map(|p| self.tree[p].position().side_to_move());
        let last_used = self.tree[live].annotation().elapsed().map(ms);
        // The running side's whole reserve, where the server reported only
        // the part its turn can use.
        let reserve = |side: Color| {
            let reported = clock.reserves[side.index()];
            match m.idle_reserves[side.index()] {
                Some(idle) if running == Some(side) => idle.max(reported),
                _ => reported,
            }
        };
        let side_view = |side: Color| {
            clock.tc(side).map(|tc| SideClockView {
                time_control: tc.to_string(),
                fractional: self.shows_fractions(&tc),
                move_time_ms: ms(if self.setup_pending(side) {
                    tc.setup_move_time()
                } else {
                    tc.move_time()
                }),
                reserve_ms: ms(reserve(side)),
                turn_allowance_ms: ms(self.allowance(side, tc, reserve(side))),
                last_used_ms: last_used.filter(|_| running != Some(side) && mover == Some(side)),
            })
        };
        Some(ClockView {
            gold: side_view(Color::Gold),
            silver: side_view(Color::Silver),
            running,
            turn_elapsed_ms: ms(elapsed),
            turn_allowance_ms: ms(allowance),
            game_remaining_ms: clock.game_deadline().map(|d| ms(d.saturating_duration_since(Instant::now()))),
            turns_left: self.turns_left(clock.turn_limit(), live),
            past: false,
        })
    }

    /// Turns left at node `id` before a turn limit of `limit`, the turn to
    /// play there included, counted as `after_move` ends the game: after
    /// silver's move in turn `limit`. `None` without a limit or once the
    /// limit is reached.
    fn turns_left(&self, limit: Option<u32>, id: NodeId) -> Option<u32> {
        let turn = (self.tree[id].ply() / 2) as u32;
        limit.filter(|&l| l > turn).map(|l| l - turn)
    }

    /// The clocks for the player bars: the live clock while a match goes
    /// on or at its live position, otherwise the clocks after the shown
    /// move ([`Self::past_clock`]).
    fn shown_clock_view(&self) -> Option<ClockView> {
        let cursor = self.cursor_node();
        match &self.matchup {
            Some(m) if self.live_result().is_none() || cursor == m.live => self.clock_view(),
            _ => self.past_clock(cursor),
        }
    }

    /// The time control per side for working out past clocks: the match's,
    /// or else the record's `GoldTimeControl`/`SilverTimeControl` tag, or
    /// its `TimeControl` for both sides. An untimed one, such as
    /// arimaa.com's postal `0/0/0/0/0`, counts as none.
    fn time_controls(&self) -> [Option<TimeControl>; 2] {
        if let Some(clock) = self.matchup.as_ref().and_then(|m| m.clock.as_ref()) {
            return clock.tcs;
        }
        let setup_minimum = self
            .tag(SETUP_MINIMUM_TAG)
            .and_then(|t| TimeControl::parse_time(&t).ok())
            .unwrap_or(DEFAULT_SETUP_MINIMUM);
        // arimaa.com's server has its own reading of a missing percent.
        let arimaa_com = self.is_arimaa_com_game();
        let parse = |t: String| if arimaa_com { TimeControl::parse_arimaa_com(&t) } else { t.parse() };
        Color::ALL.map(|side| {
            self.tag(&format!("{side:?}TimeControl"))
                .or_else(|| self.tag("TimeControl"))
                .and_then(|t| parse(t).ok())
                .filter(|t| !(t.move_time().is_zero() && t.starting_reserve().is_zero()))
                .map(|t| t.with_setup_minimum(setup_minimum))
        })
    }

    /// The clocks as they stood after move `id`: the reserves worked out
    /// from the time control and the move times (`%emt`) on the line to it, with the time the
    /// move took on the side that made it. `None` without a time control,
    /// or if a move on the line has no time.
    fn past_clock(&self, id: NodeId) -> Option<ClockView> {
        let tcs = self.time_controls();
        if tcs.iter().all(Option::is_none) {
            return None;
        }
        let mut reserves = tcs.map(|tc| tc.map_or(Duration::ZERO, |t| t.starting_reserve()));
        let arimaa_com = self.is_arimaa_com_game();
        let mut mover = None;
        let mut used = Duration::ZERO;
        for &n in &self.tree.path(id)[1..] {
            let node = &self.tree[n];
            let parent = node.parent().expect("only the root has no parent");
            let side = self.tree[parent].position().side_to_move();
            used = node.annotation().elapsed()?;
            mover = Some(side);
            if let Some(tc) = tcs[side.index()] {
                let reserve = reserves[side.index()];
                reserves[side.index()] = if Game::is_setup_ply(self.tree.start_ply() + node.ply() - 1) {
                    tc.reserve_after_setup(reserve, used)
                } else {
                    // arimaa.com charges whole seconds; games played here
                    // are charged to the millisecond.
                    let rounding = if arimaa_com { Rounding::Gameroom } else { Rounding::Exact };
                    tc.reserve_after(reserve, used, rounding)
                };
            }
        }
        let ms = |d: Duration| d.as_millis() as u64;
        let ply = self.tree[id].ply();
        let side_view = |side: Color| {
            let setup = self.tree.start_ply() + ply <= side.index();
            let reserve = reserves[side.index()];
            tcs[side.index()].map(|tc| SideClockView {
                time_control: tc.to_string(),
                fractional: self.shows_fractions(&tc),
                move_time_ms: ms(if setup { tc.setup_move_time() } else { tc.move_time() }),
                reserve_ms: ms(reserve),
                turn_allowance_ms: ms(if setup {
                    tc.setup_allowance(reserve)
                } else {
                    tc.turn_allowance(reserve)
                }),
                last_used_ms: (mover == Some(side)).then(|| ms(used)),
            })
        };
        let time_limit = tcs.iter().flatten().map(|tc| tc.time_limit()).filter(|t| !t.is_zero()).min();
        Some(ClockView {
            gold: side_view(Color::Gold),
            silver: side_view(Color::Silver),
            running: None,
            turn_elapsed_ms: 0,
            turn_allowance_ms: 0,
            game_remaining_ms: time_limit
                .and_then(|limit| Some(ms(limit.saturating_sub(self.game_time(id)?)))),
            turns_left: self
                .turns_left(tcs.iter().flatten().map(|tc| tc.turn_limit).filter(|&t| t > 0).min(), id),
            past: true,
        })
    }
}

/// The setups that would place the tree's set position, strongest pieces
/// first, and gold's pass when silver moves first. Only a position from
/// move 2 follows setups.
fn start_setups(tree: &GameTree) -> Vec<StartSetupView> {
    let start = tree.start_ply();
    if !(2..=3).contains(&start) {
        return Vec::new();
    }
    let position = tree[GameTree::ROOT].position();
    let setup = |color: Color| {
        let mut placed: Vec<Placement> = position
            .pieces()
            .filter(|(_, piece)| piece.color == color)
            .map(|(square, piece)| Placement { piece, square })
            .collect();
        placed.sort_by_key(|p| (std::cmp::Reverse(p.piece.kind), p.square.index()));
        if placed.is_empty() { "pass".to_string() } else { notation::format_placements(&placed) }
    };
    let mut rows = vec![(0, setup(Color::Gold)), (1, setup(Color::Silver))];
    if start == 3 {
        rows.push((2, "pass".to_string()));
    }
    rows.into_iter()
        .map(|(ply, notation)| StartSetupView { label: notation::move_label(ply), notation })
        .collect()
}

pub(crate) fn position_view(pos: &Position, ids: &IdMap) -> PositionView {
    let pieces = pos
        .pieces()
        .map(|(sq, piece)| PieceView {
            // Fallback ids can't collide with real ones (0..32).
            id: ids[sq.index() as usize].unwrap_or(1000 + sq.index() as PieceId),
            piece,
            square: sq,
            frozen: pos.is_frozen(sq),
        })
        .collect();
    PositionView { side_to_move: pos.side_to_move(), pieces, short: pos.to_short_string() }
}

/// Refuses a setup key (`parse_setup_key`) that isn't a whole side's setup.
pub fn check_setup_key(key: &str) -> Result<(), ApiError> {
    let placements = parse_setup_key(Color::Gold, key)
        .ok_or_else(|| ApiError::illegal(format!("not a setup: {key:?}")))?;
    validate_setup(Color::Gold, &placements).map_err(ApiError::illegal)
}

/// Whether two setups put the same pieces on the same squares, in any order.
fn same_placements(a: &[Placement], b: &[Placement]) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.contains(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session whose setups start as the tests were written: the
    /// standard setup, elephants on e2 and e7.
    fn test_session() -> Session {
        let mut s = Session::new();
        s.set_default_setup(Some(STANDARD.into())).unwrap();
        s
    }

    const STANDARD: &str = "RRRRRRRRHDCMECDH";

    #[test]
    fn setups_start_from_arimaa_coms_default_or_the_chosen_one() {
        let kind_at = |s: &Session, at: &str| {
            s.view().position.pieces.iter().find(|p| p.square == sq(at)).map(|p| p.piece.kind)
        };
        let mut s = Session::new();
        assert_eq!(kind_at(&s, "d2"), Some(howdah_arimaa::PieceKind::Elephant));
        assert_eq!(kind_at(&s, "e2"), Some(howdah_arimaa::PieceKind::Camel));
        // An untouched draft takes a new default at once.
        assert!(s.set_default_setup(Some("RRRDDRRRRHCMECHR".into())).unwrap());
        assert_eq!(kind_at(&s, "d1"), Some(howdah_arimaa::PieceKind::Dog));
        // One the user has changed keeps their changes.
        s.setup_swap(sq("a1"), sq("b2")).unwrap();
        assert!(!s.set_default_setup(None).unwrap());
        assert_eq!(kind_at(&s, "a1"), Some(howdah_arimaa::PieceKind::Horse));
        assert!(s.set_default_setup(Some("RRRR".into())).is_err());
        // Silver's draft reads the key from its own side, and a new game
        // keeps the choice.
        s.commit_setup().unwrap();
        assert_eq!(kind_at(&s, "d7"), Some(howdah_arimaa::PieceKind::Camel), "arimaa.com's silver default");
        s.set_default_setup(Some("RRRDDRRRRHCMECHR".into())).unwrap();
        assert_eq!(kind_at(&s, "d8"), Some(howdah_arimaa::PieceKind::Dog));
        s.new_game();
        assert_eq!(kind_at(&s, "d1"), Some(howdah_arimaa::PieceKind::Dog));
    }
    use crate::dto::PvTurn;

    #[test]
    fn a_win_chance_is_the_share_and_the_comment() {
        let chance = Eval::CentiRabbits { value: 166, chance: Some(637) };
        assert_eq!(gold_share(chance), 0.637);
        assert_eq!(format_eval(chance), "Gold 64%");
        assert_eq!(format_eval(Eval::CentiRabbits { value: -35, chance: None }), "-0.35");
        assert_eq!(format_eval(Eval::Decided { winner: Color::Silver, turns: Some(2) }), "Silver wins in 2");
        assert_eq!(format_eval(Eval::Decided { winner: Color::Gold, turns: None }), "Gold wins");
        assert_eq!(
            (format_chance(996), format_chance(4), format_chance(10)),
            ("99.6%".into(), "0.4%".into(), "1%".into())
        );
    }

    #[test]
    fn a_set_position_lists_its_setups() {
        let mut s = test_session();
        assert!(s.view().start_setups.is_empty());
        s.load("[Position \"s [    e          r                                R           E   ]\"]\n\n")
            .unwrap();
        let rows: Vec<(String, String)> =
            s.view().start_setups.into_iter().map(|r| (r.label, r.notation)).collect();
        let row = |l: &str, n: &str| (l.to_string(), n.to_string());
        assert_eq!(rows, [row("1g", "Ee1 Ra2"), row("1s", "ee8 rh7"), row("2g", "pass")]);
    }

    const SAMPLE: &str = include_str!("../../../crates/howdah-arimaa/tests/data/sample_game.txt");

    fn sq(s: &str) -> Square {
        s.parse().unwrap()
    }

    fn id_at(view: &SessionView, s: &str) -> PieceId {
        view.position.pieces.iter().find(|p| p.square == sq(s)).unwrap().id
    }

    #[test]
    fn a_pass_is_only_for_analysis() {
        let mut s = test_session();
        assert!(!s.view().can_pass, "not during the setups");
        s.commit_setup().unwrap();
        s.commit_setup().unwrap();
        assert!(s.view().can_pass);
        s.pass().unwrap();
        let v = s.view();
        assert_eq!(v.position.side_to_move, Color::Silver);
        assert_eq!(v.moves.last().unwrap().notation, "pass");
        assert!(v.can_undo);
        s.undo_step().unwrap();
        assert_eq!(s.view().position.side_to_move, Color::Gold);

        s.start_match([Player::Human, Player::Human], [None, None], false);
        s.commit_setup().unwrap();
        s.commit_setup().unwrap();
        assert!(!s.view().can_pass, "not in a game");
        assert!(s.pass().is_err());
    }

    #[test]
    fn new_session_starts_with_gold_setup_draft() {
        let s = test_session();
        let v = s.view();
        assert_eq!(v.phase, Phase::Setup);
        assert_eq!(v.position.pieces.len(), 16);
    }

    #[test]
    fn setup_swap_and_commit() {
        let mut s = test_session();
        let e = id_at(&s.view(), "e2");
        let anim = s.setup_swap(sq("e2"), sq("a1")).unwrap();
        assert_eq!(anim[0].id, e);
        assert_eq!(id_at(&s.view(), "a1"), e);
        assert!(s.setup_swap(sq("a1"), sq("a3")).is_err());
        s.commit_setup().unwrap();
        assert_eq!(s.view().position.pieces.len(), 32, "gold placed plus silver draft");
        // Ids survive the commit.
        assert_eq!(id_at(&s.view(), "a1"), e);
        s.commit_setup().unwrap();
        assert_eq!(s.view().phase, Phase::Play);
    }

    #[test]
    fn setup_set_rearranges_the_draft() {
        let mut s = test_session();
        let e = id_at(&s.view(), "e2");
        let a1 = id_at(&s.view(), "a1");
        let anim = s.setup_set("RRRDDRRRRHCMECHR").unwrap();
        assert!(anim.iter().all(|a| a.from != a.to));
        assert_eq!(id_at(&s.view(), "e2"), e, "the elephant stays put");
        assert_eq!(id_at(&s.view(), "a1"), a1, "so does the a1 rabbit");
        let at = |s: &Session, sq: &str| {
            s.view().position.pieces.iter().find(|p| p.square == sq.parse().unwrap()).map(|p| p.piece.kind)
        };
        assert_eq!(at(&s, "d1"), Some(howdah_arimaa::PieceKind::Dog));
        assert_eq!(at(&s, "a2"), Some(howdah_arimaa::PieceKind::Rabbit));
        assert!(s.setup_set("RRRDDRRRRHCMECHH").is_err(), "wrong counts");
        assert!(s.setup_set("nonsense").is_err());
        s.commit_setup().unwrap();
        // Silver reads the same letters from its own side.
        s.setup_set("RRRDDRRRRHCMECHR").unwrap();
        assert_eq!(at(&s, "d8"), Some(howdah_arimaa::PieceKind::Dog));
        assert_eq!(at(&s, "h7"), Some(howdah_arimaa::PieceKind::Rabbit));
        s.commit_setup().unwrap();
        assert!(s.setup_set("RRRDDRRRRHCMECHR").is_err(), "no draft in play");
    }

    #[test]
    fn steps_keep_ids_and_commit() {
        let mut s = test_session();
        s.commit_setup().unwrap();
        s.commit_setup().unwrap();
        let e = id_at(&s.view(), "e2");
        let anim = s.try_step(sq("e2"), sq("e3")).unwrap();
        assert_eq!(
            anim,
            vec![AnimStep {
                id: e,
                from: sq("e2"),
                to: sq("e3"),
                captured: None,
                restored: None,
                mover: Color::Gold
            }]
        );
        assert_eq!(id_at(&s.view(), "e3"), e);
        assert!(s.try_step(sq("a1"), sq("a2")).is_err());
        assert_eq!(s.view().turn.unwrap().steps.len(), 1);
        s.commit_turn(false).unwrap();
        assert_eq!(s.view().moves.last().unwrap().notation, "Ee2n");
        assert_eq!(id_at(&s.view(), "e3"), e);
    }

    #[test]
    fn route_follows_the_dragged_path() {
        let mut s = test_session();
        s.commit_setup().unwrap();
        s.commit_setup().unwrap();
        let squares = |v: Vec<Square>| v.iter().map(|q| q.to_string()).collect::<Vec<_>>().join(" ");
        let plan = |s: &Session, path: &[&str]| {
            let path: Vec<Square> = path.iter().map(|p| sq(p)).collect();
            s.plan_route(sq("e2"), sq("f4"), &path).map(squares)
        };
        assert_eq!(plan(&s, &["e3", "f3", "f4"]).as_deref(), Some("e3 f3 f4"));
        assert_eq!(plan(&s, &["e3", "e4", "f4"]).as_deref(), Some("e3 e4 f4"));
        assert_eq!(s.plan_route(sq("e2"), sq("e7"), &[]), None, "five steps away");

        let e = id_at(&s.view(), "e2");
        let anim = s.try_route(sq("e2"), sq("f4"), &[sq("e3"), sq("e4"), sq("f4")]).unwrap();
        assert_eq!(anim.iter().map(|a| a.to).collect::<Vec<_>>(), vec![sq("e3"), sq("e4"), sq("f4")]);
        assert!(anim.iter().all(|a| a.id == e));
        assert_eq!(id_at(&s.view(), "f4"), e);
        assert!(s.try_route(sq("f4"), sq("f7"), &[]).is_err(), "only one step left");
        assert_eq!(s.try_route(sq("f4"), sq("g4"), &[]).unwrap().len(), 1);
    }

    #[test]
    fn enemy_drop_two_away_flips_through_the_vacated_square() {
        let mut s = test_session();
        s.new_game_from(&set_start("Ed4 Ra1 cd5 rh8", Color::Gold, 2)).unwrap();
        s.try_step(sq("d4"), sq("d3")).unwrap();
        let c4 = s.legal_targets(sq("d5")).into_iter().find(|t| t.to == sq("c4")).unwrap();
        assert_eq!((c4.kind, c4.steps), (Some(StepKind::PushStart), 2));
        let cat = id_at(&s.view(), "d5");
        let anim = s.try_route(sq("d5"), sq("c4"), &[sq("d4"), sq("c4")]).unwrap();
        assert_eq!(anim.iter().map(|a| a.to).collect::<Vec<_>>(), vec![sq("d4"), sq("c4")]);
        assert!(anim.iter().all(|a| a.id == cat));
        s.try_step(sq("d3"), sq("d4")).unwrap();
        s.commit_turn(false).unwrap();
        assert_eq!(s.view().moves.last().unwrap().notation, "Ed4s cd5s cd4w Ed3n");
    }

    #[test]
    fn multi_step_targets_have_distances() {
        let mut s = test_session();
        s.commit_setup().unwrap();
        s.commit_setup().unwrap();
        let targets = s.legal_targets(sq("e2"));
        let steps = |q: &str| targets.iter().find(|t| t.to == sq(q)).map(|t| t.steps);
        assert_eq!(steps("e3"), Some(1));
        assert_eq!(steps("e5"), Some(3));
        assert_eq!(steps("e7"), None);
    }

    #[test]
    fn a_third_repetition_names_the_earlier_moves() {
        let mut s = test_session();
        s.commit_setup().unwrap();
        s.commit_setup().unwrap();
        // Horses shuffle back to the position after the setups twice.
        for (from, to) in [("a2", "a3"), ("a7", "a6"), ("a3", "a2"), ("a6", "a7")].iter().cycle().take(7) {
            s.try_step(sq(from), sq(to)).unwrap();
            s.commit_turn(false).unwrap();
        }
        s.try_step(sq("a6"), sq("a7")).unwrap();
        let why = "the move repeats a position for the third time (as after 1s and 3s)";
        assert_eq!(s.view().turn.unwrap().commit_blocker.as_deref(), Some(why));
        assert_eq!(s.commit_turn(false).unwrap_err().message, why);
    }

    fn set_start(spec: &str, side: Color, move_number: u32) -> StartPosition {
        let pieces = spec
            .split_whitespace()
            .map(|w| (howdah_arimaa::Piece::from_letter(w.chars().next().unwrap()).unwrap(), sq(&w[1..])));
        StartPosition { position: Position::from_pieces(side, pieces).unwrap(), move_number }
    }

    #[test]
    fn games_from_a_set_position() {
        let mut s = test_session();
        let bad = set_start("Ra2 Dc3 rh7", Color::Gold, 2);
        let err = s.new_game_from(&bad).unwrap_err();
        assert!(err.message.contains("Gold dog alone on trap c3"), "{}", err.message);
        s.new_game_from(&set_start("Ra2 Hb2 hg7 rh7", Color::Silver, 12)).unwrap();
        let v = s.view();
        assert_eq!((v.phase, v.position.pieces.len()), (Phase::Play, 4));
        assert_eq!(s.tree.label_after(GameTree::ROOT), "12s");
        s.try_step(sq("g7"), sq("f7")).unwrap();
        s.commit_turn(false).unwrap();
        s.try_step(sq("b2"), sq("c2")).unwrap();
        s.commit_turn(false).unwrap();
        let v = s.view();
        assert_eq!(v.moves.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["12s", "13g"]);
        assert_eq!(v.tree[0].label, "12s");
        assert!(s.export(false).starts_with("[Position \"s ["), "{}", s.export(false));
        assert!(s.export(true).contains("\n12s hg7w\n13g Hb2e\n"), "{}", s.export(true));
        // The editor gets the shown position back, with its move number.
        let shown = s.shown_start();
        assert_eq!((shown.move_number, shown.position.side_to_move()), (13, Color::Silver));
        // A third repetition names the start.
        for (from, to) in [("f7", "g7"), ("c2", "b2"), ("g7", "f7"), ("b2", "c2"), ("f7", "g7"), ("c2", "b2")]
        {
            s.try_step(sq(from), sq(to)).unwrap();
            if s.view().turn.is_some_and(|t| t.commit_blocker.is_none()) {
                s.commit_turn(false).unwrap();
            }
        }
        let blocker = s.view().turn.and_then(|t| t.commit_blocker);
        assert_eq!(
            blocker.as_deref(),
            Some("the move repeats a position for the third time (as after the start and 14g)")
        );
        // Records from a set position load and open at the start.
        let mut t = test_session();
        t.load_record_from_start(GameRecord::parse(&s.export(false)).unwrap());
        assert_eq!((t.view().ply, t.view().moves.len()), (0, s.tree.main_line().len() - 1));
    }

    /// Gold to win in two: the rabbit runs up, silver steps aside, goal.
    const PUZZLE: &str = "mode=selfPlay\n&movelist=1w Ra5 Ee1%0d1b rh7 eh8%0d2w Ra5n Ra6n%0d\
        2b rh7w rg7w%0d3w Ra7n%0d3b \n&chat=Gold to win in two\n\n&side=w\n&startmove=2w\n";

    fn puzzle(s: &Session) -> PuzzleView {
        s.view().puzzle.expect("a puzzle")
    }

    fn play(s: &mut Session, steps: &[(&str, &str)]) {
        for (from, to) in steps {
            s.try_step(sq(from), sq(to)).unwrap();
        }
        s.commit_turn(false).unwrap();
    }

    #[test]
    fn solving_a_puzzle() {
        let mut s = test_session();
        s.load(PUZZLE).unwrap();
        let p = puzzle(&s);
        assert_eq!(
            (p.status, p.solver, p.moves_left, p.at_frontier),
            (PuzzleStatus::Solving, Color::Gold, 2, true)
        );
        assert_eq!(p.question.as_deref(), Some("Gold to win in two"));
        assert_eq!(s.view().tree.len(), 0, "the solution stays hidden");

        // A wrong move stays as a variation; try again goes back.
        play(&mut s, &[("a5", "b5")]);
        let p = puzzle(&s);
        assert_eq!(
            (p.status, p.wrong_move.as_deref(), p.at_frontier),
            (PuzzleStatus::Wrong, Some("2g Ra5e"), false)
        );
        s.puzzle_retry().unwrap();
        let p = puzzle(&s);
        assert_eq!((p.at_frontier, p.status, p.wrong_move), (true, PuzzleStatus::Solving, None));

        // The right move: silver's reply follows, animated.
        play(&mut s, &[("a5", "a6"), ("a6", "a7")]);
        assert_eq!(s.take_puzzle_animation().len(), 2, "the reply's two steps");
        let p = puzzle(&s);
        assert_eq!(
            (p.status, p.moves_left, p.at_frontier, p.wrong_move),
            (PuzzleStatus::Solving, 1, true, None)
        );
        assert_eq!(s.view().moves.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["2g", "2s"]);

        play(&mut s, &[("a7", "a8")]);
        assert_eq!(puzzle(&s).status, PuzzleStatus::Solved);
        assert_eq!(s.view().result.map(|r| r.winner), Some(Color::Gold));
    }

    #[test]
    fn a_win_solves_a_puzzle_and_the_answer_can_be_shown() {
        let mut s = test_session();
        s.load(PUZZLE).unwrap();
        // Goal at once, faster than the solution.
        play(&mut s, &[("a5", "a6"), ("a6", "a7"), ("a7", "a8")]);
        assert_eq!(puzzle(&s).status, PuzzleStatus::Solved);

        let mut s = test_session();
        s.load(PUZZLE).unwrap();
        play(&mut s, &[("a5", "b5")]);
        s.show_puzzle_answer().unwrap();
        let p = puzzle(&s);
        assert_eq!((p.status, p.at_frontier, p.moves_left), (PuzzleStatus::Shown, true, 0));
        // Forward follows the answer, not the wrong move.
        s.goto(1).unwrap();
        assert_eq!(
            s.view().moves.iter().map(|m| m.notation.as_str()).collect::<Vec<_>>(),
            ["Ra5n Ra6n", "rh7w rg7w", "Ra7n"]
        );
        // Moves after it aren't checked any more.
        assert!(s.puzzle_needs_hint().is_none(), "no arimaa.com id");
    }

    #[test]
    fn a_puzzle_without_its_answer_is_open() {
        let mut s = test_session();
        s.load("&movelist=1w Ra5 Ee1%0d1b rh7 eh8%0d2w \n&side=w\n").unwrap();
        let p = puzzle(&s);
        assert_eq!((p.status, p.has_solution), (PuzzleStatus::Open, false));
        play(&mut s, &[("a5", "b5")]);
        assert_eq!(puzzle(&s).status, PuzzleStatus::Open, "nothing to check against");
        assert!(s.show_puzzle_answer().is_err());
        s.new_game();
        assert!(s.view().puzzle.is_none(), "a new game drops the puzzle");
    }

    #[test]
    fn a_match_from_a_set_position() {
        let mut s = test_session();
        let start = set_start("Ra2 Hb2 hg7 rh7", Color::Gold, 2);
        s.start_match_from([Player::Human, engine("e")], [None, None], false, Some(&start)).unwrap();
        assert_eq!(s.engine_turn(), None, "gold, a human, moves first");
        s.try_step(sq("b2"), sq("c2")).unwrap();
        s.commit_turn(false).unwrap();
        let turn = s.engine_turn().unwrap();
        assert_eq!((turn.ply, turn.moves.as_slice()), (1, ["Hb2e".to_string()].as_slice()));
        assert_eq!(turn.start.as_ref(), Some(&start.position));
        let g = turn.generation;
        s.apply_engine_move(g, Color::Silver, 1, "hg7w").unwrap();
        assert_eq!(s.view().moves.len(), 2);
    }

    #[test]
    fn net_null_turn_cannot_commit() {
        let mut s = test_session();
        s.commit_setup().unwrap();
        s.commit_setup().unwrap();
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.try_step(sq("e3"), sq("e2")).unwrap();
        assert!(s.view().turn.unwrap().commit_blocker.is_some());
        assert!(s.commit_turn(false).is_err());
        assert!(s.view().turn.is_some(), "failed commit keeps the turn");
        let anim = s.undo_step().unwrap();
        assert_eq!((anim[0].from, anim[0].to), (sq("e2"), sq("e3")));
        s.cancel_turn();
        assert!(s.view().turn.is_none());
    }

    #[test]
    fn navigation_animates_single_moves() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        assert_eq!(s.view().ply, 10);
        // 4g hg3w hf3x Eg4s Eg3n: the horse is captured on f3.
        s.goto(6).unwrap();
        let fwd = s.goto(7).unwrap();
        assert_eq!(fwd.len(), 3);
        assert_eq!(fwd[0].captured.unwrap().square, sq("f3"));
        let back = s.goto(6).unwrap();
        assert_eq!(back.len(), 3);
        assert_eq!(back[2].restored.unwrap().square, sq("f3"));
        assert_eq!((back[0].from, back[0].to), (sq("g4"), sq("g3")));
        assert!(s.goto(2).unwrap().is_empty(), "jumps snap");
        assert!(s.goto(11).is_err());
    }

    #[test]
    fn move_from_earlier_ply_adds_a_branch() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        s.goto(2).unwrap();
        assert_eq!(s.view().moves_after_cursor, 8);
        s.try_step(sq("a2"), sq("a3")).unwrap();
        s.commit_turn(false).unwrap();
        // The new branch is shown; the game is still there.
        let v = s.view();
        assert_eq!((v.ply, v.moves.len()), (3, 3));
        assert_eq!(v.moves[2].notation, "Ha2n");
        assert_eq!(s.tree.main_line().len(), 11);
        let record = s.export(false);
        assert!(record.contains("(\n2g Ha2n\n)"), "{record}");
        // Playing the game's own move (2g Ee2n Ee3n Ee4n Ee5e) goes back
        // onto the main line instead of adding a copy.
        s.goto(2).unwrap();
        s.try_route(sq("e2"), sq("e5"), &[]).unwrap();
        s.try_step(sq("e5"), sq("f5")).unwrap();
        s.commit_turn(false).unwrap();
        let v = s.view();
        assert_eq!((v.ply, v.moves.len()), (3, 10), "back on the game's line");
        assert_eq!(s.tree[s.tree.main_line()[2]].children().len(), 2);
    }

    /// The sample game with a variation for 2g (Ha2n) and one inside it.
    fn with_variations() -> Session {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        s.goto(2).unwrap();
        s.try_step(sq("a2"), sq("a3")).unwrap();
        s.commit_turn(false).unwrap();
        s.try_step(sq("h7"), sq("h6")).unwrap();
        s.commit_turn(false).unwrap();
        s.goto(3).unwrap();
        s.try_step(sq("a7"), sq("a6")).unwrap();
        s.commit_turn(false).unwrap();
        s
    }

    #[test]
    fn tree_view_lists_variations_after_the_move_they_replace() {
        let s = with_variations();
        let v = s.view();
        let rows: Vec<String> = v
            .tree
            .iter()
            .map(|m| {
                let mark = if m.starts_variation { "(" } else { "" };
                let end = ")".repeat(m.closes as usize);
                format!(
                    "{}{mark}{} {}{end}",
                    "  ".repeat(m.depth),
                    m.label,
                    m.notation.split(' ').next().unwrap()
                )
            })
            .collect();
        assert_eq!(rows[2..6], ["2g Ee2n", "  (2g Ha2n", "  2s hh7s", "    (2s ha7s))"], "{rows:#?}");
        assert_eq!(rows[6], "2s hh7s");
        assert_eq!(v.cursor, s.cursor_node());
        let shown: Vec<_> = v.tree.iter().filter(|m| m.on_line).map(|m| m.notation.as_str()).collect();
        assert_eq!(shown.len(), 4);
        assert_eq!(shown[2..], ["Ha2n", "ha7s"]);
    }

    #[test]
    fn goto_node_switches_lines() {
        let mut s = with_variations();
        let main_2s = s.tree.main_line()[4];
        let anim = s.goto_node(main_2s).unwrap();
        assert!(anim.is_empty(), "a jump to another line snaps");
        let v = s.view();
        assert_eq!((v.ply, v.moves.len()), (4, 10));
        // A move forward off the line animates.
        let alt = s.tree[s.tree.main_line()[2]].children()[1];
        s.goto(2).unwrap();
        let anim = s.goto_node(alt).unwrap();
        assert_eq!(anim.len(), 1);
        assert_eq!(s.view().moves[2].notation, "Ha2n");
        assert!(s.goto_node(NodeId(999)).is_err());
    }

    #[test]
    fn line_edits() {
        let mut s = with_variations();
        let alt = s.tree[s.tree.main_line()[2]].children()[1];
        s.promote(alt).unwrap();
        assert_eq!(s.tree.main_line()[3], alt);
        s.demote(alt).unwrap();
        s.make_main_line(s.cursor_node()).unwrap();
        assert_eq!(s.tree.main_line().len(), 5);
        // Deleting the shown move moves the board back to its parent.
        let shown = s.cursor_node();
        let parent = s.tree[shown].parent().unwrap();
        s.delete_from(shown).unwrap();
        assert_eq!(s.cursor_node(), parent);
        assert!(s.delete_from(GameTree::ROOT).is_err());
    }

    #[test]
    fn returning_to_a_move_follows_the_line_last_shown() {
        let mut s = with_variations();
        let alt = s.tree[s.tree.main_line()[2]].children()[1];
        let deep = s.cursor_node();
        s.goto_node(s.tree.main_line()[4]).unwrap();
        assert_eq!(s.line, s.tree.main_line());
        // Back to the variation: its deeper line, not its main continuation.
        s.goto_node(alt).unwrap();
        assert_eq!(s.line_end(), deep);
        assert_eq!(s.view().moves[3].notation.split(' ').next(), Some("ha7s"));
    }

    #[test]
    fn sibling_and_branch_navigation() {
        let mut s = with_variations();
        let main = s.tree.main_line();
        let alt = s.tree[main[2]].children()[1];
        let deep = s.cursor_node();
        s.goto_node(alt).unwrap();
        s.goto_sibling(-1).unwrap();
        assert_eq!(s.cursor_node(), main[3]);
        s.goto_sibling(-1).unwrap();
        assert_eq!(s.cursor_node(), main[3], "no earlier alternative");
        s.goto_sibling(1).unwrap();
        assert_eq!((s.cursor_node(), s.line_end()), (alt, deep));

        s.goto_node(main[4]).unwrap();
        s.goto(0).unwrap();
        s.goto_branch(true).unwrap();
        assert_eq!(s.cursor, 3, "the first move with alternatives");
        s.goto_branch(true).unwrap();
        assert_eq!(s.cursor, main.len() - 1, "no more: the end of the line");
        s.goto_branch(false).unwrap();
        assert_eq!(s.cursor, 3);
        s.goto_branch(false).unwrap();
        assert_eq!(s.cursor, 0);
    }

    #[test]
    fn comments_and_glyphs() {
        let mut s = with_variations();
        let alt = s.tree[s.tree.main_line()[2]].children()[1];
        let row = |s: &Session| s.view().tree.into_iter().find(|m| m.id == alt).unwrap();
        s.set_comment(alt, "Try this.\n").unwrap();
        assert_eq!(row(&s).comment.as_deref(), Some("Try this."));
        s.set_comment(alt, "  ").unwrap();
        assert_eq!(row(&s).comment, None);
        s.set_comment(GameTree::ROOT, "A game").unwrap();
        assert_eq!(s.view().game_comment.as_deref(), Some("A game"));
        s.toggle_glyph(alt, Glyph::GOOD).unwrap();
        s.toggle_glyph(alt, Glyph::MISTAKE).unwrap();
        assert_eq!(row(&s).glyphs, ["?"], "one move glyph replaces another");
        s.toggle_glyph(alt, Glyph::MISTAKE).unwrap();
        assert!(row(&s).glyphs.is_empty());
        assert!(s.toggle_glyph(GameTree::ROOT, Glyph::GOOD).is_err());
        assert!(s.set_comment(NodeId(999), "x").is_err());

        // Commands in a comment are kept, but not shown or edited.
        s.tree.annotation_mut(alt).unwrap().set_command("emt", "0:00:12");
        assert_eq!(row(&s).comment, None);
        s.set_comment(alt, "Timed.").unwrap();
        assert_eq!(row(&s).comment.as_deref(), Some("Timed."));
        assert!(s.export(false).contains("{Timed. [%emt 0:00:12]}"), "{}", s.export(false));
        assert!(s.export(false).contains("{A game}"));
        assert_eq!(s.export(true), s.tree.main_game().to_record());
    }

    #[test]
    fn folding_variations() {
        let mut s = with_variations();
        let main = s.tree.main_line();
        let alt = s.tree[main[2]].children()[1];
        assert!(s.toggle_collapsed(main[3]).is_err(), "main line moves don't fold");
        s.toggle_collapsed(alt).unwrap();
        let row = |s: &Session| s.view().tree.into_iter().find(|m| m.id == alt).unwrap();
        assert_eq!((row(&s).collapsible, row(&s).folded), (true, 0), "open while the board is inside it");
        s.goto_node(main[4]).unwrap();
        let v = s.view();
        assert_eq!(row(&s).folded, 2);
        assert_eq!(v.tree.iter().filter(|m| m.depth > 0).count(), 1, "only its first move shows");
        s.toggle_collapsed(alt).unwrap();
        assert_eq!(row(&s).folded, 0);
    }

    #[test]
    fn a_running_match_keeps_its_line() {
        let mut s = human_vs_engine_started();
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(false).unwrap();
        s.goto(2).unwrap();
        s.try_step(sq("d2"), sq("d3")).unwrap();
        s.commit_turn(false).unwrap();
        let plan = s.cursor_node();
        let live = s.matchup.as_ref().unwrap().live;
        assert!(s.promote(plan).is_err());
        assert!(s.make_main_line(plan).is_err());
        assert!(s.delete_from(live).is_err());
        assert!(s.demote(live).is_err());
        s.delete_from(plan).unwrap();
        // After the game ends its line can be rearranged, but not deleted.
        s.engine_failed(s.generation(), Color::Silver, "crashed".into());
        s.goto(2).unwrap();
        s.try_step(sq("d2"), sq("d3")).unwrap();
        s.commit_turn(false).unwrap();
        s.promote(s.cursor_node()).unwrap();
        assert!(s.delete_from(live).is_err());
    }

    #[test]
    fn loaded_games_name_their_players() {
        let mut s = test_session();
        s.load("[Gold \"alice\"]\n\n1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2\n")
            .unwrap();
        assert_eq!(s.view().tag_names, [Some("alice".to_string()), None]);
        s.set_tag("SilverRating", "1500");
        assert_eq!(s.view().tag_ratings, [None, Some("1500".to_string())]);
        s.new_game();
        assert_eq!(s.view().tag_names, [None, None]);
    }

    #[test]
    fn loaded_games_describe_themselves() {
        let mut s = test_session();
        let setup = "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2\n";
        s.load(&format!(
            "[Event \"Casual game\"]\n[Date \"2014.01.04\"]\n[TimeControl \"2m/2m/100\"]\n\
             [SilverTimeControl \"30s/5m\"]\n[Rated \"1\"]\n[GameId \"671438\"]\n\n{setup}"
        ))
        .unwrap();
        let info = s.view().game_info;
        assert_eq!(info.time_controls, [Some("2m/2m/100".to_string()), Some("30s/5m".to_string())]);
        assert_eq!(info.event.as_deref(), Some("Casual game"));
        assert_eq!(info.date.as_deref(), Some("2014.01.04"));
        assert_eq!(info.rated, Some(true));
        assert_eq!(info.game_id.as_deref(), Some("671438"));
        // A game from another server has no arimaa.com id.
        s.load(&format!("[Site \"test.example.org\"]\n[GameId \"671438\"]\n\n{setup}")).unwrap();
        assert_eq!(s.view().game_info.game_id, None);
        s.load(&format!("[Site \"Over the Net\"]\n[GameId \"671438\"]\n\n{setup}")).unwrap();
        assert_eq!(s.view().game_info.game_id.as_deref(), Some("671438"));
        s.new_game();
        assert_eq!(s.view().game_info, GameInfoView::default());
    }

    #[test]
    fn records_can_open_at_the_start() {
        let mut s = test_session();
        s.load_record_from_start(GameRecord::parse(SAMPLE).unwrap());
        let v = s.view();
        assert_eq!(v.ply, 2, "after both setups");
        assert!(s.line.len() > 3, "the whole game is on the line");
        let mut s = test_session();
        let setup = "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2\n";
        s.load_record_from_start(GameRecord::parse(setup).unwrap());
        assert_eq!(s.view().ply, 1, "a game shorter than its setups shows its end");
    }

    #[test]
    fn loaded_variations_export_in_full() {
        let mut s = test_session();
        let mut text = SAMPLE.lines().take(3).collect::<Vec<_>>().join("\n");
        text.push_str(" {first} !?\n");
        s.load(&text).unwrap();
        assert!(s.export(false).contains("{first}"));
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        assert_eq!(s.export(false), Game::parse(SAMPLE).unwrap().to_record(), "a plain game stays plain");
    }

    #[test]
    fn capture_during_turn_entry() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        s.goto(6).unwrap(); // gold to move: E on g4, silver horse on g3
        let anim = s.try_step(sq("g3"), sq("f3")).unwrap();
        assert_eq!(anim[0].captured.map(|c| c.square), Some(sq("f3")));
        assert_eq!(s.view().turn.unwrap().push_pending, Some(sq("g3")));
    }

    #[test]
    fn last_move_and_captures() {
        use howdah_arimaa::PieceKind;
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        s.goto(2).unwrap();
        assert_eq!(s.view().last_move, None, "setups have no last move");

        // After 4g: the silver horse is pushed onto f3 and captured.
        s.goto(7).unwrap();
        let v = s.view();
        let last = v.last_move.unwrap();
        assert_eq!(last.color, Color::Gold);
        assert_eq!(last.steps.len(), 3);
        assert_eq!(last.steps[0].piece.color, Color::Silver);
        assert_eq!((last.steps[0].from, last.steps[0].to), (sq("g3"), sq("f3")));
        assert_eq!(
            last.steps[0].captured.map(|c| (c.piece.kind, c.square)),
            Some((PieceKind::Horse, sq("f3")))
        );
        assert_eq!(v.captured.silver, vec![PieceKind::Horse]);
        assert!(v.captured.gold.is_empty());

        // Before 4g nothing is captured, until the turn being entered captures.
        s.goto(6).unwrap();
        assert!(s.view().captured.silver.is_empty());
        s.try_step(sq("g3"), sq("f3")).unwrap();
        assert_eq!(s.view().captured.silver, vec![PieceKind::Horse]);
    }

    #[test]
    fn move_replay_animates_the_shown_move() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        s.goto(2).unwrap();
        assert!(s.move_replay().is_none(), "setups aren't replayed");
        s.goto(7).unwrap();
        let r = s.move_replay().unwrap();
        let shown = s.view();
        // Replaying from `before` reproduces the shown pieces.
        let mut squares: std::collections::HashMap<PieceId, Square> =
            r.before.iter().map(|p| (p.id, p.square)).collect();
        for a in &r.animation {
            squares.insert(a.id, a.to);
            if let Some(c) = a.captured {
                squares.remove(&c.id);
            }
        }
        let expected: std::collections::HashMap<PieceId, Square> =
            shown.position.pieces.iter().map(|p| (p.id, p.square)).collect();
        assert_eq!(squares, expected);
    }

    #[test]
    fn legal_targets_include_pushes() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        s.goto(6).unwrap(); // gold to move: E on g4, silver horse on g3
        let targets: Vec<Square> = s.legal_targets(sq("g3")).into_iter().map(|t| t.to).collect();
        assert!(targets.contains(&sq("f3")));
        assert!(targets.contains(&sq("h3")));
    }

    fn engine(name: &str) -> Player {
        Player::Engine { id: name.into(), name: name.into(), options: vec![] }
    }

    fn setup_text(color: Color) -> String {
        howdah_arimaa::notation::format_placements(&parse_setup_key(color, STANDARD).unwrap())
    }

    #[test]
    fn human_vs_engine_turn_taking() {
        let mut s = test_session();
        s.start_match([Player::Human, engine("bot")], [None, None], false);
        let g = s.generation();
        let v = s.view();
        assert!(v.can_input);
        assert_eq!(v.players.unwrap().silver.name, "bot");
        assert_eq!(v.position.pieces.len(), 16, "gold's setup draft is shown");
        assert_eq!(s.engine_turn(), None);

        s.commit_setup().unwrap();
        let turn = s.engine_turn().unwrap();
        assert_eq!((turn.side, turn.ply, turn.moves.len()), (Color::Silver, 1, 1));
        assert!(!s.can_input());
        assert!(s.commit_setup().is_err(), "no draft for the engine's side");
        assert!(s.try_step(sq("a2"), sq("a3")).is_err());

        s.apply_engine_move(g, Color::Silver, 1, &setup_text(Color::Silver)).unwrap();
        assert!(s.can_input());
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(false).unwrap();
        assert_eq!(s.engine_turn().unwrap().ply, 3);
    }

    #[test]
    fn engine_vs_engine_has_no_draft() {
        let mut s = test_session();
        s.start_match([engine("a"), engine("b")], [None, None], false);
        assert_eq!(s.view().position.pieces.len(), 0);
        assert!(!s.can_input());
        let t = s.engine_turn().unwrap();
        assert_eq!((t.side, t.engine_id.as_str()), (Color::Gold, "a"));
    }

    #[test]
    fn an_engines_options_for_the_game_can_change_mid_game() {
        let mut s = test_session();
        s.start_match([Player::Human, engine("b")], [None, None], false);
        let g = s.generation();
        let hash = vec![EngineOption { name: "hash".into(), value: "64".into() }];
        s.set_engine_options(Color::Silver, hash.clone()).unwrap();
        assert_eq!(s.generation(), g, "the engine keeps running");
        assert_eq!(s.engine_players(), [None, Some(("b".into(), hash.clone()))]);
        assert_eq!(s.view().players.unwrap().silver.options, hash);
        assert!(s.set_engine_options(Color::Gold, hash).is_err(), "gold is human");
    }

    #[test]
    fn stale_and_illegal_engine_moves() {
        let mut s = test_session();
        s.start_match([engine("a"), engine("b")], [None, None], false);
        let g = s.generation();
        assert!(s.apply_engine_move(g + 1, Color::Gold, 0, &setup_text(Color::Gold)).is_err(), "old game");
        assert!(s.apply_engine_move(g, Color::Silver, 0, &setup_text(Color::Silver)).is_err(), "wrong side");
        s.apply_engine_move(g, Color::Gold, 0, &setup_text(Color::Gold)).unwrap();
        s.apply_engine_move(g, Color::Silver, 1, &setup_text(Color::Silver)).unwrap();
        // Gold plays an illegal move and loses.
        s.apply_engine_move(g, Color::Gold, 2, "Ea1n").unwrap();
        let v = s.view();
        assert_eq!(v.result.unwrap(), GameResult { winner: Color::Silver, reason: WinReason::IllegalMove });
        assert!(v.end_detail.unwrap().contains("Ea1n"));
        assert_eq!(s.engine_turn(), None);
    }

    #[test]
    fn engine_moves_follow_only_when_watching_live() {
        let mut s = test_session();
        s.start_match([engine("a"), engine("b")], [None, None], false);
        let g = s.generation();
        s.apply_engine_move(g, Color::Gold, 0, &setup_text(Color::Gold)).unwrap();
        s.apply_engine_move(g, Color::Silver, 1, &setup_text(Color::Silver)).unwrap();
        let anim = s.apply_engine_move(g, Color::Gold, 2, "Ee2n Ee3n").unwrap();
        assert_eq!(anim.len(), 2, "watching live: animate");
        assert_eq!(s.view().ply, 3);
        s.goto(1).unwrap();
        let anim = s.apply_engine_move(g, Color::Silver, 3, "ee7s").unwrap();
        assert!(anim.is_empty());
        assert_eq!(s.view().ply, 1, "browsing: the cursor stays");
        assert_eq!(s.view().moves.len(), 4);
    }

    fn remote(name: &str) -> Player {
        Player::Remote { name: name.into() }
    }

    /// The first `n` moves of the sample game, as a server reports them.
    fn sample_moves(n: usize) -> Vec<String> {
        SAMPLE.lines().take(n).map(|l| l.split_once(' ').unwrap().1.to_string()).collect()
    }

    #[test]
    fn remote_moves_are_played_from_the_servers_list() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        assert!(!s.can_input(), "no setup draft for a remote side");
        assert_eq!(s.engine_turn(), None);
        // Joining a game in progress: no animation for a batch.
        assert!(s.sync_remote(g, &sample_moves(3), None).unwrap().is_snap());
        let v = s.view();
        assert_eq!((v.ply, v.moves.len()), (3, 3));
        assert_eq!(v.players.unwrap().gold.kind, PlayerKind::Remote);
        assert!(s.sync_remote(g, &sample_moves(3), None).unwrap().is_snap(), "nothing new");
        // One new move while watching live is animated.
        assert_eq!(s.sync_remote(g, &sample_moves(4), None).unwrap().animation.len(), 3);
        assert_eq!(s.view().ply, 4);
        // Only the move seen arriving has a time; the batch's are unknown.
        let times: Vec<_> = s.view().tree.iter().map(|m| m.elapsed_ms.is_some()).collect();
        assert_eq!(times, [false, false, false, true]);
        assert!(s.sync_remote(g + 1, &sample_moves(5), None).is_err(), "old game");
        // Browsing: the move is played but the cursor stays.
        s.goto(2).unwrap();
        assert!(s.sync_remote(g, &sample_moves(5), None).unwrap().is_snap());
        let v = s.view();
        assert_eq!((v.ply, v.live_ply), (2, Some(5)));
        // The server's time for its last move wins, even in a batch.
        s.sync_remote(g, &sample_moves(7), Some(Duration::from_secs(42))).unwrap();
        let times: Vec<_> = s.view().tree.iter().map(|m| m.elapsed_ms).collect();
        assert_eq!(times[5..], [None, Some(42_000)]);
    }

    #[test]
    fn remote_moves_arriving_together_animate_one_after_another() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(4), None).unwrap();
        // 3g and 3s in one reply: gold's four steps (a pull is two) queued
        // with the position after them, then silver's three.
        let anim = s.sync_remote(g, &sample_moves(6), None).unwrap();
        assert_eq!(anim.earlier.len(), 1);
        let gold = &anim.earlier[0];
        assert!(gold.animation.len() == 4 && gold.animation.iter().all(|a| a.mover == Color::Gold));
        assert!(anim.animation.len() == 3 && anim.animation.iter().all(|a| a.mover == Color::Silver));
        let gold_pieces = gold.pieces.clone();
        assert_eq!(s.view().ply, 6);
        s.goto(5).unwrap();
        assert_eq!(gold_pieces, s.view().position.pieces, "the position after gold's move");
        s.goto(6).unwrap();
        // A reconnect's four: three queued, then the last.
        let anim = s.sync_remote(g, &sample_moves(10), None).unwrap();
        assert_eq!((anim.earlier.len(), s.view().ply), (3, 10));
        // The setups and a first move together (joining at the start): a snap.
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        assert!(s.sync_remote(g, &sample_moves(3), None).unwrap().is_snap());
    }

    #[test]
    fn a_shorter_remote_list_takes_moves_back() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(5), None).unwrap();
        s.sync_remote(g, &sample_moves(4), None).unwrap();
        let v = s.view();
        assert_eq!((v.ply, v.live_ply), (4, Some(4)));
        assert_eq!(v.moves_after_cursor, 1, "the taken-back move stays as the continuation");
        // A different move then replaces it on the main line.
        let mut moves = sample_moves(4);
        moves.push("Ef5w".into());
        s.sync_remote(g, &moves, None).unwrap();
        assert_eq!(s.view().moves[4].notation, "Ef5w");
        assert_eq!(s.export(true).lines().count(), 5);
    }

    #[test]
    fn an_illegal_remote_move_is_refused() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        let mut moves = sample_moves(2);
        moves.push("Ea1n".into());
        let e = s.sync_remote(g, &moves, None).unwrap_err();
        assert!(e.message.contains("server move 3"), "{}", e.message);
        let v = s.view();
        assert_eq!((v.live_ply, v.result), (Some(2), None), "the moves before it stay");
    }

    #[test]
    fn a_remote_turn_shows_the_whole_reserve_the_server_capped() {
        let mut s = test_session();
        let tc: TimeControl = "2m/6m/100/0/8h/6m".parse().unwrap();
        s.start_match([remote("a"), remote("b")], [Some(tc); 2], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(3), None).unwrap();
        let mins = |m: u64| Duration::from_secs(60 * m);
        let report = |gold, silver| RemoteClock {
            reserves: [mins(gold), mins(silver)],
            turn_elapsed: Duration::ZERO,
            game_elapsed: None,
            running: true,
            turn_started: None,
            game_started: None,
        };
        let reserves = |s: &Session| {
            let c = s.view().clock.unwrap();
            (c.gold.unwrap().reserve_ms / 60_000, c.silver.unwrap().reserve_ms / 60_000)
        };
        // Silver moves; gold, waiting, has 56 minutes.
        s.set_remote_clock(g, report(56, 10)).unwrap();
        assert_eq!(reserves(&s), (56, 10));
        // On gold's turn the server reports only the 4 minutes it can use.
        s.sync_remote(g, &sample_moves(4), None).unwrap();
        s.set_remote_clock(g, report(4, 11)).unwrap();
        assert_eq!(reserves(&s), (56, 11));
        assert_eq!(s.view().clock.unwrap().turn_allowance_ms, 360_000);
    }

    #[test]
    fn the_server_keeps_a_remote_games_clock() {
        let mut s = test_session();
        let tc: TimeControl = "1s/0".parse().unwrap();
        s.start_match([remote("a"), remote("b")], [Some(tc); 2], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(2), None).unwrap();
        // Far past gold's allowance, but only the server ends the game.
        assert!(!s.check_timeout(Instant::now() + Duration::from_secs(60)));
        let reported = RemoteClock {
            reserves: [Duration::from_secs(30), Duration::from_secs(20)],
            turn_elapsed: Duration::from_secs(5),
            game_elapsed: None,
            running: true,
            turn_started: None,
            game_started: None,
        };
        s.set_remote_clock(g, reported).unwrap();
        let clock = s.view().clock.unwrap();
        assert_eq!(clock.gold.unwrap().reserve_ms, 30_000);
        assert_eq!(clock.silver.unwrap().reserve_ms, 20_000);
        assert!(clock.turn_elapsed_ms >= 5_000);
        // An estimated start is used as it is, not counted back from now.
        let started = Instant::now() - Duration::from_millis(7_250);
        s.set_remote_clock(g, RemoteClock { turn_started: Some(started), ..reported }).unwrap();
        let elapsed = s.view().clock.unwrap().turn_elapsed_ms;
        assert!((7_250..8_000).contains(&elapsed), "{elapsed}");
        // Before the game starts, the server's clock stands still.
        s.set_remote_clock(g, RemoteClock { running: false, ..reported }).unwrap();
        assert_eq!(s.view().clock.unwrap().running, None);
        s.set_remote_clock(g, reported).unwrap();
        let result = GameResult { winner: Color::Silver, reason: WinReason::Timeout };
        s.finish_remote(g, result, None).unwrap();
        assert_eq!(s.view().result, Some(result));
        assert!(s.sync_remote(g, &sample_moves(3), None).is_err(), "no moves after the end");
    }

    /// A human (gold) against a remote opponent, with the sample game's
    /// setups played.
    fn human_vs_remote() -> (Session, u64) {
        let mut s = test_session();
        s.start_match([Player::Human, remote("opponent")], [None, None], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(2), None).unwrap();
        (s, g)
    }

    /// Enters the sample game's gold move 2 (`Ee2n Ee3n Ee4n Ee5e`).
    fn enter_gold_move(s: &mut Session) {
        for (from, to) in [("e2", "e3"), ("e3", "e4"), ("e4", "e5"), ("e5", "f5")] {
            s.try_step(sq(from), sq(to)).unwrap();
        }
        s.commit_turn(false).unwrap();
    }

    #[test]
    fn the_move_being_played_is_labelled() {
        let mut s = test_session();
        assert_eq!(s.view().live_label, None, "no match");
        s.start_match([Player::Human, remote("opponent")], [None, None], false);
        let g = s.generation();
        assert_eq!(s.view().live_label.as_deref(), Some("1g"));
        s.sync_remote(g, &sample_moves(3), None).unwrap();
        assert_eq!(s.view().live_label.as_deref(), Some("2s"));
        // Shown anywhere on the line, not only at the live node.
        s.goto(1).unwrap();
        assert_eq!(s.view().live_label.as_deref(), Some("2s"));
        let result = GameResult { winner: Color::Silver, reason: WinReason::Timeout };
        s.finish_remote(g, result, None).unwrap();
        assert_eq!(s.view().live_label, None, "the game is over");
    }

    #[test]
    fn a_humans_setup_is_sent() {
        let mut s = test_session();
        s.start_match([Player::Human, remote("opponent")], [None, None], false);
        let g = s.generation();
        assert!(s.plays_live() && s.can_input(), "gold's setup is the human's");
        s.commit_setup().unwrap();
        let out = s.outgoing_move().unwrap();
        assert_eq!((out.generation, out.ply), (g, 0));
        assert_eq!(out.text, setup_text(Color::Gold));
        let v = s.view();
        assert_eq!((v.sent, v.live_ply, v.ply), (Some(out.node), Some(0), 1));
        assert!(!s.plays_live(), "one move on its way at a time");
        // The server's list has it: played, and nothing to animate.
        assert!(s.sync_remote(g, &[out.text], None).unwrap().is_snap());
        let v = s.view();
        assert_eq!((v.sent, v.live_ply, v.ply), (None, Some(1), 1));
        assert_eq!(s.outgoing_move(), None);
    }

    #[test]
    fn a_humans_move_is_played_when_the_server_has_it() {
        let (mut s, g) = human_vs_remote();
        enter_gold_move(&mut s);
        let out = s.outgoing_move().unwrap();
        assert_eq!((out.ply, out.text.as_str()), (2, "Ee2n Ee3n Ee4n Ee5e"));
        let v = s.view();
        assert_eq!((v.live_ply, v.ply, v.sent), (Some(2), 3, Some(out.node)));
        assert_eq!(v.moves.len(), 3, "the sent move shows on the main line");
        assert!(s.sync_remote(g, &sample_moves(2), None).unwrap().is_snap(), "not yet");
        assert_eq!(s.view().sent, Some(out.node));
        // It comes back together with the reply: only the reply animates.
        let anim = s.sync_remote(g, &sample_moves(4), None).unwrap();
        assert_eq!((anim.earlier.len(), anim.animation.len()), (0, 3), "silver's three steps");
        let v = s.view();
        assert_eq!((v.live_ply, v.ply, v.sent), (Some(4), 4, None));
    }

    #[test]
    fn captures_are_sent_in_full() {
        let (mut s, g) = human_vs_remote();
        let mut moves = sample_moves(2);
        // Gold's cat steps onto the f3 trap with no friend beside it.
        s.try_step(sq("f2"), sq("f3")).unwrap();
        s.commit_turn(false).unwrap();
        let text = s.outgoing_move().unwrap().text;
        assert_eq!(text, "Cf2n Cf3x", "the server refuses a capture without its token");
        moves.push(text);
        s.sync_remote(g, &moves, None).unwrap();
        assert_eq!(s.view().live_ply, Some(3));
    }

    #[test]
    fn a_refused_move_becomes_a_plan() {
        let (mut s, g) = human_vs_remote();
        enter_gold_move(&mut s);
        let out = s.outgoing_move().unwrap();
        assert!(s.move_refused(g + 1, out.node).is_err(), "old game");
        s.move_refused(g, out.node).unwrap();
        let v = s.view();
        assert_eq!((v.sent, v.live_ply, v.moves.len()), (None, Some(2), 3));
        assert!(v.plan_move.is_some(), "Enter sends it again");
        assert!(s.move_refused(g, out.node).is_err(), "no longer on its way");
        s.commit_turn(false).unwrap();
        assert_eq!(s.outgoing_move(), Some(out));
    }

    #[test]
    fn the_server_playing_something_else_drops_the_sent_move() {
        let (mut s, g) = human_vs_remote();
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(false).unwrap();
        assert!(s.outgoing_move().is_some());
        s.sync_remote(g, &sample_moves(3), None).unwrap();
        let v = s.view();
        assert_eq!((v.sent, v.live_ply), (None, Some(3)));
        assert_eq!(v.moves[2].notation, "Ee2n Ee3n Ee4n Ee5e", "the server's move");
        // So does the game ending.
        let (mut s, g) = human_vs_remote();
        enter_gold_move(&mut s);
        let result = GameResult { winner: Color::Silver, reason: WinReason::Timeout };
        s.finish_remote(g, result, None).unwrap();
        assert_eq!(s.outgoing_move(), None);
    }

    /// [`human_vs_remote`] after gold's move 2 and silver's reply: gold to
    /// move, with a move to take back.
    fn human_vs_remote_with_moves() -> (Session, u64) {
        let (mut s, g) = human_vs_remote();
        s.sync_remote(g, &sample_moves(4), None).unwrap();
        (s, g)
    }

    #[test]
    fn the_user_asks_for_a_takeback() {
        let (mut s, g) = human_vs_remote();
        assert!(s.view().takeback_blocker.is_some(), "only setups so far");
        assert!(s.request_takeback().is_err());
        let (mut s, g2) = human_vs_remote_with_moves();
        assert_eq!(g, g2);
        assert!(s.view().takeback_blocker.is_none());
        s.request_takeback().unwrap();
        let v = s.view();
        let t = v.takeback.unwrap();
        assert_eq!((t.by, t.shown, t.answer), (Color::Gold, false, None));
        assert!(v.takeback_blocker.is_some(), "one request at a time");
        assert!(s.request_takeback().is_err());
        let out = s.outgoing_takeback().unwrap();
        assert_eq!(out, OutgoingTakeback { generation: g, action: TakebackAction::Request });
        // A state from before the request reached the server leaves it.
        s.sync_takeback(g, None).unwrap();
        assert_eq!(s.outgoing_takeback(), Some(out));
        s.takeback_sent(g, TakebackAction::Request).unwrap();
        assert_eq!(s.outgoing_takeback(), None);
        assert!(s.takeback_unconfirmed());
        assert_eq!(s.sync_takeback(g, None).unwrap(), None, "maybe not shown yet");
        assert!(s.view().takeback.is_some());
        s.sync_takeback(g, Some(Color::Gold)).unwrap();
        assert!(s.view().takeback.unwrap().shown && !s.takeback_unconfirmed());
        assert!(s.answer_takeback(true).is_err(), "not the user's to answer");
        // Accepted: the server's list goes back two plies.
        s.sync_remote(g, &sample_moves(2), None).unwrap();
        assert_eq!(s.sync_takeback(g, None).unwrap(), None);
        let v = s.view();
        assert_eq!((v.takeback, v.live_ply, v.ply), (None, Some(2), 2));
    }

    #[test]
    fn rated_games_have_no_takeback_requests() {
        let (mut s, g) = human_vs_remote_with_moves();
        s.forbid_takeback_requests();
        assert!(s.view().takeback_blocker.is_some());
        assert!(s.request_takeback().unwrap_err().message.contains("rated"));
        s.sync_takeback(g, Some(Color::Silver)).unwrap();
        s.answer_takeback(false).unwrap();
    }

    #[test]
    fn a_takeback_request_can_be_declined_or_lost() {
        let (mut s, g) = human_vs_remote_with_moves();
        s.request_takeback().unwrap();
        s.takeback_sent(g, TakebackAction::Request).unwrap();
        s.sync_takeback(g, Some(Color::Gold)).unwrap();
        assert_eq!(s.sync_takeback(g, None).unwrap(), Some(TakebackEnd::Declined));
        let v = s.view();
        assert_eq!((v.takeback, v.live_ply), (None, Some(4)));
        assert!(v.takeback_blocker.is_none(), "the user can ask again");
        // One the server never shows, or refuses, is dropped.
        s.request_takeback().unwrap();
        assert!(s.takeback_failed(g + 1, TakebackAction::Request).is_err(), "old game");
        s.takeback_failed(g, TakebackAction::Request).unwrap();
        assert_eq!(s.view().takeback, None);
        // So is one when the game ends.
        s.request_takeback().unwrap();
        let result = GameResult { winner: Color::Silver, reason: WinReason::Resignation };
        s.finish_remote(g, result, None).unwrap();
        let v = s.view();
        assert_eq!((v.takeback, v.takeback_blocker.is_none()), (None, false));
    }

    #[test]
    fn the_user_answers_the_opponents_request() {
        let (mut s, g) = human_vs_remote_with_moves();
        assert!(s.answer_takeback(true).is_err(), "nothing to answer");
        s.sync_takeback(g, Some(Color::Silver)).unwrap();
        let v = s.view();
        let t = v.takeback.unwrap();
        assert_eq!((t.by, t.shown, t.answer), (Color::Silver, true, None));
        assert!(v.takeback_blocker.is_some(), "answer first");
        assert_eq!(s.outgoing_takeback(), None, "nothing to send until the user answers");
        s.answer_takeback(false).unwrap();
        assert_eq!(s.outgoing_takeback().unwrap().action, TakebackAction::Reply(false));
        assert!(s.answer_takeback(true).is_err(), "already answered");
        // The answer didn't get through: it can be given again.
        s.takeback_failed(g, TakebackAction::Reply(false)).unwrap();
        assert_eq!(s.view().takeback.unwrap().answer, None);
        s.answer_takeback(true).unwrap();
        s.takeback_sent(g, TakebackAction::Reply(true)).unwrap();
        assert_eq!(s.outgoing_takeback(), None);
        s.sync_takeback(g, Some(Color::Silver)).unwrap();
        assert_eq!(s.view().takeback.unwrap().answer, Some(true), "the server hasn't acted yet");
        // Silver's move 2 goes back.
        s.sync_remote(g, &sample_moves(3), None).unwrap();
        s.sync_takeback(g, None).unwrap();
        let v = s.view();
        assert_eq!((v.takeback, v.live_ply), (None, Some(3)));
    }

    #[test]
    fn spectators_see_takeback_requests_but_dont_answer() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(4), None).unwrap();
        assert!(s.view().takeback_blocker.is_some());
        assert!(s.request_takeback().is_err());
        s.sync_takeback(g, Some(Color::Gold)).unwrap();
        assert_eq!(s.view().takeback.unwrap().by, Color::Gold);
        assert!(s.answer_takeback(true).is_err());
        assert_eq!(s.sync_takeback(g, None).unwrap(), None, "not the user's request");
        // And a local game has none.
        let mut s = test_session();
        s.start_match([Player::Human, Player::Human], [None, None], true);
        assert!(s.sync_takeback(s.generation(), None).is_err());
    }

    #[test]
    fn nothing_played_here_enters_a_watched_game() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(2), None).unwrap();
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(false).unwrap();
        let v = s.view();
        assert_eq!((v.live_ply, v.sent), (Some(2), None), "the move is a plan");
        let mut e = test_session();
        e.start_match([engine("bot"), remote("opponent")], [None, None], false);
        assert_eq!(e.engine_turn(), None, "no engine moves without the server");
    }

    #[test]
    fn remote_calls_need_a_remote_game() {
        let mut s = test_session();
        s.start_match([Player::Human, engine("bot")], [None, None], false);
        let g = s.generation();
        assert!(s.sync_remote(g, &sample_moves(1), None).is_err());
        let result = GameResult { winner: Color::Gold, reason: WinReason::Resignation };
        assert!(s.finish_remote(g, result, None).is_err());
        assert!(s.complete_remote(g, &sample_moves(1)).is_err());
    }

    #[test]
    fn an_ended_game_gets_the_moves_the_server_reported_late() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(3), None).unwrap();
        assert!(s.complete_remote(g, &sample_moves(4)).is_err(), "not ended yet");
        // The result came before the last two moves.
        let result = GameResult { winner: Color::Gold, reason: WinReason::Resignation };
        s.finish_remote(g, result, None).unwrap();
        // A record that doesn't continue the line changes nothing.
        let mut other = sample_moves(5);
        other[2] = sample_moves(4)[3].clone();
        assert!(s.complete_remote(g, &other).unwrap().is_snap());
        assert!(s.complete_remote(g, &sample_moves(2)).unwrap().is_snap());
        assert_eq!(s.view().live_ply, Some(3));
        s.complete_remote(g, &sample_moves(5)).unwrap();
        let v = s.view();
        assert_eq!((v.live_ply, v.ply, v.result), (Some(5), 5, Some(result)));
        assert_eq!(s.tree[s.live()].result(), Some(result), "ended after the last move");
        assert!(s.tree[s.tree.path(s.live())[3]].result().is_none(), "and not before it");
        assert!(s.complete_remote(g, &sample_moves(5)).unwrap().is_snap(), "nothing more");
    }

    /// A human (gold) against an engine, with both setups played.
    fn human_vs_engine_started() -> Session {
        let mut s = test_session();
        s.start_match([Player::Human, engine("bot")], [None, None], false);
        s.commit_setup().unwrap();
        s.apply_engine_move(s.generation(), Color::Silver, 1, &setup_text(Color::Silver)).unwrap();
        s
    }

    #[test]
    fn planning_during_a_match() {
        let mut s = human_vs_engine_started();
        assert!(s.plays_live());
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(false).unwrap();
        // The engine's turn: a move at the live position is a plan.
        assert!(!s.plays_live() && s.can_input());
        s.try_step(sq("e7"), sq("e6")).unwrap();
        s.commit_turn(false).unwrap();
        let v = s.view();
        assert_eq!((v.ply, v.live_ply), (4, Some(3)));
        assert_eq!(s.engine_turn().unwrap().ply, 3, "the plan isn't played");
        // The engine plays something else; the plan stays as a variation
        // and the board stays on it.
        let anim = s.apply_engine_move(s.generation(), Color::Silver, 3, "db7s").unwrap();
        assert!(anim.is_empty());
        assert_eq!(s.view().moves[3].notation, "ee7s");
        let live = s.matchup.as_ref().unwrap().live;
        assert_eq!(s.tree[live].mv().unwrap().notation(), "db7s");
        assert!(s.tree.is_main_line(live));
        s.goto_live();
        let v = s.view();
        assert_eq!((v.ply, v.live_ply, v.plays_live), (4, Some(4), true));
    }

    /// Gold's elephant walks e2 to d5, using all four steps.
    fn full_gold_turn(s: &mut Session) {
        for (from, to) in [("e2", "e3"), ("e3", "e4"), ("e4", "e5"), ("e5", "d5")] {
            s.try_step(sq(from), sq(to)).unwrap();
        }
    }

    #[test]
    fn a_step_after_a_full_turn_starts_the_next() {
        let mut s = test_session();
        s.commit_setup().unwrap();
        s.commit_setup().unwrap();
        full_gold_turn(&mut s);
        assert!(s.legal_targets(sq("e7")).iter().any(|t| t.to == sq("e6")), "silver's steps are offered");
        let anim = s.try_step(sq("e7"), sq("e6")).unwrap();
        assert_eq!(anim.len(), 1);
        let v = s.view();
        assert_eq!(v.moves.last().unwrap().notation, "Ee2n Ee3n Ee4n Ee5w");
        assert_eq!((v.ply, v.turn.unwrap().steps.len()), (3, 1));

        // Turned off, the fifth step is refused.
        s.cancel_turn();
        s.goto(2).unwrap();
        s.set_continue_turns(false);
        full_gold_turn(&mut s);
        assert!(s.legal_targets(sq("e7")).is_empty());
        assert!(s.try_step(sq("e7"), sq("e6")).is_err());
        assert_eq!(s.view().turn.unwrap().steps.len(), 4);
    }

    #[test]
    fn stepping_past_your_move_plans_it_until_played() {
        let mut s = human_vs_engine_started();
        full_gold_turn(&mut s);
        s.try_step(sq("e7"), sq("e6")).unwrap();
        let v = s.view();
        assert_eq!((v.ply, v.live_ply), (3, Some(2)), "gold's turn is a plan, not played");
        assert!(s.engine_turn().is_none(), "the engine isn't asked to move");
        assert_eq!(v.plan_move.as_deref(), Some("2g Ee2n Ee3n Ee4n Ee5w"));

        // Enter with no turn in progress plays the plan's first move.
        s.cancel_turn();
        s.commit_turn(false).unwrap();
        let v = s.view();
        assert_eq!((v.ply, v.live_ply), (3, Some(3)));
        assert_eq!(s.engine_turn().unwrap().ply, 3);
    }

    #[test]
    fn a_short_turn_can_end_as_a_plan() {
        let mut s = human_vs_engine_started();
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(true).unwrap();
        let v = s.view();
        assert_eq!((v.ply, v.live_ply), (3, Some(2)));
        assert!(s.commit_turn(true).is_err(), "nothing to end");
    }

    #[test]
    fn backspace_reopens_the_previous_move() {
        let mut s = test_session();
        s.commit_setup().unwrap();
        s.commit_setup().unwrap();
        full_gold_turn(&mut s);
        s.commit_turn(false).unwrap();
        assert!(s.view().can_undo);
        let anim = s.undo_step().unwrap();
        assert_eq!((anim.len(), anim[0].from, anim[0].to), (1, sq("d5"), sq("e5")));
        let v = s.view();
        assert_eq!((v.ply, v.turn.unwrap().steps.len()), (2, 3));
        assert_eq!(s.tree[s.line[3]].mv().unwrap().notation(), "Ee2n Ee3n Ee4n Ee5w", "the move stays");
        // The setups aren't reopened.
        s.cancel_turn();
        assert!(!s.view().can_undo && s.undo_step().is_err());
    }

    /// A human (gold) against an engine with takebacks, after gold's
    /// elephant move and the engine's reply.
    fn takeback_game() -> Session {
        let mut s = test_session();
        s.start_match([Player::Human, engine("bot")], [None, None], true);
        s.commit_setup().unwrap();
        s.apply_engine_move(s.generation(), Color::Silver, 1, &setup_text(Color::Silver)).unwrap();
        full_gold_turn(&mut s);
        s.commit_turn(false).unwrap();
        s.apply_engine_move(s.generation(), Color::Silver, 3, "ee7s").unwrap();
        s
    }

    #[test]
    fn backspace_takes_back_to_the_humans_move() {
        let mut s = takeback_game();
        assert!(s.view().can_take_back);
        let anim = s.undo_step().unwrap();
        assert_eq!(anim.len(), 2, "the engine's step, then gold's last step");
        let v = s.view();
        assert_eq!((v.ply, v.live_ply, v.plays_live), (2, Some(2), true));
        assert_eq!(v.turn.unwrap().steps.len(), 3);
        assert!(s.engine_turn().is_none());
        // A different move replaces the old line, which stays as a variation.
        s.try_step(sq("d2"), sq("d3")).unwrap();
        s.commit_turn(false).unwrap();
        let live = s.matchup.as_ref().unwrap().live;
        assert_eq!(s.tree[live].mv().unwrap().notation(), "Ee2n Ee3n Ee4n Md2n");
        assert!(s.tree.is_main_line(live));
        assert_eq!(s.tree[s.tree[live].parent().unwrap()].children().len(), 2);
        assert_eq!(s.engine_turn().unwrap().ply, 3);
    }

    #[test]
    fn take_back_while_the_engine_thinks() {
        let mut s = takeback_game();
        s.take_back().unwrap();
        s.try_step(sq("d2"), sq("d3")).unwrap();
        s.commit_turn(false).unwrap();
        assert_eq!(s.engine_turn().unwrap().ply, 3);
        // The engine is to move: taking back undoes only gold's move.
        let anim = s.take_back().unwrap();
        assert_eq!(anim.len(), 1);
        let v = s.view();
        assert_eq!((v.ply, v.live_ply, v.turn.is_none()), (2, Some(2), true));
        assert!(s.take_back().is_err(), "not into the setups");
    }

    #[test]
    fn takebacks_between_engines_undo_one_ply() {
        let mut s = test_session();
        s.start_match([engine("a"), engine("b")], [None, None], true);
        let g = s.generation();
        s.apply_engine_move(g, Color::Gold, 0, &setup_text(Color::Gold)).unwrap();
        s.apply_engine_move(g, Color::Silver, 1, &setup_text(Color::Silver)).unwrap();
        s.apply_engine_move(g, Color::Gold, 2, "Ee2n Ee3n").unwrap();
        s.apply_engine_move(g, Color::Silver, 3, "ee7s").unwrap();
        s.undo_step().unwrap();
        assert_eq!(s.view().live_ply, Some(3));
        assert_eq!(s.engine_turn().unwrap().side, Color::Silver);
    }

    #[test]
    fn a_takeback_restores_the_clocks() {
        let mut s = test_session();
        s.start_match([Player::Human, engine("bot")], [Some("30s/2m".parse().unwrap()); 2], true);
        s.commit_setup().unwrap();
        s.apply_engine_move(s.generation(), Color::Silver, 1, &setup_text(Color::Silver)).unwrap();
        let reserves = |s: &Session| s.matchup.as_ref().unwrap().clock.as_ref().unwrap().reserves;
        let before = reserves(&s);
        // Gold takes 50 s over its 30 s move time.
        s.matchup.as_mut().unwrap().turn_started -= Duration::from_secs(50);
        full_gold_turn(&mut s);
        s.commit_turn(false).unwrap();
        s.apply_engine_move(s.generation(), Color::Silver, 3, "ee7s").unwrap();
        assert_ne!(reserves(&s), before);
        s.take_back().unwrap();
        assert_eq!(reserves(&s), before);
    }

    #[test]
    fn takebacks_are_off_by_default() {
        let mut s = human_vs_engine_started();
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(false).unwrap();
        let v = s.view();
        assert!(!v.can_take_back && !v.can_undo);
        assert!(s.undo_step().is_err());
    }

    #[test]
    fn a_plan_matching_the_engine_move_becomes_the_game() {
        let mut s = human_vs_engine_started();
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(false).unwrap();
        s.try_step(sq("e7"), sq("e6")).unwrap();
        s.commit_turn(false).unwrap();
        s.goto(3).unwrap();
        let anim = s.apply_engine_move(s.generation(), Color::Silver, 3, "ee7s").unwrap();
        assert_eq!(anim.len(), 1, "watching live: animate");
        let v = s.view();
        assert_eq!((v.ply, v.moves.len(), v.live_ply), (4, 4, Some(4)));
        assert_eq!(s.tree.len(), 5, "no duplicate node");
    }

    #[test]
    fn exploring_earlier_moves_in_a_match() {
        let mut s = human_vs_engine_started();
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(false).unwrap();
        s.goto(2).unwrap();
        s.try_step(sq("d2"), sq("d3")).unwrap();
        s.commit_turn(false).unwrap();
        let v = s.view();
        assert_eq!((v.ply, v.live_ply, v.plays_live), (3, None, false));
        assert_eq!(s.engine_turn().unwrap().moves.last().unwrap(), "Ee2n");
        // Setups can't be planned.
        s.goto(1).unwrap();
        assert!(!s.can_input());
    }

    #[test]
    fn plans_stay_as_analysis_after_the_game_ends() {
        let mut s = test_session();
        s.start_match([Player::Human, engine("b")], [Some("1s/0".parse().unwrap()); 2], false);
        s.commit_setup().unwrap();
        s.apply_engine_move(s.generation(), Color::Silver, 1, &setup_text(Color::Silver)).unwrap();
        s.goto(1).unwrap();
        // An earlier variation survives; nothing is planned past the live node here.
        assert!(s.check_timeout(Instant::now() + Duration::from_secs(5)));
        let v = s.view();
        assert_eq!(v.ply, 1);
        s.goto_live();
        assert_eq!(s.view().result.unwrap().reason, WinReason::Timeout);

        let mut s = human_vs_engine_started();
        s.try_step(sq("e2"), sq("e3")).unwrap();
        s.commit_turn(false).unwrap();
        s.try_step(sq("e7"), sq("e6")).unwrap();
        s.commit_turn(false).unwrap();
        let g = s.generation();
        s.engine_failed(g, Color::Silver, "crashed".into());
        let v = s.view();
        assert_eq!((v.ply, v.moves.len()), (4, 4), "the board stays on the plan");
        s.goto_live();
        let v = s.view();
        assert_eq!((v.ply, v.live_ply, v.moves_after_cursor), (3, Some(3), 1), "still on the plan's line");
        assert_eq!(v.result.unwrap().reason, WinReason::Forfeit);
        assert_eq!(v.phase, Phase::Play, "the position can still be analysed");
        // More analysis after the end is a variation, and the plan is still there.
        s.try_step(sq("d7"), sq("d6")).unwrap();
        s.commit_turn(false).unwrap();
        let live = s.matchup.as_ref().unwrap().live;
        assert_eq!(s.tree[live].children().len(), 2);
        assert_eq!(s.tree.line_end(GameTree::ROOT), live);
        let record = s.export(false);
        assert_eq!(record.matches("(\n2s ").count(), 2, "{record}");
        assert!(record.ends_with(")\n1-0\n"), "{record}");
    }

    #[test]
    fn timeouts_and_failures() {
        let mut s = test_session();
        s.start_match([Player::Human, engine("b")], [Some("1s/0".parse().unwrap()); 2], false);
        let v = s.view();
        let clock = v.clock.unwrap();
        // Under a minute per move, the setup gets a minute.
        assert_eq!((clock.running, clock.turn_allowance_ms), (Some(Color::Gold), 60_000));
        assert!(!s.check_timeout(Instant::now() + Duration::from_secs(59)));
        assert!(s.check_timeout(Instant::now() + Duration::from_secs(61)));
        assert_eq!(
            s.view().result.unwrap(),
            GameResult { winner: Color::Silver, reason: WinReason::Timeout }
        );
        assert!(s.view().clock.unwrap().running.is_none());

        let mut s = test_session();
        s.start_match([engine("a"), engine("b")], [None, None], false);
        let g = s.generation();
        s.engine_failed(g, Color::Gold, "crashed".into());
        assert_eq!(s.view().result.unwrap().reason, WinReason::Forfeit);
    }

    #[test]
    fn separate_time_controls_per_side() {
        let mut s = test_session();
        let gold: TimeControl = "1s/0".parse().unwrap();
        s.start_match([engine("a"), engine("b")], [Some(gold), None], false);
        let clock = s.view().clock.unwrap();
        assert_eq!(clock.gold.unwrap().move_time_ms, 1000, "engines get no setup minute");
        assert!(clock.silver.is_none());
        assert_eq!(s.engine_turn().unwrap().time_control, Some(gold.with_setup_minimum(Duration::ZERO)));
        s.apply_engine_move(s.generation(), Color::Gold, 0, &setup_text(Color::Gold)).unwrap();
        assert_eq!(s.view().clock.unwrap().gold.unwrap().move_time_ms, 1000);
        // Silver is untimed: no deadline, no running clock.
        assert_eq!(s.turn_deadline(), None);
        assert_eq!(s.engine_turn().unwrap().time_control, None);
        assert!(s.view().clock.unwrap().running.is_none());
        assert!(!s.check_timeout(Instant::now() + Duration::from_secs(3600)));
    }

    #[test]
    fn match_moves_record_their_times() {
        let mut s = test_session();
        s.start_match([engine("a"), engine("b")], [None, None], false);
        let play = |s: &mut Session, side, ply, text: &str, secs| {
            s.matchup.as_mut().unwrap().turn_started = Instant::now() - Duration::from_secs(secs);
            s.apply_engine_move(s.generation(), side, ply, text).unwrap();
        };
        play(&mut s, Color::Gold, 0, &setup_text(Color::Gold), 12);
        play(&mut s, Color::Silver, 1, &setup_text(Color::Silver), 5);
        play(&mut s, Color::Gold, 2, "Ee2n Ee3n", 75);
        let v = s.view();
        let times: Vec<_> = v.tree.iter().map(|m| (m.elapsed_ms, m.game_time_ms)).collect();
        assert_eq!(
            times,
            [(Some(12_000), Some(12_000)), (Some(5_000), Some(17_000)), (Some(75_000), Some(92_000))]
        );
        assert!(s.export(false).contains("2g Ee2n Ee3n {[%emt 0:01:15]}"), "{}", s.export(false));
    }

    #[test]
    fn a_fractional_time_control_records_milliseconds() {
        let mut s = test_session();
        let tc: TimeControl = "2.5s/1m".parse().unwrap();
        s.start_match([engine("a"), engine("b")], [Some(tc); 2], false);
        s.matchup.as_mut().unwrap().turn_started = Instant::now() - Duration::from_millis(1_250);
        s.apply_engine_move(s.generation(), Color::Gold, 0, &setup_text(Color::Gold)).unwrap();
        let used = s.view().tree[0].elapsed_ms.unwrap();
        assert!((1_250..1_300).contains(&used), "{used}");
        let record = s.export(false);
        assert!(record.contains("[TimeControl \"2.5s/1m/100\"]"), "{record}");
        let fraction = format!("{:03}", used % 1000);
        let emt = format!("{{[%emt 0:00:01.{}]}}", fraction.trim_end_matches('0'));
        assert!(record.contains(&emt), "{emt} in {record}");
    }

    #[test]
    fn clocks_show_fractions_with_a_short_move_time_off_arimaa_com() {
        let mut s = test_session();
        let shows = |s: &Session, t: &str| s.shows_fractions(&t.parse().unwrap());
        assert!(shows(&s, "2.5s/1m"));
        assert!(shows(&s, "5s/1m"), "whole seconds");
        assert!(!shows(&s, "30s/1m/100/0/0/1.5s"), "a long move time");
        assert!(!shows(&s, "10s/1.5s"), "a move time of 10 s");
        s.set_tag("Site", "arimaa.com");
        assert!(!shows(&s, "5s/1m"), "arimaa.com's times are whole seconds");
        s.set_tag("Site", "example.org");
        assert!(shows(&s, "5s/1m"));

        // The move list follows the same rule.
        s.load("[TimeControl \"5s/1m\"]\n\n").unwrap();
        assert!(s.view().fractional_times);
        s.load("[TimeControl \"30s/1m\"]\n\n").unwrap();
        assert!(!s.view().fractional_times);
        s.load("[Site \"arimaa.com\"]\n[TimeControl \"5s/1m\"]\n\n").unwrap();
        assert!(!s.view().fractional_times);
        s.load("").unwrap();
        assert!(!s.view().fractional_times, "no time control");
    }

    #[test]
    fn a_whole_second_time_control_records_milliseconds_too() {
        let mut s = test_session();
        let tc: TimeControl = "5s/1m".parse().unwrap();
        s.start_match([engine("a"), engine("b")], [Some(tc); 2], false);
        assert!(s.view().fractional_times);
        s.matchup.as_mut().unwrap().turn_started = Instant::now() - Duration::from_millis(1_250);
        s.apply_engine_move(s.generation(), Color::Gold, 0, &setup_text(Color::Gold)).unwrap();
        let used = s.view().tree[0].elapsed_ms.unwrap();
        assert!((1_250..1_300).contains(&used), "{used}");
    }

    #[test]
    fn a_finished_games_times_fill_in_the_line() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(3), Some(Duration::from_secs(9))).unwrap();
        let secs = |v: &[u64]| v.iter().map(|&t| Duration::from_secs(t)).collect::<Vec<_>>();
        assert!(!s.fill_move_times(g, &secs(&[1, 2])), "a count that doesn't match");
        assert!(!s.fill_move_times(g + 1, &secs(&[1, 2, 3])), "old game");
        assert!(s.fill_move_times(g, &secs(&[4, 5, 6])));
        let times: Vec<_> = s.view().tree.iter().map(|m| m.elapsed_ms).collect();
        assert_eq!(times, [Some(4000), Some(5000), Some(6000)]);
    }

    #[test]
    fn a_loaded_games_clocks_follow_the_shown_move() {
        let mut s = test_session();
        // 30 s a move, 2 min reserve, 50% of unused time added, 3 min cap,
        // and a 10 min game limit.
        let tc = "[TimeControl \"30s/2m/50/3m/10m\"]\n\n";
        let moves = "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2 {[%emt 0:01:10]}\n\
                     1s ra7 rb7 rc7 rd7 re7 rf7 rg7 rh7 ha8 db8 cc8 ed8 me8 cf8 dg8 hh8 {[%emt 0:00:20]}\n\
                     2g Ee2n {[%emt 0:00:10]}\n2s ra7s {[%emt 0:01:00]}\n";
        s.load(&format!("{tc}{moves}")).unwrap();
        let shown = |s: &Session| {
            let c = s.view().shown_clock.unwrap();
            assert!(c.past && c.running.is_none());
            let side = |v: Option<SideClockView>| {
                let v = v.unwrap();
                (v.move_time_ms / 1000, v.reserve_ms / 1000, v.last_used_ms.map(|t| t / 1000))
            };
            (side(c.gold), side(c.silver), c.game_remaining_ms.map(|t| t / 1000))
        };
        // The end: gold's 10 s move added half its unused 20 s, and silver's
        // minute took 30 s.
        assert_eq!(shown(&s), ((30, 120, None), (30, 90, Some(60)), Some(600 - 160)));
        s.goto(3).unwrap();
        assert_eq!(shown(&s), ((30, 120, Some(10)), (30, 120, None), Some(600 - 100)));
        // Setups get a minute: gold's 10 s over it comes out of the reserve,
        // silver's unused 40 s isn't added.
        s.goto(2).unwrap();
        assert_eq!(shown(&s), ((30, 110, None), (30, 120, Some(20)), Some(600 - 90)));
        s.goto(1).unwrap();
        assert_eq!(shown(&s), ((30, 110, Some(70)), (60, 120, None), Some(600 - 70)));
        s.goto(0).unwrap();
        assert_eq!(shown(&s), ((60, 120, None), (60, 120, None), Some(600)));

        // Without a time on every move there's no clock to show.
        s.load(&format!("{tc}1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2\n")).unwrap();
        assert!(s.view().shown_clock.is_none());
        // Nor without a time control, or with arimaa.com's untimed one.
        s.load(moves).unwrap();
        assert!(s.view().shown_clock.is_none());
        s.load(&format!("[TimeControl \"0/0/0/0/0\"]\n\n{moves}")).unwrap();
        assert!(s.view().shown_clock.is_none());
    }

    #[test]
    fn past_clocks_round_to_whole_seconds_only_for_arimaa_com() {
        let mut s = test_session();
        // Gold's 10.4 s move leaves 19.6 s of its 30 s, all added.
        let moves = "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2 {[%emt 0:00:20]}\n\
                     1s ra7 rb7 rc7 rd7 re7 rf7 rg7 rh7 ha8 db8 cc8 ed8 me8 cf8 dg8 hh8 {[%emt 0:00:20]}\n\
                     2g Ee2n {[%emt 0:00:10.4]}\n";
        let gold_reserve = |s: &Session| s.view().shown_clock.unwrap().gold.unwrap().reserve_ms;
        s.load(&format!("[TimeControl \"30s/2m/100\"]\n\n{moves}")).unwrap();
        assert_eq!(gold_reserve(&s), 139_600, "charged to the millisecond");
        s.load(&format!("[Site \"arimaa.com\"]\n[TimeControl \"30s/2m/100\"]\n\n{moves}")).unwrap();
        assert_eq!(gold_reserve(&s), 140_000, "the addition rounded up to a second");
    }

    #[test]
    fn a_missing_percent_is_100_except_in_arimaa_com_games() {
        let mut s = test_session();
        let moves = "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2 {[%emt 0:00:11]}\n\
                     1s ra7 rb7 rc7 rd7 re7 rf7 rg7 rh7 ha8 db8 cc8 ed8 me8 cf8 dg8 hh8 {[%emt 0:00:08]}\n\
                     2g Ee2n {[%emt 0:00:11]}\n";
        let mut gold = |site: &str, tc: &str| {
            s.load(&format!("{site}[TimeControl \"{tc}\"]\n\n{moves}")).unwrap();
            assert_eq!(s.view().game_info.arimaa_com, !site.is_empty());
            let gold = s.view().shown_clock.unwrap().gold.unwrap();
            (gold.reserve_ms / 1000, gold.time_control)
        };
        let arimaa_com = "[Site \"arimaa.com\"]\n";
        assert_eq!(gold("", "2m/5m"), (409, "2m/5m/100".into()));
        assert_eq!(gold(arimaa_com, "2m/5m"), (300, "2m/5m/0".into()), "as its server charges it");
        assert_eq!(gold(arimaa_com, "2m/5m/100"), (409, "2m/5m/100".into()));
    }

    #[test]
    fn a_finished_matchs_clocks_follow_the_shown_move() {
        let mut s = test_session();
        let tc: TimeControl = "1m/5m".parse().unwrap();
        s.start_match([engine("a"), engine("b")], [Some(tc); 2], false);
        let play = |s: &mut Session, side, ply, text: &str, secs| {
            s.matchup.as_mut().unwrap().turn_started = Instant::now() - Duration::from_secs(secs);
            s.apply_engine_move(s.generation(), side, ply, text).unwrap();
        };
        play(&mut s, Color::Gold, 0, &setup_text(Color::Gold), 12);
        play(&mut s, Color::Silver, 1, &setup_text(Color::Silver), 5);
        // While the game goes on, the bars keep the live clock.
        s.goto(1).unwrap();
        assert!(!s.view().shown_clock.unwrap().past);
        play(&mut s, Color::Gold, 2, "Ee2n Ee3n", 75);
        s.finish(GameResult { winner: Color::Gold, reason: WinReason::Resignation }, None);
        s.goto_live();
        assert!(!s.view().shown_clock.unwrap().past, "the live position keeps the live clock");
        s.goto(2).unwrap();
        let c = s.view().shown_clock.unwrap();
        assert!(c.past);
        assert_eq!(c.silver.unwrap().last_used_ms.map(|t| t / 1000), Some(5));
        assert_eq!(c.gold.unwrap().reserve_ms / 1000, 300);
        // The record keeps the time control, to work the clocks out again.
        assert!(s.export(false).contains("[TimeControl \"1m/5m/100\"]"), "{}", s.export(false));
    }

    #[test]
    fn the_setup_minute_is_for_humans() {
        let tc: TimeControl = "15s/1m".parse().unwrap();
        let mut s = test_session();
        s.start_match([Player::Human, engine("b")], [Some(tc); 2], false);
        assert_eq!(s.view().clock.unwrap().gold.unwrap().move_time_ms, 60_000);
        assert!(!s.export(false).contains("SetupMinimum"), "{}", s.export(false));
        s.start_match([engine("a"), engine("b")], [Some(tc); 2], false);
        assert_eq!(s.view().clock.unwrap().gold.unwrap().move_time_ms, 15_000);

        // A record's tag sets the minimum for its replayed clocks; without
        // one it's arimaa.com's minute.
        let setup = "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2 {[%emt 0:00:25]}\n";
        let reserve = |tags: &str| {
            let mut s = test_session();
            s.load(&format!("[TimeControl \"15s/1m\"]\n{tags}\n{setup}")).unwrap();
            s.view().shown_clock.unwrap().gold.unwrap().reserve_ms / 1000
        };
        assert_eq!(reserve(""), 60);
        assert_eq!(reserve("[SetupMinimum \"0\"]\n"), 50);
        assert_eq!(reserve("[SetupMinimum \"20s\"]\n"), 55);
    }

    #[test]
    fn a_record_keeps_each_sides_time_control() {
        let play = |s: &mut Session, side, ply, text: &str, secs| {
            s.matchup.as_mut().unwrap().turn_started = Instant::now() - Duration::from_secs(secs);
            s.apply_engine_move(s.generation(), side, ply, text).unwrap();
        };
        let reloaded = |tcs: [Option<&str>; 2]| {
            let mut s = test_session();
            s.start_match([engine("a"), engine("b")], tcs.map(|t| t.map(|t| t.parse().unwrap())), false);
            play(&mut s, Color::Gold, 0, &setup_text(Color::Gold), 70);
            play(&mut s, Color::Silver, 1, &setup_text(Color::Silver), 90);
            let record = s.export(false);
            let mut loaded = test_session();
            loaded.load(&record).unwrap();
            let clock = loaded.view().shown_clock.unwrap();
            let side = |v: Option<SideClockView>| v.map(|v| (v.time_control, v.reserve_ms / 1000));
            (record, side(clock.gold), side(clock.silver))
        };
        let (record, gold, silver) = reloaded([Some("1m/5m"), Some("30s/2m")]);
        assert!(
            record.contains("[GoldTimeControl \"1m/5m/100\"]\n[SilverTimeControl \"30s/2m/100\"]"),
            "{record}"
        );
        assert!(!record.contains("[TimeControl"), "{record}");
        assert!(record.contains("[SetupMinimum \"0\"]"), "{record}");
        // Engines get no setup minute: gold's 10 s over its minute and
        // silver's 60 s over its 30 s come out of their own reserves.
        assert_eq!((gold, silver), (Some(("1m/5m/100".into(), 290)), Some(("30s/2m/100".into(), 60))));

        let (record, gold, silver) = reloaded([None, Some("30s/2m")]);
        assert!(!record.contains("GoldTimeControl"), "{record}");
        assert_eq!((gold, silver), (None, Some(("30s/2m/100".into(), 60))), "gold stays untimed");

        // A side's own tag wins over `TimeControl`.
        let mut s = test_session();
        s.load(
            "[TimeControl \"1m/5m\"]\n[SilverTimeControl \"30s/2m\"]\n\n\
             1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2 {[%emt 0:00:05]}\n",
        )
        .unwrap();
        let clock = s.view().shown_clock.unwrap();
        assert_eq!(clock.gold.unwrap().time_control, "1m/5m/100");
        assert_eq!(clock.silver.unwrap().time_control, "30s/2m/100");
    }

    #[test]
    fn game_time_limit_ends_by_score() {
        let mut s = test_session();
        // 1 h per move, but a 1 s game limit.
        let tc: TimeControl = "1h/0/100/0/1s".parse().unwrap();
        s.start_match([engine("a"), engine("b")], [Some(tc); 2], false);
        assert!(s.view().clock.unwrap().game_remaining_ms.unwrap() <= 1000);
        assert!(s.check_timeout(Instant::now() + Duration::from_secs(2)));
        let v = s.view();
        assert_eq!(v.result.unwrap().reason, WinReason::Score);
        assert_eq!(v.end_detail.as_deref(), Some("game time limit reached"));
    }

    #[test]
    fn live_clock_shows_the_last_move_time_and_turns_left() {
        let mut s = test_session();
        let tc: TimeControl = "1m/5m/100/0/3t".parse().unwrap();
        s.start_match([engine("a"), engine("b")], [Some(tc); 2], false);
        let clock = s.view().clock.unwrap();
        assert_eq!(clock.turns_left, Some(3));
        assert_eq!(clock.gold.unwrap().last_used_ms, None, "no move yet");
        std::thread::sleep(Duration::from_millis(20));
        s.apply_engine_move(s.generation(), Color::Gold, 0, &setup_text(Color::Gold)).unwrap();
        let clock = s.view().clock.unwrap();
        assert_eq!(clock.running, Some(Color::Silver));
        assert!(clock.gold.unwrap().last_used_ms.is_some(), "gold made the last move");
        assert_eq!(clock.silver.unwrap().last_used_ms, None, "silver's clock runs");
        assert_eq!(clock.turns_left, Some(3), "still turn 1");
        s.apply_engine_move(s.generation(), Color::Silver, 1, &setup_text(Color::Silver)).unwrap();
        let clock = s.view().clock.unwrap();
        assert_eq!(clock.turns_left, Some(2));
        assert!(clock.silver.unwrap().last_used_ms.is_some());
        assert_eq!(clock.gold.unwrap().last_used_ms, None);
    }

    #[test]
    fn past_clock_counts_turns_left() {
        let mut s = test_session();
        s.load(
            "[TimeControl \"1m/5m/100/0/40t\"]\n\n\
             1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2 {[%emt 0:00:05]}\n",
        )
        .unwrap();
        let clock = s.view().shown_clock.unwrap();
        assert_eq!(clock.turns_left, Some(40), "silver's setup is still turn 1");
    }

    #[test]
    fn moves_are_timed_without_a_clock() {
        let mut s = test_session();
        s.start_match([engine("a"), engine("b")], [None, None], false);
        assert_eq!(s.last_move_time(), None);
        std::thread::sleep(Duration::from_millis(20));
        s.apply_engine_move(s.generation(), Color::Gold, 0, &setup_text(Color::Gold)).unwrap();
        assert!(s.last_move_time().unwrap() >= Duration::from_millis(20));
        assert!(s.view().clock.is_none());
    }

    #[test]
    fn end_match_returns_to_free_play() {
        let mut s = test_session();
        s.start_match([engine("a"), engine("b")], [None, None], false);
        let g = s.generation();
        s.end_match();
        assert!(s.generation() > g);
        let v = s.view();
        assert!(v.players.is_none() && v.can_input);
        assert_eq!(v.position.pieces.len(), 16, "gold's draft is back");
    }

    #[test]
    fn load_error_has_line() {
        let mut s = test_session();
        let err = s.load("1g Ra1\n").unwrap_err();
        assert_eq!(err.line, Some(1));
    }

    fn analysing(s: &mut Session) {
        s.set_analysis(Some(AnalysisEngine { id: "e".into(), name: "E".into(), options: vec![] })).unwrap();
    }

    #[test]
    fn analysis_options_stay_with_the_engine_chosen() {
        let mut s = test_session();
        let hash = vec![EngineOption { name: "hash".into(), value: "64".into() }];
        assert!(s.set_analysis_options(hash.clone()).is_err(), "analysis is off");
        analysing(&mut s);
        s.set_analysis_options(hash.clone()).unwrap();
        analysing(&mut s);
        assert_eq!(s.view().analysis_options, hash, "the same engine keeps them");
        s.set_analysis(Some(AnalysisEngine { id: "f".into(), name: "F".into(), options: vec![] })).unwrap();
        assert!(s.view().analysis_options.is_empty(), "another engine starts without");
    }

    #[test]
    fn no_stored_evals_while_playing_online() {
        let stored = StoredEval {
            v: 1,
            depth: Some("10".into()),
            eval: Some(crate::library::StoredScore::CentiRabbits { cr: 50, chance: None }),
            nodes: None,
            pv: Vec::new(),
            time_ms: Some(1000),
            runner_up_lead: None,
        };
        let mut s = test_session();
        s.start_match([Player::Human, remote("opponent")], [None, None], false);
        let g = s.generation();
        let moves: Vec<String> = [
            "Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2",
            "ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7",
            "Ed2n",
        ]
        .map(String::from)
        .to_vec();
        s.sync_remote(g, &moves, None).unwrap();
        assert!(s.plays_online());
        assert!(s.take_eval_lookups().is_empty(), "positions aren't looked up while playing");
        let at = *s.tree.main_line().last().unwrap();
        s.set_preferred_source(Some("e".into()), None);
        assert!(!s.merge_stored_eval("e", at, &stored));
        assert!(s.shown_eval(at).is_none());
        // Once the game is over, they're looked up after all.
        s.finish_remote(g, GameResult { winner: Color::Gold, reason: WinReason::Resignation }, None).unwrap();
        assert!(!s.take_eval_lookups().is_empty());
        assert!(s.merge_stored_eval("e", at, &stored));
        assert!(s.shown_eval(at).is_some());
    }

    #[test]
    fn no_analysis_while_playing_online() {
        let mut s = test_session();
        analysing(&mut s);
        // Watching an online game: analysis stays on.
        s.start_match([remote("a"), remote("b")], [None, None], false);
        assert!(s.view().analysis_engine.is_some() && s.view().analysis_allowed);
        // Playing one: it goes off, and can't come back on.
        s.start_match([Player::Human, remote("opponent")], [None, None], false);
        let v = s.view();
        assert!(v.analysis_engine.is_none() && !v.analysis_allowed);
        let engine = AnalysisEngine { id: "e".into(), name: "E".into(), options: vec![] };
        assert!(s.set_analysis(Some(engine.clone())).is_err());
        assert!(s.set_analysis(None).is_ok());
        // Leaving it mid-game keeps analysis off until another game.
        let mut left = test_session();
        left.start_match([Player::Human, remote("opponent")], [None, None], false);
        left.end_match();
        assert!(!left.view().analysis_allowed);
        assert!(left.set_analysis(Some(engine.clone())).is_err());
        left.new_game();
        assert!(left.view().analysis_allowed);
        // Once the game is over, it's allowed again.
        let g = s.generation();
        s.finish_remote(g, GameResult { winner: Color::Silver, reason: WinReason::Resignation }, None)
            .unwrap();
        assert!(s.view().analysis_allowed);
        s.set_analysis(Some(engine)).unwrap();
        // Ending the match after the game has ended blocks nothing.
        s.end_match();
        assert!(s.view().analysis_allowed);
        // A local match never stops it.
        s.start_match([Player::Human, Player::Human], [None, None], false);
        assert!(s.view().analysis_engine.is_some());
    }

    fn strings(moves: &[&str]) -> Vec<String> {
        moves.iter().map(|m| m.to_string()).collect()
    }

    #[test]
    fn analysis_targets_the_shown_node() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        assert!(s.analysis_target().is_none(), "off");
        analysing(&mut s);
        s.goto(4).unwrap();
        let t = s.analysis_target().unwrap();
        assert_eq!((t.node, t.label.as_str(), t.moves.len()), (s.cursor_node(), "3g", 4));
        assert_eq!(t.moves[2], "Ee2n Ee3n Ee4n Ee5e");
        // A turn being entered doesn't change the target.
        s.try_step(sq("a2"), sq("a3")).unwrap();
        assert!(s.analysis_target().unwrap().same(&t));
        // Analysis stays on for a new game; the target is new.
        s.new_game();
        let fresh = s.analysis_target().unwrap();
        assert!(!fresh.same(&t));
        assert_eq!(fresh.label, "1g");
    }

    fn sample_to_sweep() -> Session {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        analysing(&mut s);
        s
    }

    #[test]
    fn a_sweep_goes_over_the_main_line_setups_included() {
        let mut s = sample_to_sweep();
        let line: Vec<NodeId> = s.tree.main_line();
        assert!(line.len() >= 4, "the game has moves after the setups");
        assert!(s.start_sweep(Some(Duration::from_secs(600))).is_ok());
        let v = s.view().sweep.unwrap();
        assert_eq!((v.phase, v.done, v.total, v.live), (SweepPhase::Quick, 0, line.len(), false));
        assert_eq!(v.remaining_ms, Some(600_000));
        // It doesn't follow the board.
        s.goto(3).unwrap();
        let t = s.analysis_target().unwrap();
        let quick = t.time.expect("a timed search");
        assert_eq!(t.node, line[0], "gold's setup");
        s.sweep_done(s.generation() + 1, line[0], quick, quick, false);
        assert_eq!(s.view().sweep.unwrap().done, 0, "an old game's");
        s.sweep_done(s.generation(), line[0], quick, quick, false);
        assert_eq!(s.view().sweep.unwrap().done, 1);
        assert_eq!(s.analysis_target().unwrap().node, line[1], "silver's setup");
        // An engine that answers a setup at once (Sharp) settles it.
        s.sweep_done(s.generation(), line[1], Duration::from_millis(5), Duration::from_millis(5), true);
        assert_eq!(s.analysis_target().unwrap().node, line[2]);
        s.stop_sweep();
        let t = s.analysis_target().unwrap();
        assert_eq!((t.node, t.time), (line[3], None), "back to the shown node");
    }

    #[test]
    fn a_sweep_until_stopped_has_no_budget_and_a_half_second_quick_pass() {
        let mut s = sample_to_sweep();
        s.start_sweep(None).unwrap();
        let v = s.view().sweep.unwrap();
        assert_eq!((v.remaining_ms, v.spent_ms, v.settled), (None, 0, false));
        let t = s.analysis_target().unwrap();
        assert_eq!(t.time, Some(Duration::from_millis(500)));
        s.sweep_done(s.generation(), t.node, Duration::from_millis(500), Duration::from_millis(500), false);
        assert_eq!(s.view().sweep.unwrap().spent_ms, 500);
    }

    #[test]
    fn a_sweep_skips_what_was_searched_for_long_enough() {
        let mut s = sample_to_sweep();
        let line = s.tree.main_line();
        let searched_at = |node, ms| AnalysisLine {
            node,
            depth: Some("9".into()),
            eval: Some(Eval::CentiRabbits { value: 20, chance: None }),
            pv: vec![],
            nodes: None,
            time_ms: Some(ms),
            runner_up_lead: None,
        };
        let searched = |ms| searched_at(line[2], ms);
        // The setups were searched long enough already.
        for node in [line[0], line[1]] {
            s.store_analysis(s.generation(), "e", &searched_at(node, 2000));
        }
        // A budget giving the quick pass a second a position.
        s.start_sweep(Some(Duration::from_secs(1))).unwrap();
        let budget = Duration::from_secs(10 * s.view().sweep.unwrap().total as u64);
        s.store_analysis(s.generation(), "e", &searched(400));
        s.start_sweep(Some(budget)).unwrap();
        assert_eq!(s.analysis_target().unwrap().time, Some(Duration::from_secs(1)));
        assert_eq!(s.analysis_target().unwrap().node, line[2], "too short");
        s.store_analysis(s.generation(), "e", &searched(600));
        s.start_sweep(Some(budget)).unwrap();
        assert_eq!(s.analysis_target().unwrap().node, line[3]);
        let node = s.view().tree.into_iter().find(|m| m.id == line[2]).unwrap();
        assert_eq!(node.eval, Some(Eval::CentiRabbits { value: 20, chance: None }));
    }

    #[test]
    fn a_sweep_ends_with_its_last_position_and_with_its_engine() {
        let mut s = sample_to_sweep();
        let minute = Duration::from_secs(60);
        s.start_sweep(Some(minute)).unwrap();
        // Without evals there's nothing to refine after the quick pass.
        while let Some(t) = s.analysis_target().filter(|t| t.time.is_some()) {
            s.sweep_done(s.generation(), t.node, t.time.unwrap(), t.time.unwrap(), false);
        }
        let v = s.view();
        assert!(v.sweep.is_none() && v.analysis_engine.is_none(), "the engine stops");
        assert_eq!(v.run_end, Some(RunEnd::Done));
        analysing(&mut s);
        assert_eq!(s.view().run_end, None);
        s.start_sweep(Some(minute)).unwrap();
        s.set_analysis(Some(AnalysisEngine { id: "e".into(), name: "E".into(), options: vec![] })).unwrap();
        assert!(s.view().sweep.is_some(), "the same engine carries on");
        s.set_analysis(Some(AnalysisEngine { id: "f".into(), name: "F".into(), options: vec![] })).unwrap();
        assert!(s.view().sweep.is_none());
        s.set_analysis(None).unwrap();
        assert!(s.start_sweep(Some(minute)).is_err(), "analysis is off");
    }

    /// `SAMPLE` with evals before and after 2g, with `best` preferred there.
    fn judged(before: i32, after: i32, best: &str) -> Session {
        let mut s = sample_to_sweep();
        let line = s.tree.main_line();
        let eval = |node, value, pv: &[&str]| AnalysisLine {
            node,
            depth: Some("9".into()),
            eval: Some(Eval::CentiRabbits { value, chance: None }),
            pv: pv
                .iter()
                .map(|t| PvTurn { label: "".into(), notation: t.to_string(), steps: None })
                .collect(),
            nodes: None,
            time_ms: Some(1000),
            runner_up_lead: None,
        };
        s.store_analysis(s.generation(), "e", &eval(line[2], before, &[best]));
        s.store_analysis(s.generation(), "e", &eval(line[3], after, &[]));
        s
    }

    use crate::dto::{RetroAction, RetroStatus, RetroView};

    fn mark_of(s: &Session) -> Option<MoveMark> {
        s.view().tree[2].mark.clone()
    }

    /// `SAMPLE` learning from gold's 2g, a mistake where `Ee2n` was better,
    /// with engine `e` to judge the tries but none analysing.
    fn learning() -> (Session, NodeId, NodeId) {
        let mut s = judged(0, -300, "Ee2n");
        s.set_engine_author("e", "E 1".into());
        s.set_analysis(None).unwrap();
        let line = s.tree.main_line();
        assert_eq!(s.view().mistakes, [1, 0]);
        let judge = AnalysisEngine { id: "e".into(), name: "E".into(), options: vec![] };
        s.start_retro(Color::Gold, Some(judge)).unwrap();
        (s, line[2], line[3])
    }

    fn retro(s: &Session) -> RetroView {
        s.view().retro.expect("learning")
    }

    fn play_at(s: &mut Session, from: &str, to: &str) {
        s.try_step(sq(from), sq(to)).unwrap();
        s.commit_turn(false).unwrap();
    }

    /// Ends the search wanted now, from gold's side.
    fn probed(s: &mut Session, value: i32) -> Probe {
        let t = s.analysis_target().expect("a search");
        let probe = t.probe.expect("one judging a move");
        let line = AnalysisLine {
            node: t.node,
            depth: None,
            eval: Some(Eval::CentiRabbits { value, chance: None }),
            pv: vec![],
            nodes: None,
            time_ms: Some(300),
            runner_up_lead: None,
        };
        s.retro_searched(s.generation(), "e", probe, Some(&line));
        probe
    }

    #[test]
    fn learning_asks_for_a_better_move_and_keeps_the_answer_back() {
        let (mut s, before, played) = learning();
        let v = s.view();
        let r = v.retro.clone().unwrap();
        assert_eq!((r.status, r.position, r.at_position), (RetroStatus::Find, Some(before), true));
        assert_eq!((r.done, r.total), (0, 1));
        assert_eq!(r.played.unwrap().label, "2g");
        assert!(r.choice.is_none() && v.stored_analysis.is_none());
        let mark = v.tree[2].mark.clone().expect("still marked");
        assert!(mark.best.is_none() && mark.line.is_empty());
        // The answer as a variation (from "Add marks") isn't listed either.
        s.tree.add_notation(before, "Ee2n").unwrap();
        // Nor is any other variation, whoever it's from, or another mark's line.
        s.tree.add_notation(played, "ha7s").unwrap();
        let line = s.tree.main_line();
        for (node, value, pv) in [(line[3], -300, "hh7s"), (line[4], 300, "")] {
            let turn = PvTurn { label: "".into(), notation: pv.into(), steps: None };
            let found = AnalysisLine {
                node,
                depth: None,
                eval: Some(Eval::CentiRabbits { value, chance: None }),
                pv: if pv.is_empty() { vec![] } else { vec![turn] },
                nodes: None,
                time_ms: Some(5000),
                runner_up_lead: None,
            };
            s.evals.get_mut("E 1").unwrap().insert(node, found);
        }
        let tree = s.view().tree;
        assert!(tree.iter().all(|m| m.depth == 0));
        let other = tree[3].mark.as_ref().expect("silver's 2s is marked too");
        assert!(other.best.is_none() && other.line.is_empty());
        // On the move played, the line from before it would give it away.
        s.goto_node(played).unwrap();
        assert!(s.view().prior_analysis.is_none() && !retro(&s).at_position);
        s.retro_action(RetroAction::Resume).unwrap();
        assert!(retro(&s).at_position);
        // The engine's choice is right at once, and everything is shown.
        play_at(&mut s, "e2", "e3");
        let v = s.view();
        let r = v.retro.unwrap();
        assert_eq!((r.status, r.done, r.total), (RetroStatus::Right, 1, 1));
        assert_eq!(r.choice.unwrap().notation, "Ee2n");
        assert!(v.prior_analysis.is_some_and(|p| p.agrees) && v.tree.iter().any(|m| m.depth == 1));
        assert!(v.tree.iter().any(|m| m.notation == "ha7s"), "the other variations are back");
        assert!(v.tree.iter().filter_map(|m| m.mark.as_ref()).any(|m| m.best.as_deref() == Some("hh7s")));
        s.retro_action(RetroAction::Next).unwrap();
        assert_eq!(retro(&s).status, RetroStatus::Done);
        s.retro_action(RetroAction::Again).unwrap();
        assert_eq!((retro(&s).status, retro(&s).done), (RetroStatus::Find, 0));
        s.retro_action(RetroAction::OtherSide).unwrap();
        let r = retro(&s);
        assert_eq!((r.side, r.status, r.total), (Color::Silver, RetroStatus::Find, 1));
        s.retro_action(RetroAction::Close).unwrap();
        assert!(s.view().retro.is_none() && s.analysis_engine().is_none(), "its engine stops");
    }

    #[test]
    fn a_try_is_judged_against_the_engines_choice() {
        let (mut s, before, _) = learning();
        let moves = s.tree[before].children().len();
        play_at(&mut s, "a2", "a3");
        assert_eq!(retro(&s).status, RetroStatus::Checking);
        // The choice's position, the same side to move as after the try.
        let t = s.analysis_target().unwrap();
        assert_eq!((t.moves.len(), t.moves[2].as_str(), t.time), (3, "Ee2n", Some(retro::SEARCH_TIME)));
        probed(&mut s, -100);
        assert_eq!(s.analysis_target().unwrap().moves[2], "Ha2n");
        // Well below it: wrong, and taken out again.
        probed(&mut s, -200);
        let r = retro(&s);
        assert_eq!((r.status, r.unchecked, r.at_position), (RetroStatus::Wrong, false, true));
        assert_eq!(r.last_try.unwrap().notation, "Ha2n");
        assert_eq!(s.tree[before].children().len(), moves);
        // Nearly as good: right, though it's below the eval before the move.
        play_at(&mut s, "b2", "b3");
        probed(&mut s, -110);
        assert_eq!(retro(&s).status, RetroStatus::Right);
        let node = s.cursor_node();
        assert!(s.shown_eval(node).is_some(), "its eval is kept");
        assert_eq!(s.tree[before].children().len(), moves + 1);
    }

    #[test]
    fn the_move_played_is_wrong_at_once_and_stays() {
        let (mut s, before, played) = learning();
        for (from, to) in [("e2", "e3"), ("e3", "e4"), ("e4", "e5"), ("e5", "f5")] {
            s.try_step(sq(from), sq(to)).unwrap();
        }
        // The next step must not run into the reply.
        s.set_continue_turns(true);
        assert!(s.try_step(sq("a7"), sq("a6")).is_err());
        s.commit_turn(false).unwrap();
        assert_eq!(retro(&s).status, RetroStatus::Wrong);
        assert!(s.tree.contains(played) && s.cursor_node() == before);
    }

    #[test]
    fn without_an_engine_only_the_choice_is_right() {
        let (mut s, _, _) = learning();
        s.retro_engine_failed("e");
        assert!(s.analysis_engine().is_none() && s.analysis_target().is_none());
        play_at(&mut s, "a2", "a3");
        assert_eq!((retro(&s).status, retro(&s).unchecked), (RetroStatus::Wrong, true));
        play_at(&mut s, "e2", "e3");
        assert_eq!(retro(&s).status, RetroStatus::Right);
        // One failing while a try waits.
        let (mut s, _, _) = learning();
        play_at(&mut s, "a2", "a3");
        s.retro_engine_failed("e");
        assert_eq!((retro(&s).status, retro(&s).unchecked), (RetroStatus::Wrong, true));
    }

    #[test]
    fn the_answer_is_added_and_marks_in_the_game_change_nothing() {
        let mut s = judged(0, -300, "Ee2n");
        s.annotate_game().unwrap();
        assert!(s.view().tree[2].mark.is_none());
        assert_eq!(s.view().mistakes, [1, 0]);
        s.start_retro(Color::Gold, None).unwrap();
        s.retro_action(RetroAction::Answer).unwrap();
        let r = retro(&s);
        assert_eq!((r.status, r.done), (RetroStatus::Shown, 1));
        assert_eq!(s.tree[s.cursor_node()].mv().unwrap().notation(), "Ee2n");
        assert!(s.retro_action(RetroAction::Answer).is_err(), "it's shown");
        // Free to explore from there.
        assert_eq!(s.analysis_target().unwrap().node, s.cursor_node());
        play_at(&mut s, "a7", "a6");
        assert_eq!(retro(&s).status, RetroStatus::Shown);
    }

    #[test]
    fn a_move_that_holds_up_is_let_off() {
        let quick = |s: &mut Session| {
            for lines in s.evals.values_mut() {
                lines.values_mut().for_each(|l| l.time_ms = Some(200));
            }
        };
        let (mut s, _, played) = learning();
        assert_eq!(probed(&mut s, -100), Probe { mistake: played, kind: retro::ProbeKind::Choice });
        assert!(s.analysis_target().is_none(), "it had more search than a check would get");
        quick(&mut s);
        assert_eq!(probed(&mut s, -105).kind, retro::ProbeKind::Played);
        let r = retro(&s);
        assert_eq!((r.status, r.solving, r.total), (RetroStatus::Fine, false, 0));
        s.retro_action(RetroAction::Next).unwrap();
        assert_eq!(retro(&s).status, RetroStatus::Done);
        // Not once the user has begun on it.
        let (mut s, _, _) = learning();
        quick(&mut s);
        s.try_step(sq("a2"), sq("a3")).unwrap();
        probed(&mut s, -100);
        probed(&mut s, -105);
        assert_eq!(retro(&s).status, RetroStatus::Find);
    }

    #[test]
    fn deleting_moves_and_new_games_end_what_they_take_away() {
        let (mut s, _, played) = learning();
        play_at(&mut s, "a2", "a3");
        let tried = s.cursor_node();
        s.delete_from(tried).unwrap();
        assert_eq!(retro(&s).status, RetroStatus::Find);
        play_at(&mut s, "a2", "a3");
        s.retro_action(RetroAction::Skip).unwrap();
        assert!(!s.tree.contains(s.tree[played].children()[0]) || retro(&s).status == RetroStatus::Done);
        s.retro_action(RetroAction::Again).unwrap();
        s.delete_from(played).unwrap();
        assert_eq!((retro(&s).status, retro(&s).total), (RetroStatus::Done, 0));
        s.new_game();
        assert!(s.view().retro.is_none());
        s.start_match([Player::Human, Player::Human], [None, None], false);
        assert!(s.start_retro(Color::Gold, None).is_err(), "still being played");
    }

    #[test]
    fn a_game_in_progress_is_paced_by_the_side_to_move() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        // Joining a game in progress: arimaa.com gives only the last
        // move's time, so neither side has a pace yet.
        s.sync_remote(g, &sample_moves(9), None).unwrap();
        assert_eq!(s.live_side(), Color::Silver);
        assert_eq!((s.median_move_time(Color::Gold), s.median_move_time(Color::Silver)), (None, None));
        // A quick bot as gold and a slow person as silver, each with an
        // outlier; silver's first move is still untimed.
        let line = s.tree.main_line();
        let secs = |i: usize| match i {
            3 => Some(2),
            5 => Some(3),
            7 => Some(90),
            9 => Some(2),
            6 => Some(40),
            8 => Some(44),
            _ => None,
        };
        for (i, &node) in line.iter().enumerate() {
            if let Some(t) = secs(i) {
                s.tree.annotation_mut(node).unwrap().set_elapsed(Duration::from_secs(t));
            }
        }
        let ms = Duration::from_millis;
        assert_eq!(s.median_move_time(Color::Gold), Some(ms(2500)), "the middle two of four");
        assert_eq!(s.median_move_time(Color::Silver), Some(ms(42_000)), "untimed moves left out");
        analysing(&mut s);
        s.start_sweep(None).unwrap();
        assert_eq!(s.sweep.as_ref().unwrap().pace(), Some(ms(42_000)), "silver's pace");
        // Silver moves (the server gives its time): gold's turn, gold's pace.
        s.sync_remote(g, &sample_moves(10), Some(Duration::from_secs(38))).unwrap();
        s.refresh_sweep();
        assert_eq!(s.sweep.as_ref().unwrap().pace(), Some(ms(2500)), "then gold's");
        assert_eq!(s.median_move_time(Color::Silver), Some(ms(40_000)));
    }

    #[test]
    fn a_sweep_of_a_game_in_progress_follows_its_new_moves() {
        let mut s = test_session();
        s.start_match([remote("a"), remote("b")], [None, None], false);
        let g = s.generation();
        s.sync_remote(g, &sample_moves(4), None).unwrap();
        analysing(&mut s);
        s.start_sweep(Some(Duration::from_secs(60))).unwrap();
        let v = s.view().sweep.unwrap();
        assert!(v.live);
        assert_eq!((v.remaining_ms, v.after_game_ms), (None, Some(60_000)), "the budget waits for the end");
        while s.view().sweep.unwrap().phase == SweepPhase::Quick {
            let t = s.analysis_target().unwrap();
            s.sweep_done(g, t.node, t.time.unwrap(), t.time.unwrap(), false);
        }
        // With no budget during the game, it goes on refining (the moves
        // here have no times, so no pace limits it).
        let t = s.analysis_target().unwrap();
        assert!(t.time.is_some());
        let v = s.view().sweep.unwrap();
        assert_eq!((v.phase, v.done, v.total), (SweepPhase::Refining, 5, 5));
        // A move arrives: its position gets a quick look first.
        s.sync_remote(g, &sample_moves(5), None).unwrap();
        s.refresh_sweep();
        let t = s.analysis_target().unwrap();
        assert_eq!((t.node, t.time), (s.tree.main_line()[5], Some(sweep::LIVE_QUICK)));
        assert_eq!(s.view().sweep.unwrap().remaining_ms, None);
    }

    #[test]
    fn a_mark_near_its_threshold_is_provisional_until_searched_longer() {
        // A drop of about 0.15 of the bar: right at `??`'s threshold.
        let mut s = judged(0, -186, "Md2n");
        let mark = mark_of(&s).unwrap();
        assert!(mark.provisional, "{mark:?}");
        assert!(!mark_of(&judged(0, -400, "Md2n")).unwrap().provisional, "a clear blunder");
        let line = s.tree.main_line();
        for node in [line[2], line[3]] {
            let mut long = s.stored_analysis(s.generation(), "e", node).unwrap().clone();
            long.time_ms = Some(64_000);
            s.store_analysis(s.generation(), "e", &long);
        }
        assert!(!mark_of(&s).unwrap().provisional, "settled by a long search");
    }

    #[test]
    fn the_line_from_more_search_is_kept() {
        let mut s = sample_to_sweep();
        let node = s.tree.main_line()[2];
        let line = |depth: &str, nodes, ms| AnalysisLine {
            node,
            depth: Some(depth.into()),
            eval: Some(Eval::CentiRabbits { value: 0, chance: None }),
            pv: vec![],
            nodes,
            time_ms: ms,
            runner_up_lead: None,
        };
        let kept = |s: &Session| {
            let l = s.stored_analysis(s.generation(), "e", node).unwrap();
            (l.depth.clone().unwrap(), l.nodes, l.time_ms)
        };
        s.store_analysis(s.generation(), "e", &line("12", Some(5000), Some(4000)));
        // Fewer nodes, though deeper and longer (a slower machine's): kept out.
        s.store_analysis(s.generation(), "e", &line("14", Some(1000), Some(9000)));
        assert_eq!(kept(&s), ("12".into(), Some(5000), Some(4000)));
        // An MCTS engine's average depth can fall as its search goes on.
        s.store_analysis(s.generation(), "e", &line("9.5", Some(8000), Some(2000)));
        assert_eq!(kept(&s).0, "9.5");
        // Without nodes on both, depth decides, then time.
        s.store_analysis(s.generation(), "e", &line("20", None, None));
        assert_eq!(kept(&s).0, "20");
        s.store_analysis(s.generation(), "e", &line("20", None, Some(100)));
        s.store_analysis(s.generation(), "e", &line("20", None, Some(300)));
        assert_eq!(kept(&s), ("20".into(), None, Some(300)));
        s.store_analysis(s.generation(), "e", &line("20", None, Some(200)));
        assert_eq!(kept(&s).2, Some(300));
    }

    #[test]
    fn moves_are_marked_by_how_much_they_lose() {
        let glyph = |after| mark_of(&judged(0, after, "Md2n")).map(|m| m.glyph);
        assert_eq!(glyph(-30), None, "a small drop");
        assert_eq!(glyph(-75), Some("?!".into()));
        assert_eq!(glyph(-150), Some("?".into()));
        assert_eq!(glyph(-250), Some("??".into()));
        assert_eq!(mark_of(&judged(0, -400, "Md2n")).unwrap().best.as_deref(), Some("Md2n"));
    }

    #[test]
    fn moves_better_than_the_engines_choice_are_praised() {
        let glyph = |after| mark_of(&judged(0, after, "Md2n")).map(|m| m.glyph);
        assert_eq!(glyph(30), None, "a small gain");
        assert_eq!(glyph(75), Some("!?".into()));
        assert_eq!(glyph(150), Some("!".into()));
        assert_eq!(glyph(250), Some("!!".into()));
        let mark = mark_of(&judged(0, 400, "Md2n")).unwrap();
        assert_eq!(mark.best.as_deref(), Some("Md2n"), "the engine's choice");
        assert!(mark.line.is_empty(), "no preview of the worse line");
    }

    #[test]
    fn annotating_works_from_stored_lines_without_an_engine() {
        let mut s = judged(0, -400, "Md2n");
        s.set_engine_author("e", "Eng 1.0".into());
        s.set_analysis(None).unwrap();
        assert!(mark_of(&s).is_some(), "the stored lines still mark it");
        s.annotate_game().unwrap();
        let tree = s.view().tree;
        let line = s.tree.main_line();
        let alt = tree.iter().find(|m| m.parent == line[2] && m.id != line[3]).unwrap();
        assert_eq!(alt.intro.as_deref(), Some("Eng 1.0 +0.00"), "named by its source");
        s.set_analysis_open(false).unwrap();
        assert!(s.annotate_game().is_err(), "analysis is off");
    }

    #[test]
    fn annotating_a_praised_move_adds_only_its_glyph() {
        let mut s = judged(0, 400, "Md2n");
        s.annotate_game().unwrap();
        let tree = s.view().tree;
        assert_eq!(tree[2].glyphs, ["!!"]);
        let line = s.tree.main_line();
        assert_eq!(s.tree[line[2]].children().len(), 1, "no variation");
    }

    #[test]
    fn a_mark_previews_the_engines_line_until_the_game_has_it() {
        let mut s = judged(0, -400, "Md2n");
        let mark = mark_of(&s).unwrap();
        assert_eq!(mark.eval, Some(Eval::CentiRabbits { value: 0, chance: None }));
        assert_eq!(mark.line.iter().map(|t| t.notation.as_str()).collect::<Vec<_>>(), ["Md2n"]);
        let before = s.tree.main_line()[2];
        s.add_line(before, &["Md2n".to_string()]).unwrap();
        assert!(mark_of(&s).unwrap().line.is_empty(), "the variation is in the game now");
    }

    #[test]
    fn the_shown_move_has_the_line_from_before_it() {
        let mut s = judged(0, -400, "Md2n");
        let line = s.tree.main_line();
        s.goto_node(line[3]).unwrap();
        let prior = s.view().prior_analysis.unwrap();
        assert_eq!(prior.line.unwrap().node, line[2]);
        assert_eq!(prior.label, s.tree.label_of(line[3]).unwrap());
        assert!(!prior.agrees);
        s.goto_node(line[5]).unwrap();
        assert!(s.view().prior_analysis.unwrap().line.is_none(), "not searched before this one");
        s.goto_node(line[2]).unwrap();
        assert!(s.view().prior_analysis.is_none(), "a setup");
    }

    #[test]
    fn the_same_drop_matters_less_when_far_ahead() {
        assert!(mark_of(&judged(2000, 1600, "Md2n")).is_none());
    }

    #[test]
    fn the_engines_own_choice_isnt_marked() {
        assert!(mark_of(&judged(0, -400, "Ee2n Ee3n Ee4n Ee5e")).is_none());
        assert!(mark_of(&judged(0, -400, "Ee3n Ee2n Ee5e Ee4n")).is_none(), "in another order");
        // Other steps to the same position are the same move (672433's 25g,
        // two rabbits each going to the other's square, as here the elephant
        // reaching f5 by f4).
        let s = judged(0, -400, "Ee2n Ee3n Ee4e Ef4n");
        assert!(mark_of(&s).is_none(), "the same position");
        let line = s.tree.main_line();
        assert!(s.sweep_entries()[2].next_is_choice);
        assert!(s.has_child_move(line[2], s.shown_eval(line[2]).unwrap().pv.first()));
        assert!(mark_of(&judged(0, -400, "Ee2n Ee3n Ee4e Ef4e")).is_some(), "a different square");
    }

    #[test]
    fn a_glyph_of_the_users_replaces_the_mark() {
        let mut s = judged(0, -400, "Md2n");
        s.toggle_glyph(s.tree.main_line()[3], Glyph::GOOD).unwrap();
        assert!(mark_of(&s).is_none());
    }

    #[test]
    fn annotating_adds_the_glyph_and_the_engines_line() {
        let mut s = judged(0, -400, "Md2n");
        s.annotate_game().unwrap();
        let tree = s.view().tree;
        let played = &tree[2];
        assert_eq!(played.glyphs, ["??"]);
        assert!(played.mark.is_none());
        let line = s.tree.main_line();
        let alt = tree.iter().find(|m| m.parent == line[2] && m.id != line[3]).unwrap();
        assert_eq!(alt.notation, "Md2n");
        assert_eq!(alt.intro.as_deref(), Some("E +0.00"));
        assert_eq!(s.tree.main_line(), line, "the main line stays");
        assert!(s.annotate_game().is_err(), "nothing left to mark");
    }

    #[test]
    fn a_line_added_from_the_engines_pv_keeps_its_eval_on_its_first_move() {
        let mut s = judged(0, -400, "Md2n");
        let line = s.tree.main_line();
        let pv = |turns: &[&str]| -> Vec<PvTurn> {
            turns.iter().map(|t| PvTurn { label: "".into(), notation: t.to_string(), steps: None }).collect()
        };
        let searched = AnalysisLine {
            eval: Some(Eval::CentiRabbits { value: 25, chance: Some(530) }),
            pv: pv(&["Md2n", "ee7s", "Ee2n"]),
            ..s.evals[s.source_of("e").as_ref()][&line[2]].clone()
        };
        s.set_engine_author("e", "E 1".into());
        s.store_analysis(s.generation(), "e", &searched);
        s.take_unsaved_evals();
        s.add_line(line[2], &strings(&["Md2n", "ee7s"])).unwrap();
        let first = s.tree[line[2]].children()[1];
        let carried = s.evals[s.source_of("e").as_ref()][&first].clone();
        assert_eq!(carried.eval, searched.eval);
        assert_eq!(carried.pv, pv(&["ee7s", "Ee2n"]));
        assert_eq!(carried.time_ms, searched.time_ms);
        let shown = s.view().tree.into_iter().find(|m| m.id == first).unwrap();
        assert_eq!(shown.eval, searched.eval, "shown in the move list");
        let second = s.tree[first].children()[0];
        assert!(!s.evals[s.source_of("e").as_ref()].contains_key(&second), "only the first move");
        assert_eq!(s.take_unsaved_evals().len(), 1, "saved with the game's evals");

        // A search of the move itself with more time stays.
        let longer = AnalysisLine { node: first, time_ms: Some(5000), ..carried.clone() };
        s.store_analysis(s.generation(), "e", &longer);
        s.add_line(line[2], &strings(&["Md2n"])).unwrap();
        assert_eq!(s.evals[s.source_of("e").as_ref()][&first].time_ms, Some(5000));

        // A move other than the engine's gets nothing.
        s.add_line(line[2], &strings(&["Cc2n"])).unwrap();
        let other = s.tree[line[2]].children()[2];
        assert!(!s.evals[s.source_of("e").as_ref()].contains_key(&other));
    }

    #[test]
    fn a_proven_win_carried_to_the_winners_move_is_a_turn_nearer() {
        let mut s = judged(0, -400, "Md2n");
        let line = s.tree.main_line();
        let win = AnalysisLine {
            eval: Some(Eval::Decided { winner: Color::Gold, turns: Some(3) }),
            ..s.evals[s.source_of("e").as_ref()][&line[2]].clone()
        };
        s.store_analysis(s.generation(), "e", &win);
        s.add_line(line[2], &strings(&["Md2n"])).unwrap();
        let first = s.tree[line[2]].children()[1];
        assert_eq!(
            s.evals[s.source_of("e").as_ref()][&first].eval,
            Some(Eval::Decided { winner: Color::Gold, turns: Some(2) })
        );
    }

    #[test]
    fn annotating_gives_the_engines_line_its_eval() {
        let mut s = judged(0, -400, "Md2n");
        s.annotate_game().unwrap();
        let line = s.tree.main_line();
        let alt = s.tree[line[2]].children()[1];
        assert_eq!(
            s.evals[s.source_of("e").as_ref()][&alt].eval,
            Some(Eval::CentiRabbits { value: 0, chance: None })
        );
    }

    #[test]
    fn evals_and_win_chances_go_in_the_record_only_when_asked() {
        let mut s = judged(35, -120, "Md2n");
        let line = s.tree.main_line();
        let with = |node, eval| AnalysisLine {
            node,
            eval: Some(eval),
            ..s.evals[s.source_of("e").as_ref()][&line[3]].clone()
        };
        let chance = with(line[3], Eval::CentiRabbits { value: -120, chance: Some(377) });
        let proven = with(line[4], Eval::Decided { winner: Color::Silver, turns: Some(3) });
        s.store_analysis(s.generation(), "e", &chance);
        s.store_analysis(s.generation(), "e", &proven);
        assert!(!s.export(false).contains("[%"));
        let lines_of = |record: &str, n: NodeId| {
            let label = s.tree.label_of(n).unwrap();
            let line = record.lines().find(|l| l.starts_with(&format!("{label} "))).unwrap();
            line[line.find('{').unwrap_or(line.len())..].to_string()
        };
        let both = s.export_record(false, true, true);
        assert_eq!(lines_of(&both, line[2]), "{[%eval 0.35]}", "no chance given: no %win");
        assert_eq!(lines_of(&both, line[3]), "{[%eval -1.20] [%win 37.7]}");
        assert_eq!(lines_of(&both, line[4]), "{[%eval #-3] [%win 0.0]}");
        assert_eq!(lines_of(&both, line[5]), "", "not analysed");
        let evals = s.export_record(false, true, false);
        assert_eq!(lines_of(&evals, line[3]), "{[%eval -1.20]}");
        let chances = s.export_record(false, false, true);
        assert_eq!(lines_of(&chances, line[2]), "");
        assert_eq!(lines_of(&chances, line[3]), "{[%win 37.7]}");
        assert!(!s.export_record(true, true, true).contains("[%"), "a plain record has no comments");
        assert!(s.tree[line[3]].annotation().comment.is_none(), "the game itself is unchanged");
    }

    #[test]
    fn evals_already_in_the_comments_go_out_only_when_asked() {
        // A record exported with evals and loaded back has them in its
        // comments; unticked, the export leaves them out.
        let mut s = judged(35, -120, "Md2n");
        let line = s.tree.main_line();
        let stored = "Sharp. [%eval 9.99] [%win 99.0] [%emt 0:00:05]";
        for n in [line[3], line[5]] {
            s.tree.annotation_mut(n).unwrap().comment = Some(stored.into());
        }
        let comment = |record: &str, n: NodeId| {
            let label = s.tree.label_of(n).unwrap();
            let line = record.lines().find(|l| l.starts_with(&format!("{label} "))).unwrap();
            line[line.find('{').unwrap_or(line.len())..].to_string()
        };
        let neither = s.export_record(false, false, false);
        assert!(!neither.contains("%eval") && !neither.contains("%win"), "{neither}");
        assert_eq!(comment(&neither, line[3]), "{Sharp. [%emt 0:00:05]}");
        assert_eq!(s.export(false), neither);
        let evals = s.export_record(false, true, false);
        assert_eq!(
            comment(&evals, line[3]),
            "{Sharp. [%eval -1.20] [%emt 0:00:05]}",
            "the engine's replaces it"
        );
        assert_eq!(
            comment(&evals, line[5]),
            "{Sharp. [%eval 9.99] [%emt 0:00:05]}",
            "kept where the engine has none"
        );
        let chances = s.export_record(false, false, true);
        assert_eq!(comment(&chances, line[5]), "{Sharp. [%win 99.0] [%emt 0:00:05]}");
        let v = s.view();
        assert!(v.record_evals && v.record_chances, "the comments' commands are offered");
        assert_eq!(s.tree[line[3]].annotation().comment.as_deref(), Some(stored), "the game is unchanged");
    }

    #[test]
    fn the_record_offers_what_analysis_found() {
        let s = sample_to_sweep();
        assert!(!s.view().record_evals && !s.view().record_chances);
        let s = judged(35, -120, "Md2n");
        assert!(s.view().record_evals && !s.view().record_chances, "no chances from this engine");
    }

    #[test]
    fn analysis_goes_on_after_a_resignation_but_not_a_goal() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        analysing(&mut s);
        s.finish(GameResult { winner: Color::Silver, reason: WinReason::Resignation }, None);
        let t = s.analysis_target().expect("the position is still open");
        assert_eq!(t.game.result(), None);
        // A result on the board ends the search. (Set directly: the sample
        // has no goal.)
        s.load(SAMPLE).unwrap();
        s.finish(GameResult { winner: Color::Gold, reason: WinReason::Goal }, None);
        assert!(s.analysis_target().is_none());
        s.goto(9).unwrap();
        assert!(s.analysis_target().is_some());
    }

    #[test]
    fn engine_output_is_kept_numbered_until_the_game_is_replaced() {
        let line = |side: Color, text: &str| crate::dto::EngineOutput {
            seq: 0,
            side,
            kind: crate::dto::EngineOutputKind::Log,
            text: text.into(),
            depth: None,
            score: None,
            chance: None,
            decided: None,
            turns: None,
            pv: None,
        };
        let mut s = test_session();
        assert_eq!(s.record_engine_output(line(Color::Gold, "a")).seq, 1);
        s.record_engine_output(line(Color::Silver, "b"));
        for i in 0..OUTPUT_KEPT {
            s.record_engine_output(line(Color::Gold, &i.to_string()));
        }
        let kept = s.engine_output();
        assert_eq!(kept.len(), OUTPUT_KEPT + 1, "gold's oldest dropped");
        assert_eq!((kept[0].text.as_str(), kept[0].seq), ("b", 2));
        assert!(kept.windows(2).all(|w| w[0].seq < w[1].seq));
        s.new_game();
        assert!(s.engine_output().is_empty());
        assert_eq!(
            s.record_engine_output(line(Color::Gold, "c")).seq,
            OUTPUT_KEPT as u64 + 3,
            "numbers go on"
        );
    }

    #[test]
    fn a_game_with_no_moves_is_analysed_in_position_mode() {
        let mut s = test_session();
        let minute = Some(Duration::from_secs(60));
        s.set_analysis_mode(AnalysisMode::Game, minute, true);
        analysing(&mut s);
        let v = s.view();
        assert_eq!(v.analysis_mode, AnalysisMode::Position, "nothing to run over");
        assert!(v.sweep.is_none() && v.analysis_engine.is_some(), "the engine stays on the position");
        // A board starting with the remembered mode after its engine did
        // (an analysis board) stays on the position too.
        s.set_analysis_mode(AnalysisMode::Game, minute, false);
        s.set_analysis_mode(AnalysisMode::Game, minute, false);
        assert_eq!(s.view().analysis_mode, AnalysisMode::Position);
        assert!(s.view().analysis_engine.is_some());
        // Asked for, a run goes over the one position.
        s.set_analysis_mode(AnalysisMode::Game, minute, true);
        assert!(s.view().sweep.is_some());
        // A game in progress is run over from its start.
        let mut s = test_session();
        s.set_analysis_mode(AnalysisMode::Game, minute, true);
        s.start_match([remote("a"), remote("b")], [None, None], false);
        analysing(&mut s);
        assert!(s.view().sweep.is_some_and(|v| v.live));
    }

    #[test]
    fn game_mode_runs_over_the_game_and_stops_when_there_is_nothing_to_do() {
        let mut s = sample_to_sweep();
        s.set_analysis(None).unwrap();
        let minute = Some(Duration::from_secs(60));
        s.set_analysis_mode(AnalysisMode::Game, minute, true);
        assert!(s.view().sweep.is_none(), "nothing runs");
        analysing(&mut s);
        let v = s.view();
        assert_eq!(v.analysis_mode, AnalysisMode::Game);
        assert_eq!(v.sweep.unwrap().remaining_ms, Some(60_000), "starting runs over the game");
        // Switching moves the engine to the shown position and back.
        s.set_analysis_mode(AnalysisMode::Position, minute, true);
        assert!(s.view().sweep.is_none() && s.analysis_target().unwrap().time.is_none());
        s.set_analysis_mode(AnalysisMode::Game, minute, true);
        assert!(s.view().sweep.is_some());
        // A new game gets a run of its own.
        s.load(SAMPLE).unwrap();
        assert!(s.view().sweep.is_some() && s.view().analysis_engine.is_some());
        // Every position searched long enough: nothing to do, so the
        // engine stops at once.
        let line = s.tree.main_line();
        for &node in &line {
            let l = AnalysisLine {
                node,
                depth: Some("9".into()),
                eval: Some(Eval::CentiRabbits { value: 0, chance: None }),
                pv: vec![],
                nodes: None,
                time_ms: Some(600_000),
                runner_up_lead: None,
            };
            s.store_analysis(s.generation(), "e", &l);
        }
        s.set_analysis(None).unwrap();
        analysing(&mut s);
        let v = s.view();
        assert!(v.analysis_engine.is_none() && v.analysis_open);
        assert_eq!(v.run_end, Some(RunEnd::Settled));
    }

    #[test]
    fn analysis_stays_open_without_an_engine() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        let line = |s: &Session| AnalysisLine {
            node: s.cursor_node(),
            depth: Some("7".into()),
            eval: None,
            pv: Vec::new(),
            nodes: None,
            time_ms: None,
            runner_up_lead: None,
        };
        assert!(!s.view().analysis_open);
        s.set_analysis_open(true).unwrap();
        let v = s.view();
        assert!(v.analysis_open && v.analysis_engine.is_none(), "open with nothing running");
        analysing(&mut s);
        s.set_engine_author("e", "E 1".into());
        s.store_analysis(s.generation(), "e", &line(&s));
        // Stop keeps it open, on what was found.
        s.set_analysis(None).unwrap();
        let v = s.view();
        assert!(v.analysis_open && v.analysis_engine.is_none());
        assert_eq!(v.stored_analysis.and_then(|l| l.depth).as_deref(), Some("7"));
        let sources = &v.analysis_sources;
        assert_eq!(sources.len(), 1);
        assert_eq!(
            (sources[0].source.as_str(), sources[0].lines, sources[0].engines.clone()),
            ("E 1", 1, vec!["e".to_string()])
        );
        // Kept across games.
        s.load(SAMPLE).unwrap();
        assert!(s.view().analysis_open);
        // Closing stops the engine.
        analysing(&mut s);
        s.set_analysis_open(false).unwrap();
        let v = s.view();
        assert!(!v.analysis_open && v.analysis_engine.is_none());
    }

    #[test]
    fn the_shown_source_falls_back_from_the_chosen_one_to_the_last_engine() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        let g = s.generation();
        let at = |s: &Session, depth: &str| AnalysisLine {
            node: s.cursor_node(),
            depth: Some(depth.into()),
            eval: None,
            pv: Vec::new(),
            nodes: None,
            time_ms: None,
            runner_up_lead: None,
        };
        // A running engine's lines wait under its id until its author is
        // known, then move there and can be saved.
        analysing(&mut s);
        s.store_analysis(g, "e", &at(&s, "4"));
        assert!(s.take_unsaved_evals().is_empty());
        assert_eq!(s.view().shown_source, None, "no author yet");
        s.set_engine_author("e", "E 1".into());
        assert_eq!(s.view().shown_source.as_deref(), Some("E 1"));
        assert_eq!(s.take_unsaved_evals().iter().map(|(a, _, _)| a.as_str()).collect::<Vec<_>>(), ["E 1"]);
        s.set_analysis(None).unwrap();
        assert_eq!(s.view().shown_source.as_deref(), Some("E 1"), "chosen by running it");
        // Another source with more lines; the chosen one still shows.
        s.set_engine_author("f", "F 2".into());
        s.store_analysis(g, "f", &at(&s, "6"));
        s.goto(2).unwrap();
        s.store_analysis(g, "f", &at(&s, "6"));
        assert_eq!(s.view().shown_source.as_deref(), Some("E 1"));
        // A chosen source without lines here falls back to the engine used
        // last, with lines or not (opening analysis runs it); one that has
        // never started names no source.
        s.set_preferred_source(Some("Gone 3".into()), Some("e".into()));
        assert_eq!(s.view().shown_source.as_deref(), Some("E 1"));
        s.set_preferred_source(Some("Gone 3".into()), Some("g".into()));
        assert_eq!(s.view().shown_source, None);
        // Kept across games.
        s.set_preferred_source(Some("E 1".into()), Some("f".into()));
        s.load(SAMPLE).unwrap();
        assert_eq!(s.view().shown_source.as_deref(), Some("F 2"), "no lines yet");
        s.store_analysis(s.generation(), "e", &at(&s, "2"));
        assert_eq!(s.view().shown_source.as_deref(), Some("E 1"));
    }

    #[test]
    fn stored_analysis_keeps_the_deepest_line() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        let node = s.cursor_node();
        let line = |depth: &str| AnalysisLine {
            node,
            depth: Some(depth.into()),
            eval: None,
            pv: Vec::new(),
            nodes: None,
            time_ms: None,
            runner_up_lead: None,
        };
        let g = s.generation();
        s.set_engine_author("e", "E".into());
        s.set_preferred_source(None, Some("e".into()));
        s.store_analysis(g, "e", &line("8"));
        s.store_analysis(g, "e", &line("12"));
        s.store_analysis(g, "e", &line("9+"));
        assert_eq!(s.stored_analysis(g, "e", node).unwrap().depth.as_deref(), Some("12"));
        s.store_analysis(g, "e", &line("12+"));
        assert_eq!(s.view().stored_analysis.unwrap().depth.as_deref(), Some("12+"));
        s.store_analysis(g + 1, "e", &line("30"));
        assert_eq!(s.stored_analysis(g, "e", node).unwrap().depth.as_deref(), Some("12+"), "old game");
        s.goto(3).unwrap();
        let earlier = s.cursor_node();
        s.delete_from(s.line[4]).unwrap();
        assert!(s.stored_analysis(g, "e", node).is_none(), "dropped with its node");
        s.load(SAMPLE).unwrap();
        assert!(s.stored_analysis(s.generation(), "e", earlier).is_none(), "cleared with a new game");
        // Each engine has its own, and they stay when another is used.
        analysing(&mut s);
        s.store_analysis(s.generation(), "e", &AnalysisLine { node: s.cursor_node(), ..line("5") });
        s.set_analysis(None).unwrap();
        assert!(s.view().stored_analysis.is_some(), "still shown after turning it off");
        let other = AnalysisEngine { id: "f".into(), name: "F".into(), options: vec![] };
        s.set_analysis(Some(other)).unwrap();
        assert!(s.view().stored_analysis.is_none(), "the other engine has none");
        s.store_analysis(s.generation(), "f", &AnalysisLine { node: s.cursor_node(), ..line("3") });
        assert_eq!(s.view().stored_analysis.unwrap().depth.as_deref(), Some("3"), "not compared with e's 5");
        analysing(&mut s);
        assert_eq!(s.view().stored_analysis.unwrap().depth.as_deref(), Some("5"), "back to e's");
        assert_eq!(depth_key(None), (-1.0, false));
        assert!(depth_key(Some("12.4+")) > depth_key(Some("12")));
    }

    #[test]
    fn add_line_adds_and_shows_a_variation() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        s.goto(2).unwrap();
        let from = s.cursor_node();
        let anim = s.add_line(from, &strings(&["Ee2n", "ee7s", "Ee3n"])).unwrap();
        assert_eq!(anim.len(), 3, "the moves from the shown node animate");
        let v = s.view();
        assert_eq!((v.ply, v.moves[2].notation.as_str()), (5, "Ee2n"));
        assert_eq!(s.tree[from].children().len(), 2);
        // The game's own moves are reused, and an illegal move adds nothing.
        let nodes = s.tree.len();
        s.add_line(from, &strings(&["Ee2n Ee3n Ee4n Ee5e", "hh7s hh6s hh5w"])).unwrap();
        assert_eq!(s.tree.len(), nodes);
        assert_eq!(s.view().moves_after_cursor, 6, "on the game's line");
        let err = s.add_line(from, &strings(&["Ee2n", "Ra1n"])).unwrap_err();
        assert!(err.message.starts_with("Ra1n"), "{}", err.message);
        assert_eq!(s.tree.len(), nodes);
        assert!(s.add_line(from, &[]).is_err());
        // From a node other than the shown one: no animation.
        s.goto(0).unwrap();
        assert!(s.add_line(from, &strings(&["Ee2n", "ee7s"])).unwrap().is_empty());
        assert_eq!(s.view().ply, 4);
    }

    #[test]
    fn add_line_in_a_match_is_a_plan() {
        let mut s = human_vs_engine_started();
        let live = s.matchup.as_ref().unwrap().live;
        s.add_line(live, &strings(&["Ee2n", "ee7s"])).unwrap();
        assert_eq!(s.matchup.as_ref().unwrap().live, live, "nothing played");
        assert_eq!(s.engine_turn(), None, "still the human's turn");
        assert_eq!(s.view().ply, 4);
        let mut s = test_session();
        s.start_match([Player::Human, engine("bot")], [None, None], false);
        assert!(s.add_line(GameTree::ROOT, &[setup_text(Color::Gold)]).is_err(), "setups aren't planned");
    }

    #[test]
    fn preview_line_shows_the_position_after_it() {
        let mut s = test_session();
        s.load(SAMPLE).unwrap();
        s.goto(2).unwrap();
        let from = s.cursor_node();
        let p = s.preview_line(from, &strings(&["Ee2n Ee3n", "ee7s"])).unwrap();
        let at = |q: &str| p.pieces.iter().find(|x| x.square == sq(q)).map(|x| x.piece);
        assert!(at("e4").is_some() && at("e2").is_none() && at("e6").is_some());
        assert_eq!(p.side_to_move, Color::Gold);
        assert!(s.preview_line(from, &strings(&["Ra1n"])).is_err());
        assert_eq!(s.view().ply, 2, "nothing changes");
    }
}
