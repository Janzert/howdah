//! The app's command handlers, independent of Tauri. `commands.rs` wraps
//! them as Tauri commands. The dev bridge (`src/bin/dev-bridge.rs`) serves
//! them over HTTP through [`Backend::dispatch`], so the frontend can run in
//! a plain browser against the real session and engines.
//!
//! Commands are intents: mutating commands return only success or an error,
//! and the new state arrives as a `game://changed` event. Queries
//! (`get_state`, `legal_targets`, `export_game`, the engine list) return data.
//!
//! Every state source (UI intents, the engine controller, a followed
//! gameroom game) goes through the same event path, so the frontend has one
//! place where state comes in.
//!
//! The backend holds several sessions, each a game with its own engine
//! controller (a window per game, or a gameroom game being followed). Every
//! session command names its session, and every event from a session
//! carries a `session` field. Each session is a game window's; the main
//! window (the lobby) has none.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use howdah_arimaa::{Color, Glyph, NodeId, Square, TimeControl};
use howdah_gameroom::RecordFilter;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::chatroom;
use crate::controller::{self, Controller, SharedRegistry, SharedSession};
use crate::dto::{
    AnalysisMode, AnimStep, ApiError, ArchivedTestView, BotInfoView, ChatArchiveDay, ChatArchiveEarlier,
    ChatArchiveMonth, ChatMessageView, ChatRoomView, EngineCatalogView, EngineIdentity, EngineOption,
    EngineOutput, EngineSpec, ExplorerView, GameCommentView, GameroomGames, GameroomStatus, LibraryFilter,
    LibraryPageView, MatchSpec, MoveReplay, NewTestSpec, PastGameView, PlayerGamesView, PlayerMatchView,
    PlayerProfileView, PlayerRecordView, PlayerSpec, PositionCheck, PositionProblemView, PositionSpec,
    PositionView, PostalGameView, PuzzleGroupView, QueuedMove, RatingPointView, RetroAction, ServerBotsView,
    SessionId, SessionUpdate, SessionView, SessionsChanged, SetupStatsView, ShowBoard, SpsaStepView,
    StartedBotView, StepTarget, SystemClock, TestDetailView, TestView, TourneyStatusView, UpdateView,
    WatchView,
};
use crate::engine_install::{self, EngineCatalog};
use crate::engines::{self, EngineRegistry};
use crate::gameroom::{self, Gameroom, SavedLogin, WATCH_UPDATE, Watch};
use crate::library::{self, Library, SetupGroupSpec};
use crate::puzzles::PuzzleBook;
use crate::session::{AnalysisEngine, Player, PuzzleMeta, Session};
use crate::tourney::{self, Tourney};

/// Event carrying a [`SessionUpdate`] after every change to the session.
pub const GAME_CHANGED: &str = "game://changed";

/// Where events go: Tauri's event system in the app, the dev bridge's
/// event stream outside it.
pub trait EventSink: Send + Sync + 'static {
    fn emit(&self, event: &str, payload: Value);
}

pub type Events = Arc<dyn EventSink>;

/// The main window's session. It's opened with the backend and can't be
/// closed. `api.ts` has the same number.
/// Event carrying [`SessionsChanged`] when a session opens or closes.
pub const SESSIONS_CHANGED: &str = "sessions://changed";
/// Event carrying [`ShowBoard`].
pub const SHOW_BOARD: &str = "sessions://show";

/// The session a game window shows, from its label (`game-<session>`, as
/// the frontend names the windows it opens; `lib/windows.ts`).
pub fn game_window_session(label: &str) -> Option<SessionId> {
    label.strip_prefix("game-")?.parse().ok().map(SessionId)
}

/// Adds the session's id to every event it sends, as a `session` field.
struct SessionEvents {
    id: SessionId,
    inner: Events,
}

impl EventSink for SessionEvents {
    fn emit(&self, event: &str, mut payload: Value) {
        if let Value::Object(fields) = &mut payload {
            fields.insert("session".into(), self.id.0.into());
        }
        self.inner.emit(event, payload);
    }
}

/// Serializes `payload` and sends it to `events`.
pub fn emit(events: &Events, event: &str, payload: impl Serialize) {
    match serde_json::to_value(payload) {
        Ok(v) => events.emit(event, v),
        Err(e) => eprintln!("failed to serialize {event}: {e}"),
    }
}

/// Saves a session's game to the database as it changes, until the
/// session closes (`library.rs`).
fn spawn_saver(library: Arc<Library>, handle: std::sync::Weak<SessionHandle>) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(library::SAVE_EVERY).await;
            let Some(h) = handle.upgrade() else { break };
            if library::save_session(&library, &h.session, &h.saved) {
                let s = h.lock();
                emit_session(&h.events, &s, Vec::new(), None);
            }
        }
    });
}

pub fn emit_session(events: &Events, session: &Session, animation: Vec<AnimStep>, budget: Option<Duration>) {
    emit_moves(events, session, Vec::new(), animation, budget);
}

/// [`emit_session`] with moves to animate before `animation`
/// (`SessionUpdate.earlier`).
pub fn emit_moves(
    events: &Events,
    session: &Session,
    earlier: Vec<QueuedMove>,
    animation: Vec<AnimStep>,
    budget: Option<Duration>,
) {
    let update = SessionUpdate {
        view: session.view(),
        earlier,
        animation,
        animation_from: None,
        animation_budget_ms: budget.map(|d| d.as_millis() as u64),
        animation_together: false,
    };
    emit(events, GAME_CHANGED, update);
}

/// [`emit_session`] for an animation whose pieces all slide at once
/// (`SessionUpdate.animation_together`).
fn emit_together(events: &Events, session: &Session, animation: Vec<AnimStep>) {
    let update = SessionUpdate {
        view: session.view(),
        earlier: Vec::new(),
        animation,
        animation_from: None,
        animation_budget_ms: None,
        animation_together: true,
    };
    emit(events, GAME_CHANGED, update);
}

/// [`emit_session`] for a move shown from the position before it, wherever
/// the board was (`SessionUpdate.animation_from`).
fn emit_replay(events: &Events, session: &Session, replay: MoveReplay) {
    let update = SessionUpdate {
        view: session.view(),
        earlier: Vec::new(),
        animation: replay.animation,
        animation_from: Some(replay.before),
        animation_budget_ms: None,
        animation_together: false,
    };
    emit(events, GAME_CHANGED, update);
}

/// One session, the controller running its engines, and the gameroom
/// game it follows, if any.
struct SessionHandle {
    session: SharedSession,
    controller: Controller,
    events: Events,
    watch: Mutex<Option<Watch>>,
    /// What was last saved of the session's game (`library.rs`).
    saved: Mutex<library::Saved>,
}

impl SessionHandle {
    fn lock(&self) -> MutexGuard<'_, Session> {
        // A panic mid-command can't leave the session half-updated in a way
        // that matters more than refusing all further commands would.
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn watch(&self) -> MutexGuard<'_, Option<Watch>> {
        self.watch.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Stops following a gameroom game (or forgets an ended one), if the
    /// session has one.
    fn stop_watching(&self) {
        let watch = self.watch().take();
        if let Some(mut watch) = watch {
            emit(&self.events, WATCH_UPDATE, watch.stop());
        }
    }
}

impl Drop for SessionHandle {
    fn drop(&mut self) {
        // Ends the coordinator, which quits the session's engines.
        self.controller.shutdown();
    }
}

pub struct Backend {
    sessions: Mutex<BTreeMap<SessionId, Arc<SessionHandle>>>,
    /// The sessions shown as panels in the lobby rather than in windows
    /// of their own: closing a window on one leaves it open.
    docked: Mutex<BTreeSet<SessionId>>,
    next_session: AtomicU32,
    engines: SharedRegistry,
    /// Engine manifests and installing from them.
    catalog: Arc<Mutex<EngineCatalog>>,
    gameroom: Arc<Gameroom>,
    puzzles: PuzzleBook,
    /// The engine test daemon, as a client.
    tourney: Arc<Tourney>,
    /// Held while a session picks and opens a test game to follow, so
    /// sessions following one test pick different games.
    following: tokio::sync::Mutex<()>,
    /// The setup drafts start from, as the frontend's setting has it (a
    /// key; `None`, arimaa.com's default): given to every session.
    default_setup: Mutex<Option<String>>,
    /// The game database.
    library: Arc<Library>,
    /// Analysis files imported from chat links whose runs go on.
    links: Arc<crate::analysis_link::LinkStore>,
    /// Installing the base game database.
    base: crate::base::Base,
    /// The system clipboard, opened at the first copy and kept: on Linux
    /// what was copied is served from it.
    clipboard: Mutex<Option<arboard::Clipboard>>,
    events: Events,
}

impl Backend {
    /// Creates the backend, with no sessions open. Needs a Tokio runtime
    /// registered with `tauri::async_runtime`.
    pub fn new(
        registry: EngineRegistry,
        catalog: EngineCatalog,
        saved_login: SavedLogin,
        events: Events,
    ) -> Backend {
        Backend {
            sessions: Mutex::new(BTreeMap::new()),
            docked: Mutex::new(BTreeSet::new()),
            next_session: AtomicU32::new(1),
            engines: Arc::new(Mutex::new(registry)),
            catalog: Arc::new(Mutex::new(catalog)),
            gameroom: Arc::new(Gameroom::new(saved_login, events.clone())),
            puzzles: PuzzleBook::new(),
            tourney: Arc::new(Tourney::new(howdah_tourney::default_data_dir(), events.clone())),
            following: tokio::sync::Mutex::new(()),
            default_setup: Mutex::new(None),
            library: Arc::new(Library::open(None)),
            links: Arc::new(crate::analysis_link::LinkStore::load(None)),
            base: crate::base::Base::default(),
            clipboard: Mutex::new(None),
            events,
        }
    }

    /// Keeps the game database at `path` (None: none).
    /// Analysis links' store goes beside it.
    pub fn with_library(mut self, path: Option<PathBuf>) -> Backend {
        let links = path.as_ref().map(|p| p.with_file_name(crate::analysis_link::STORE_NAME));
        self.links = Arc::new(crate::analysis_link::LinkStore::load(links));
        self.library = Arc::new(Library::open(path));
        self
    }

    /// Keeps the gameroom chat room's archive in `dir` (None: in memory).
    pub fn with_chat_archive_dir(self, dir: Option<PathBuf>) -> Backend {
        self.gameroom.archive.set_dir(dir);
        self
    }

    /// Uses `dir` as the engine test daemon's data directory instead of the
    /// default (None: no engine tests).
    pub fn with_tourney_dir(mut self, dir: Option<PathBuf>) -> Backend {
        self.tourney = Arc::new(Tourney::new(dir, self.events.clone()));
        self
    }

