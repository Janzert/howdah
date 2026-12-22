//! View types sent to the frontend. TypeScript definitions are generated from
//! these with ts-rs (`npm run bindings`); don't hand-edit `src/lib/bindings`.

use howdah_arimaa::{Color, GameResult, NodeId, Piece, PieceKind, Square, StepKind};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Stable identity for a piece across plies, so the UI can animate it.
pub type PieceId = u16;

/// Identifies one of the backend's sessions (a game shown in a window).
/// Every session command takes one, and session events carry it as a
/// `session` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionId(pub u32);

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// The sessions open now, sent as `sessions://changed` whenever one opens,
/// closes, or moves between a window and the lobby. Each is a board: a
/// game window's, or one docked as a panel in the lobby (`docked`).
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct SessionsChanged {
    pub sessions: Vec<SessionId>,
    pub docked: Vec<SessionId>,
}

/// Asks the lobby to show docked board `board`, sent as `sessions://show`
/// (a game window's Next game going to it). Named `board`, not `session`,
/// so every window's `on` passes it.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct ShowBoard {
    pub board: SessionId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PieceView {
    pub id: PieceId,
    pub piece: Piece,
    pub square: Square,
    pub frozen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PositionView {
    pub side_to_move: Color,
    pub pieces: Vec<PieceView>,
    /// AEI short format, handy for debugging and engine hand-off.
    pub short: String,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MoveView {
    /// Ply after this move; `goto_ply(ply)` shows the position it produced.
    pub ply: usize,
    /// Move number label, e.g. `2g`.
    pub label: String,
    pub notation: String,
}

/// One move of the game tree, as the move list shows it. `SessionView.tree`
/// lists them in display order: each main move, then the variations that
/// replace it (and continuations after a line's last move), nested.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MoveNodeView {
    pub id: NodeId,
    pub parent: NodeId,
    /// Ply after this move.
    pub ply: usize,
    /// Nesting: 0 on the main line, one more per level of variation.
    pub depth: usize,
    /// The first move of a variation.
    pub starts_variation: bool,
    /// How many variations end with this move (nested ones can end
    /// together).
    pub closes: u32,
    /// Move number label, e.g. `2g`.
    pub label: String,
    pub notation: String,
    /// How long the move took (its `%emt`), if known.
    #[ts(type = "number | null")]
    pub elapsed_ms: Option<u64>,
    /// Time from the start of the game to the end of this move: the move
    /// times on its line added up, if every one is known.
    #[ts(type = "number | null")]
    pub game_time_ms: Option<u64>,
    /// Annotation glyphs as written (`!?`, `$14`).
    pub glyphs: Vec<String>,
    pub comment: Option<String>,
    /// Introduction to the variation this move starts.
    pub intro: Option<String>,
    /// On the line being shown.
    pub on_line: bool,
    /// How the game ended at this move, if it did.
    pub result: Option<GameResult>,
    /// The first move of a variation with more moves after it, which can
    /// be folded.
    pub collapsible: bool,
    /// While folded, how many moves of the variation are hidden after this
    /// one (0 when it's open).
    pub folded: u32,
    /// What analysis made of the position after this move, if it looked.
    pub eval: Option<Eval>,
    /// Analysis's judgment of this move, unless the move has a glyph.
    pub mark: Option<MoveMark>,
}

/// A source of engine lines in the game: an engine's `id name` and `id
/// version`, as the database keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnalysisSourceView {
    pub source: String,
    /// How many of the game's positions it has a line for.
    pub lines: u32,
    /// The engines (ids in the engine list) known to write as this
    /// source; installed or not.
    pub engines: Vec<String>,
}

/// The line the analysis engine keeps for the position before the shown
/// move, beside that move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PriorAnalysis {
    /// The shown move's label, e.g. `12g`.
    pub label: String,
    /// The engine's line from the position before it, if it has looked.
    pub line: Option<AnalysisLine>,
    /// Whether the move played is the line's first move.
    pub agrees: bool,
}

/// A move analysis found lost ground, or turned out better than the
/// engine's own choice, from the evals before and after it. It isn't part
/// of the game until it's added (`annotate_game`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MoveMark {
    /// `?!`, `?` or `??` for a move that lost ground; `!?`, `!` or `!!`
    /// for one better than the engine's choice.
    pub glyph: String,
    /// The engine's choice instead, in notation.
    pub best: Option<String>,
    /// Whether more search could well change it.
    pub provisional: bool,
    /// The engine's eval of the position before the move.
    pub eval: Option<Eval>,
    /// The start of the engine's line from the position before the move,
    /// to show as a preview under it. Empty when the game already has its
    /// first move there, and for a move better than the engine's choice.
    pub line: Vec<PvTurn>,
}

/// A piece on a square.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PieceAt {
    pub piece: Piece,
    pub square: Square,
}

/// One step of the move that produced the shown position.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LastStepView {
    /// The piece that stepped; an enemy of the mover when pushed or pulled.
    pub piece: Piece,
    pub from: Square,
    pub to: Square,
    /// A piece captured on a trap as a result of this step.
    pub captured: Option<PieceAt>,
}

/// The move that produced the shown position, for the last-move display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LastMoveView {
    pub color: Color,
    pub steps: Vec<LastStepView>,
}

/// Pieces of each color captured so far, strongest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CapturedView {
    pub gold: Vec<PieceKind>,
    pub silver: Vec<PieceKind>,
}

/// A move for the board to animate, with the pieces after it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QueuedMove {
    pub pieces: Vec<PieceView>,
    pub animation: Vec<AnimStep>,
}

/// What the board needs to replay the move that produced the shown position.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MoveReplay {
    /// Pieces before the move.
    pub before: Vec<PieceView>,
    pub animation: Vec<AnimStep>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Phase {
    /// The side to move is arranging its setup.
    Setup,
    Play,
    /// The game has a result; no more moves at the end of the record.
    Over,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TurnStepView {
    pub notation: String,
    pub kind: StepKind,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TurnView {
    pub steps: Vec<TurnStepView>,
    pub steps_left: usize,
    /// Square a pushing piece must step into, if a push is under way.
    pub push_pending: Option<Square>,
    /// Why the turn can't be committed yet, or `None` if it can.
    pub commit_blocker: Option<String>,
}

/// A takeback request in a game on a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TakebackView {
    /// The side asking.
    pub by: Color,
    /// Whether the server shows the request (the user's has reached it).
    pub shown: bool,
    /// The user's answer to the opponent's request, while it's on its way.
    pub answer: Option<bool>,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionView {
    /// The puzzle being solved, if the game is one.
    pub puzzle: Option<PuzzleView>,
    /// Learning from a side's mistakes, while that's open.
    pub retro: Option<RetroView>,
    /// How many mistakes gold and silver could learn from by the shown
    /// analysis; 0 where that isn't offered.
    pub mistakes: [u32; 2],
    /// The line being shown, one entry per move.
    pub moves: Vec<MoveView>,
    /// Every move of the game tree, in display order.
    pub tree: Vec<MoveNodeView>,
    /// The comment on the whole game (before the first move).
    pub game_comment: Option<String>,
    /// A set position from move 2, written as the setups that would place
    /// it, for the move list. They aren't moves of the game.
    pub start_setups: Vec<StartSetupView>,
    /// The node being shown (the root before any move).
    pub cursor: NodeId,
    /// In a match, the live node: the end of the game being played.
    pub live: Option<NodeId>,
    /// In a game with a remote side, the user's move sent to the server
    /// and not yet played there (a child of `live`).
    pub sent: Option<NodeId>,
    /// In a match still going on, the label of the move being played at
    /// the live node (`12s`), for its row in the move list; none while a
    /// move of the user's is on its way (`sent` shows it).
    pub live_label: Option<String>,
    /// In a game with a remote side, an open takeback request.
    pub takeback: Option<TakebackView>,
    /// Why the user can't ask for a takeback now, or `None` if they can (a
    /// game they play on a server, with a move of theirs to take back).
    pub takeback_blocker: Option<String>,
    /// Ply being shown (0 = empty board, `moves.len()` = latest).
    pub ply: usize,
    pub phase: Phase,
    /// Position at `ply`, including any in-progress turn or setup draft.
    pub position: PositionView,
    /// Present while a turn is being entered.
    pub turn: Option<TurnView>,
    /// The move that produced the position at `ply`, unless it was a setup.
    pub last_move: Option<LastMoveView>,
    /// Pieces captured up to `ply`, including in the turn being entered.
    pub captured: CapturedView,
    /// Moves after `ply` on the line being shown.
    pub moves_after_cursor: usize,
    pub result: Option<GameResult>,
    pub end_marker: Option<String>,
    /// Why the game ended, when it wasn't on the board (illegal engine move,
    /// engine crash, ...).
    pub end_detail: Option<String>,
    /// Present during a match (a game with an engine or a clock).
    pub players: Option<PlayersView>,
    /// The players' names from the record's `Gold` and `Silver` tags (a
    /// loaded game's players), for when there's no match.
    pub tag_names: [Option<String>; 2],
    /// The players' ratings from the `GoldRating` and `SilverRating` tags.
    pub tag_ratings: [Option<String>; 2],
    /// What the record's tags say about the game, for the line above the
    /// move list.
    pub game_info: GameInfoView,
    /// The match's live clock.
    pub clock: Option<ClockView>,
    /// The clocks the player bars show: the live clock while the match
    /// goes on or at its live position, otherwise the clocks after the
    /// shown move, worked out from the move times (`ClockView.past`).
    pub shown_clock: Option<ClockView>,
    /// Move times show fractions of a second under 10 s, as the clocks
    /// do (`SideClockView.fractional`): a side's move time is under 10 s,
    /// and the game isn't arimaa.com's.
    pub fractional_times: bool,
    /// The side whose engine is thinking.
    pub thinking: Option<Color>,
    /// Whether board input is accepted now: any time outside a match; in a
    /// match, moves anywhere (as plans) but setups only on a human's turn.
    pub can_input: bool,
    /// Whether committing now plays a move in the match (a human's turn at
    /// the live position), rather than adding a variation.
    pub plays_live: bool,
    /// The plan move Enter would play (`3g Ee2n …`), when the cursor is in
    /// a plan for the user's move.
    pub plan_move: Option<String>,
    /// In a match, the latest move played (`3s ed7s …`), if any.
    pub live_move: Option<String>,
    /// Whether Undo step (Backspace) has something to undo: a step, the
    /// move into the shown position, or a takeback.
    pub can_undo: bool,
    /// Whether the side to move can pass (analysis only).
    pub can_pass: bool,
    /// Whether played moves can be taken back now (a match with takebacks,
    /// shown at the live position).
    pub can_take_back: bool,
    /// In a match, the ply of the live position if it's on the line being
    /// shown.
    pub live_ply: Option<usize>,
    /// The engine analysing the shown position, while one runs.
    pub analysis_engine: Option<String>,
    /// Whether analysis is open (its panel, the eval bar and the graph),
    /// with an engine running or not.
    pub analysis_open: bool,
    /// The sources with lines in this game, for the analysis panel's
    /// picker.
    pub analysis_sources: Vec<AnalysisSourceView>,
    /// What Start runs: a run over the game, or the shown position.
    pub analysis_mode: AnalysisMode,
    /// Why the last run over the game stopped its engine by itself, until
    /// an engine starts again or the game changes.
    pub run_end: Option<RunEnd>,
    /// The source (an engine's author, `id name` and `id version`) whose
    /// lines are shown: the running engine's, else the one chosen last.
    pub shown_source: Option<String>,
    /// The game's id in the game database, when it was opened from there
    /// or saved there.
    #[ts(type = "number | null")]
    pub db_id: Option<i64>,
    /// The analysis engine's options for this session (over its saved ones).
    pub analysis_options: Vec<EngineOption>,
    /// Whether analysis may be turned on (not while the user plays an
    /// online game).
    pub analysis_allowed: bool,
    /// Whether the record can carry evals (`[%eval]`) and gold's win
    /// chances (`[%win]`): the shown engine has some, or the game's
    /// comments do. The Record dialog offers each only then.
    pub record_evals: bool,
    pub record_chances: bool,
    /// In a server's game, the side to move when its every move would be a
    /// third repetition: it can't move, but the server may not end the
    /// game (Howdah doesn't, there; the side's clock runs out instead).
    pub stuck: Option<Color>,
    /// What analysis found at the shown node earlier, if anything, so the
    /// eval shows at once while the new search starts.
    pub stored_analysis: Option<AnalysisLine>,
    /// What analysis found at the position before the shown move: what the
    /// engine would have played there instead. None at the start and for
    /// setups.
    pub prior_analysis: Option<PriorAnalysis>,
    /// How far a run of analysis over the whole game has got.
    pub sweep: Option<SweepView>,
    /// The engine test game shown, when the session shows one.
    pub test_game: Option<TestGameTag>,
}

/// A run of analysis over the main line, under way (`sweep.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SweepView {
    pub phase: SweepPhase,
    /// Positions the quick pass has looked at.
    pub done: usize,
    /// Positions in the run.
    pub total: usize,
    /// Positions queued for more search.
    pub queued: usize,
    /// Time left in the budget; `None` in a run until stopped, and while
    /// the game it follows is in progress.
    #[ts(type = "number | null")]
    pub remaining_ms: Option<u64>,
    /// The budget, while the game it follows is in progress: it starts
    /// when the game ends.
    #[ts(type = "number | null")]
    pub after_game_ms: Option<u64>,
    /// Time searched so far.
    #[ts(type = "number")]
    pub spent_ms: u64,
    /// Every move is settled: more time now changes little (a run until
    /// stopped goes on deepening them all).
    pub settled: bool,
    /// Whether it follows a game in progress.
    pub live: bool,
}

/// What analysis searches while an engine runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AnalysisMode {
    /// A run over the main line, within the budget.
    Game,
    /// The shown position, until the board moves on.
    #[default]
    Position,
}

/// Why a run over the game stopped its engine by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RunEnd {
    /// It spent its budget, or settled every move.
    Done,
    /// It found nothing to do in its budget: the game was analysed
    /// already, so the engine didn't start.
    Settled,
}

/// Where a run over the game is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SweepPhase {
    /// A short search of every position.
    Quick,
    /// More search where the evals or marks are unsettled.
    Refining,
    /// A game in progress with nothing queued: the live position.
    Following,
}

/// Centi-rabbits giving gold about 73% of the eval bar: its share is
/// 1 / (1 + e^(−value / scale)), a logistic (`goldShare` in `analysis.ts`).
/// A win chance from an engine goes on the bar as it is, so a chance and a
/// score correspond on this scale.
pub const EVAL_BAR_SCALE: f64 = 300.0;

/// An evaluation from gold's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum Eval {
    /// Centi-rabbits: a rabbit up in the opening is about +100. `chance` is
    /// gold's chance of winning in tenths of a percent, when the engine
    /// gave one (`info winrate`).
    CentiRabbits { value: i32, chance: Option<u16> },
    /// A proven win. `turns` counts the winner's turns to it, its next
    /// one as 1, when the engine gave it (`info proven win 2`).
    Decided { winner: Color, turns: Option<u32> },
}

/// One turn of an engine's principal variation, checked to be legal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PvTurn {
    /// Move number label, e.g. `12s`.
    pub label: String,
    /// In normal form, with capture tokens.
    pub notation: String,
    /// The steps, for drawing (`None` for a setup).
    pub steps: Option<LastMoveView>,
}

/// What an engine has found about one node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnalysisLine {
    /// The node analysed: the line starts from its position.
    pub node: NodeId,
    /// As the engine writes it, e.g. `12+`.
    pub depth: Option<String>,
    pub eval: Option<Eval>,
    pub pv: Vec<PvTurn>,
    #[ts(type = "number | null")]
    pub nodes: Option<u64>,
    #[ts(type = "number | null")]
    pub time_ms: Option<u64>,
    /// How many playouts the line's first turn led the next best turn by,
    /// for an engine that says (Clew with `runner_up`): how near the
    /// search was to changing its mind.
    #[ts(type = "number | null")]
    pub runner_up_lead: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AnalysisState {
    /// Analysis is off.
    Off,
    /// The engine is starting.
    Starting,
    Searching,
    /// The engine stopped by itself (a proven result, a single move, a setup).
    Finished,
    /// The shown position has a result on the board; nothing to search.
    Idle,
    /// The engine failed; analysis was turned off. `detail` says why.
    Failed,
}

/// Payload of the `analysis://update` event: a snapshot of the analysis,
/// sent at most every 100 ms while the engine reports.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnalysisView {
    pub state: AnalysisState,
    /// The engine's configured name.
    pub engine: Option<String>,
    /// The node being analysed.
    pub node: Option<NodeId>,
    /// The move being searched for, e.g. `12s`.
    pub label: Option<String>,
    /// The best line known for `node`: this search's, or a deeper one
    /// stored from an earlier visit.
    pub line: Option<AnalysisLine>,
    /// `line` is from an earlier visit; this search hasn't reached its depth.
    pub stored: bool,
    /// Engine output since the previous update.
    pub log: Vec<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PlayerKind {
    Human,
    Engine,
    /// Plays elsewhere, such as on arimaa.com.
    Remote,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlayerView {
    pub kind: PlayerKind,
    pub name: String,
    /// An engine's id in the engine list.
    pub engine_id: Option<String>,
    /// An engine's options for this game only, over its saved ones.
    pub options: Vec<EngineOption>,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlayersView {
    pub gold: PlayerView,
    pub silver: PlayerView,
}

/// One side's clock.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SideClockView {
    pub time_control: String,
    /// The clock shows fractions of a second under 10 s: a move time under
    /// 10 s, and not an arimaa.com game.
    pub fractional: bool,
    #[ts(type = "number")]
    pub move_time_ms: u64,
    #[ts(type = "number")]
    pub reserve_ms: u64,
    /// The time this side has for a turn from its start: move time plus
    /// reserve, within the time control's turn limit (the setup's minute
    /// included). The UI colors the clock by it.
    #[ts(type = "number")]
    pub turn_allowance_ms: u64,
    /// The time the last move took, on the side that made it, while the
    /// other side's clock runs or the clocks stand (shown in place of the
    /// move time, as arimaa.com's gameroom and game viewer do).
    #[ts(type = "number | null")]
    pub last_used_ms: Option<u64>,
}

/// Clock snapshot. The UI counts down locally from `turnElapsedMs` for the
/// running side.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClockView {
    /// Per side; `None` for an untimed side.
    pub gold: Option<SideClockView>,
    pub silver: Option<SideClockView>,
    /// Side whose clock is running, if any.
    pub running: Option<Color>,
    /// Time used so far on the running side's turn.
    #[ts(type = "number")]
    pub turn_elapsed_ms: u64,
    /// Total time the running side may take this turn.
    #[ts(type = "number")]
    pub turn_allowance_ms: u64,
    /// Time left before the game time limit, if there is one.
    #[ts(type = "number | null")]
    pub game_remaining_ms: Option<u64>,
    /// Turns left before the turn limit, if there is one, the current
    /// turn included (1: the last turn).
    pub turns_left: Option<u32>,
    /// Worked out for the shown move from the move times and the time
    /// control, rather than the live clock.
    pub past: bool,
}