    fn sessions(&self) -> MutexGuard<'_, BTreeMap<SessionId, Arc<SessionHandle>>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn engines(&self) -> MutexGuard<'_, EngineRegistry> {
        self.engines.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn handle(&self, id: SessionId) -> Result<Arc<SessionHandle>, ApiError> {
        self.sessions().get(&id).cloned().ok_or_else(|| ApiError::state(format!("no session {id}")))
    }

    /// Reads the session `id`.
    fn read<T>(&self, id: SessionId, f: impl FnOnce(&Session) -> T) -> Result<T, ApiError> {
        Ok(f(&self.handle(id)?.lock()))
    }

    /// Runs a mutation, broadcasts the result, and lets the controller react.
    fn mutate(
        &self,
        id: SessionId,
        f: impl FnOnce(&mut Session) -> Result<Vec<AnimStep>, ApiError>,
    ) -> Result<(), ApiError> {
        let handle = self.handle(id)?;
        {
            let mut session = handle.lock();
            let animation = f(&mut session)?;
            emit_session(&handle.events, &session, animation, None);
        }
        handle.controller.poke();
        if let Some(watch) = handle.watch().as_ref() {
            watch.poke();
        }
        Ok(())
    }

    /// Opens a new session with an empty game, and returns its id.
    pub fn open_session(&self) -> SessionId {
        let id = SessionId(self.next_session.fetch_add(1, Ordering::Relaxed));
        self.start_session(id);
        self.sessions_changed();
        id
    }

    /// Tells every window which sessions are open, and which are docked.
    fn sessions_changed(&self) {
        emit(
            &self.events,
            SESSIONS_CHANGED,
            SessionsChanged { sessions: self.list_sessions(), docked: self.docked_sessions() },
        );
    }

    fn docked(&self) -> MutexGuard<'_, BTreeSet<SessionId>> {
        self.docked.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The sessions docked in the lobby.
    pub fn docked_sessions(&self) -> Vec<SessionId> {
        self.docked().iter().copied().collect()
    }

    /// Docks session `id` in the lobby (a window closing on it then leaves
    /// it open), or undocks it before it gets a window of its own.
    pub fn set_session_docked(&self, id: SessionId, docked: bool) -> Result<(), ApiError> {
        self.handle(id)?;
        let changed = if docked { self.docked().insert(id) } else { self.docked().remove(&id) };
        if changed {
            self.sessions_changed();
        }
        Ok(())
    }

    /// Asks the lobby to show docked board `id`.
    pub fn show_board(&self, id: SessionId) -> Result<(), ApiError> {
        self.handle(id)?;
        emit(&self.events, SHOW_BOARD, ShowBoard { board: id });
        Ok(())
    }

    /// Starts session `id` with an empty game.
    fn start_session(&self, id: SessionId) {
        let events: Events = Arc::new(SessionEvents { id, inner: self.events.clone() });
        let mut session = Session::new();
        let default = self.default_setup.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // The key was checked as it was set.
        let _ = session.set_default_setup(default);
        let session = Arc::new(Mutex::new(session));
        let controller = controller::spawn(events.clone(), session.clone(), self.engines.clone());
        let handle = Arc::new(SessionHandle {
            session,
            controller,
            events,
            watch: Mutex::new(None),
            saved: Mutex::new(None),
        });
        spawn_saver(self.library.clone(), Arc::downgrade(&handle));
        self.sessions().insert(id, handle);
    }

    /// Closes a session, quitting its engines and leaving any arimaa.com
    /// game it follows (the game goes on there).
    pub fn close_session(&self, id: SessionId) -> Result<(), ApiError> {
        let handle =
            self.sessions().remove(&id).ok_or_else(|| ApiError::state(format!("no session {id}")))?;
        self.docked().remove(&id);
        handle.stop_watching();
        library::save_session(&self.library, &handle.session, &handle.saved);
        self.sessions_changed();
        Ok(())
    }

    /// A window was destroyed (`label` is its Tauri label). A game window's
    /// session ends with it, as [`close_session`](Self::close_session)
    /// does, unless the frontend closed it already or it was docked in
    /// the lobby (the window's Dock).
    pub fn window_closed(&self, label: &str) {
        if let Some(id) = game_window_session(label)
            && !self.docked().contains(&id)
        {
            let _ = self.close_session(id);
        }
    }

    pub fn list_sessions(&self) -> Vec<SessionId> {
        self.sessions().keys().copied().collect()
    }

    pub fn get_state(&self, id: SessionId) -> Result<SessionView, ApiError> {
        self.read(id, Session::view)
    }

    pub fn new_game(&self, id: SessionId) -> Result<(), ApiError> {
        self.handle(id)?.stop_watching();
        self.mutate(id, |s| {
            s.new_game();
            Ok(Vec::new())
        })
    }

    /// A new game in the session from a set position (the position
    /// editor's Analyse).
    pub fn new_game_from(&self, id: SessionId, position: &PositionSpec) -> Result<(), ApiError> {
        let start = position.to_start()?;
        self.handle(id)?.stop_watching();
        self.mutate(id, |s| s.new_game_from(&start).map(|_| Vec::new()))
    }

    /// The position the session shows (before any turn being entered), for
    /// the position editor. During the setups it's the pieces placed so
    /// far, with gold to move at `2g`.
    pub fn editor_position(&self, id: SessionId) -> Result<PositionSpec, ApiError> {
        self.read(id, |s| PositionSpec::from_start(&s.shown_start()))
    }

    pub fn load_game(&self, id: SessionId, record: &str) -> Result<(), ApiError> {
        self.handle(id)?.stop_watching();
        self.mutate(id, |s| s.load(record).map(|_| Vec::new()))
    }

    pub fn export_game(
        &self,
        id: SessionId,
        main_line_only: bool,
        evals: bool,
        chances: bool,
    ) -> Result<String, ApiError> {
        self.read(id, |s| s.export_record(main_line_only, evals, chances))
    }

    pub fn goto_ply(&self, id: SessionId, ply: usize) -> Result<(), ApiError> {
        self.mutate(id, |s| s.goto(ply))
    }

    pub fn goto_node(&self, id: SessionId, node: NodeId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.goto_node(node))
    }

    pub fn goto_sibling(&self, id: SessionId, offset: isize) -> Result<(), ApiError> {
        self.mutate(id, |s| s.goto_sibling(offset))
    }

    pub fn goto_branch(&self, id: SessionId, forward: bool) -> Result<(), ApiError> {
        self.mutate(id, |s| s.goto_branch(forward))
    }

    pub fn set_comment(&self, id: SessionId, node: NodeId, text: &str) -> Result<(), ApiError> {
        self.mutate(id, |s| s.set_comment(node, text))
    }

    pub fn toggle_glyph(&self, id: SessionId, node: NodeId, glyph: Glyph) -> Result<(), ApiError> {
        self.mutate(id, |s| s.toggle_glyph(node, glyph))
    }

    pub fn toggle_collapsed(&self, id: SessionId, node: NodeId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.toggle_collapsed(node))
    }

    pub fn promote(&self, id: SessionId, node: NodeId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.promote(node))
    }

    pub fn demote(&self, id: SessionId, node: NodeId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.demote(node))
    }

    pub fn make_main_line(&self, id: SessionId, node: NodeId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.make_main_line(node))
    }

    pub fn delete_from(&self, id: SessionId, node: NodeId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.delete_from(node))
    }

    pub fn goto_live(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.goto_live();
            Ok(Vec::new())
        })
    }

    pub fn move_replay(&self, id: SessionId) -> Result<Option<MoveReplay>, ApiError> {
        self.read(id, Session::move_replay)
    }

    pub fn legal_targets(&self, id: SessionId, from: Square) -> Result<Vec<StepTarget>, ApiError> {
        self.read(id, |s| s.legal_targets(from))
    }

    pub fn try_step(&self, id: SessionId, from: Square, to: Square) -> Result<(), ApiError> {
        self.mutate(id, |s| s.try_step(from, to))
    }

    pub fn plan_route(
        &self,
        id: SessionId,
        from: Square,
        to: Square,
        path: &[Square],
    ) -> Result<Option<Vec<Square>>, ApiError> {
        self.read(id, |s| s.plan_route(from, to, path))
    }

    pub fn try_route(
        &self,
        id: SessionId,
        from: Square,
        to: Square,
        path: &[Square],
    ) -> Result<(), ApiError> {
        self.mutate(id, |s| s.try_route(from, to, path))
    }

    pub fn pass_turn(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.pass().map(|_| Vec::new()))
    }

    pub fn undo_step(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.undo_step())
    }

    pub fn cancel_turn(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| Ok(s.cancel_turn()))
    }

    /// Ends the turn being entered: plays it in a match on the user's move
    /// (or plays the shown plan's move), unless `plan` keeps it as a plan.
    pub fn commit_turn(&self, id: SessionId, plan: bool) -> Result<(), ApiError> {
        // A found puzzle move brings the solution's reply, animated.
        self.mutate(id, |s| s.commit_turn(plan).map(|_| s.take_puzzle_animation()))
    }

    /// Takes back played moves to the last human move (one ply between engines).
    pub fn take_back(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.take_back())
    }

    /// Asks the opponent in a game on a server to take back the user's last
    /// move.
    pub fn request_takeback(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.request_takeback().map(|_| Vec::new()))
    }

    /// Answers the opponent's takeback request in a game on a server.
    pub fn answer_takeback(&self, id: SessionId, accept: bool) -> Result<(), ApiError> {
        self.mutate(id, |s| s.answer_takeback(accept).map(|_| Vec::new()))
    }

    /// Whether a step after a full turn starts the other side's turn.
    pub fn set_continue_turns(&self, id: SessionId, on: bool) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.set_continue_turns(on);
            Ok(Vec::new())
        })
    }

    /// The analysis source the user chose last and the engine they
    /// analysed with last, for what a game shows without a running engine.
    pub fn set_analysis_source(
        &self,
        id: SessionId,
        source: Option<String>,
        engine: Option<String>,
    ) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.set_preferred_source(source, engine);
            Ok(Vec::new())
        })
    }

    pub fn setup_swap(&self, id: SessionId, a: Square, b: Square) -> Result<(), ApiError> {
        self.mutate(id, |s| s.setup_swap(a, b))
    }

    pub fn setup_set(&self, id: SessionId, key: &str) -> Result<(), ApiError> {
        let handle = self.handle(id)?;
        {
            let mut session = handle.lock();
            let animation = session.setup_set(key)?;
            emit_together(&handle.events, &session, animation);
        }
        handle.controller.poke();
        Ok(())
    }

    pub fn commit_setup(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.commit_setup().map(|_| Vec::new()))
    }

    pub fn start_match(&self, id: SessionId, spec: &MatchSpec) -> Result<(), ApiError> {
        let player = |p: &PlayerSpec| -> Result<Player, ApiError> {
            match p {
                PlayerSpec::Human => Ok(Player::Human),
                PlayerSpec::Engine { engine_id, options } => {
                    let e = self
                        .engines()
                        .get(engine_id)
                        .ok_or_else(|| ApiError::illegal(format!("unknown engine {engine_id:?}")))?;
                    Ok(Player::Engine {
                        id: e.id,
                        name: e.name,
                        options: options.clone().unwrap_or_default(),
                    })
                }
            }
        };
        let players = [player(&spec.gold)?, player(&spec.silver)?];
        let parse = |tc: &Option<String>| -> Result<Option<TimeControl>, ApiError> {
            match tc.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                Some(t) => {
                    t.parse().map(Some).map_err(|e| ApiError::illegal(format!("time control {t:?}: {e}")))
                }
                None => Ok(None),
            }
        };
        let tcs = [parse(&spec.gold_time_control)?, parse(&spec.silver_time_control)?];
        let start = spec.start.as_ref().map(PositionSpec::to_start).transpose()?;
        self.handle(id)?.stop_watching();
        self.mutate(id, |s| {
            s.start_match_from(players, tcs, spec.takebacks, start.as_ref()).map(|_| Vec::new())
        })
    }

    /// Stops the match (and following a gameroom game); the game stays.
    pub fn end_match(&self, id: SessionId) -> Result<(), ApiError> {
        self.handle(id)?.stop_watching();
        self.mutate(id, |s| {
            s.end_match();
            Ok(Vec::new())
        })
    }

    /// Turns analysis on with the engine `engine_id`, or off with `None`.
    /// Turning it on is refused while the user plays an online game.
    pub fn set_analysis(&self, id: SessionId, engine_id: Option<&str>) -> Result<(), ApiError> {
        let engine = engine_id.map(|e| self.analysis_engine(e)).transpose()?;
        self.mutate(id, |s| {
            s.set_analysis(engine)?;
            Ok(Vec::new())
        })
    }

    fn analysis_engine(&self, id: &str) -> Result<AnalysisEngine, ApiError> {
        let spec =
            self.engines().get(id).ok_or_else(|| ApiError::illegal(format!("unknown engine {id:?}")))?;
        Ok(AnalysisEngine { id: spec.id, name: spec.name, options: Vec::new() })
    }

    /// Starts going through `side`'s mistakes ([`Session::start_retro`]),
    /// with engine `engine_id` to judge the moves tried.
    pub fn start_retro(&self, id: SessionId, side: Color, engine_id: Option<&str>) -> Result<(), ApiError> {
        let engine = engine_id.map(|e| self.analysis_engine(e)).transpose()?;
        self.mutate(id, |s| s.start_retro(side, engine).map(|_| Vec::new()))
    }

    pub fn retro_action(&self, id: SessionId, action: RetroAction) -> Result<(), ApiError> {
        let handle = self.handle(id)?;
        {
            let mut session = handle.lock();
            session.retro_action(action)?;
            // The answer is played on the board, from the mistake's position.
            match session.move_replay().filter(|_| action == RetroAction::Answer) {
                Some(replay) => emit_replay(&handle.events, &session, replay),
                None => emit_session(&handle.events, &session, Vec::new(), None),
            }
        }
        handle.controller.poke();
        Ok(())
    }

    /// The shown source's analysis of the game as an analysis file, written
    /// to `path`, or returned as its text without one.
    pub fn export_analysis(&self, id: SessionId, path: Option<&str>) -> Result<String, ApiError> {
        let text = self.read(id, |s| s.export_analysis())??.to_json();
        match path {
            Some(p) => {
                std::fs::write(p, &text).map_err(|e| ApiError::state(format!("{p}: {e}")))?;
                Ok(String::new())
            }
            None => Ok(text),
        }
    }

    /// Sets what a running engine searches (switching one that runs) and
    /// a run over the game's budget in seconds (`None`: until stopped);
    /// `chosen`: the user picked it, rather than a board starting with
    /// the remembered setting.
    pub fn set_analysis_mode(
        &self,
        id: SessionId,
        mode: AnalysisMode,
        budget: Option<u32>,
        chosen: bool,
    ) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.set_analysis_mode(mode, budget.map(|b| Duration::from_secs(b.into())), chosen);
            Ok(Vec::new())
        })
    }

    /// Opens analysis without starting an engine, or closes it.
    pub fn set_analysis_open(&self, id: SessionId, open: bool) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.set_analysis_open(open)?;
            Ok(Vec::new())
        })
    }

    /// Starts a run of analysis over the main line, `budget` seconds in
    /// all, or until stopped (`None`).
    pub fn start_sweep(&self, id: SessionId, budget: Option<u32>) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.start_sweep(budget.map(|b| Duration::from_secs(b.into())))?;
            Ok(Vec::new())
        })
    }

    /// Has the run refine `node`'s move next.
    pub fn focus_sweep(&self, id: SessionId, node: NodeId) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.focus_sweep(node)?;
            Ok(Vec::new())
        })
    }

    /// Ends the run of analysis over the main line.
    pub fn stop_sweep(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.stop_sweep();
            Ok(Vec::new())
        })
    }

    /// Adds analysis's marks on the main line to the game.
    pub fn annotate_game(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.annotate_game()?;
            Ok(Vec::new())
        })
    }

    /// Adds moves as a line from `from` and shows its end (see
    /// [`Session::add_line`]).
    pub fn add_line(&self, id: SessionId, from: NodeId, moves: &[String]) -> Result<(), ApiError> {
        self.mutate(id, |s| s.add_line(from, moves))
    }

    pub fn preview_line(
        &self,
        id: SessionId,
        from: NodeId,
        moves: &[String],
    ) -> Result<PositionView, ApiError> {
        self.read(id, |s| s.preview_line(from, moves))?
    }

    /// Sets the options for this game of the engine playing `side`.
    pub fn set_engine_options(
        &self,
        id: SessionId,
        side: Color,
        options: Vec<EngineOption>,
    ) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.set_engine_options(side, options)?;
            Ok(Vec::new())
        })
    }

    /// Sets the analysis engine's options for this session.
    pub fn set_analysis_options(&self, id: SessionId, options: Vec<EngineOption>) -> Result<(), ApiError> {
        self.mutate(id, |s| {
            s.set_analysis_options(options)?;
            Ok(Vec::new())
        })
    }

    /// Presses the button option `name` of the engine playing `side`, or of
    /// the analysis engine with `None`.
    pub fn press_engine_button(
        &self,
        id: SessionId,
        side: Option<Color>,
        name: String,
    ) -> Result<(), ApiError> {
        if name.is_empty() || name.contains(char::is_whitespace) {
            return Err(ApiError::illegal(format!("not an option name: {name:?}")));
        }
        self.handle(id)?.controller.press(side, name);
        Ok(())
    }

    pub fn engine_move_now(&self, id: SessionId) -> Result<(), ApiError> {
        self.handle(id)?.controller.move_now();
        Ok(())
    }

    pub fn list_engines(&self) -> Vec<EngineSpec> {
        self.engines().list()
    }

    pub fn save_engine(&self, spec: EngineSpec) -> Result<EngineSpec, ApiError> {
        self.engines().save(spec)
    }

    /// Removes an engine; one installed from a manifest takes its
    /// downloaded files with it.
    pub fn delete_engine(&self, id: &str) -> Result<(), ApiError> {
        let mut engines = self.engines();
        let gone = engines.get(id);
        engines.delete(id)?;
        let remaining = engines.list();
        drop(engines);
        match gone {
            Some(spec) => self.catalog().remove_files(&spec, &remaining),
            None => Ok(()),
        }
    }

    /// The engine manifests added and suggested, with what's installed.
    pub fn engine_catalog(&self) -> EngineCatalogView {
        let engines = self.engines().list();
        self.catalog().view(&engines)
    }

    fn catalog(&self) -> MutexGuard<'_, EngineCatalog> {
        self.catalog.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds an engine manifest from a URL (fetched) or a file's text,
    /// replacing one with the same id.
    pub async fn add_engine_manifest(
        &self,
        url: Option<&str>,
        text: Option<&str>,
    ) -> Result<EngineCatalogView, ApiError> {
        match (url.filter(|u| !u.trim().is_empty()), text) {
            (Some(url), _) => {
                engine_install::add_url(&self.catalog, url).await?;
            }
            (None, Some(text)) => {
                self.catalog().add_text(text)?;
            }
            (None, None) => return Err(ApiError::illegal("give a manifest's address or file")),
        }
        Ok(self.engine_catalog())
    }

    /// Forgets an engine manifest; an engine installed from it stays.
    pub fn remove_engine_manifest(&self, id: &str) -> Result<EngineCatalogView, ApiError> {
        self.catalog().remove(id)?;
        Ok(self.engine_catalog())
    }

    /// Fetches a manifest's newest release (nothing is installed).
    pub async fn refresh_engine_manifest(&self, id: &str) -> Result<EngineCatalogView, ApiError> {
        engine_install::refresh(&self.catalog, id).await?;
        Ok(self.engine_catalog())
    }

    /// Downloads and installs a manifest's release for this computer, and
    /// adds the engine (or updates the one installed from it before).
    pub async fn install_engine(&self, id: &str) -> Result<EngineSpec, ApiError> {
        engine_install::install(&self.catalog, &self.engines, id).await
    }

    /// Starts the engine to check it speaks AEI, and reports its identity.
    pub async fn test_engine(spec: &EngineSpec) -> Result<EngineIdentity, ApiError> {
        engines::probe(spec).await
    }

    pub fn gameroom_status(&self) -> GameroomStatus {
        self.gameroom.status()
    }

    /// Logs in to arimaa.com. An empty password uses the saved one; with
    /// `remember` the login is saved (the password obfuscated), and without
    /// it any saved login is forgotten.
    pub async fn gameroom_login(
        &self,
        username: &str,
        password: &str,
        remember: bool,
    ) -> Result<GameroomStatus, ApiError> {
        let status = self.gameroom.login(username, password, remember).await?;
        self.gameroom.watch_lobby();
        Ok(status)
    }

    /// Invites `who` to a game with the user as `side`; the answer comes as
    /// `gameroom://invitation`.
    pub async fn invite_gameroom_player(
        &self,
        who: &str,
        side: Color,
        time_control: &str,
        rated: bool,
        message: &str,
    ) -> Result<(), ApiError> {
        self.gameroom.invite(who, side, time_control, rated, message).await
    }

    /// Accepts an invitation (the inviter's id and its time) and plays the
    /// game it makes in session `id`.
    pub async fn accept_gameroom_invitation(
        &self,
        id: SessionId,
        other_id: &str,
        created: &str,
    ) -> Result<(), ApiError> {
        let handle = self.handle(id)?;
        let target = gameroom::Target {
            session: handle.session.clone(),
            controller: handle.controller.clone(),
            events: handle.events.clone(),
        };
        let watch = gameroom::accept(&self.gameroom, other_id, created, target).await?;
        let old = handle.watch().replace(watch);
        drop(old);
        Ok(())
    }

    /// Declines an invitation (the inviter's id and its time).
    pub async fn decline_gameroom_invitation(
        &self,
        other_id: &str,
        created: &str,
        reason: &str,
    ) -> Result<(), ApiError> {
        self.gameroom.decline_invite(other_id, created, reason).await
    }

    /// Cancels the user's invitation (the invited player's id and its time).
    pub async fn cancel_gameroom_invitation(&self, other_id: &str, created: &str) -> Result<(), ApiError> {
        self.gameroom.cancel_invite(other_id, created).await
    }

    pub async fn gameroom_logout(&self) -> Result<(), ApiError> {
        self.gameroom.logout().await
    }

    /// The games being played in the gameroom now, and the last few
    /// finished.
    pub async fn gameroom_games(&self) -> Result<GameroomGames, ApiError> {
        self.gameroom.games().await
    }

    /// The app's version, for the Help panel.
    pub fn app_version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }

    /// Whether the system uses a 12- or a 24-hour clock, as far as it says.
    pub fn system_clock(&self) -> SystemClock {
        crate::clock_format::system_clock()
    }

    /// Whether this build checks for new releases (see `update.rs`).
    pub fn update_checks(&self) -> bool {
        crate::update::BUILT_IN
    }

    /// The newest release, if it's newer than this app.
    pub async fn check_for_update(&self) -> Result<Option<UpdateView>, ApiError> {
        crate::update::check(&self.app_version()).await
    }

    /// Opens a web page in the system's browser (links in the gameroom's
    /// announcements). Only http(s) URLs.
    pub fn open_url(&self, url: &str) -> Result<(), ApiError> {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(ApiError::state("only web pages can be opened"));
        }
        open::that_detached(url).map_err(|e| ApiError::state(format!("couldn't open {url}: {e}")))
    }

    /// Puts text on the system clipboard. The webview's own clipboard
    /// (`navigator.clipboard`) refuses writes in WebKitGTK at times, even
    /// from a click.
    pub fn copy_text(&self, text: &str) -> Result<(), ApiError> {
        let failed = |e: arboard::Error| ApiError::state(format!("couldn't copy: {e}"));
        let mut clipboard = self.clipboard.lock().unwrap();
        if clipboard.is_none() {
            *clipboard = Some(arboard::Clipboard::new().map_err(failed)?);
        }
        clipboard.as_mut().unwrap().set_text(text).map_err(failed)
    }

    /// The gameroom's chat room as it stands (see `chatroom.rs`).
    pub fn chatroom_state(&self) -> ChatRoomView {
        self.gameroom.chat.view()
    }

    /// Enters the gameroom's chat room. `auto_leave` says whether to leave
    /// it for games that call for that (rated games between people that
    /// aren't postal, and event games).
    pub async fn enter_chatroom(&self, auto_leave: bool) -> Result<ChatRoomView, ApiError> {
        self.gameroom.chat.set_auto_leave(auto_leave);
        self.gameroom.enter_chat().await
    }

    pub async fn leave_chatroom(&self) -> Result<(), ApiError> {
        self.gameroom.chat.leave(None).await
    }

    /// `text` as the chat room would show it, for a preview of a message
    /// being written.
    pub fn format_chat_message(&self, text: &str) -> ChatMessageView {
        chatroom::message_view(text)
    }

    /// Says `text` in the chat room, in `color` (`rrggbb`).
    pub async fn say_in_chatroom(&self, text: &str, color: &str) -> Result<(), ApiError> {
        self.gameroom.chat.say(text, color).await
    }

    /// How each day of a month stands in the local chat archive.
    pub fn chat_archive_month(&self, year: i32, month: u32) -> Result<ChatArchiveMonth, ApiError> {
        self.gameroom.archive.month(year, month)
    }

    /// A day (`YYYY-MM-DD`) of the chat archive; with `fetch`, what the
    /// local archive lacks of it is asked of arimaa.com first.
    pub async fn chat_archive_day(&self, date: &str, fetch: bool) -> Result<ChatArchiveDay, ApiError> {
        self.gameroom.archive.day(date, fetch).await
    }

    /// The chat room's log before `until`, less its last `skip` events:
    /// what the room's own log has scrolled past. What the local archive
    /// lacks is asked of arimaa.com, within a limit.
    pub async fn chat_archive_earlier(&self, until: i64, skip: u32) -> Result<ChatArchiveEarlier, ApiError> {
        self.gameroom.archive.earlier(until, skip).await
    }

    /// Whether the chat room's panel is in view (it's asked more often).
    pub fn set_chatroom_active(&self, active: bool) {
        self.gameroom.chat.set_active(active);
    }

    /// Sets the setup every session's drafts start from (a key, as
    /// `parse_setup_key` reads it; `None` for arimaa.com's default). Drafts
    /// still as they started take it at once.
    pub fn set_default_setup(&self, key: Option<String>) -> Result<(), ApiError> {
        if let Some(key) = &key {
            crate::session::check_setup_key(key)?;
        }
        *self.default_setup.lock().unwrap_or_else(|e| e.into_inner()) = key.clone();
        let handles: Vec<_> = self.sessions().values().cloned().collect();
        for handle in handles {
            let mut session = handle.lock();
            if session.set_default_setup(key.clone())? {
                emit_session(&handle.events, &session, Vec::new(), None);
            }
        }
        Ok(())
    }

    pub fn set_chatroom_auto_leave(&self, on: bool) {
        self.gameroom.chat.set_auto_leave(on);
    }

    /// The gameroom's lists as last fetched, without asking the server.
    pub fn gameroom_last_games(&self) -> Option<GameroomGames> {
        self.gameroom.last_games()
    }

    /// The gameroom's players whose username or real name contains `text`.
    pub async fn search_gameroom_players(&self, text: &str) -> Result<Vec<PlayerMatchView>, ApiError> {
        self.gameroom.search_players(text).await
    }

    /// The postal games being played in the gameroom.
    pub async fn gameroom_postal_games(&self) -> Result<Vec<PostalGameView>, ApiError> {
        self.gameroom.postal_games().await
    }

    /// The bots arimaa.com runs, with the user's record against each.
    /// arimaa.com's puzzle list (fetched once, or again with `refresh`).
    pub async fn puzzle_list(&self, refresh: bool) -> Result<Vec<PuzzleGroupView>, ApiError> {
        self.puzzles.list(refresh).await
    }

    /// Opens arimaa.com puzzle `puzzle` (`p4`) in the session, from its
    /// answer file: the position, with the solution to check moves against.
    pub async fn open_puzzle(&self, id: SessionId, puzzle: &str) -> Result<(), ApiError> {
        let text = self.puzzles.answer(puzzle).await?;
        let game = howdah_arimaa::ViewerGame::parse(&text)?;
        let meta = PuzzleMeta { id: Some(puzzle.to_string()), title: self.puzzles.title(puzzle).await };
        self.handle(id)?.stop_watching();
        self.mutate(id, |s| {
            s.load_puzzle(game, meta);
            Ok(Vec::new())
        })
    }

    /// Fetches the puzzle's page for its hint (and author), once.
    pub async fn puzzle_hint(&self, id: SessionId) -> Result<(), ApiError> {
        let Some(puzzle) = self.read(id, Session::puzzle_needs_hint)? else { return Ok(()) };
        let page = self.puzzles.page(&puzzle).await?;
        self.mutate(id, |s| {
            s.set_puzzle_page(page.hint, page.author);
            Ok(Vec::new())
        })
    }

    pub fn puzzle_answer(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.show_puzzle_answer().map(|_| Vec::new()))
    }

    pub fn puzzle_retry(&self, id: SessionId) -> Result<(), ApiError> {
        self.mutate(id, |s| s.puzzle_retry().map(|_| Vec::new()))
    }

    pub async fn gameroom_server_bots(&self) -> Result<ServerBotsView, ApiError> {
        self.gameroom.server_bots().await
    }

    /// What a server bot's page (`ServerBotView.page`) says about it.
    pub async fn gameroom_bot_info(&self, page: &str) -> Result<BotInfoView, ApiError> {
        self.gameroom.bot_info(page).await
    }

    /// Starts server bot `name` (its page `page`) playing `bot_side`, and
    /// waits for the game it opens (see `Gameroom::start_bot`). The user
    /// joins it with [`Backend::play_gameroom_game`].
    pub async fn start_gameroom_bot(
        &self,
        page: &str,
        name: &str,
        bot_side: Color,
    ) -> Result<StartedBotView, ApiError> {
        self.gameroom.start_bot(page, name, bot_side).await
    }

    /// A gameroom player's finished games, newest first, 50 from `offset`.
    pub async fn gameroom_player_games(
        &self,
        player_id: &str,
        offset: u32,
    ) -> Result<PlayerGamesView, ApiError> {
        let mut page = self.gameroom.player_games(player_id, offset).await?;
        page.games = self.rate_past_games(page.games).await;
        Ok(page)
    }

    /// What an arimaa.com player's page says about them.
    pub async fn gameroom_player_profile(&self, player_id: &str) -> Result<PlayerProfileView, ApiError> {
        self.gameroom.player_profile(player_id).await
    }

    /// The arimaa.com player who goes by `username` (in any case): from
    /// the game database when it knows them, which asks the server
    /// nothing, else from their page.
    pub async fn gameroom_find_player(&self, username: &str) -> Result<PlayerMatchView, ApiError> {
        let library = self.library.clone();
        let wanted = username.to_string();
        let known = tauri::async_runtime::spawn_blocking(move || library.arimaa_player_named(&wanted))
            .await
            .ok()
            .flatten();
        match known {
            Some((id, username)) => Ok(PlayerMatchView { id, username, name: None }),
            None => self.gameroom.player_named(username).await,
        }
    }

    /// An arimaa.com player's rating before each rated game, oldest first.
    pub async fn gameroom_rating_history(&self, username: &str) -> Result<Vec<RatingPointView>, ApiError> {
        self.gameroom.rating_history(username).await
    }

    /// An arimaa.com player's record by opponent: rated or unrated games
    /// only, and bots or humans only, when given.
    pub async fn gameroom_player_record(
        &self,
        player_id: &str,
        rated: Option<bool>,
        bots: Option<bool>,
    ) -> Result<PlayerRecordView, ApiError> {
        let record = self.gameroom.player_record(player_id, RecordFilter { rated, bots }).await?;
        Ok(self.rate_opponents(record).await)
    }

    /// Fills in the opponents' ratings from the game database, when it
    /// has the whole archive (`Library::arimaa_player_ratings`).
    async fn rate_opponents(&self, mut record: PlayerRecordView) -> PlayerRecordView {
        let library = self.library.clone();
        let ids: Vec<String> = record.opponents.iter().filter_map(|o| o.opponent_id.clone()).collect();
        let found = tauri::async_runtime::spawn_blocking(move || {
            library.arimaa_player_ratings(&ids.iter().map(String::as_str).collect::<Vec<_>>())
        })
        .await
        .ok()
        .flatten();
        let Some(found) = found else { return record };
        record.ratings = true;
        for o in &mut record.opponents {
            if let Some(&(rating, at)) = o.opponent_id.as_ref().and_then(|id| found.get(id)) {
                o.rating = Some(rating);
                o.rating_at = at;
            }
        }
        record
    }

    /// An arimaa.com player's games against another, newest first.
    pub async fn gameroom_games_against(
        &self,
        player_id: &str,
        opponent_id: &str,
        rated: Option<bool>,
        bots: Option<bool>,
    ) -> Result<Vec<PastGameView>, ApiError> {
        let games = self.gameroom.games_against(player_id, opponent_id, RecordFilter { rated, bots }).await?;
        Ok(self.rate_past_games(games).await)
    }

    /// The last 100 games finished in the gameroom, newest first.
    pub async fn gameroom_recent_games(&self) -> Result<Vec<PastGameView>, ApiError> {
        let games = self.gameroom.recent_games().await?;
        Ok(self.rate_past_games(games).await)
    }

    /// Fills in past games' ratings before the game from the game
    /// database, for the games it has (the base database has them all up
    /// to its last update). A game it doesn't have keeps none.
    async fn rate_past_games(&self, mut games: Vec<PastGameView>) -> Vec<PastGameView> {
        let library = self.library.clone();
        let gids: Vec<String> = games.iter().map(|g| g.gid.clone()).collect();
        let found = tauri::async_runtime::spawn_blocking(move || {
            library.arimaa_ratings(&gids.iter().map(String::as_str).collect::<Vec<_>>())
        })
        .await
        .unwrap_or_default();
        for g in &mut games {
            if let Some([gold, silver]) = found.get(&g.gid) {
                g.gold_rating = gold.map(|r| r.to_string());
                g.silver_rating = silver.map(|r| r.to_string());
            }
        }
        games
    }

    /// The comments on a finished arimaa.com game, oldest first.
    pub async fn gameroom_game_comments(&self, gid: &str) -> Result<Vec<GameCommentView>, ApiError> {
        self.gameroom.game_comments(gid).await
    }

    /// The engine test daemon's state; the first call starts passing on
    /// its events (`tourney://changed`).
    pub async fn tourney_status(&self) -> TourneyStatusView {
        self.tourney.status().await
    }

    pub async fn tourney_tests(&self) -> Result<Vec<TestView>, ApiError> {
        self.tourney.tests().await
    }

    pub async fn tourney_test(&self, id: &str) -> Result<TestDetailView, ApiError> {
        self.tourney.test(id).await
    }

    /// An SPSA run's steps after the first `skip`.
    pub async fn tourney_spsa_history(&self, id: &str, skip: usize) -> Result<Vec<SpsaStepView>, ApiError> {
        self.tourney.spsa_history(id, skip).await
    }

    /// Adds a test of two engines from the engine list (or a pool of them)
    /// to the daemon's queue.
    pub async fn tourney_submit(&self, spec: NewTestSpec) -> Result<TestView, ApiError> {
        let engines = {
            let registry = self.engines();
            let find = |id: &str| registry.get(id).ok_or_else(|| ApiError::state(format!("no engine {id}")));
            spec.engines.iter().map(|id| find(id)).collect::<Result<Vec<_>, _>>()?
        };
        self.tourney.submit(spec, engines).await
    }

    /// Adds an engine from the engine list to a pool.
    pub async fn tourney_add_engine(&self, id: &str, engine: &str) -> Result<TestView, ApiError> {
        let spec =
            self.engines().get(engine).ok_or_else(|| ApiError::state(format!("no engine {engine}")))?;
        self.tourney.add_engine(id, spec).await
    }

    /// Retires a pool's engine (by its name in the pool), or brings it back.
    pub async fn tourney_set_engine_retired(
        &self,
        id: &str,
        name: &str,
        retired: bool,
    ) -> Result<TestView, ApiError> {
        self.tourney.set_engine_retired(id, name, retired).await
    }

    /// Pauses, resumes or stops a test (`action`).
    pub async fn tourney_control(&self, id: &str, action: &str) -> Result<TestView, ApiError> {
        self.tourney.control(id, action).await
    }

    pub async fn tourney_set_priority(&self, id: &str, priority: i32) -> Result<TestView, ApiError> {
        self.tourney.set_priority(id, priority).await
    }

    /// Changes how many of a test's games may run at once.
    pub async fn tourney_set_concurrency(&self, id: &str, concurrency: u32) -> Result<TestView, ApiError> {
        self.tourney.set_concurrency(id, concurrency).await
    }

    pub async fn tourney_set_max_pairs(
        &self,
        id: &str,
        max_pairs: Option<u32>,
    ) -> Result<TestView, ApiError> {
        self.tourney.set_max_pairs(id, max_pairs).await
    }

    /// Changes the chance of deciding within the pair limit below which a
    /// test ends undecided (None: it plays on to the limit).
    pub async fn tourney_set_undecided_below(
        &self,
        id: &str,
        cutoff: Option<f64>,
    ) -> Result<TestView, ApiError> {
        self.tourney.set_undecided_below(id, cutoff).await
    }

    /// Archives (zips) or deletes a test that isn't active; the archive's
    /// path, when archived.
    pub async fn tourney_remove(&self, id: &str, archive: bool) -> Result<Option<String>, ApiError> {
        self.tourney.remove(id, archive).await
    }

    /// The daemon's archived tests, newest first.
    pub async fn tourney_archived(&self) -> Result<Vec<ArchivedTestView>, ApiError> {
        self.tourney.archived().await
    }

    /// Puts an archived test back in the daemon's queue.
    pub async fn tourney_restore(&self, file: &str) -> Result<TestView, ApiError> {
        self.tourney.restore(file).await
    }

    pub async fn tourney_delete_archived(&self, file: &str) -> Result<(), ApiError> {
        self.tourney.delete_archived(file).await
    }

    pub async fn tourney_set_slots(&self, slots: u32) -> Result<(), ApiError> {
        self.tourney.set_slots(slots).await
    }

    pub async fn tourney_start_daemon(&self, slots: u32) -> Result<(), ApiError> {
        self.tourney.start_daemon(slots).await
    }

    pub async fn tourney_shutdown(&self, now: bool) -> Result<(), ApiError> {
        self.tourney.shutdown(now).await
    }

    pub async fn tourney_cancel_shutdown(&self) -> Result<(), ApiError> {
        self.tourney.cancel_shutdown().await
    }

    /// Opens a test's game in session `id`: a running one is followed
    /// (moves and clocks from the daemon), a finished one loaded whole.
    pub async fn open_tourney_game(
        &self,
        id: SessionId,
        test: &str,
        pair: u32,
        game: u8,
    ) -> Result<(), ApiError> {
        let handle = self.handle(id)?;
        handle.stop_watching();
        let opened = self
            .tourney
            .open_game(
                handle.session.clone(),
                handle.controller.clone(),
                handle.events.clone(),
                test,
                pair,
                game,
            )
            .await?;
        match opened {
            tourney::Opened::Following => Ok(()),
            tourney::Opened::Finished(record, tag) => self.mutate(id, |s| {
                s.load_record_from_start(record);
                s.set_test_game(tag);
                Ok(Vec::new())
            }),
        }
    }

    /// The engine output kept for session `id`'s game, oldest first, for an
    /// engine panel that opens after it was sent.
    pub fn engine_output(&self, id: SessionId) -> Result<Vec<EngineOutput>, ApiError> {
        self.read(id, Session::engine_output)
    }

    /// Follows test `test` in session `id`: opens its most recently started
    /// running game that no other session shows (the daemon lists them in
    /// the order they started), so windows following one test watch
    /// different games. False when there's none.
    pub async fn follow_tourney_test(&self, id: SessionId, test: &str) -> Result<bool, ApiError> {
        let _picking = self.following.lock().await;
        let detail = self.tourney.test(test).await?;
        let shown: Vec<(u32, u8)> = self
            .sessions()
            .iter()
            .filter(|(other, _)| **other != id)
            .filter_map(|(_, h)| {
                let s = h.lock();
                s.test_game().filter(|g| g.test == test).map(|g| (g.pair, g.game))
            })
            .collect();
        let next = detail.test.running.iter().rev().find(|r| !shown.contains(&(r.pair, r.game)));
        let Some(next) = next else { return Ok(false) };
        self.open_tourney_game(id, test, next.pair, next.game).await?;
        Ok(true)
    }

    /// Opens arimaa.com game `gid` in session `id`. A live game (its
    /// gameroom id) is followed as a viewer: the session becomes that game,
    /// and moves, clocks and the result arrive as the server reports them
    /// (see `gameroom.rs`). A finished game (its permanent id) is loaded
    /// whole.
    ///
    /// With `finished`, `gid` is known to be a permanent id (a finished
    /// game's list or link gave it), so the game database is asked first
    /// and arimaa.com only if it hasn't the game. A finished game fetched
    /// is kept there.
    pub async fn open_gameroom_game(&self, id: SessionId, gid: &str, finished: bool) -> Result<(), ApiError> {
        let handle = self.handle(id)?;
        let gid = gid.trim();
        if finished && let Some((db_id, record)) = self.library.arimaa_game(gid) {
            handle.stop_watching();
            return self.mutate(id, |s| {
                s.load_record_from_start(record);
                s.set_db_id(Some(db_id));
                Ok(Vec::new())
            });
        }
        let target = gameroom::Target {
            session: handle.session.clone(),
            controller: handle.controller.clone(),
            events: handle.events.clone(),
        };
        match gameroom::open(&self.gameroom, gid, target).await? {
            gameroom::Open::Watching(watch) => {
                // An earlier watch's task ends as it's dropped, without a
                // "stopped" event, which would hide the new one.
                let old = handle.watch().replace(watch);
                drop(old);
                Ok(())
            }
            gameroom::Open::Finished(record) => {
                handle.stop_watching();
                let db_id = self.library.keep_fetched(&record);
                self.mutate(id, |s| {
                    s.load_record_from_start(record);
                    s.set_db_id(db_id);
                    Ok(Vec::new())
                })
            }
        }
    }

    /// A page of the game list: `limit` games matching `filter`, newest
    /// first, after skipping `offset`.
    /// Runs on a blocking thread, since a filter by setup reads every
    /// game.
    pub async fn library_games(
        &self,
        filter: LibraryFilter,
        offset: u32,
        limit: u32,
    ) -> Result<LibraryPageView, ApiError> {
        let library = self.library.clone();
        tauri::async_runtime::spawn_blocking(move || library.page(&filter, offset, limit.min(500)))
            .await
            .map_err(|e| ApiError::state(format!("the game list stopped: {e}")))?
    }

    /// The setup explorer (`Library::setups`): the `limit` most played
    /// setups at `level` (`gold`, `silver`, or `replies` to gold setup
    /// `gold`) among the games `filter` lets through, or groups of them
    /// (`group`, `within`).
    pub async fn library_setups(
        &self,
        filter: LibraryFilter,
        level: String,
        gold: Option<String>,
        group: SetupGroupSpec,
        limit: u32,
    ) -> Result<SetupStatsView, ApiError> {
        let library = self.library.clone();
        tauri::async_runtime::spawn_blocking(move || {
            library.setups(&filter, &level, gold.as_deref(), &group, limit.min(1000) as usize)
        })
        .await
        .map_err(|e| ApiError::state(format!("the setup explorer stopped: {e}")))?
    }

    /// The game database's move tree at session `id`'s shown position,
    /// over the games `filter` lets through: the `limit` most played
    /// moves next. Refused while the user plays an online game. Runs on
    /// a blocking thread, since it replays the games.
    pub async fn explore_library(
        &self,
        id: SessionId,
        filter: LibraryFilter,
        limit: u32,
    ) -> Result<ExplorerView, ApiError> {
        let ((node, position, ply), exclude) = self
            .read(id, |s| s.explorer_position().map(|p| (p, s.db_id())))?
            .ok_or_else(|| ApiError::state("the game database isn't open during an online game you play"))?;
        let library = self.library.clone();
        tauri::async_runtime::spawn_blocking(move || {
            library.explore(&filter, node, position, ply, exclude, limit.min(500) as usize)
        })
        .await
        .map_err(|e| ApiError::state(format!("the explorer stopped: {e}")))?
    }

    /// The setup explorer's move tree after gold setup `gold`, silver's
    /// reply `reply` and `moves` (`Library::line`). Runs on a blocking
    /// thread.
    pub async fn library_line(
        &self,
        filter: LibraryFilter,
        gold: String,
        reply: String,
        moves: Vec<String>,
        limit: u32,
    ) -> Result<ExplorerView, ApiError> {
        let library = self.library.clone();
        tauri::async_runtime::spawn_blocking(move || {
            library.line(&filter, &gold, &reply, &moves, limit.min(500) as usize)
        })
        .await
        .map_err(|e| ApiError::state(format!("the explorer stopped: {e}")))?
    }

    /// Opens game `game` from the game database in session `id`, showing
    /// the position after `ply` moves if given (else the start). A game
    /// known only by its header is fetched from arimaa.com.
    pub async fn open_library_game(
        &self,
        id: SessionId,
        game: i64,
        ply: Option<usize>,
    ) -> Result<(), ApiError> {
        match self.library.record(game)? {
            Ok(record) => {
                self.handle(id)?.stop_watching();
                self.mutate(id, |s| {
                    s.load_record_from_start(record);
                    s.set_db_id(Some(game));
                    if let Some(ply) = ply {
                        s.goto(ply)?;
                    }
                    Ok(Vec::new())
                })
            }
            Err(gid) => self.open_gameroom_game(id, &gid, true).await,
        }
    }

    /// The base game database: what's installed and what's available.
    /// The base database's state; `check` fetches the manifest even if
    /// it was checked today.
    pub async fn base_status(&self, check: bool) -> crate::base::BaseStatus {
        self.base.status(&self.library, check).await
    }

    /// Downloads the newest base game database and merges it in.
    pub async fn install_base(&self) -> Result<String, ApiError> {
        self.base.install(self.library.clone(), self.events.clone()).await
    }

    /// Installs new games from the base game database by itself, when
    /// that's only small deltas onto an installed base (`Base::auto_update`).
    pub async fn auto_update_base(&self) -> Result<Option<String>, ApiError> {
        self.base.auto_update(self.library.clone(), self.events.clone()).await
    }

    /// Exports a selection of the game database to a new file at `path`.
    /// Runs on a blocking thread.
    pub async fn library_export(
        &self,
        spec: crate::dto::LibraryExportSpec,
        path: String,
    ) -> Result<crate::dto::LibraryExportView, ApiError> {
        let library = self.library.clone();
        tauri::async_runtime::spawn_blocking(move || library.export(&spec, std::path::Path::new(&path)))
            .await
            .map_err(|e| ApiError::state(format!("the export stopped: {e}")))?
    }

    /// Imports a game database file or a record file at `path` into the
    /// game database. Runs on a blocking thread.
    /// Boards showing a game the import joined into take the joined game
    /// in, or their next save would write over what it added.
    /// `earlier` (`replace`, `keep`, or none to ask) says what to do with
    /// lines a game here already has from the file's source, such as an
    /// earlier analysis by the same engine: asked, nothing is imported if
    /// there are any, and the view lists them (`undecided`).
    pub async fn library_import(
        &self,
        path: String,
        earlier: Option<String>,
    ) -> Result<crate::dto::LibraryImportView, ApiError> {
        let how = match earlier.as_deref() {
            None | Some("ask") => howdah_db::EarlierLines::Ask,
            Some("keep") => howdah_db::EarlierLines::Keep,
            Some("replace") => howdah_db::EarlierLines::Replace,
            Some(other) => return Err(ApiError::state(format!("unknown choice for earlier lines: {other}"))),
        };
        let library = self.library.clone();
        let handles: Vec<Arc<SessionHandle>> = self.sessions().values().cloned().collect();
        let (view, joined) = tauri::async_runtime::spawn_blocking(move || {
            // Saved first, so the import joins into what the boards show.
            for h in &handles {
                library::save_session(&library, &h.session, &h.saved);
            }
            library.import(std::path::Path::new(&path), how)
        })
        .await
        .map_err(|e| ApiError::state(format!("the import stopped: {e}")))??;
        let replaced: std::collections::HashSet<i64> = if how == howdah_db::EarlierLines::Replace {
            view.earlier.iter().map(|e| e.game).collect()
        } else {
            Default::default()
        };
        self.take_joined(&joined, &replaced);
        self.look_up_imported_evals(&view);
        Ok(view)
    }

    /// The analysis file a chat link leads to, if it leads to one
    /// (`analysis_link::probe`): its address, else `None`.
    pub async fn analysis_link(&self, url: String) -> Option<String> {
        crate::analysis_link::probe(&url).await
    }

    /// Fetches the analysis file at `file` (from [`Backend::analysis_link`])
    /// and imports it into the game database, keeping lines already there
    /// from its source, as an Import… of the file would. Says which game
    /// to open and the source to show. A file whose run goes on is
    /// remembered, to be fetched again later ([`Backend::refresh_analysis_link`]).
    pub async fn import_analysis_link(&self, file: String) -> Result<crate::dto::AnalysisLinkView, ApiError> {
        let text = match crate::analysis_link::fetch_file(&file).await {
            Ok(text) => text,
            Err(e) => {
                self.links.failed(&file, unix_now());
                return Err(e);
            }
        };
        let library = self.library.clone();
        let handles: Vec<Arc<SessionHandle>> = self.sessions().values().cloned().collect();
        let name = file.clone();
        let imported = tauri::async_runtime::spawn_blocking(move || {
            for h in &handles {
                library::save_session(&library, &h.session, &h.saved);
            }
            library.import_analysis_text(&text, &name)
        })
        .await
        .map_err(|e| ApiError::state(format!("the import stopped: {e}")))??;
        self.links.fetched(&file, imported.game, &imported.source, imported.progress, unix_now());
        self.take_joined(&imported.joined, &Default::default());
        self.look_up_imported_evals(&imported.view);
        Ok(crate::dto::AnalysisLinkView {
            game: imported.game,
            source: imported.source,
            import: imported.view,
        })
    }

    /// The unfinished analysis file the shown lines of session `id` came
    /// from (its game in the game database, the shown source), if any.
    pub fn analysis_link_status(
        &self,
        id: SessionId,
    ) -> Result<Option<crate::dto::AnalysisLinkStatus>, ApiError> {
        Ok(self.shown_link(id)?.map(|l| link_status(&l, unix_now())))
    }

    /// Fetches the unfinished analysis file behind session `id`'s shown
    /// lines again, if it's due (`asked`: the user asked, so only not
    /// within seconds of the last fetch), and says where it stands then.
    pub async fn refresh_analysis_link(
        &self,
        id: SessionId,
        asked: bool,
    ) -> Result<Option<crate::dto::AnalysisLinkStatus>, ApiError> {
        let Some(link) = self.shown_link(id)? else { return Ok(None) };
        if link.due(unix_now(), asked) {
            // A failure by itself is noted (not tried again at once) and
            // otherwise quiet; one asked for is the user's to see.
            if let Err(e) = self.import_analysis_link(link.file.clone()).await
                && asked
            {
                return Err(e);
            }
        }
        self.analysis_link_status(id)
    }

    /// The unfinished link record for session `id`'s game and shown source.
    fn shown_link(&self, id: SessionId) -> Result<Option<crate::analysis_link::LinkRecord>, ApiError> {
        self.read(id, |s| self.links.find(s.db_id()?, &s.view_source()?))
    }

    /// After an import that added or replaced evals, every board looks its
    /// positions up again (they're looked up once each otherwise), so the
    /// new lines show within a save interval, on the imported game and on
    /// any other that reaches the same positions.
    fn look_up_imported_evals(&self, view: &crate::dto::LibraryImportView) {
        if view.evals_added + view.evals_replaced == 0 {
            return;
        }
        for h in self.sessions().values() {
            h.lock().look_up_evals_again();
        }
    }

    /// Boards showing a game an import joined into take the joined game in.
    fn take_joined(
        &self,
        joined: &[(i64, howdah_arimaa::GameRecord)],
        replaced: &std::collections::HashSet<i64>,
    ) {
        let handles: Vec<Arc<SessionHandle>> = self.sessions().values().cloned().collect();
        for (id, record) in joined {
            for h in &handles {
                // A board unchanged since its save takes the stored game as
                // it is (newer comments, removed lines); one edited since
                // only takes in what was added.
                let saved =
                    h.saved.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, r)| r.clone());
                let mut s = h.lock();
                let edited = saved.is_none() || s.saveable() != saved;
                if s.take_stored(*id, &record.tree, !edited, replaced.contains(id)) {
                    emit_session(&h.events, &s, Vec::new(), None);
                }
            }
        }
    }

    /// The sources of the game database's contents.
    pub async fn library_sources(&self) -> Result<Vec<crate::dto::LibrarySourceView>, ApiError> {
        let library = self.library.clone();
        tauri::async_runtime::spawn_blocking(move || library.sources())
            .await
            .map_err(|e| ApiError::state(format!("the sources stopped: {e}")))?
    }

    /// Removes what came from source `source`.
    pub async fn library_remove_source(
        &self,
        source: i64,
    ) -> Result<crate::dto::LibraryRemoveView, ApiError> {
        let library = self.library.clone();
        tauri::async_runtime::spawn_blocking(move || library.remove_source(source))
            .await
            .map_err(|e| ApiError::state(format!("removing the source stopped: {e}")))?
    }

    /// The engines with evals in the game database.
    pub fn library_eval_engines(&self) -> Result<Vec<crate::dto::LibraryEngineView>, ApiError> {
        self.library.eval_engines()
    }

    /// Deletes game `game` from the game database. A board showing it
    /// saves it again as a new game if it's changed.
    pub fn delete_library_game(&self, game: i64) -> Result<(), ApiError> {
        self.library.delete(game)
    }

    /// Plays live arimaa.com game `gid` (its gameroom id) in session `id`
    /// as `side`: the user's seat is taken, the session becomes that game
    /// with the user as `side`'s human player, and the moves played there
    /// are sent to the server (see `gameroom.rs`). `unrated` sits in the
    /// gameroom's unrated mode, which makes a rated game against a bot
    /// unrated.
    pub async fn play_gameroom_game(
        &self,
        id: SessionId,
        gid: &str,
        side: Color,
        unrated: bool,
    ) -> Result<(), ApiError> {
        let handle = self.handle(id)?;
        let target = gameroom::Target {
            session: handle.session.clone(),
            controller: handle.controller.clone(),
            events: handle.events.clone(),
        };
        let watch = gameroom::play_with(&self.gameroom, gid, side, unrated, target).await?;
        let old = handle.watch().replace(watch);
        drop(old);
        Ok(())
    }

    /// Creates an arimaa.com game with the user as `side` and plays it in
    /// session `id`, as [`Backend::play_gameroom_game`] does. Until an
    /// opponent sits, the user's first move is held (`WatchView.waiting`).
    pub async fn create_gameroom_game(
        &self,
        id: SessionId,
        side: Color,
        time_control: &str,
        rated: bool,
    ) -> Result<(), ApiError> {
        let handle = self.handle(id)?;
        let target = gameroom::Target {
            session: handle.session.clone(),
            controller: handle.controller.clone(),
            events: handle.events.clone(),
        };
        let watch = gameroom::create(&self.gameroom, side, time_control, rated, target).await?;
        let old = handle.watch().replace(watch);
        drop(old);
        Ok(())
    }

    /// Cancels arimaa.com game `gid`, which the user created and nobody
    /// has joined. A session playing it starts a new game, since nothing
    /// was played.
    pub async fn cancel_gameroom_game(&self, gid: &str) -> Result<(), ApiError> {
        self.gameroom.cancel_game(gid).await?;
        let handles: Vec<_> = self.sessions().iter().map(|(id, h)| (*id, h.clone())).collect();
        for (id, handle) in handles {
            let playing = handle.watch().as_ref().is_some_and(|w| w.view().gid == gid.trim());
            if playing {
                self.new_game(id)?;
            }
        }
        Ok(())
    }

    /// Resigns the arimaa.com game session `id` plays.
    pub async fn resign_gameroom_game(&self, id: SessionId) -> Result<(), ApiError> {
        let request = match self.handle(id)?.watch().as_ref() {
            Some(watch) => watch.resign()?,
            None => return Err(ApiError::state("no arimaa.com game here")),
        };
        request.await
    }

    /// Sends `text` to the chat of the arimaa.com game session `id` plays.
    pub async fn send_gameroom_chat(&self, id: SessionId, text: &str) -> Result<(), ApiError> {
        let request = match self.handle(id)?.watch().as_ref() {
            Some(watch) => watch.chat(text)?,
            None => return Err(ApiError::state("no arimaa.com game here")),
        };
        request.await
    }

    /// Stops following the session's gameroom game; the game stays.
    pub fn stop_watching(&self, id: SessionId) -> Result<(), ApiError> {
        self.handle(id)?.stop_watching();
        Ok(())
    }

    /// The session following arimaa.com game `gid` (its gameroom id), if
    /// one does, so a game gets only one window.
    pub fn gameroom_game_session(&self, gid: &str) -> Option<SessionId> {
        let gid = gid.trim();
        let handles: Vec<_> = self.sessions().iter().map(|(id, h)| (*id, h.clone())).collect();
        handles
            .into_iter()
            .find(|(_, h)| h.watch().as_ref().is_some_and(|w| w.view().gid == gid))
            .map(|(id, _)| id)
    }

    /// The session's followed gameroom game, if it has one.
    pub fn watch_status(&self, id: SessionId) -> Result<Option<WatchView>, ApiError> {
        Ok(self.handle(id)?.watch().as_ref().map(Watch::view))
    }

    /// Runs a command by name with JSON arguments, as `invoke(cmd, args)`
    /// does in the app. Used by the dev bridge. Keep it in step with the
    /// handler list in `lib.rs`; a test checks it covers `api.ts`.
    pub async fn dispatch(&self, cmd: &str, args: &Value) -> Result<Value, ApiError> {
        fn ok(v: impl Serialize) -> Result<Value, ApiError> {
            serde_json::to_value(v)
                .map_err(|e| ApiError::state(format!("couldn't serialize the result: {e}")))
        }
        let sid = || arg::<SessionId>(args, "session");
        match cmd {
            "open_session" => ok(self.open_session()),
            "close_session" => ok(self.close_session(sid()?)?),
            "list_sessions" => ok(self.list_sessions()),
            "docked_sessions" => ok(self.docked_sessions()),
            "set_session_docked" => ok(self.set_session_docked(sid()?, arg::<bool>(args, "docked")?)?),
            "show_board" => ok(self.show_board(sid()?)?),
            "get_state" => ok(self.get_state(sid()?)?),
            "new_game" => ok(self.new_game(sid()?)?),
            "load_game" => ok(self.load_game(sid()?, &arg::<String>(args, "record")?)?),
            "new_game_from" => ok(self.new_game_from(sid()?, &arg(args, "position")?)?),
            "editor_position" => ok(self.editor_position(sid()?)?),
            "parse_position" => ok(parse_position(&arg::<String>(args, "text")?)?),
            "check_position" => ok(check_position(&arg(args, "position")?)?),
            "edit_position" => ok(edit_position(&arg(args, "position")?, &arg::<String>(args, "text")?)?),
            "default_position" => ok(default_position()),
            "export_game" => ok(self.export_game(
                sid()?,
                arg(args, "mainLineOnly")?,
                arg::<Option<bool>>(args, "evals")?.unwrap_or(false),
                arg::<Option<bool>>(args, "chances")?.unwrap_or(false),
            )?),
            "goto_ply" => ok(self.goto_ply(sid()?, arg(args, "ply")?)?),
            "goto_live" => ok(self.goto_live(sid()?)?),
            "goto_node" => ok(self.goto_node(sid()?, arg(args, "node")?)?),
            "goto_sibling" => ok(self.goto_sibling(sid()?, arg(args, "offset")?)?),
            "goto_branch" => ok(self.goto_branch(sid()?, arg(args, "forward")?)?),
            "set_comment" => {
                ok(self.set_comment(sid()?, arg(args, "node")?, &arg::<String>(args, "text")?)?)
            }
            "toggle_glyph" => ok(self.toggle_glyph(sid()?, arg(args, "node")?, arg(args, "glyph")?)?),
            "toggle_collapsed" => ok(self.toggle_collapsed(sid()?, arg(args, "node")?)?),
            "promote" => ok(self.promote(sid()?, arg(args, "node")?)?),
            "demote" => ok(self.demote(sid()?, arg(args, "node")?)?),
            "make_main_line" => ok(self.make_main_line(sid()?, arg(args, "node")?)?),
            "delete_from" => ok(self.delete_from(sid()?, arg(args, "node")?)?),
            "move_replay" => ok(self.move_replay(sid()?)?),
            "legal_targets" => ok(self.legal_targets(sid()?, arg(args, "from")?)?),
            "try_step" => ok(self.try_step(sid()?, arg(args, "from")?, arg(args, "to")?)?),
            "plan_route" => ok(self.plan_route(
                sid()?,
                arg(args, "from")?,
                arg(args, "to")?,
                &arg::<Vec<Square>>(args, "path")?,
            )?),
            "try_route" => ok(self.try_route(
                sid()?,
                arg(args, "from")?,
                arg(args, "to")?,
                &arg::<Vec<Square>>(args, "path")?,
            )?),
            "pass_turn" => ok(self.pass_turn(sid()?)?),
            "undo_step" => ok(self.undo_step(sid()?)?),
            "cancel_turn" => ok(self.cancel_turn(sid()?)?),
            "commit_turn" => ok(self.commit_turn(sid()?, arg(args, "plan")?)?),
            "take_back" => ok(self.take_back(sid()?)?),
            "request_takeback" => ok(self.request_takeback(sid()?)?),
            "answer_takeback" => ok(self.answer_takeback(sid()?, arg(args, "accept")?)?),
            "set_continue_turns" => ok(self.set_continue_turns(sid()?, arg(args, "on")?)?),
            "set_analysis_source" => {
                ok(self.set_analysis_source(sid()?, arg(args, "source")?, arg(args, "engine")?)?)
            }
            "setup_swap" => ok(self.setup_swap(sid()?, arg(args, "a")?, arg(args, "b")?)?),
            "setup_set" => ok(self.setup_set(sid()?, &arg::<String>(args, "key")?)?),
            "commit_setup" => ok(self.commit_setup(sid()?)?),
            "start_match" => ok(self.start_match(sid()?, &arg(args, "spec")?)?),
            "end_match" => ok(self.end_match(sid()?)?),
            "engine_move_now" => ok(self.engine_move_now(sid()?)?),
            "set_engine_options" => {
                ok(self.set_engine_options(sid()?, arg(args, "side")?, arg(args, "options")?)?)
            }
            "set_analysis_options" => ok(self.set_analysis_options(sid()?, arg(args, "options")?)?),
            "press_engine_button" => {
                ok(self.press_engine_button(sid()?, arg(args, "side")?, arg(args, "name")?)?)
            }
            "set_analysis" => {
                ok(self.set_analysis(sid()?, arg::<Option<String>>(args, "engineId")?.as_deref())?)
            }
            "start_retro" => ok(self.start_retro(
                sid()?,
                arg(args, "side")?,
                arg::<Option<String>>(args, "engineId")?.as_deref(),
            )?),
            "retro_action" => ok(self.retro_action(sid()?, arg(args, "action")?)?),
            "export_analysis" => {
                ok(self.export_analysis(sid()?, arg::<Option<String>>(args, "path")?.as_deref())?)
            }
            "set_analysis_mode" => ok(self.set_analysis_mode(
                sid()?,
                arg(args, "mode")?,
                arg::<Option<u32>>(args, "budget")?,
                arg::<Option<bool>>(args, "chosen")?.unwrap_or(true),
            )?),
            "set_analysis_open" => ok(self.set_analysis_open(sid()?, arg(args, "open")?)?),
            "start_sweep" => ok(self.start_sweep(sid()?, arg::<Option<u32>>(args, "budget")?)?),
            "focus_sweep" => ok(self.focus_sweep(sid()?, arg(args, "node")?)?),
            "stop_sweep" => ok(self.stop_sweep(sid()?)?),
            "annotate_game" => ok(self.annotate_game(sid()?)?),
            "add_line" => {
                ok(self.add_line(sid()?, arg(args, "from")?, &arg::<Vec<String>>(args, "moves")?)?)
            }
            "preview_line" => {
                ok(self.preview_line(sid()?, arg(args, "from")?, &arg::<Vec<String>>(args, "moves")?)?)
            }
            "list_engines" => ok(self.list_engines()),
            "save_engine" => ok(self.save_engine(arg(args, "spec")?)?),
            "delete_engine" => ok(self.delete_engine(&arg::<String>(args, "id")?)?),
            "test_engine" => ok(Backend::test_engine(&arg(args, "spec")?).await?),
            "engine_catalog" => ok(self.engine_catalog()),
            "add_engine_manifest" => ok(self
                .add_engine_manifest(
                    arg::<Option<String>>(args, "url")?.as_deref(),
                    arg::<Option<String>>(args, "text")?.as_deref(),
                )
                .await?),
            "remove_engine_manifest" => ok(self.remove_engine_manifest(&arg::<String>(args, "id")?)?),
            "refresh_engine_manifest" => {
                ok(self.refresh_engine_manifest(&arg::<String>(args, "id")?).await?)
            }
            "install_engine" => ok(self.install_engine(&arg::<String>(args, "id")?).await?),
            "gameroom_status" => ok(self.gameroom_status()),
            "gameroom_login" => ok(self
                .gameroom_login(
                    &arg::<String>(args, "username")?,
                    &arg::<String>(args, "password")?,
                    arg(args, "remember")?,
                )
                .await?),
            "gameroom_logout" => ok(self.gameroom_logout().await?),
            "gameroom_games" => ok(self.gameroom_games().await?),
            "gameroom_last_games" => ok(self.gameroom_last_games()),
            "app_version" => ok(self.app_version()),
            "system_clock" => ok(self.system_clock()),
            "update_checks" => ok(self.update_checks()),
            "check_for_update" => ok(self.check_for_update().await?),
            "open_url" => ok(self.open_url(&arg::<String>(args, "url")?)?),
            "copy_text" => ok(self.copy_text(&arg::<String>(args, "text")?)?),
            "chatroom_state" => ok(self.chatroom_state()),
            "chat_archive_month" => ok(self.chat_archive_month(arg(args, "year")?, arg(args, "month")?)?),
            "chat_archive_earlier" => {
                ok(self.chat_archive_earlier(arg(args, "until")?, arg(args, "skip")?).await?)
            }
            "chat_archive_day" => {
                ok(self.chat_archive_day(&arg::<String>(args, "date")?, arg(args, "fetch")?).await?)
            }
            "enter_chatroom" => ok(self.enter_chatroom(arg(args, "autoLeave")?).await?),
            "leave_chatroom" => ok(self.leave_chatroom().await?),
            "format_chat_message" => ok(self.format_chat_message(&arg::<String>(args, "text")?)),
            "say_in_chatroom" => ok(self
                .say_in_chatroom(&arg::<String>(args, "text")?, &arg::<String>(args, "color")?)
                .await?),
            "set_chatroom_active" => {
                self.set_chatroom_active(arg(args, "active")?);
                ok(())
            }
            "set_default_setup" => ok(self.set_default_setup(arg(args, "key")?)?),
            "set_chatroom_auto_leave" => {
                self.set_chatroom_auto_leave(arg(args, "on")?);
                ok(())
            }
            "gameroom_game_session" => ok(self.gameroom_game_session(&arg::<String>(args, "gid")?)),
            "gameroom_postal_games" => ok(self.gameroom_postal_games().await?),
            "invite_gameroom_player" => ok(self
                .invite_gameroom_player(
                    &arg::<String>(args, "who")?,
                    arg(args, "side")?,
                    &arg::<String>(args, "timeControl")?,
                    arg(args, "rated")?,
                    &arg::<String>(args, "message")?,
                )
                .await?),
            "accept_gameroom_invitation" => ok(self
                .accept_gameroom_invitation(
                    sid()?,
                    &arg::<String>(args, "otherId")?,
                    &arg::<String>(args, "created")?,
                )
                .await?),
            "decline_gameroom_invitation" => ok(self
                .decline_gameroom_invitation(
                    &arg::<String>(args, "otherId")?,
                    &arg::<String>(args, "created")?,
                    &arg::<String>(args, "reason")?,
                )
                .await?),
            "cancel_gameroom_invitation" => ok(self
                .cancel_gameroom_invitation(
                    &arg::<String>(args, "otherId")?,
                    &arg::<String>(args, "created")?,
                )
                .await?),
            "search_gameroom_players" => {
                ok(self.search_gameroom_players(&arg::<String>(args, "text")?).await?)
            }
            "gameroom_player_games" => ok(self
                .gameroom_player_games(&arg::<String>(args, "playerId")?, arg(args, "offset")?)
                .await?),
            "gameroom_recent_games" => ok(self.gameroom_recent_games().await?),
            "gameroom_game_comments" => ok(self.gameroom_game_comments(&arg::<String>(args, "gid")?).await?),
            "gameroom_player_profile" => {
                ok(self.gameroom_player_profile(&arg::<String>(args, "playerId")?).await?)
            }
            "gameroom_find_player" => {
                ok(self.gameroom_find_player(&arg::<String>(args, "username")?).await?)
            }
            "gameroom_rating_history" => {
                ok(self.gameroom_rating_history(&arg::<String>(args, "username")?).await?)
            }
            "gameroom_player_record" => ok(self
                .gameroom_player_record(
                    &arg::<String>(args, "playerId")?,
                    arg(args, "rated")?,
                    arg(args, "bots")?,
                )
                .await?),
            "gameroom_games_against" => ok(self
                .gameroom_games_against(
                    &arg::<String>(args, "playerId")?,
                    &arg::<String>(args, "opponentId")?,
                    arg(args, "rated")?,
                    arg(args, "bots")?,
                )
                .await?),
            "tourney_status" => ok(self.tourney_status().await),
            "tourney_tests" => ok(self.tourney_tests().await?),
            "tourney_test" => ok(self.tourney_test(&arg::<String>(args, "id")?).await?),
            "tourney_spsa_history" => ok(self
                .tourney_spsa_history(&arg::<String>(args, "id")?, arg::<usize>(args, "skip")?)
                .await?),
            "tourney_submit" => ok(self.tourney_submit(arg(args, "spec")?).await?),
            "tourney_add_engine" => ok(self
                .tourney_add_engine(&arg::<String>(args, "id")?, &arg::<String>(args, "engine")?)
                .await?),
            "tourney_set_engine_retired" => ok(self
                .tourney_set_engine_retired(
                    &arg::<String>(args, "id")?,
                    &arg::<String>(args, "name")?,
                    arg(args, "retired")?,
                )
                .await?),
            "tourney_control" => {
                ok(self.tourney_control(&arg::<String>(args, "id")?, &arg::<String>(args, "action")?).await?)
            }
            "tourney_set_priority" => {
                ok(self.tourney_set_priority(&arg::<String>(args, "id")?, arg(args, "priority")?).await?)
            }
            "tourney_set_concurrency" => ok(self
                .tourney_set_concurrency(&arg::<String>(args, "id")?, arg(args, "concurrency")?)
                .await?),
            "tourney_set_max_pairs" => {
                ok(self.tourney_set_max_pairs(&arg::<String>(args, "id")?, arg(args, "maxPairs")?).await?)
            }
            "tourney_set_undecided_below" => ok(self
                .tourney_set_undecided_below(&arg::<String>(args, "id")?, arg(args, "undecidedBelow")?)
                .await?),
            "tourney_remove" => {
                ok(self.tourney_remove(&arg::<String>(args, "id")?, arg(args, "archive")?).await?)
            }
            "tourney_archived" => ok(self.tourney_archived().await?),
            "tourney_restore" => ok(self.tourney_restore(&arg::<String>(args, "file")?).await?),
            "tourney_delete_archived" => {
                ok(self.tourney_delete_archived(&arg::<String>(args, "file")?).await?)
            }
            "tourney_set_slots" => ok(self.tourney_set_slots(arg(args, "slots")?).await?),
            "tourney_start_daemon" => ok(self.tourney_start_daemon(arg(args, "slots")?).await?),
            "tourney_shutdown" => ok(self.tourney_shutdown(arg(args, "now")?).await?),
            "tourney_cancel_shutdown" => ok(self.tourney_cancel_shutdown().await?),
            "open_tourney_game" => ok(self
                .open_tourney_game(
                    sid()?,
                    &arg::<String>(args, "test")?,
                    arg(args, "pair")?,
                    arg(args, "game")?,
                )
                .await?),
            "engine_output" => ok(self.engine_output(sid()?)?),
            "follow_tourney_test" => {
                ok(self.follow_tourney_test(sid()?, &arg::<String>(args, "test")?).await?)
            }
            "library_games" => ok(self
                .library_games(
                    arg(args, "filter")?,
                    arg::<Option<u32>>(args, "offset")?.unwrap_or(0),
                    arg::<Option<u32>>(args, "limit")?.unwrap_or(50),
                )
                .await?),
            "library_setups" => ok(self
                .library_setups(
                    arg(args, "filter")?,
                    arg(args, "level")?,
                    arg(args, "gold")?,
                    SetupGroupSpec { by: arg(args, "group")?, within: arg(args, "within")? },
                    arg::<Option<u32>>(args, "limit")?.unwrap_or(100),
                )
                .await?),
            "open_library_game" => {
                ok(self.open_library_game(sid()?, arg(args, "game")?, arg(args, "ply")?).await?)
            }
            "library_line" => ok(self
                .library_line(
                    arg(args, "filter")?,
                    arg(args, "gold")?,
                    arg(args, "reply")?,
                    arg(args, "moves")?,
                    arg::<Option<u32>>(args, "limit")?.unwrap_or(50),
                )
                .await?),
            "explore_library" => ok(self
                .explore_library(
                    sid()?,
                    arg(args, "filter")?,
                    arg::<Option<u32>>(args, "limit")?.unwrap_or(50),
                )
                .await?),
            "delete_library_game" => ok(self.delete_library_game(arg(args, "game")?)?),
            "library_export" => ok(self.library_export(arg(args, "spec")?, arg(args, "path")?).await?),
            "library_import" => ok(self.library_import(arg(args, "path")?, arg(args, "earlier")?).await?),
            "analysis_link" => ok(self.analysis_link(arg(args, "url")?).await),
            "import_analysis_link" => ok(self.import_analysis_link(arg(args, "file")?).await?),
            "analysis_link_status" => ok(self.analysis_link_status(sid()?)?),
            "refresh_analysis_link" => ok(self.refresh_analysis_link(sid()?, arg(args, "asked")?).await?),
            "library_sources" => ok(self.library_sources().await?),
            "library_remove_source" => ok(self.library_remove_source(arg(args, "source")?).await?),
            "library_eval_engines" => ok(self.library_eval_engines()?),
            "base_status" => ok(self.base_status(arg::<Option<bool>>(args, "check")?.unwrap_or(false)).await),
            "install_base" => ok(self.install_base().await?),
            "auto_update_base" => ok(self.auto_update_base().await?),
            "open_gameroom_game" => ok(self
                .open_gameroom_game(
                    sid()?,
                    &arg::<String>(args, "gid")?,
                    arg::<Option<bool>>(args, "finished")?.unwrap_or(false),
                )
                .await?),
            "play_gameroom_game" => ok(self
                .play_gameroom_game(
                    sid()?,
                    &arg::<String>(args, "gid")?,
                    arg(args, "side")?,
                    arg::<Option<bool>>(args, "unrated")?.unwrap_or(false),
                )
                .await?),
            "gameroom_server_bots" => ok(self.gameroom_server_bots().await?),
            "puzzle_list" => {
                ok(self.puzzle_list(arg::<Option<bool>>(args, "refresh")?.unwrap_or(false)).await?)
            }
            "open_puzzle" => ok(self.open_puzzle(sid()?, &arg::<String>(args, "puzzle")?).await?),
            "puzzle_hint" => ok(self.puzzle_hint(sid()?).await?),
            "puzzle_answer" => ok(self.puzzle_answer(sid()?)?),
            "puzzle_retry" => ok(self.puzzle_retry(sid()?)?),
            "gameroom_bot_info" => ok(self.gameroom_bot_info(&arg::<String>(args, "page")?).await?),
            "start_gameroom_bot" => ok(self
                .start_gameroom_bot(
                    &arg::<String>(args, "page")?,
                    &arg::<String>(args, "name")?,
                    arg(args, "botSide")?,
                )
                .await?),
            "create_gameroom_game" => ok(self
                .create_gameroom_game(
                    sid()?,
                    arg(args, "side")?,
                    &arg::<String>(args, "timeControl")?,
                    arg(args, "rated")?,
                )
                .await?),
            "cancel_gameroom_game" => ok(self.cancel_gameroom_game(&arg::<String>(args, "gid")?).await?),
            "resign_gameroom_game" => ok(self.resign_gameroom_game(sid()?).await?),
            "send_gameroom_chat" => {
                ok(self.send_gameroom_chat(sid()?, &arg::<String>(args, "text")?).await?)
            }
            "stop_watching" => ok(self.stop_watching(sid()?)?),
            "watch_status" => ok(self.watch_status(sid()?)?),
            // A browser has no native widgets to match.
            "set_native_appearance" => ok(()),
            _ => Err(ApiError::state(format!("unknown command {cmd:?}"))),
        }
    }
}