/// A player choice when starting a game.
#[derive(Clone, Debug, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum PlayerSpec {
    Human,
    #[serde(rename_all = "camelCase")]
    Engine {
        engine_id: String,
        /// Options for this game only, sent over the engine's saved ones.
        #[serde(default)]
        #[ts(optional)]
        options: Option<Vec<EngineOption>>,
    },
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MatchSpec {
    pub gold: PlayerSpec,
    pub silver: PlayerSpec,
    /// Arimaa time control per side, e.g. `30s/5m`; `None` leaves that side
    /// untimed.
    pub gold_time_control: Option<String>,
    pub silver_time_control: Option<String>,
    /// Whether played moves can be taken back.
    #[serde(default)]
    pub takebacks: bool,
    /// A set position to start from instead of the empty board.
    #[serde(default)]
    #[ts(optional)]
    pub start: Option<PositionSpec>,
}

/// A set position (position editor): the board in AEI's short format, the
/// side to move and the move number, so `2g` is the first turn after the
/// setups.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PositionSpec {
    /// `[` + 64 squares from a8 to h1 + `]`, a space for an empty square.
    pub short: String,
    pub side_to_move: Color,
    pub move_number: u32,
}

impl PositionSpec {
    pub fn from_start(s: &howdah_arimaa::StartPosition) -> PositionSpec {
        PositionSpec {
            short: s.position.to_short_string(),
            side_to_move: s.position.side_to_move(),
            move_number: s.move_number,
        }
    }

    pub fn to_start(&self) -> Result<howdah_arimaa::StartPosition, ApiError> {
        let position = howdah_arimaa::Position::from_short_string(self.side_to_move, &self.short)
            .map_err(|e| ApiError::illegal(e.to_string()))?;
        if self.move_number < 2 {
            return Err(ApiError::illegal("a set position comes after the setups (move 2 or later)"));
        }
        Ok(howdah_arimaa::StartPosition { position, move_number: self.move_number })
    }
}

/// A heading of arimaa.com's puzzle list and its puzzles.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PuzzleGroupView {
    pub name: String,
    pub puzzles: Vec<PuzzleEntryView>,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PuzzleEntryView {
    /// arimaa.com's id, such as `p4`.
    pub id: String,
    pub title: String,
}

/// A puzzle being solved: its question, and how the solving goes.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PuzzleView {
    /// arimaa.com's puzzle id (`p4`), for one from its puzzle pages.
    pub id: Option<String>,
    pub title: Option<String>,
    /// What to do, such as "Gold to move and win in two".
    pub question: Option<String>,
    /// The side the solver plays.
    pub solver: Color,
    pub status: PuzzleStatus,
    /// Whether the puzzle came with its solution, to check moves against.
    pub has_solution: bool,
    /// The solver's moves left in the solution.
    pub moves_left: u32,
    /// The position the solver's next move is expected from is shown.
    pub at_frontier: bool,
    /// The hint, once asked for (empty when the puzzle has none).
    pub hint: Option<String>,
    /// Whether a hint can be asked for (arimaa.com's puzzles have one).
    pub hint_available: bool,
    pub author: Option<String>,
    /// The last move tried that isn't the solution, as `2g Ee2n ...`.
    pub wrong_move: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PuzzleStatus {
    /// Waiting for the solver's move.
    Solving,
    /// The last move tried wasn't the solution; try again.
    Wrong,
    /// Every move of the solution was found (or the game was won).
    Solved,
    /// The answer was shown before it was found.
    Shown,
    /// No solution came with the puzzle: explore freely.
    Open,
}

/// Learning from one side's mistakes: the position before each is shown,
/// and a better move asked for.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RetroView {
    pub side: Color,
    pub status: RetroStatus,
    /// Looking for a move: the engine's lines and evals are kept back.
    pub solving: bool,
    /// The node before the mistake, where tries are played.
    pub position: Option<NodeId>,
    /// That position is shown.
    pub at_position: bool,
    /// The mistake: the move played in the game.
    pub played: Option<RetroMove>,
    /// The engine's choice, once it's no longer being looked for.
    pub choice: Option<RetroMove>,
    /// The last try, if it was wrong.
    pub last_try: Option<RetroMove>,
    /// The last try is wrong only as far as is known: no engine could
    /// judge it.
    pub unchecked: bool,
    /// The engine that judges tries, if there's one.
    pub engine: Option<String>,
    /// The side's mistakes done (found, shown or skipped), of how many.
    pub done: u32,
    pub total: u32,
    /// A run over the game is going on, and may find more.
    pub running: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RetroMove {
    /// Move number label, e.g. `12s`.
    pub label: String,
    pub notation: String,
    pub steps: Option<LastMoveView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RetroStatus {
    /// Waiting for a better move.
    Find,
    /// An engine is judging the move tried.
    Checking,
    /// The last try wasn't good enough; try again.
    Wrong,
    /// A good move was found.
    Right,
    /// The answer was asked for.
    Shown,
    /// On a closer look the move played was fine.
    Fine,
    /// No mistakes left (or none found).
    Done,
}

/// A button of the panel for learning from mistakes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RetroAction {
    /// To the next mistake, after one that's done.
    Next,
    /// To the next mistake, leaving this one.
    Skip,
    /// Shows the engine's choice.
    Answer,
    /// Back to the position being solved.
    Resume,
    /// Goes through the side's mistakes once more.
    Again,
    /// Goes on to the other side's mistakes.
    OtherSide,
    Close,
}

/// What the position editor shows about a position: what keeps it from
/// starting a game, and the position in both formats.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PositionCheck {
    pub problems: Vec<PositionProblemView>,
    /// The short format with the side to move, `g [...]`, as the record's
    /// `Position` tag and AEI's `setposition` take it.
    pub short: String,
    /// The long format: the move label, then the board diagram.
    pub long: String,
    /// As two setup moves (`1g ...`, `1s ...`, and `2g pass` for silver to
    /// move), as arimaa.com's puzzle viewer writes positions.
    pub setup: String,
    /// The first move's label, e.g. `2g`.
    pub label: String,
    /// How many pieces of each kind each side has left to place, by
    /// piece letter (`E`, `m`, ...); negative when there are too many.
    pub left: Vec<(char, i32)>,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PositionProblemView {
    pub message: String,
    /// The squares it's about, to mark on the board.
    pub squares: Vec<Square>,
}

/// A configured engine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EngineSpec {
    /// Stable id; empty when adding a new engine.
    pub id: String,
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    pub working_dir: Option<String>,
    /// Sent with `setoption` after the handshake, for play and analysis
    /// (`threads`, `hash`, ...). They override the options the app sets for
    /// a known engine.
    #[serde(default)]
    pub options: Vec<EngineOption>,
    /// The manifest release it was installed from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub installed: Option<InstalledFrom>,
}

/// Which manifest release an engine was installed from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InstalledFrom {
    /// The manifest's `id`.
    pub manifest: String,
    pub version: String,
}

/// The engine manifests the user has added, and the suggested ones not
/// added yet.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EngineCatalogView {
    /// This computer's platform, as manifests name it (`linux-x86_64`).
    pub platform: String,
    pub manifests: Vec<ManifestView>,
    pub suggested: Vec<SuggestedEngine>,
    /// The engines (by id) whose downloaded files go when they're deleted.
    pub with_files: Vec<String>,
}

/// An engine Howdah suggests, by the URL of its newest manifest.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SuggestedEngine {
    pub name: String,
    pub url: String,
    /// Home's first-run card offers it.
    pub starter: bool,
}

/// An engine manifest the user added.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ManifestView {
    pub id: String,
    pub name: String,
    /// The release this manifest describes.
    pub version: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub license: Option<String>,
    /// Where it was fetched from (none for a file).
    pub source: Option<String>,
    /// Whether it says where updates are (or came from a URL).
    pub updatable: bool,
    /// Whether it has a download for this computer.
    pub downloadable: bool,
    /// The newest version installed from it, and that engine's id.
    pub installed_version: Option<String>,
    pub engine_id: Option<String>,
    pub options: Vec<ManifestOptionView>,
}

/// An option a manifest describes.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ManifestOptionView {
    pub name: String,
    /// `check`, `spin`, `float`, `combo`, `string`, `file`, `path` or `button`.
    pub kind: String,
    /// The default as `setoption` would send it.
    pub default: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub choices: Vec<String>,
    pub description: Option<String>,
}