/// Reads one named argument, as Tauri does for a command parameter.
/// Reads a position in the short or long format (position editor import).
pub fn parse_position(text: &str) -> Result<PositionSpec, ApiError> {
    let start = howdah_arimaa::StartPosition::parse(text).map_err(|e| ApiError::illegal(e.to_string()))?;
    Ok(PositionSpec::from_start(&start))
}

/// What keeps a position from starting a game, and the position written
/// out, for the position editor.
pub fn check_position(position: &PositionSpec) -> Result<PositionCheck, ApiError> {
    use howdah_arimaa::{Piece, PieceKind, check_start_position};
    let start = position.to_start()?;
    let p = &start.position;
    let problems = check_start_position(p)
        .iter()
        .map(|problem| PositionProblemView { message: problem.to_string(), squares: problem.squares(p) })
        .collect();
    let left = Color::ALL
        .into_iter()
        .flat_map(|color| PieceKind::ALL.into_iter().rev().map(move |kind| Piece::new(color, kind)))
        .map(|piece| (piece.letter(), piece.kind.initial_count() as i32 - p.count(piece) as i32))
        .collect();
    Ok(PositionCheck {
        problems,
        short: start.to_short_string(),
        long: start.to_long_string(),
        setup: start.to_setup_moves(),
        label: start.label(),
        left,
    })
}