impl From<&howdah_aei::manifest::OptionSpec> for ManifestOptionView {
    fn from(o: &howdah_aei::manifest::OptionSpec) -> Self {
        use howdah_aei::manifest::OptionKind as K;
        let (kind, default, min, max, choices) = match &o.kind {
            K::Check { default } => ("check", default.map(|b| b.to_string()), None, None, vec![]),
            K::Spin { default, min, max } => {
                ("spin", default.map(|d| d.to_string()), min.map(|x| x as f64), max.map(|x| x as f64), vec![])
            }
            K::Float { default, min, max } => ("float", default.map(|d| d.to_string()), *min, *max, vec![]),
            K::Combo { default, choices } => ("combo", default.clone(), None, None, choices.clone()),
            K::String { default } => ("string", default.clone(), None, None, vec![]),
            K::File { default } => ("file", default.clone(), None, None, vec![]),
            K::Path { default } => ("path", default.clone(), None, None, vec![]),
            K::Button => ("button", None, None, None, vec![]),
        };
        ManifestOptionView {
            name: o.name.clone(),
            kind: kind.into(),
            default,
            min,
            max,
            choices,
            description: o.description.clone(),
        }
    }
}

/// One engine option, as `setoption name <name> value <value>` sends it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EngineOption {
    pub name: String,
    pub value: String,
}

/// What an engine reported about itself in the handshake.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EngineIdentity {
    pub name: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    pub protocol_version: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum EngineOutputKind {
    /// Parsed `info` line.
    #[default]
    Info,
    Log,
    /// Something the engine shouldn't have sent.
    Unexpected,
    /// A controller status message (started, thinking, failed...).
    Status,
}

/// Payload of the `engine://output` event.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EngineOutput {
    /// Numbers the session's engine output, from 1 (0 until it's kept,
    /// `Session::record_engine_output`).
    #[ts(type = "number")]
    pub seq: u64,
    pub side: Color,
    pub kind: EngineOutputKind,
    /// Display text, e.g. `depth 12+` or the log line.
    pub text: String,
    pub depth: Option<String>,
    /// From the engine's side, in centi-rabbits.
    pub score: Option<i32>,
    /// The engine's chance of winning (`info winrate`), in tenths of a
    /// percent.
    pub chance: Option<u16>,
    /// The engine sees a forced result: `true` a win for itself, `false`
    /// a loss (`info proven`, or a score its profile reads as one).
    pub decided: Option<bool>,
    /// With `decided`, the winner's turns to it, its next one as 1, when
    /// the engine gave them.
    pub turns: Option<u32>,
    pub pv: Option<Vec<String>>,
}

/// A piece appearing or disappearing during an animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnimPiece {
    pub id: PieceId,
    pub piece: Piece,
    pub square: Square,
}

/// One step of an animation. Play in order: fade in `restored`, slide `id`
/// from `from` to `to`, then fade out `captured`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnimStep {
    pub id: PieceId,
    pub from: Square,
    pub to: Square,
    pub captured: Option<AnimPiece>,
    pub restored: Option<AnimPiece>,
    /// The side whose turn the step is in (a push moves the other side's
    /// piece), so a capture can be told from losing one's own piece.
    pub mover: Color,
}

impl AnimStep {
    /// The same step played backward.
    pub fn reversed(self) -> AnimStep {
        AnimStep { from: self.to, to: self.from, captured: None, restored: self.captured, ..self }
    }
}

/// Payload of the `game://changed` event: the new state, plus the steps to
/// animate from the previous state (empty means snap).
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionUpdate {
    pub view: SessionView,
    /// Moves that came in together before the last, to animate first, one
    /// after another, as the board's queue does any moves it falls behind
    /// on (a server's moves arriving together).
    pub earlier: Vec<QueuedMove>,
    pub animation: Vec<AnimStep>,
    /// The pieces `animation` starts from, when the board may be showing
    /// something else: it goes there first, without sliding (the answer to
    /// a mistake, asked for from anywhere in the game).
    pub animation_from: Option<Vec<PieceView>>,
    /// For a live move: how long it took off the clock. Once a later move
    /// waits behind it, the rest of its animation fits into this.
    #[ts(type = "number | null")]
    pub animation_budget_ms: Option<u64>,
    /// Slide every piece of `animation` at once rather than one after
    /// another: a setup rearranged in one go (`setup_set`).
    pub animation_together: bool,
}

#[derive(Clone, Copy, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StepTarget {
    pub to: Square,
    /// `None` for setup swaps.
    pub kind: Option<StepKind>,
    /// Steps the piece needs to get there (more than 1 for a multi-step route).
    pub steps: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ErrorKind {
    /// A game record failed to parse or replay.
    Record,
    /// The requested step or move isn't legal.
    Illegal,
    /// The request doesn't fit the current state (e.g. a step during setup).
    State,
    /// A request to arimaa.com didn't get through.
    Network,
}

/// Error returned by commands.
#[derive(Clone, Debug, Serialize, TS, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
#[error("{message}")]
pub struct ApiError {
    pub kind: ErrorKind,
    pub message: String,
    /// 1-based record line, for `Record` errors.
    pub line: Option<usize>,
}

impl ApiError {
    pub fn new(kind: ErrorKind, message: impl ToString) -> ApiError {
        ApiError { kind, message: message.to_string(), line: None }
    }

    pub fn illegal(message: impl ToString) -> ApiError {
        ApiError::new(ErrorKind::Illegal, message)
    }

    pub fn state(message: impl ToString) -> ApiError {
        ApiError::new(ErrorKind::State, message)
    }
}

impl From<howdah_arimaa::RecordError> for ApiError {
    fn from(e: howdah_arimaa::RecordError) -> ApiError {
        ApiError { kind: ErrorKind::Record, message: e.error.to_string(), line: Some(e.line) }
    }
}

/// The arimaa.com gameroom login.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GameroomStatus {
    /// Who is logged in, if anyone: their gameroom username, also when
    /// they logged in with their email address.
    pub username: Option<String>,
    /// The name of the remembered login (a username or email address), if one is saved (its password
    /// stays in the backend).
    pub saved_username: Option<String>,
}

/// A game in one of the gameroom's lists: being played, open for a
/// player to sit, or the user's own. A free seat has no player.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LiveGameView {
    pub gid: String,
    pub gold: Option<String>,
    pub silver: Option<String>,
    /// The players' ratings, where the list gives them (the live games).
    pub gold_rating: Option<String>,
    pub silver_rating: Option<String>,
    /// The players' ids, for their pages, where the list gives them.
    pub gold_id: Option<String>,
    pub silver_id: Option<String>,
    pub time_control: Option<String>,
    pub rated: bool,
    pub postal: bool,
    /// The side to move, where the list says (the user's games, the live
    /// games).
    pub turn: Option<Color>,
    /// The number of the move being played, where the list says (the live
    /// games): 12 with silver to move is 12s.
    pub move_number: Option<u32>,
}

/// A postal game being played on arimaa.com, from the gameroom's postal
/// games page.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PostalGameView {
    /// The gameroom id, to watch it by.
    pub gid: String,
    pub gold: String,
    pub silver: String,
    pub gold_rating: Option<String>,
    pub silver_rating: Option<String>,
    /// The players' ids, for their pages.
    pub gold_id: Option<String>,
    pub silver_id: Option<String>,
    pub time_control: Option<String>,
    pub rated: bool,
}

/// A game recently finished on arimaa.com, from the gameroom's list.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecentGameView {
    /// The permanent id.
    pub gid: String,
    pub gold: Option<String>,
    pub silver: Option<String>,
    pub gold_rating: Option<String>,
    pub silver_rating: Option<String>,
    /// The players' ids, for their pages.
    pub gold_id: Option<String>,
    pub silver_id: Option<String>,
    pub time_control: Option<String>,
    pub rated: bool,
    pub postal: bool,
    pub result: Option<GameResult>,
    /// The last move's number (`5` for a game ending at 5b).
    pub moves: Option<u32>,
    /// When it ended, in milliseconds since the Unix epoch.
    #[ts(type = "number | null")]
    pub ended_ms: Option<u64>,
}

/// A player found by the gameroom's player search.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlayerMatchView {
    /// The player id, which the player's games are asked for by.
    pub id: String,
    pub username: String,
    /// The real name the player gave.
    pub name: Option<String>,
}

/// A game from a player's past games.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PastGameView {
    /// The permanent id.
    pub gid: String,
    pub gold: String,
    pub silver: String,
    /// The players' ratings before the game, from the game database
    /// when it has the game (the page gives only their ratings now).
    pub gold_rating: Option<String>,
    pub silver_rating: Option<String>,
    /// The players' ids, for their pages.
    pub gold_id: Option<String>,
    pub silver_id: Option<String>,
    pub time_control: Option<String>,
    pub rated: bool,
    pub result: Option<GameResult>,
    /// The last move's number.
    pub moves: Option<u32>,
    /// When it finished, as the server writes it.
    pub finished: Option<String>,
    /// How many comments it has on arimaa.com.
    pub comments: u32,
}

/// A comment on a finished arimaa.com game.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GameCommentView {
    /// The writer's username.
    pub author: String,
    /// When it was written, as the server writes it.
    pub written: Option<String>,
    pub text: String,
}

/// A page of a player's past games, newest first.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlayerGamesView {
    pub games: Vec<PastGameView>,
    /// The offset of the next (older) page, if there is one.
    pub next: Option<u32>,
}

/// What an arimaa.com player's page says about them.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlayerProfileView {
    /// The player id the page was asked for by.
    pub id: String,
    pub username: String,
    /// The page's "Player #N" (not the id).
    pub number: Option<u32>,
    /// The real name they gave.
    pub name: Option<String>,
    pub rating: Option<u32>,
    /// The rating's uncertainty (30 the most accurate, 120 the least).
    pub rating_uncertainty: Option<u32>,
    pub provisional: bool,
    pub country: Option<String>,
    /// "Now Online", "Yesterday" or a date, as the page writes it.
    pub last_seen: Option<String>,
    pub online: bool,
    /// The day they joined, as the page writes it.
    pub joined: Option<String>,
    pub games: Option<u32>,
    pub games_gold: Option<u32>,
    pub games_silver: Option<u32>,
    pub wins: Option<u32>,
    pub losses: Option<u32>,
    pub draws: Option<u32>,
    /// The current streak: wins if positive, losses if negative.
    pub streak: Option<i32>,
    /// A bot account (a `bot_` name, or the page offers no Invite).
    pub bot: bool,
    /// Their time zone, seconds east of UTC.
    pub utc_offset: Option<i32>,
}

/// A player's rating before one rated game.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RatingPointView {
    /// When the game was played, Unix seconds.
    #[ts(type = "number")]
    pub time: i64,
    pub rating: u32,
    /// The game's permanent id.
    pub gid: String,
}

/// Games, wins, losses and draws.
#[derive(Clone, Copy, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TallyView {
    pub games: u32,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
}

/// A player's record against one opponent, or the totals.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecordLineView {
    /// The opponent's player id and username (none for the totals).
    pub opponent_id: Option<String>,
    pub opponent: Option<String>,
    pub all: TallyView,
    /// The games the player played as gold and as silver.
    pub gold: TallyView,
    pub silver: TallyView,
    /// The opponent's rating before their newest game in the game
    /// database, and when that game was (Unix seconds); only when
    /// `PlayerRecordView.ratings`.
    #[ts(type = "number | null")]
    pub rating: Option<i64>,
    #[ts(type = "number | null")]
    pub rating_at: Option<i64>,
}

/// A player's record by opponent.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlayerRecordView {
    pub totals: Option<RecordLineView>,
    /// Most games first.
    pub opponents: Vec<RecordLineView>,
    /// Whether the opponents' ratings were looked up: the game database
    /// has the whole archive, so its newest games are theirs.
    pub ratings: bool,
}

/// A bot arimaa.com runs, which anyone can start a game against.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ServerBotView {
    /// Its username (`bot_…`).
    pub name: String,
    pub rating: Option<u32>,
    /// The rating's uncertainty (30 the most accurate, 120 the least).
    pub rating_uncertainty: Option<u32>,
    /// Its control page, which `start_gameroom_bot` takes.
    pub page: String,
    /// Whether the user has yet to beat it (the bot ladder's "To be won");
    /// none if arimaa.com didn't give the user's record.
    pub to_be_won: Option<bool>,
    /// The user's games against it, won and lost, once they've played it.
    pub games: Option<u32>,
    pub won: Option<u32>,
    pub lost: Option<u32>,
}

/// The server's bots, and the official bot ladder among them.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ServerBotsView {
    /// Every bot, in the order of the server's list.
    pub bots: Vec<ServerBotView>,
    /// The official bot ladder's bots (`ServerBotView.name`), highest
    /// first; empty if arimaa.com didn't give it.
    pub ladder: Vec<String>,
    /// How many of `ladder` are above the user (not beaten yet); the user
    /// stands between them and the rest.
    pub ladder_above: u32,
}

/// What a server bot's page says about it.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BotInfoView {
    pub about: Option<String>,
    /// Whether it runs, and how many may at once, as its page says.
    pub status: Option<String>,
    /// The time control of the games it opens.
    pub time_control: Option<String>,
    pub rated: Option<bool>,
    /// Whether players may start it.
    pub can_start: bool,
}

/// A server bot started: what the server answered, and the game the bot
/// opened, once it shows in the open games.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StartedBotView {
    /// The text of the server's answer.
    pub message: String,
    /// The game's gameroom id; none if it didn't show in time.
    pub gid: Option<String>,
    /// Whether that game is rated.
    pub rated: bool,
}

/// The gameroom's game lists.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GameroomGames {
    /// Who the lists are for: the logged-in user.
    pub user: Option<String>,
    pub live: Vec<LiveGameView>,
    /// The last few games finished, newest first.
    pub recent: Vec<RecentGameView>,
    /// The user's games: ones they created, waiting for an opponent, and
    /// ones they play.
    pub mine: Vec<LiveGameView>,
    /// Games others created, with a seat to take.
    pub open: Vec<LiveGameView>,
    /// Open invitations, to the user and from them.
    pub invitations: Vec<InvitationView>,
    /// Who is logged in to the gameroom, the user among them.
    pub online: Vec<OnlinePlayerView>,
    /// The gameroom's announcements, newest first as the server gives them.
    pub announcements: Vec<AnnouncementView>,
    /// How many people are in the gameroom's chat room (it lags by up to
    /// a minute).
    pub chat_count: Option<u32>,
}

/// A gameroom announcement, read from its HTML into styled text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnnouncementView {
    /// When it was last edited (Unix seconds). An edit makes an old one
    /// new again.
    #[ts(type = "number | null")]
    pub modified: Option<i64>,
    /// How long ago that was by the server's clock, in seconds.
    #[ts(type = "number | null")]
    pub age: Option<i64>,
    pub blocks: Vec<AnnouncementBlock>,
}

/// A paragraph of an announcement, or a list item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnnouncementBlock {
    pub item: bool,
    pub spans: Vec<AnnouncementSpan>,
}

/// A run of an announcement's text in one style; `\n` is a line break.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnnouncementSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    /// An http(s) URL, opened in the system's browser (`open_url`).
    pub link: Option<String>,
}

/// A player logged in to the gameroom.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OnlinePlayerView {
    /// The player id, which their page is asked for by.
    pub id: String,
    pub username: String,
    pub rating: Option<String>,
    pub title: Option<String>,
    pub country: Option<String>,
    pub bot: bool,
    /// Whether they take invitations (their gameroom setting), and
    /// whether they're at a table (the browser lobby offers no invitation
    /// then; Howdah still does to a bot).
    pub invite_me: bool,
    pub busy: bool,
    /// When they last asked the lobby for anything, in Unix seconds. It
    /// moves only for clients that poll the lobby (a new login's
    /// `inviteme` isn't its setting until it has).
    #[ts(type = "number | null")]
    pub idle: Option<i64>,
}

/// An open invitation to play, to the user (`incoming`) or from them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InvitationView {
    pub incoming: bool,
    /// The other player's username and rating.
    pub opponent: Option<String>,
    pub opponent_rating: Option<String>,
    /// The side the user would play.
    pub side: Color,
    pub time_control: Option<String>,
    pub rated: bool,
    /// The inviter's message.
    pub message: Option<String>,
    /// The other player's id and when it was sent, which name the
    /// invitation in the accept, decline and cancel commands.
    pub other_id: String,
    pub created: String,
}

/// How an invitation the user sent was answered, sent as
/// `gameroom://invitation`.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InvitationAnswer {
    pub opponent: String,
    pub outcome: InvitationOutcome,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum InvitationOutcome {
    /// Accepted: the new game, and the user's side in it.
    Accepted { gid: String, side: Color },
    /// Declined, in the server's words with the reason.
    Declined { message: String },
    /// Gone without an answer (cancelled elsewhere, or expired).
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WatchState {
    /// Waiting for the server's next change.
    Following,
    /// The connection failed; trying again (`detail` says why).
    Reconnecting,
    /// The game is over.
    Ended,
    /// The user stopped watching, or the session moved on to another game;
    /// the watch is over and forgotten.
    Stopped,
    /// Watching failed and stopped (`detail` says why).
    Failed,
}

/// A session following an arimaa.com game, sent as `gameroom://watch`
/// whenever it changes. (The server doesn't show spectators the game's
/// chat.)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WatchView {
    pub gid: String,
    pub state: WatchState,
    pub detail: Option<String>,
    /// Whether the seat is an ASIP viewer seat, which the server sends
    /// moves to only every ~10 s.
    pub delayed: bool,
    /// The game's permanent arimaa.com id, once it has ended and the
    /// server has given one.
    pub finished_id: Option<String>,
    /// The user's side, when they play the game rather than watch it.
    pub side: Option<Color>,
    /// Whether it's a postal game (moves days apart).
    pub postal: bool,
    /// The game's time control in the gameroom's format, and whether it's
    /// rated (for a new game with the same settings).
    pub time_control: Option<String>,
    pub rated: bool,
    /// Whether gold and silver have left the table (the server says so;
    /// their clocks keep running).
    pub away: [bool; 2],
    /// Whether the user's seat waits for an opponent to sit down. Their
    /// first move is held until then.
    pub waiting: bool,
    /// Why the server refused the user's last move, until a move goes
    /// through.
    pub refused: Option<String>,
    /// The game's chat, oldest first (players get it; spectators don't).
    pub chat: Vec<ChatLineView>,
    /// Whether the user can write in the chat: at their seat, also after
    /// the game ends (players often stay to talk), until the server clears
    /// the table away or the user leaves.
    pub chat_open: bool,
}