/// Applies typed edits (`Ra1 Ra1n Ra1x s`) to a position.
pub fn edit_position(position: &PositionSpec, text: &str) -> Result<PositionSpec, ApiError> {
    let mut start = position.to_start()?;
    start.apply_edits(text).map_err(|e| ApiError::illegal(e.to_string()))?;
    Ok(PositionSpec::from_start(&start))
}

/// Both default setups, gold to move at `2g`: the editor's starting position.
pub fn default_position() -> PositionSpec {
    PositionSpec::from_start(&howdah_arimaa::StartPosition::new(howdah_arimaa::default_start()))
}

fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, ApiError> {
    let v = args.get(name).cloned().unwrap_or(Value::Null);
    serde_json::from_value(v).map_err(|e| ApiError::state(format!("argument {name:?}: {e}")))
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// What the board says of an unfinished analysis file.
fn link_status(l: &crate::analysis_link::LinkRecord, now: i64) -> crate::dto::AnalysisLinkStatus {
    crate::dto::AnalysisLinkStatus {
        file: l.file.clone(),
        next_at: l.next_at,
        fetched_at: l.fetched_at,
        due_at: l.due_at(now),
        given_up: l.given_up(now),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::dto::{AnalysisLine, Eval, PvTurn};

    struct NullSink;
    impl EventSink for NullSink {
        fn emit(&self, _: &str, _: Value) {}
    }

    /// Keeps the events it's sent.
    #[derive(Default)]
    struct Recorder(Mutex<Vec<(String, Value)>>);
    impl EventSink for Recorder {
        fn emit(&self, event: &str, payload: Value) {
            self.0.lock().unwrap().push((event.to_string(), payload));
        }
    }

    /// One runtime for every test: Tauri's can only be set once (and a
    /// test using `tauri::async_runtime` first would start its own), and
    /// the controllers keep running on it after a test's own runtime would
    /// end.
    pub(crate) fn runtime() -> &'static tokio::runtime::Runtime {
        static RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
        RT.get_or_init(|| {
            let rt = tokio::runtime::Runtime::new().expect("a runtime");
            tauri::async_runtime::set(rt.handle().clone());
            rt
        })
    }

    fn backend(events: Events) -> Backend {
        runtime();
        let path = std::env::temp_dir().join(format!("arimaa-backend-test-{}.json", std::process::id()));
        let catalog =
            EngineCatalog::load(path.with_extension("manifests.json"), path.with_extension("engines"));
        Backend::new(EngineRegistry::load(path), catalog, SavedLogin::new(None), events)
            .with_tourney_dir(None)
    }

    #[test]
    fn sessions_are_separate_and_tag_their_events() {
        let recorder = Arc::new(Recorder::default());
        let b = backend(recorder.clone());
        assert_eq!(b.list_sessions(), []);
        let one = b.open_session();
        let other = b.open_session();
        assert_ne!(one, other);
        recorder.0.lock().unwrap().clear();
        b.setup_swap(other, "a1".parse().unwrap(), "e2".parse().unwrap()).unwrap();
        b.commit_setup(other).unwrap();
        assert_eq!(b.get_state(other).unwrap().ply, 1);
        assert_eq!(b.get_state(one).unwrap().ply, 0, "the other session is untouched");
        let events = recorder.0.lock().unwrap().clone();
        assert!(!events.is_empty());
        for (name, payload) in &events {
            assert_eq!(name, GAME_CHANGED);
            assert_eq!(payload["session"], other.0, "every event names its session");
        }
        assert_eq!(b.gameroom_game_session("539546"), None, "no session follows an arimaa.com game");
        b.close_session(other).unwrap();
        assert_eq!(b.list_sessions(), [one]);
        let e = b.get_state(other).unwrap_err();
        assert_eq!(e.message, format!("no session {other}"));
        assert!(b.close_session(other).is_err());
    }

    /// Show answer plays the engine's move from the mistake's position,
    /// whatever the board was showing.
    #[test]
    fn the_answer_to_a_mistake_is_animated_from_its_position() {
        let recorder = Arc::new(Recorder::default());
        let b = backend(recorder.clone());
        let id = b.open_session();
        let record = "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2\n\
            1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 ha7 db7 cc7 ed7 me7 cf7 dg7 hh7\n\
            2g Ha2n\n2s ha7s\n";
        b.load_game(id, record).unwrap();
        let nodes: Vec<NodeId> = b.get_state(id).unwrap().tree.iter().map(|n| n.id).collect();
        {
            let handle = b.handle(id).unwrap();
            let mut s = handle.lock();
            // `e`'s evals are the ones shown, with no engine running.
            let e = AnalysisEngine { id: "e".into(), name: "E".into(), options: vec![] };
            s.set_analysis(Some(e)).unwrap();
            s.set_engine_author("e", "E 1".into());
            s.set_analysis(None).unwrap();
            for (node, value, pv) in [(nodes[1], 0, "Ee2n Ee3n"), (nodes[2], -300, "")] {
                let turn = PvTurn { label: String::new(), notation: pv.into(), steps: None };
                let line = AnalysisLine {
                    node,
                    depth: None,
                    eval: Some(Eval::CentiRabbits { value, chance: None }),
                    pv: if pv.is_empty() { vec![] } else { vec![turn] },
                    nodes: None,
                    time_ms: Some(1000),
                    runner_up_lead: None,
                };
                let generation = s.generation();
                s.store_analysis(generation, "e", &line);
            }
        }
        b.start_retro(id, Color::Gold, None).unwrap();
        let before = b.get_state(id).unwrap();
        assert_eq!(before.ply, 2);
        // From the position itself, with a step entered, and from the end.
        for away in ["here", "stepped", "end"] {
            match away {
                "stepped" => b.try_step(id, "d2".parse().unwrap(), "d3".parse().unwrap()).unwrap(),
                "end" => b.goto_node(id, nodes[3]).unwrap(),
                _ => {}
            }
            recorder.0.lock().unwrap().clear();
            b.retro_action(id, RetroAction::Answer).unwrap();
            let events = recorder.0.lock().unwrap().clone();
            let (_, update) = events.iter().find(|(name, _)| name == GAME_CHANGED).unwrap();
            assert_eq!(update["view"]["retro"]["status"], "shown", "{away}");
            let pieces = serde_json::to_value(&before.position.pieces).unwrap();
            assert_eq!(update["animationFrom"], pieces, "{away}");
            assert_eq!(update["animation"].as_array().unwrap().len(), 2, "{away}");
            b.retro_action(id, RetroAction::Again).unwrap();
            assert_eq!(b.get_state(id).unwrap().ply, 2, "{away}");
        }
    }

    #[test]
    fn opening_and_closing_sessions_says_which_are_open() {
        let recorder = Arc::new(Recorder::default());
        let b = backend(recorder.clone());
        let one = b.open_session();
        let two = b.open_session();
        b.close_session(one).unwrap();
        let events = recorder.0.lock().unwrap().clone();
        let lists: Vec<_> = events
            .iter()
            .filter(|(name, _)| name == SESSIONS_CHANGED)
            .map(|(_, p)| p["sessions"].clone())
            .collect();
        assert_eq!(
            lists,
            [serde_json::json!([one.0]), serde_json::json!([one.0, two.0]), serde_json::json!([two.0])]
        );
    }

    #[test]
    fn closing_a_window_ends_its_session() {
        let b = backend(Arc::new(Recorder::default()));
        let game = b.open_session();
        let kept = b.open_session();
        b.window_closed(&format!("game-{game}"));
        assert_eq!(b.list_sessions(), [kept]);
        b.window_closed(&format!("game-{game}")); // already gone: nothing happens
        b.window_closed("main");
        assert_eq!(b.list_sessions(), [kept]);
    }

    #[test]
    fn a_docked_session_outlives_its_window() {
        let recorder = Arc::new(Recorder::default());
        let b = backend(recorder.clone());
        let id = b.open_session();
        b.set_session_docked(id, true).unwrap();
        b.window_closed(&format!("game-{id}"));
        assert_eq!(b.list_sessions(), [id]);
        assert_eq!(b.docked_sessions(), [id]);
        let last = recorder.0.lock().unwrap().iter().rev().find(|(n, _)| n == SESSIONS_CHANGED).cloned();
        assert_eq!(last.unwrap().1["docked"], serde_json::json!([id.0]));
        // Undocked again (popped out), its window's closing ends it.
        b.set_session_docked(id, false).unwrap();
        b.window_closed(&format!("game-{id}"));
        assert!(b.list_sessions().is_empty());
        // Closing a docked session undocks it.
        let other = b.open_session();
        b.set_session_docked(other, true).unwrap();
        b.close_session(other).unwrap();
        assert!(b.docked_sessions().is_empty());
        assert!(b.set_session_docked(other, true).is_err());
    }

    /// An import joining into a game a board shows: the board takes the
    /// joined variation and comment in, so its next save keeps them.
    #[test]
    fn a_board_keeps_what_an_import_joined_into_its_game() {
        let tmp = tempfile::tempdir().unwrap();
        let recorder = Arc::new(Recorder::default());
        let b = backend(recorder.clone()).with_library(Some(tmp.path().join("games.db")));
        let game = "[Gold \"a\"]\n[Silver \"b\"]\n\
             1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
             1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n2s ed7s\n";
        let id = b.open_session();
        b.load_game(id, game).unwrap();
        let h = b.handle(id).unwrap();
        library::save_session(&b.library, &h.session, &h.saved);
        let db_id = h.lock().db_id().expect("saved");

        let file = tmp.path().join("shared.txt");
        let shared = game.replace("2s ed7s", "2s ed7s {Hm.} (2s dh7s)");
        std::fs::write(&file, shared).unwrap();
        recorder.0.lock().unwrap().clear();
        let view = runtime().block_on(b.library_import(file.display().to_string(), None)).unwrap();
        assert_eq!((view.games_kept, view.moves_added, view.annotations_added), (1, 1, 1));
        assert!(
            recorder.0.lock().unwrap().iter().any(|(name, _)| name == GAME_CHANGED),
            "the board shows the joined game"
        );

        // The board changes, and saves.
        let first_move = h.lock().saveable().unwrap().tree.main_line()[3];
        b.set_comment(id, first_move, "Mine.").unwrap();
        library::save_session(&b.library, &h.session, &h.saved);
        let stored = b.library.record(db_id).unwrap().unwrap().to_record();
        assert!(stored.contains("(\n2s dh7s\n)"), "the joined variation stays: {stored}");
        assert!(stored.contains("Hm."), "the joined comment stays: {stored}");
        assert!(stored.contains("Mine."), "and the board's edit is saved: {stored}");
    }

    /// A newer analysis by the same engine of a game a board shows: the
    /// import asks first, and replacing changes the board too, so its
    /// next save doesn't bring the earlier line or comment back.
    #[test]
    fn a_board_follows_a_newer_analysis_replacing_the_earlier() {
        let tmp = tempfile::tempdir().unwrap();
        let b = backend(Arc::new(NullSink)).with_library(Some(tmp.path().join("games.db")));
        let game = "[Gold \"a\"]\n[Silver \"b\"]\n\
             1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
             1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n2s ed7s\n";
        let id = b.open_session();
        b.load_game(id, game).unwrap();
        let h = b.handle(id).unwrap();
        library::save_session(&b.library, &h.session, &h.saved);
        let db_id = h.lock().db_id().expect("saved");
        let analysis = |comment: &str, line: &str| {
            format!(
                "[Annotator \"Sharp\"]\n{}",
                game.replace("2s ed7s", &format!("2s ed7s {{{comment}}} ({{{comment} line}} {line})"))
            )
        };
        let import = |text: String, earlier: Option<&str>| {
            let file = tmp.path().join("analysis.txt");
            std::fs::write(&file, text).unwrap();
            runtime()
                .block_on(b.library_import(file.display().to_string(), earlier.map(str::to_string)))
                .unwrap()
        };
        let first = import(analysis("Sharp 51%", "2s dh7s"), None);
        assert!(!first.undecided);
        library::save_session(&b.library, &h.session, &h.saved);

        let asked = import(analysis("Sharp 53%", "2s hb7s"), None);
        assert!(asked.undecided);
        assert_eq!(asked.earlier.len(), 1);
        assert_eq!((asked.earlier[0].game, asked.earlier[0].source.as_str()), (db_id, "Sharp"));
        let done = import(analysis("Sharp 53%", "2s hb7s"), Some("replace"));
        assert_eq!((done.undecided, done.lines_removed), (false, 1));

        let board = h.lock().saveable().unwrap().to_record();
        assert!(board.contains("2s hb7s") && !board.contains("2s dh7s"), "the board's lines: {board}");
        assert!(board.contains("Sharp 53%") && !board.contains("Sharp 51%"), "the board's comment: {board}");
        library::save_session(&b.library, &h.session, &h.saved);
        let stored = b.library.record(db_id).unwrap().unwrap().to_record();
        assert!(
            !stored.contains("2s dh7s") && !stored.contains("Sharp 51%"),
            "after the board's save: {stored}"
        );
        // The board's save leaves the new line Sharp's, for the next analysis.
        let third = import(analysis("Sharp 55%", "2s cc7s"), None);
        assert_eq!(third.earlier.iter().map(|e| e.moves).sum::<i64>(), 1, "{:?}", third.earlier);
    }

    #[test]
    fn a_board_says_its_analysis_from_a_link_is_preliminary() {
        let tmp = tempfile::tempdir().unwrap();
        let b = backend(Arc::new(NullSink)).with_library(Some(tmp.path().join("games.db")));
        let game = "[Gold \"a\"]\n[Silver \"b\"]\n\
             1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
             1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n2s ed7s\n";
        let author = "Clew 1.0";
        let line = crate::analysis_file::FileLine {
            ply: 2,
            depth: None,
            eval: Some(crate::library::StoredScore::CentiRabbits { cr: 30, chance: Some(550) }),
            nodes: Some(100),
            pv: vec![],
            time_ms: None,
            runner_up_lead: None,
        };
        let mut file = crate::analysis_file::AnalysisFile::new(author.into(), game.into(), vec![line]);
        let now = unix_now();
        file.run = Some(serde_json::json!({ "status": "preliminary", "nextAt": now + 600 }));
        let url = "https://example.org/a/1/analysis.json";
        let imported = b.library.import_analysis_text(&file.to_json(), url).unwrap();
        assert!(imported.progress.more);
        b.links.fetched(url, imported.game, &imported.source, imported.progress, now);

        let id = b.open_session();
        assert!(b.analysis_link_status(id).unwrap().is_none());
        runtime().block_on(b.open_library_game(id, imported.game, None)).unwrap();
        let h = b.handle(id).unwrap();
        library::save_session(&b.library, &h.session, &h.saved); // looks its lines up
        h.lock().set_preferred_source(Some(author.into()), None);
        let status = b.analysis_link_status(id).unwrap().expect("preliminary");
        assert_eq!((status.file.as_str(), status.next_at, status.given_up), (url, Some(now + 600), false));
        assert_eq!(status.due_at, Some(now + 600 + crate::analysis_link::PUBLISH_SLACK_S));
        // Shown again before its next copy is due: nothing is fetched.
        let again = runtime().block_on(b.refresh_analysis_link(id, false)).unwrap().unwrap();
        assert_eq!(again.fetched_at, now);
        // Another source's lines aren't the link's.
        b.links.fetched(url, imported.game, author, crate::analysis_file::RunProgress::default(), now);
        assert!(b.analysis_link_status(id).unwrap().is_none(), "a finished run leaves");
    }

    #[test]
    fn game_window_labels_name_their_session() {
        assert_eq!(game_window_session("game-7"), Some(SessionId(7)));
        assert_eq!(game_window_session("main"), None);
        assert_eq!(game_window_session("game-"), None);
        assert_eq!(game_window_session("game-x"), None);
    }

    /// Every command `api.ts` invokes must be handled by `dispatch`, or the
    /// dev bridge silently falls behind the app.
    #[test]
    fn dispatch_covers_api_ts() {
        let backend = backend(Arc::new(NullSink));
        let api = include_str!("../../src/lib/api.ts");
        let names: Vec<&str> = api.split("invoke<").skip(1).filter_map(|s| s.split('\'').nth(1)).collect();
        assert!(names.len() > 10, "found only {names:?} in api.ts");
        for name in names {
            if let Err(e) = runtime().block_on(backend.dispatch(name, &Value::Null)) {
                assert!(!e.message.starts_with("unknown command"), "dispatch doesn't handle {name}");
            }
        }
    }
}