/// A line of a gameroom game's chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatLineView {
    /// Who wrote it, when the server says.
    pub side: Option<Color>,
    /// The move it was written at (`6g`), when the server says.
    pub label: Option<String>,
    pub text: String,
}

/// Where the user is with the gameroom's chat room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ChatRoomState {
    Out,
    /// Asking the room for the first time, which enters it.
    Entering,
    In,
}

/// A release newer than this app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateView {
    pub version: String,
    /// Its page, opened in the system's browser.
    pub url: String,
}

/// How the system writes the time of day (see `clock_format.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SystemClock {
    /// A 24-hour clock (or a 12-hour one) where the system says which;
    /// `None` leaves it to the locale.
    pub hour24: Option<bool>,
    /// The locale times are written in (`LC_TIME`, the region), as a
    /// language tag, where it's known apart from the webview's own.
    pub locale: Option<String>,
}

/// The gameroom's chat room, sent as `chatroom://changed` whenever it
/// changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatRoomView {
    pub state: ChatRoomState,
    /// The user's name in the room, while in it.
    pub user: Option<String>,
    /// Who is in the room, while the user is.
    pub users: Vec<String>,
    /// How many people are in the room by the lobby's count (it lags by
    /// up to a minute), for while the user isn't.
    pub count: Option<u32>,
    /// The room's log since entering (with the backlog the room sends
    /// first), oldest first, the last few hundred events.
    pub events: Vec<ChatEventView>,
    /// Why the user left without asking to (a game the room is left for),
    /// or a problem reaching the room.
    pub note: Option<String>,
    /// Whether the user is left out of the room for games that call for
    /// it (`set_chatroom_auto_leave`).
    pub auto_leave: bool,
}

/// One event in the chat room's log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatEventView {
    /// Numbers the events as they arrive, oldest lowest.
    pub id: u32,
    /// Unix seconds.
    #[ts(type = "number")]
    pub time: i64,
    pub user: String,
    pub kind: ChatEventKind,
    /// A message's color, `rrggbb` (any; white is used for spoilers).
    pub color: Option<String>,
    /// A `/me` message: the name followed at once by the parts.
    pub emote: bool,
    /// A message's text, formatted as the room does.
    pub parts: Vec<ChatPartView>,
}

/// A message as the chat room will show it (`format_chat_message`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatMessageView {
    /// A `/me` message: the name followed at once by the parts.
    pub emote: bool,
    pub parts: Vec<ChatPartView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ChatEventKind {
    In,
    Out,
    Timeout,
    Message,
}

/// The game as the record's tags describe it. Every field is `None` when
/// its tag is missing or blank.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GameInfoView {
    /// Gold's and silver's time controls: the side's own tag
    /// (`GoldTimeControl`), else the shared `TimeControl`.
    pub time_controls: [Option<String>; 2],
    /// Whether it's an arimaa.com game, by its `Site`: its server reads a
    /// time control without a percent as adding nothing to the reserve.
    pub arimaa_com: bool,
    pub event: Option<String>,
    /// The `Date` tag as written (`2014.01.04`, perhaps with `??`).
    pub date: Option<String>,
    /// Whether the game was rated, from the `Rated` tag (`1` or `0`).
    pub rated: Option<bool>,
    /// The `GameId` tag when it's an arimaa.com game's permanent id: not
    /// when `Site` names another server (`howdah_db::source_for_site`).
    pub game_id: Option<String>,
}

/// A part of a chat room message.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StartSetupView {
    pub label: String,
    pub notation: String,
}

/// The game in an arimaa.com position link (`howdah_gameroom::position_link`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatPlanView {
    /// The game as a record, for `load_game`.
    pub record: String,
    /// The position at the end of its moves.
    pub position: PositionView,
    /// Show it from silver's side.
    pub flipped: bool,
    /// The link says whose move it is.
    pub knows_side: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase", tag = "type")]
#[ts(export)]
pub enum ChatPartView {
    Text {
        text: String,
    },
    /// An http(s) link, opened in the system's browser (`open_url`), or
    /// on a board if it's a position link, a game or a puzzle.
    Link {
        url: String,
        plan: Option<ChatPlanView>,
        /// The permanent id of the finished game it shows.
        game: Option<String>,
        /// The puzzle it shows.
        puzzle: Option<String>,
    },
    /// One of the room's faces (`smiley`, `wink`, …) and the symbol typed.
    Face {
        name: String,
        symbol: String,
    },
    /// A piece symbol (`:ge`).
    Piece {
        color: Color,
        piece: PieceKind,
    },
}

/// How much of a day the local chat archive holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ChatCoverage {
    None,
    Partial,
    /// All of it (today: up to the last half minute).
    Full,
}

/// A day of the chat archive, by the computer's local date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatDaySummary {
    /// `YYYY-MM-DD`.
    pub date: String,
    pub messages: u32,
    /// Everyone who came, went or wrote.
    pub people: u32,
    pub coverage: ChatCoverage,
    /// The stretches of the day the archive holds, `[start, end)` (Unix
    /// seconds; today's only up to now).
    #[ts(type = "[number, number][]")]
    pub covered: Vec<[i64; 2]>,
    pub today: bool,
    pub future: bool,
}

/// A month of the chat archive, for the calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatArchiveMonth {
    pub year: i32,
    pub month: u32,
    pub days: Vec<ChatDaySummary>,
}

/// A day of the chat archive, to read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatArchiveDay {
    pub summary: ChatDaySummary,
    /// The day's start and end (Unix seconds).
    #[ts(type = "number")]
    pub start: i64,
    #[ts(type = "number")]
    pub end: i64,
    pub events: Vec<ChatEventView>,
}

/// A stretch of the chat room's log before a moment: all of it from
/// `from` (Unix seconds) on, which may hold no events, a quiet stretch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatArchiveEarlier {
    pub events: Vec<ChatEventView>,
    #[ts(type = "number")]
    pub from: i64,
    /// Nothing earlier: this is the start of the log.
    pub at_start: bool,
}

/// The chat archive gained events in `start..end` (Unix seconds), sent as
/// `chatarchive://changed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatArchiveChanged {
    #[ts(type = "number")]
    pub start: i64,
    #[ts(type = "number")]
    pub end: i64,
}

/// The engine test daemon (howdah-tourney), as far as the app can tell.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TourneyStatusView {
    /// Whether a daemon answers.
    pub connected: bool,
    /// Its data directory, where tests are kept.
    pub data_dir: Option<String>,
    /// Its version, when it isn't this app's (`app_version`): a daemon
    /// goes on across an upgrade until it's shut down.
    pub daemon_version: Option<String>,
    pub app_version: String,
    pub slots: Option<u32>,
    /// Games being played now.
    pub running: u32,
    /// Whether the app can start a daemon (it found `howdah-tourney`
    /// beside itself).
    pub can_start: bool,
    /// The daemon is shutting down, once its running games end.
    pub closing: bool,
}

/// An SPRT's Elo bounds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SprtView {
    pub elo0: f64,
    pub elo1: f64,
    /// With a pair limit, end undecided once the chance of deciding
    /// within it falls below this.
    pub undecided_below: Option<f64>,
}

/// A game of a test, by its pair and game number (game 1 has engine 1 as
/// gold).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TestGameRef {
    pub pair: u32,
    pub game: u8,
    pub gold: String,
    pub silver: String,
}

/// The engine test game a session shows, running or finished.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TestGameTag {
    /// The test's id.
    pub test: String,
    /// The test's name.
    pub name: String,
    pub pair: u32,
    pub game: u8,
    /// The side the engine under test (engine 1) plays; None in a pool or
    /// an SPSA run, which test no one engine.
    pub tested: Option<Color>,
}

/// An engine test, with its results so far, from engine 1's side.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TestView {
    pub id: String,
    pub name: String,
    /// Engine 1 (the one being tested) and engine 2.
    pub engines: [String; 2],
    /// The test's time control; with time odds, engine 1's and engine 2's
    /// (`4s/15s vs 2s/7.5s`).
    pub time_control: Option<String>,
    /// `active`, `paused` or `finished`.
    pub status: String,
    /// How a finished test ended: `passed`, `failed` (the SPRT), `done`
    /// (all pairs played), `undecided` (the SPRT was unlikely to decide
    /// within the pair limit), `stopped`, `halted`, or `repeats` (too many
    /// games repeated an earlier game).
    pub outcome: Option<String>,
    /// Why a halted or `repeats` test stopped.
    pub halted: Option<String>,
    pub priority: i32,
    pub max_pairs: Option<u32>,
    pub concurrency: u32,
    pub sprt: Option<SprtView>,
    pub running: Vec<TestGameRef>,
    pub games: u32,
    /// Complete pairs.
    pub pairs: u32,
    /// Games won by each engine.
    pub wins: [u32; 2],
    /// Pairs in which engine 1 won none, one and both games.
    pub pair_counts: [u32; 3],
    /// Engine 1's score (0 to 1), by pairs.
    pub score: Option<f64>,
    /// The Elo difference with its 95% interval, as text (`+12.3 [-4.0,
    /// +28.9]`; Elo can be infinite).
    pub elo: Option<String>,
    /// The chance engine 1 is the stronger.
    pub los: Option<f64>,
    pub llr: Option<f64>,
    pub llr_bounds: Option<(f64, f64)>,
    /// The chance the SPRT still reaches a bound within the pair limit;
    /// None without an SPRT and a limit, or once it has decided.
    pub decide_chance: Option<f64>,
    /// How an unfinished SPRT test is likely to end, and when; None
    /// without an SPRT, or once it has decided or finished.
    pub projection: Option<ProjectionView>,
    /// Games whose moves repeat an earlier game's.
    pub repeated: u32,
    /// An SPSA tuning run's iterations and parameters; its `engines` are
    /// the engine at θ + cΔ and at θ − cΔ.
    pub spsa: Option<SpsaView>,
    /// A pool's ratings and matchups; its `engines` are its first two, and
    /// the results above (score, Elo, pairs) mean nothing.
    pub pool: Option<PoolView>,
    pub path: String,
}

/// A pool of engines rated together from all their games.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PoolView {
    /// In the order they were added; matchups index them.
    pub engines: Vec<PoolEngineView>,
    /// Engine indexes, the best rated first; those without games last.
    pub ranking: Vec<u32>,
    /// The engine rated 0, once any has games.
    pub anchor: Option<u32>,
    /// Every matchup with games, `a < b`.
    pub matchups: Vec<MatchupView>,
    /// Pairs every matchup plays before the scheduler weighs them.
    pub min_pairs: u32,
    /// How far out of line (in standard deviations) a matchup is to be an
    /// outlier.
    pub outlier_z: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PoolEngineView {
    pub name: String,
    /// Plays no new pairs; its games still count.
    pub retired: bool,
    pub games: u32,
    pub wins: u32,
    /// Elo relative to the anchor; null before its first game.
    pub elo: Option<f64>,
    /// Half its 95% interval.
    pub error: Option<f64>,
}

/// Two engines of a pool against each other.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MatchupView {
    pub a: u32,
    pub b: u32,
    /// Games each won (a, b).
    pub wins: [u32; 2],
    /// Complete pairs.
    pub pairs: u32,
    /// `a`'s score the ratings predict (0 to 1).
    pub expected: f64,
    /// How far `a`'s wins are from that, in standard deviations.
    pub z: f64,
    pub outlier: bool,
}

/// How a test is likely to end, from simulating the rest of it many
/// times.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProjectionView {
    /// The chances it passes, fails, ends undecided (unlikely to decide
    /// in time) and plays every pair (without a pair limit: is still
    /// going after 20,000 more pairs). They add up to 1.
    pub pass: f64,
    pub fail: f64,
    pub undecided: f64,
    pub done: f64,
    /// Games left when it ends, at the 10th, 50th and 90th percentiles.
    pub games_left: [u32; 3],
    /// The same among the endings that pass or fail, and among those that
    /// don't; null when none ended that way.
    pub games_if_decided: Option<[u32; 3]>,
    pub games_if_not: Option<[u32; 3]>,
    /// With no pair limit, the 90th percentile is at the simulation's end
    /// and only a lower bound.
    pub open_ended: bool,
}

/// An SPSA tuning run's progress.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpsaView {
    pub iterations: u32,
    pub pairs_per_iteration: u32,
    /// Iterations played and stepped.
    pub done: u32,
    /// θ now, in the spec's order.
    pub params: Vec<SpsaParamView>,
}

/// One tuned parameter (an AEI option) of an SPSA run.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpsaParamView {
    pub name: String,
    /// θ now.
    pub value: f64,
    pub start: f64,
    pub min: f64,
    pub max: f64,
    /// Sent to the engine rounded.
    pub int: bool,
    /// The next iteration's perturbation: a move smaller than this is
    /// within the noise.
    pub c: f64,
}

/// An SPSA iteration's step.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpsaStepView {
    pub iteration: u32,
    /// The θ + cΔ side's wins and losses over the iteration.
    pub wins: u32,
    pub losses: u32,
    /// θ after the step, in the order of `SpsaView.params`.
    pub theta: Vec<f64>,
    /// When it ended, in seconds since the Unix epoch.
    #[ts(type = "number")]
    pub finished: u64,
}

/// A finished game of a test.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TestGameView {
    pub test: String,
    pub pair: u32,
    pub game: u8,
    pub gold: String,
    pub silver: String,
    pub winner: Color,
    /// How it ended (`goal`, `timeout`, ...).
    pub reason: String,
    pub plies: u32,
    pub detail: Option<String>,
    /// When it ended, in seconds since the Unix epoch.
    #[ts(type = "number")]
    pub finished: u64,
}

/// A test with its finished games, newest first.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TestDetailView {
    pub test: TestView,
    pub games: Vec<TestGameView>,
}

/// An archived engine test (a zip in the daemon's `archive/`).
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArchivedTestView {
    /// The zip's file name, which names it to the daemon.
    pub file: String,
    /// The zip's size in bytes.
    #[ts(type = "number")]
    pub size: u64,
    /// When it was archived, in seconds since the Unix epoch.
    #[ts(type = "number")]
    pub archived: u64,
    /// The test as it was; None if the zip couldn't be read.
    pub test: Option<TestView>,
    /// Why it couldn't be read.
    pub error: Option<String>,
}

/// A new engine test from the lobby: two engines from the engine list, or
/// a pool of two or more.
#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewTestSpec {
    pub name: String,
    /// The engines' ids: engine 1 (being tested) and engine 2, or a pool's.
    pub engines: Vec<String>,
    /// A pool, with no SPRT, playing until stopped (or `max_pairs`).
    #[serde(default)]
    pub pool: bool,
    pub time_control: Option<String>,
    pub max_pairs: Option<u32>,
    pub sprt: Option<SprtView>,
    pub concurrency: u32,
    pub priority: i32,
}

/// What changed at the test daemon (`tourney://changed`).
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TourneyUpdate {
    /// Whether the app is connected to a daemon.
    pub connected: bool,
    /// A test that changed (added, changed state, or finished a game).
    pub test: Option<TestView>,
    /// A game that finished.
    pub game: Option<TestGameView>,
    /// The daemon's slots, when they changed.
    pub slots: Option<u32>,
    /// A test taken out of the queue (archived or deleted), by id.
    pub removed: Option<String>,
    /// Whether the daemon is shutting down, when that changed.
    pub closing: Option<bool>,
}

/// A square of a position search that may hold any one of a few pieces,
/// nothing, or any piece.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SquareChoice {
    pub square: Square,
    /// The pieces as the short format writes them (`Mh`: a gold camel or
    /// a silver horse), with `.` for nothing and `?` for any piece.
    pub pieces: String,
}

/// What games the game list shows (`howdah_db::Filter`); every field set
/// narrows it.
#[derive(Clone, Debug, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct LibraryFilter {
    /// A player, by any name they've had; case doesn't matter.
    pub player: Option<String>,
    /// Their opponent, or without `player`, either player.
    pub opponent: Option<String>,
    /// The player's side.
    pub side: Option<Color>,
    /// Unix seconds: from (inclusive) and to (exclusive).
    #[ts(type = "number | null")]
    pub from: Option<i64>,
    #[ts(type = "number | null")]
    pub to: Option<i64>,
    /// `arimaa` (arimaa.com's games) or `local` (games from the app).
    pub origin: Option<String>,
    pub rated: Option<bool>,
    /// `won` or `lost`, for the player.
    pub outcome: Option<String>,
    /// The ending's letter (`g`, `e`, `m`, `t`, `r`, ...).
    pub termination: Option<String>,
    /// Gold's setup (16 letters, a1 … h1 then a2 … h2, either way round).
    pub gold_setup: Option<String>,
    /// Silver's reply to `gold_setup` as the setup explorer gives it, or
    /// with no `gold_setup`, silver's setup seen from gold's side. Either
    /// may be a pattern (`?` for any piece, sets such as `[CD]`).
    pub silver_setup: Option<String>,
    /// The setups as placed, not their mirror images too.
    pub setups_as_placed: Option<bool>,
    /// With `gold_setup` alone, games where either side's setup matches
    /// it (silver's seen from gold's side).
    pub setups_either_color: Option<bool>,
    /// Only games reaching a position (the side to move counts, the
    /// move number doesn't).
    pub position: Option<PositionSpec>,
    /// How `position` matches: `exact` (the default), `pieces` (its
    /// pieces on their squares, anything else anywhere, either side to
    /// move) or `mirrored` (exact, or its mirror image).
    pub position_match: Option<String>,
    /// With `position_match` `pieces`, squares holding any one of a few
    /// pieces; what `position` has on them doesn't count.
    pub position_choices: Option<Vec<SquareChoice>>,
    /// Leaves out one game (a board's own, from its explorer).
    #[ts(type = "number | null")]
    pub exclude: Option<i64>,
    /// Only what came from one source (`LibrarySourceView.id`): the
    /// games it brought and the games it annotated.
    #[ts(type = "number | null")]
    pub from_db: Option<i64>,
}

/// What an export of the game database holds.
#[derive(Clone, Debug, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibraryExportSpec {
    /// The games the list's filter lets through, or `games` by id, or
    /// with neither none (only evals).
    pub filter: Option<LibraryFilter>,
    #[ts(type = "number[] | null")]
    pub games: Option<Vec<i64>>,
    pub variations: bool,
    /// Comments, variation intros and glyphs.
    pub comments: bool,
    /// The move times.
    pub times: bool,
    pub chat: bool,
    /// Engine evals: `none`, `games` (the positions the games reach) or
    /// `all`.
    pub evals: String,
    /// The engines whose evals go (`LibraryEngineView.author`), or all.
    pub engines: Option<Vec<String>>,
    /// The name the user's own work goes under for whoever imports it.
    pub author: String,
}

/// What an export wrote.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibraryExportView {
    pub path: String,
    #[ts(type = "number")]
    pub games: i64,
    #[ts(type = "number")]
    pub annotations: i64,
    #[ts(type = "number")]
    pub evals: i64,
}

/// An analysis file from a chat link, imported: the game to open (in
/// the game database) and the source to show.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnalysisLinkView {
    #[ts(type = "number")]
    pub game: i64,
    pub source: String,
    pub import: LibraryImportView,
}

/// An analysis file from a chat link whose run went on when it was last
/// fetched: the board's lines from it are preliminary.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnalysisLinkStatus {
    pub file: String,
    /// When its next copy is expected (unix seconds), if it said.
    #[ts(type = "number | null")]
    pub next_at: Option<i64>,
    /// The last fetch (unix seconds).
    #[ts(type = "number")]
    pub fetched_at: i64,
    /// When it's next due to be fetched by itself (unix seconds); `None`
    /// once it's fetched only when asked.
    #[ts(type = "number | null")]
    pub due_at: Option<i64>,
    /// The run went on too long to be still going: it isn't fetched again
    /// by itself.
    pub given_up: bool,
}

/// What an import (a shared database or a record file) did.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibraryImportView {
    /// `database` or `records`.
    pub kind: String,
    /// The file's name, which its source is listed under.
    pub name: String,
    /// For a record file, the games it held.
    pub records: Option<u32>,
    #[ts(type = "number")]
    pub games_added: i64,
    /// Games known by their header only that got their moves.
    #[ts(type = "number")]
    pub games_filled: i64,
    /// Games already here, with what was new joined in.
    #[ts(type = "number")]
    pub games_kept: i64,
    /// Moves added as variations to games already here.
    #[ts(type = "number")]
    pub moves_added: i64,
    #[ts(type = "number")]
    pub annotations_added: i64,
    /// Comments both had changed, kept beside the user's under the
    /// source's name.
    #[ts(type = "number")]
    pub annotation_conflicts: i64,
    #[ts(type = "number")]
    pub evals_added: i64,
    /// Evals replaced by ones from more search.
    #[ts(type = "number")]
    pub evals_replaced: i64,
    /// Nothing was imported: games here have earlier lines from the
    /// file's source (`earlier`), and the import asks what to do with
    /// them (`library_import` again with `earlier`).
    pub undecided: bool,
    /// Games here with lines from the file's source that the file's own
    /// lines don't include, such as an earlier analysis by the same engine.
    pub earlier: Vec<EarlierLinesView>,
    /// Moves of earlier lines removed, when asked to replace them.
    #[ts(type = "number")]
    pub lines_removed: i64,
}

/// A game here with earlier lines from an import's source.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EarlierLinesView {
    #[ts(type = "number")]
    pub game: i64,
    /// The players, as "gold v silver".
    pub title: String,
    /// The source's name: the engine that analysed it, or the file.
    pub source: String,
    /// The moves replacing them would remove.
    #[ts(type = "number")]
    pub moves: i64,
}

/// A database the game database's contents came from: this computer,
/// the base download, a shared file or a record file imported.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibrarySourceView {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    /// This computer's own.
    pub own: bool,
    /// When it was first imported (Unix seconds).
    #[ts(type = "number")]
    pub added_at: i64,
    #[ts(type = "number")]
    pub games: i64,
    #[ts(type = "number")]
    pub annotations: i64,
    #[ts(type = "number")]
    pub evals: i64,
}

/// What removing a source took out.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibraryRemoveView {
    #[ts(type = "number")]
    pub games: i64,
    /// Its games kept, since they have the user's (or another source's)
    /// annotations.
    #[ts(type = "number")]
    pub games_kept: i64,
    #[ts(type = "number")]
    pub annotations: i64,
    /// Moves of its lines removed from games kept here.
    #[ts(type = "number")]
    pub moves: i64,
    #[ts(type = "number")]
    pub evals: i64,
}

/// An engine with evals in the game database.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibraryEngineView {
    /// Its name and version, as its evals are kept.
    pub author: String,
    #[ts(type = "number")]
    pub evals: i64,
}

/// A game in the game list.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibraryGameView {
    #[ts(type = "number")]
    pub id: i64,
    /// arimaa.com's permanent id, for its games.
    pub arimaa_id: Option<String>,
    pub gold: Option<String>,
    pub silver: Option<String>,
    #[ts(type = "number | null")]
    pub gold_rating: Option<i64>,
    #[ts(type = "number | null")]
    pub silver_rating: Option<i64>,
    /// `YYYY.MM.DD`.
    pub date: String,
    pub event: Option<String>,
    pub time_control: Option<String>,
    pub rated: Option<bool>,
    pub postal: Option<bool>,
    /// `g`, `s`, or old arimaa.com's `d` (draw) and `u` (unknown).
    pub winner: Option<String>,
    pub termination: Option<String>,
    /// Moves on the main line, setups included.
    #[ts(type = "number")]
    pub plies: i64,
    /// Only its header is known (not yet fetched).
    pub header_only: bool,
    pub set_position: bool,
    pub variations: bool,
    /// With a position in the filter: the moves before the game first
    /// reached it, setups included.
    #[ts(type = "number | null")]
    pub position_ply: Option<i64>,
}

/// One setup in the setup explorer (`howdah_db::SetupStat`).
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetupStatView {
    /// 16 letters (`RCDHME`), a1 … h1 then a2 … h2, seen from gold's side,
    /// with the elephant on files e–h.
    pub setup: String,
    #[ts(type = "number")]
    pub games: i64,
    #[ts(type = "number")]
    pub gold_wins: i64,
    #[ts(type = "number")]
    pub silver_wins: i64,
    /// Games with both ratings, gold's wins in them, and the wins the
    /// ratings predicted.
    #[ts(type = "number")]
    pub rated_games: i64,
    #[ts(type = "number")]
    pub rated_gold_wins: i64,
    pub expected_gold_wins: f64,
    /// The average rating of the side playing the setup.
    pub rating: Option<f64>,
    /// The newest game's date, `YYYY.MM.DD`.
    pub last_date: String,
}

/// The setup explorer's rows, most played first.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetupStatsView {
    pub rows: Vec<SetupStatView>,
    /// Games counted (those with both setups) and distinct setups.
    #[ts(type = "number")]
    pub games: i64,
    #[ts(type = "number")]
    pub setups: i64,
    pub available: bool,
}

/// Results over some games (`howdah_db::Tally`).
#[derive(Clone, Debug, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ResultsView {
    #[ts(type = "number")]
    pub games: i64,
    #[ts(type = "number")]
    pub gold_wins: i64,
    #[ts(type = "number")]
    pub silver_wins: i64,
    /// Games with both ratings, gold's wins in them, and the wins the
    /// ratings predicted for gold.
    #[ts(type = "number")]
    pub rated_games: i64,
    #[ts(type = "number")]
    pub rated_gold_wins: i64,
    pub expected_gold_wins: f64,
    /// The average rating of the side to move at the position.
    pub rating: Option<f64>,
    /// The newest game's date, `YYYY.MM.DD`.
    pub last_date: String,
    /// Games that ended at the position.
    #[ts(type = "number")]
    pub ended: i64,
}

/// A move played from the explorer's position.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExplorerMoveView {
    /// The move's notation, as most often played (the steps in another
    /// order count as the same move).
    pub notation: String,
    pub tally: ResultsView,
}

/// The game database's move tree at a board's shown position.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExplorerView {
    /// The node it's for, and its position (for the game list).
    pub node: NodeId,
    pub position: PositionSpec,
    /// How the position matches, for the game list (`exact`, or
    /// `mirrored` in the setup explorer).
    pub position_match: String,
    /// The board's own game in the database, which is left out.
    #[ts(type = "number | null")]
    pub exclude: Option<i64>,
    pub games: ResultsView,
    /// The moves played next, most played first.
    pub moves: Vec<ExplorerMoveView>,
    /// Distinct moves played next.
    #[ts(type = "number")]
    pub distinct: i64,
    /// There's a game database to search.
    pub available: bool,
}

/// A page of the game list.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibraryPageView {
    pub games: Vec<LibraryGameView>,
    /// How many games match the filter.
    #[ts(type = "number")]
    pub total: i64,
    /// Whether there's a game database at all.
    pub available: bool,
}
