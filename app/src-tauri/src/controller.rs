//! Background game controller: runs engine players, clocks and analysis.
//!
//! One coordinator task owns the engine actors (one task per engine
//! process). It watches the session for an engine to move, asks that
//! engine's actor to think, sends `stop` shortly before the deadline, flags
//! timeouts, and applies replies through the session. The session stays the
//! only place game state changes, and every change goes out as
//! `game://changed`. Engine search output goes out as `engine://output`.
//!
//! Analysis runs next to the match engines, with its own actor: while it's
//! on, the engine searches the shown node until the board moves elsewhere,
//! and what it finds goes out as `analysis://update`, at most every 100 ms.
//! An engine that keeps its search tree (Clew's `keep_tree`) reports only
//! each search's new playouts and time; the coordinator adds what it
//! already searched of the same line in that process (`Analysis.kept`), so
//! lines, the run over the game and its budget count totals.
//!
//! Commands call [`Controller::poke`] after changing the session, so the
//! coordinator re-checks whose turn it is and what to analyse.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use howdah_aei::{AeiError, Engine, EngineMessage, Info, Profile, Score, SearchLog};
use howdah_arimaa::{Color, Game, Position, TimeControl};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::backend::{Events, emit, emit_session};
use crate::dto::{
    AnalysisLine, AnalysisState, AnalysisView, EVAL_BAR_SCALE, EngineOption, EngineOutput, EngineOutputKind,
    EngineSpec, Eval, PvTurn,
};
use crate::engines::{EngineRegistry, engine_config};
use crate::session::{AnalysisEngine, AnalysisTarget, Session, more_search, steps_view};

/// Event carrying an [`EngineOutput`].
pub const ENGINE_OUTPUT: &str = "engine://output";

/// Event carrying an [`AnalysisView`].
pub const ANALYSIS_UPDATE: &str = "analysis://update";

/// Longest `stop` is sent before a deadline.
const STOP_MARGIN: Duration = Duration::from_secs(1);

/// How long an engine has to answer `stop` before a new search. Generous:
/// an engine may do real work after `stop` (Clew, finishing its turn from
/// a search of millions of playouts, took over 2 s), and a `bestmove`
/// that comes in time is never an error.
const STOP_TIMEOUT: Duration = Duration::from_secs(10);
/// The least a run's timed search takes when the engine's kept tree
/// already holds nearly the time asked for.
const MIN_KEPT_SEARCH: Duration = Duration::from_millis(100);

/// How long a run's timed search runs: `time` on top of the `base` a kept
/// tree holds when `added`, else what `time` in all adds to it, at least
/// [`MIN_KEPT_SEARCH`].
fn search_time(time: Duration, added: bool, base: Duration) -> Duration {
    if added { time } else { time.saturating_sub(base).max(MIN_KEPT_SEARCH) }
}

/// How long after a repeated `go` the repeated `stop` follows, when Sharp
/// lost the first `stop` (`Profile::ends_search_without_move`): long enough
/// for its search thread to start.
const RESTOP_DELAY: Duration = Duration::from_millis(100);

/// Analysis updates go out at most this often.
const ANALYSIS_INTERVAL: Duration = Duration::from_millis(100);

pub type SharedSession = Arc<Mutex<Session>>;
pub type SharedRegistry = Arc<Mutex<EngineRegistry>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
pub struct Controller {
    tx: UnboundedSender<ControlMsg>,
}

impl Controller {
    /// The session changed; check whether an engine should move, and what
    /// to analyse.
    pub fn poke(&self) {
        let _ = self.tx.send(ControlMsg::Poke);
    }

    /// Ask the thinking engine to move now (sends `stop`).
    pub fn move_now(&self) {
        let _ = self.tx.send(ControlMsg::MoveNow);
    }

    /// Presses the button option `name` of the engine playing `side`, or of
    /// the analysis engine with `None`, at once, even mid-search.
    pub fn press(&self, side: Option<Color>, name: String) {
        let _ = self.tx.send(ControlMsg::Press { side, name });
    }

    /// Ends the coordinator, which quits its engines (the session closed).
    pub fn shutdown(&self) {
        let _ = self.tx.send(ControlMsg::Shutdown);
    }
}

/// Which actor a message comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Player {
        generation: u64,
        side: Color,
    },
    /// Each analysis engine started gets a new run number.
    Analysis {
        run: u64,
    },
}

/// What an engine process is for. Analysis gets the profile's analysis
/// options (searching until `stop`, reporting progress).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    Play,
    Analysis,
}

enum ControlMsg {
    Poke,
    MoveNow,
    Press { side: Option<Color>, name: String },
    Shutdown,
    FromActor { origin: Origin, request: u64, event: ActorEvent },
}

enum ActorEvent {
    Line(EngineMessage),
    /// `author` is who the engine's evals are kept under in the game
    /// database: its `id name` and `id version`.
    Started {
        name: String,
        author: String,
        profile: Profile,
    },
    /// The engine became another one (an option picked its net, say), whose
    /// evals are kept under `author`. What it says from here on is that
    /// engine's.
    Renamed {
        author: String,
    },
    BestMove(String),
    Failed(String),
}

enum ActorCmd {
    Think {
        request: u64,
        /// A set position the moves start from (sent with `setposition`),
        /// boxed to keep the commands small.
        start: Option<Box<Position>>,
        moves: Vec<String>,
        tc: Option<TimeControl>,
        reserves: Option<[Duration; 2]>,
    },
    Stop,
    /// New options for this game, sent before the next search (right away
    /// if the engine is idle).
    SetOptions(Vec<EngineOption>),
    /// A button option to press, at once even if the engine is searching
    /// (the user wants it to act now).
    Press(String),
}

struct ActorHandle {
    engine_id: String,
    /// The options for this game it was last given.
    options: Vec<EngineOption>,
    cmd: UnboundedSender<ActorCmd>,
    profile: Profile,
}

struct Pending {
    request: u64,
    side: Color,
    ply: usize,
    stop_at: Option<Instant>,
    stop_sent: bool,
}

/// The analysis engine and what it's searching.
struct Analysis {
    run: u64,
    engine_id: String,
    name: String,
    /// The options for this session it was last given.
    options: Vec<EngineOption>,
    /// The engine's saved options, under `options`.
    saved: Vec<EngineOption>,
    cmd: UnboundedSender<ActorCmd>,
    profile: Profile,
    started: bool,
    /// The node being searched; `None` when there's nothing to search.
    target: Option<AnalysisTarget>,
    /// The request searching `target`; output from older ones is dropped.
    request: u64,
    state: AnalysisState,
    /// When this search's time is up, in a run over the whole game; once
    /// it's stopped, when to move on without its `bestmove`.
    stop_at: Option<Instant>,
    /// When that timed search started; taken when it's over, so it ends once.
    timed_from: Option<Instant>,
    /// The timed search was stopped after this long and its `bestmove` is
    /// awaited: what the engine says on `stop` is often the only line a
    /// short search gets.
    stopping: Option<Duration>,
    /// What this search has found so far.
    line: Option<AnalysisLine>,
    /// Engine output not sent yet.
    log: Vec<String>,
    /// A PV was cut short at an illegal move in this search (logged once).
    pv_cut: bool,
    /// The engine said this search's result is proven (`info proven`), so
    /// its scores no longer change the eval.
    proven: bool,
    /// Something changed since the last update.
    dirty: bool,
    sent_at: Option<Instant>,
    /// While the engine keeps its search tree: what this process has
    /// searched of each line (by [`tree_key`]), in all.
    kept: Option<HashMap<String, Searched>>,
    /// What the engine had searched of this search's line before it began.
    base: Searched,
}

/// Search done on a line: time and playouts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Searched {
    time_ms: u64,
    nodes: u64,
}

/// A line as an engine keeps its tree: the start and the moves, which is
/// the history its nodes depend on.
fn tree_key(t: &AnalysisTarget) -> String {
    let start = t.start.as_ref().map(|p| p.to_short_string()).unwrap_or_default();
    format!("{start}|{}", t.moves.join(" "))
}

pub fn spawn(events: Events, session: SharedSession, registry: SharedRegistry) -> Controller {
    let (controller, run) = new(events, session, registry);
    tauri::async_runtime::spawn(run);
    controller
}

/// The controller and the coordinator task to run on a Tokio runtime.
fn new(
    events: Events,
    session: SharedSession,
    registry: SharedRegistry,
) -> (Controller, impl Future<Output = ()> + Send + 'static) {
    let (tx, rx) = unbounded_channel();
    let coordinator = Coordinator {
        events,
        session,
        registry,
        tx: tx.clone(),
        generation: None,
        actors: [None, None],
        failed: [false, false],
        pending: None,
        next_request: 1,
        analysis: None,
        next_run: 1,
    };
    (Controller { tx }, coordinator.run(rx))
}

struct Coordinator {
    events: Events,
    session: SharedSession,
    registry: SharedRegistry,
    tx: UnboundedSender<ControlMsg>,
    generation: Option<u64>,
    actors: [Option<ActorHandle>; 2],
    /// Sides whose engine failed in this generation; not restarted.
    failed: [bool; 2],
    pending: Option<Pending>,
    next_request: u64,
    analysis: Option<Analysis>,
    next_run: u64,
}

impl Coordinator {
    async fn run(mut self, mut rx: UnboundedReceiver<ControlMsg>) {
        loop {
            self.sync();
            let timer = self.next_timer();
            tokio::select! {
                msg = rx.recv() => match msg {
                    // Dropping the actors' senders quits the engines.
                    Some(ControlMsg::Shutdown) | None => return,
                    Some(msg) => self.handle(msg),
                },
                _ = sleep_until(timer), if timer.is_some() => self.on_timer(),
            }
        }
    }

    fn emit(&self, session: &Session, animation: Vec<crate::dto::AnimStep>) {
        emit_session(&self.events, session, animation, None);
    }

    fn output(&self, side: Color, kind: EngineOutputKind, text: String) {
        self.publish(EngineOutput {
            seq: 0,
            side,
            kind,
            text,
            depth: None,
            score: None,
            chance: None,
            decided: None,
            turns: None,
            pv: None,
        });
    }

    /// Keeps a player's output in the session, for a panel opening later,
    /// and sends it.
    fn publish(&self, out: EngineOutput) {
        let out = lock(&self.session).record_engine_output(out);
        emit(&self.events, ENGINE_OUTPUT, out);
    }

    fn sync(&mut self) {
        self.sync_players();
        self.sync_analysis();
    }

    /// Brings the match actors and the pending request in line with the session.
    fn sync_players(&mut self) {
        let (generation, engines, turn) = {
            let s = lock(&self.session);
            (s.generation(), s.engine_players(), s.engine_turn())
        };
        if self.generation != Some(generation) {
            // New game or match: dropping the actors' senders quits them.
            self.actors = [None, None];
            self.failed = [false, false];
            self.pending = None;
            self.generation = Some(generation);
        }
        // A takeback can leave an engine thinking about a turn that's gone:
        // stop it, and its reply (for the old request) is ignored.
        if let Some(p) = &self.pending
            && turn.as_ref().is_none_or(|t| (t.side, t.ply) != (p.side, p.ply))
        {
            if let Some(a) = &self.actors[p.side.index()] {
                let _ = a.cmd.send(ActorCmd::Stop);
            }
            self.pending = None;
        }
        for side in Color::ALL {
            let wanted = &engines[side.index()];
            let current = self.actors[side.index()].as_ref().map(|a| &a.engine_id);
            if wanted.as_ref().map(|(id, _)| id) != current && !self.failed[side.index()] {
                self.actors[side.index()] =
                    wanted.as_ref().and_then(|(id, options)| self.start_actor(generation, side, id, options));
            } else if let (Some((_, options)), Some(actor)) = (wanted, &mut self.actors[side.index()])
                && actor.options != *options
            {
                actor.options = options.clone();
                let _ = actor.cmd.send(ActorCmd::SetOptions(options.clone()));
            }
        }
        if let Some(turn) = turn
            && self.pending.is_none()
            && let Some(actor) = &self.actors[turn.side.index()]
        {
            let request = self.next_request;
            self.next_request += 1;
            let stop_at = turn.deadline.map(|d| {
                let allowance = d.saturating_duration_since(Instant::now());
                d - STOP_MARGIN.min(allowance / 4)
            });
            let cmd = ActorCmd::Think {
                request,
                start: turn.start.map(Box::new),
                moves: turn.moves,
                tc: turn.time_control,
                reserves: turn.reserves,
            };
            if actor.cmd.send(cmd).is_ok() {
                self.pending =
                    Some(Pending { request, side: turn.side, ply: turn.ply, stop_at, stop_sent: false });
                let mut s = lock(&self.session);
                s.set_thinking(Some(turn.side));
                self.emit(&s, Vec::new());
            }
        }
    }

    fn start_actor(
        &mut self,
        generation: u64,
        side: Color,
        engine_id: &str,
        options: &[EngineOption],
    ) -> Option<ActorHandle> {
        let spec = lock(&self.registry).get(engine_id);
        let Some(spec) = spec else {
            self.failed[side.index()] = true;
            let mut s = lock(&self.session);
            s.engine_failed(generation, side, format!("engine {engine_id:?} isn't configured"));
            self.emit(&s, Vec::new());
            return None;
        };
        let (cmd_tx, cmd_rx) = unbounded_channel();
        let origin = Origin::Player { generation, side };
        tokio::spawn(run_actor(spec, options.to_vec(), Purpose::Play, origin, cmd_rx, self.tx.clone()));
        Some(ActorHandle {
            engine_id: engine_id.to_string(),
            options: options.to_vec(),
            cmd: cmd_tx,
            profile: Profile::Generic,
        })
    }

    /// Starts, stops or switches the analysis engine as the session asks,
    /// and points it at the session's analysis target. Only the latest
    /// target is ever sent; the actor drops searches overtaken by a newer
    /// one before starting them.
    fn sync_analysis(&mut self) {
        let (wanted, target) = {
            let mut s = lock(&self.session);
            if s.refresh_sweep() {
                emit_session(&self.events, &s, Vec::new(), None);
            }
            (s.analysis_engine().cloned(), s.analysis_target())
        };
        let mut changed = false;
        if self.analysis.as_ref().map(|a| &a.engine_id) != wanted.as_ref().map(|w| &w.id) {
            // Dropping the old actor's sender quits its engine.
            let was_on = self.analysis.take().is_some();
            match &wanted {
                Some(w) => {
                    self.analysis = self.start_analysis(w);
                    changed = true;
                }
                None if was_on => self.send_analysis_view(AnalysisView::off()),
                None => {}
            }
        }
        let Some(a) = &mut self.analysis else { return };
        // New options stop the search; it starts again with them.
        let restart = wanted.as_ref().is_some_and(|w| w.options != a.options);
        if let Some(w) = wanted.filter(|_| restart) {
            a.options = w.options;
            let _ = a.cmd.send(ActorCmd::SetOptions(a.options.clone()));
            if a.started {
                a.follow_tree();
            }
        }
        let same = match (&a.target, &target) {
            (Some(old), Some(new)) => old.same(new),
            (old, new) => old.is_none() && new.is_none(),
        };
        if !same || (restart && target.is_some()) {
            // A run's timed search replaced before its time was up was cut
            // short: charge what it had.
            if let Some(from) = a.timed_from.take()
                && let Some(old) = a.target.as_ref().filter(|t| t.time.is_some() && t.probe.is_none())
            {
                let elapsed = a.stopping.take().unwrap_or_else(|| from.elapsed());
                let total = a.searched_total(elapsed);
                lock(&self.session).sweep_cut(old.generation, old.node, elapsed, total);
            }
            match target {
                Some(t) => {
                    a.search(t, self.next_request);
                    self.next_request += 1;
                }
                None => {
                    let _ = a.cmd.send(ActorCmd::Stop);
                    a.target = None;
                    a.stop_at = None;
                    a.timed_from = None;
                    a.stopping = None;
                    if a.started {
                        a.state = AnalysisState::Idle;
                    }
                    a.line = None;
                    a.pv_cut = false;
                    a.proven = false;
                }
            }
            changed = true;
        }
        if changed {
            self.flush_analysis(true);
        }
    }

    fn start_analysis(&mut self, engine: &AnalysisEngine) -> Option<Analysis> {
        let spec = lock(&self.registry).get(&engine.id);
        let Some(spec) = spec else {
            self.analysis_failed(engine, format!("engine {:?} isn't configured", engine.name));
            return None;
        };
        let run = self.next_run;
        self.next_run += 1;
        let (cmd_tx, cmd_rx) = unbounded_channel();
        let origin = Origin::Analysis { run };
        tokio::spawn(run_actor(
            spec.clone(),
            engine.options.clone(),
            Purpose::Analysis,
            origin,
            cmd_rx,
            self.tx.clone(),
        ));
        Some(Analysis {
            run,
            engine_id: engine.id.clone(),
            name: engine.name.clone(),
            options: engine.options.clone(),
            saved: spec.options.clone(),
            cmd: cmd_tx,
            profile: Profile::Generic,
            started: false,
            target: None,
            request: 0,
            state: AnalysisState::Starting,
            stop_at: None,
            timed_from: None,
            stopping: None,
            line: None,
            log: Vec::new(),
            pv_cut: false,
            proven: false,
            dirty: true,
            sent_at: None,
            kept: None,
            base: Searched::default(),
        })
    }

    /// The analysis engine failed: analysis is turned off (if it's still
    /// this engine's) and the panel says why. Nothing in the game changes.
    fn analysis_failed(&mut self, engine: &AnalysisEngine, detail: String) {
        self.analysis = None;
        {
            let mut s = lock(&self.session);
            if s.analysis_engine().is_some_and(|a| a.id == engine.id) {
                let _ = s.set_analysis(None);
                s.retro_engine_failed(&engine.id);
                self.emit(&s, Vec::new());
            }
        }
        let view = AnalysisView {
            state: AnalysisState::Failed,
            engine: Some(engine.name.clone()),
            detail: Some(detail),
            ..AnalysisView::off()
        };
        self.send_analysis_view(view);
    }

    fn send_analysis_view(&self, view: AnalysisView) {
        emit(&self.events, ANALYSIS_UPDATE, view);
    }

    /// Sends the analysis update if one is due (or at once with `force`),
    /// and keeps the search's line with its node in the session.
    fn flush_analysis(&mut self, force: bool) {
        let Some(a) = &mut self.analysis else { return };
        let now = Instant::now();
        let due = a.sent_at.is_none_or(|t| now >= t + ANALYSIS_INTERVAL);
        if !(force || (a.dirty && due)) {
            return;
        }
        let probing = a.target.as_ref().is_some_and(|t| t.probe.is_some());
        if probing {
            // What it finds isn't shown: it may be the answer.
            a.log.clear();
        }
        let (line, stored) = match &a.target {
            Some(_) if probing => (None, false),
            Some(t) => {
                let mut s = lock(&self.session);
                let kept = s.stored_analysis(t.generation, &a.engine_id, t.node).cloned();
                if let Some(l) = &a.line {
                    s.store_analysis(t.generation, &a.engine_id, l);
                }
                match (&a.line, kept) {
                    (Some(l), Some(k)) if more_search(&k, l) => (Some(k), true),
                    (Some(l), _) => (Some(l.clone()), false),
                    (None, k) => (k.clone(), k.is_some()),
                }
            }
            None => (None, false),
        };
        let view = AnalysisView {
            state: a.state,
            engine: Some(a.name.clone()),
            node: a.target.as_ref().map(|t| t.node),
            label: a.target.as_ref().map(|t| t.label.clone()),
            line,
            stored,
            log: std::mem::take(&mut a.log),
            detail: None,
        };
        a.dirty = false;
        a.sent_at = Some(now);
        emit(&self.events, ANALYSIS_UPDATE, view);
    }

    fn next_timer(&self) -> Option<Instant> {
        let stop = self.pending.as_ref().filter(|p| !p.stop_sent).and_then(|p| p.stop_at);
        let deadline = lock(&self.session).turn_deadline();
        let analysis = self
            .analysis
            .as_ref()
            .filter(|a| a.dirty)
            .map(|a| a.sent_at.map_or_else(Instant::now, |t| t + ANALYSIS_INTERVAL));
        let sweep = self.analysis.as_ref().and_then(|a| a.stop_at);
        [stop, deadline, analysis, sweep].into_iter().flatten().min()
    }

    /// The time of a search in a run over the whole game is up: stops it
    /// and waits for its `bestmove` (up to [`STOP_TIMEOUT`]), since the
    /// engine may give its line only then.
    fn sweep_step_stop(&mut self) {
        let Some(a) = &mut self.analysis else { return };
        let Some(from) = a.timed_from else { return };
        a.stopping = Some(from.elapsed());
        a.stop_at = Some(Instant::now() + STOP_TIMEOUT);
        let _ = a.cmd.send(ActorCmd::Stop);
    }

    /// The search of a position in a run over the whole game is over: keeps
    /// what it found and moves the run on, charging the time until it was
    /// stopped. An engine that never answered the `stop` gets the next
    /// `Think`, which fails as usual if it won't stop.
    /// `ended`: the engine ended the search by itself (a proven result).
    fn sweep_step_done(&mut self, ended: bool) {
        self.flush_analysis(true);
        let Some(a) = &mut self.analysis else { return };
        a.stop_at = None;
        let stopped = a.stopping.take();
        let Some(from) = a.timed_from.take() else { return };
        let Some(t) = a.target.as_ref().filter(|t| t.time.is_some()) else { return };
        let mut s = lock(&self.session);
        if let Some(probe) = t.probe {
            s.retro_searched(t.generation, &a.engine_id, probe, a.line.as_ref());
            emit_session(&self.events, &s, Vec::new(), None);
            return;
        }
        let elapsed = stopped.unwrap_or_else(|| from.elapsed());
        let total = a.searched_total(elapsed);
        s.sweep_done(t.generation, t.node, elapsed, total, ended && stopped.is_none());
        emit_session(&self.events, &s, Vec::new(), None);
    }

    fn on_timer(&mut self) {
        self.flush_analysis(false);
        if let Some(a) = &self.analysis
            && a.stop_at.is_some_and(|t| Instant::now() >= t)
        {
            if a.stopping.is_some() {
                self.sweep_step_done(false);
            } else {
                self.sweep_step_stop();
            }
        }
        let now = Instant::now();
        if let Some(p) = &mut self.pending
            && !p.stop_sent
            && p.stop_at.is_some_and(|t| now >= t)
        {
            p.stop_sent = true;
            if let Some(actor) = &self.actors[p.side.index()] {
                let _ = actor.cmd.send(ActorCmd::Stop);
            }
        }
        let mut s = lock(&self.session);
        if s.check_timeout(now) {
            self.emit(&s, Vec::new());
            drop(s);
            // The engine (if any) may still be thinking; its reply will be stale.
            if let Some(p) = self.pending.take()
                && let Some(actor) = &self.actors[p.side.index()]
            {
                let _ = actor.cmd.send(ActorCmd::Stop);
            }
        }
    }

    fn handle(&mut self, msg: ControlMsg) {
        match msg {
            ControlMsg::Poke | ControlMsg::Shutdown => {}
            ControlMsg::MoveNow => {
                if let Some(p) = &mut self.pending
                    && let Some(actor) = &self.actors[p.side.index()]
                {
                    p.stop_sent = true;
                    let _ = actor.cmd.send(ActorCmd::Stop);
                }
            }
            ControlMsg::Press { side: Some(side), name } => {
                let Some(actor) = &self.actors[side.index()] else { return };
                let _ = actor.cmd.send(ActorCmd::Press(name.clone()));
                self.output(side, EngineOutputKind::Status, format!("button {name}"));
            }
            ControlMsg::Press { side: None, name } => {
                let Some(a) = &mut self.analysis else { return };
                let _ = a.cmd.send(ActorCmd::Press(name.clone()));
                a.log.push(format!("button {name}"));
                a.dirty = true;
                self.flush_analysis(true);
            }
            ControlMsg::FromActor { origin: Origin::Player { generation, side }, request, event } => {
                if self.generation != Some(generation) {
                    return;
                }
                self.on_player_event(generation, side, request, event);
            }
            ControlMsg::FromActor { origin: Origin::Analysis { run }, request, event } => {
                self.on_analysis_event(run, request, event);
            }
        }
    }

    fn on_player_event(&mut self, generation: u64, side: Color, request: u64, event: ActorEvent) {
        match event {
            ActorEvent::Line(msg) => {
                let profile = self.actors[side.index()].as_ref().map_or(Profile::Generic, |a| a.profile);
                if let Some(out) = engine_output(side, profile, msg) {
                    self.publish(out);
                }
            }
            ActorEvent::Started { name, profile, .. } => {
                if let Some(actor) = &mut self.actors[side.index()] {
                    actor.profile = profile;
                }
                self.output(side, EngineOutputKind::Status, format!("{name} ready"));
            }
            // A player's evals aren't kept.
            ActorEvent::Renamed { .. } => {}
            ActorEvent::BestMove(text) => {
                let Some(p) = self.pending.take_if(|p| p.request == request) else { return };
                self.output(side, EngineOutputKind::Status, format!("bestmove {text}"));
                let mut s = lock(&self.session);
                if let Ok(anim) = s.apply_engine_move(generation, p.side, p.ply, &text) {
                    emit_session(&self.events, &s, anim, s.last_move_time());
                }
            }
            ActorEvent::Failed(detail) => {
                self.actors[side.index()] = None;
                self.failed[side.index()] = true;
                if self.pending.as_ref().is_some_and(|p| p.side == side) {
                    self.pending = None;
                }
                self.output(side, EngineOutputKind::Status, detail.clone());
                let mut s = lock(&self.session);
                s.engine_failed(generation, side, detail);
                self.emit(&s, Vec::new());
            }
        }
    }

    fn on_analysis_event(&mut self, run: u64, request: u64, event: ActorEvent) {
        let Some(a) = self.analysis.as_mut().filter(|a| a.run == run) else { return };
        match event {
            ActorEvent::Started { name, author, profile } => {
                lock(&self.session).set_engine_author(&a.engine_id, author);
                a.profile = profile;
                a.started = true;
                a.follow_tree();
                a.set_stop_time();
                if a.state == AnalysisState::Starting {
                    a.state = if a.target.is_some() { AnalysisState::Searching } else { AnalysisState::Idle };
                }
                a.log.push(format!("{name} ready"));
                a.dirty = true;
            }
            ActorEvent::Renamed { author } => {
                lock(&self.session).set_engine_author(&a.engine_id, author);
                a.renamed();
            }
            ActorEvent::Line(msg) => {
                let Some(search) = read_search(a.profile, msg) else { return };
                if request == 0 {
                    // Before any search: what it said about its options.
                    a.log.push(search.text);
                    a.dirty = true;
                } else if request == a.request && a.target.is_some() {
                    a.read(search);
                }
            }
            ActorEvent::BestMove(text) => {
                if request != a.request || a.target.is_none() {
                    return;
                }
                a.state = AnalysisState::Finished;
                a.read_best_move(text);
                self.sweep_step_done(true);
            }
            ActorEvent::Failed(detail) => {
                let engine = AnalysisEngine {
                    id: a.engine_id.clone(),
                    name: a.name.clone(),
                    options: a.options.clone(),
                };
                self.analysis_failed(&engine, detail);
            }
        }
    }
}

impl Analysis {
    /// Has the engine search `target` as request `request`, from scratch.
    fn search(&mut self, target: AnalysisTarget, request: u64) {
        self.request = request;
        let cmd = ActorCmd::Think {
            request,
            start: target.start.clone().map(Box::new),
            moves: target.moves.clone(),
            tc: None,
            reserves: None,
        };
        // If the actor is gone, its failure report is on the way.
        let _ = self.cmd.send(cmd);
        self.state = if self.started { AnalysisState::Searching } else { AnalysisState::Starting };
        self.base = self.kept.as_ref().and_then(|k| k.get(&tree_key(&target)).copied()).unwrap_or_default();
        self.target = Some(target);
        self.line = None;
        self.pv_cut = false;
        self.proven = false;
        self.stopping = None;
        self.set_stop_time();
    }

    /// Starts the clock of a timed search, once the engine is up. A run
    /// asks for a position's search in all, so a kept tree's search takes
    /// only what it adds, except a search capped at a game's pace, which
    /// runs its whole time (`AnalysisTarget::added`).
    fn set_stop_time(&mut self) {
        let time = self.target.as_ref().and_then(|t| t.time).filter(|_| self.started);
        let added = self.target.as_ref().is_some_and(|t| t.added);
        let base = Duration::from_millis(self.base.time_ms);
        let time = time.map(|t| search_time(t, added, base));
        self.stop_at = time.map(|t| Instant::now() + t);
        self.timed_from = time.map(|_| Instant::now());
    }

    /// Checks, now that the engine is up or its options changed, whether
    /// it keeps its tree, and forgets what it searched if that changed.
    fn follow_tree(&mut self) {
        let merged = merge_options(&self.saved, &self.options);
        let keeps = self.profile.keeps_tree(merged.iter().map(|o| (o.name.as_str(), o.value.as_str())));
        if keeps != self.kept.is_some() {
            self.kept = keeps.then(HashMap::new);
            self.base = Searched::default();
        }
    }

    /// The engine is another one now: nothing found or searched so far is
    /// its own.
    fn renamed(&mut self) {
        self.line = None;
        self.pv_cut = false;
        self.proven = false;
        self.kept = self.kept.is_some().then(HashMap::new);
        self.base = Searched::default();
        if self.stopping.is_none() {
            self.set_stop_time();
        }
        self.dirty = true;
    }

    /// This search's line in all, `elapsed` into it: what the engine had
    /// searched of the line before it, and this search.
    fn searched_total(&self, elapsed: Duration) -> Duration {
        Duration::from_millis(self.base.time_ms) + elapsed
    }

    /// Takes in the engine's answer. Without a PV (Sharp sends none for a
    /// setup), the move it chose is the line.
    fn read_best_move(&mut self, text: String) {
        let no_pv = self.line.as_ref().is_none_or(|l| l.pv.is_empty());
        let playable = !text.trim().is_empty() && !text.trim().eq_ignore_ascii_case("resign");
        let search = Search {
            kind: EngineOutputKind::Info,
            text: format!("bestmove {text}"),
            pv: (no_pv && playable).then(|| vec![text]),
            ..Search::default()
        };
        self.read(search);
    }

    /// Takes in one line of the current search's output.
    fn read(&mut self, mut search: Search) {
        let Some(t) = &self.target else { return };
        let progress = search.progress();
        if !search.text.is_empty() {
            self.log.push(std::mem::take(&mut search.text));
        }
        if !progress {
            return;
        }
        let mover = t.game.current_position().side_to_move();
        let line = self.line.get_or_insert_with(|| AnalysisLine {
            node: t.node,
            depth: None,
            eval: None,
            pv: Vec::new(),
            nodes: None,
            time_ms: None,
            runner_up_lead: None,
        });
        line.eval = update_eval(line.eval, &mut self.proven, &search, mover);
        if let Some(d) = search.depth {
            line.depth = Some(d);
        }
        if let Some(n) = search.nodes {
            line.nodes = Some(self.base.nodes + n);
        }
        if let Some(t) = search.time {
            line.time_ms = Some(self.base.time_ms + (t * 1000.0).round() as u64);
        }
        if let Some(kept) = &mut self.kept
            && (search.nodes.is_some() || search.time.is_some())
        {
            let total = Searched { time_ms: line.time_ms.unwrap_or(0), nodes: line.nodes.unwrap_or(0) };
            kept.insert(tree_key(t), total);
        }
        if let Some(l) = search.runner_up_lead {
            line.runner_up_lead = Some(l);
        }
        if let Some(pv) = search.pv {
            let (turns, cut) = validate_pv(&t.game, &pv);
            line.pv = turns;
            if let Some(bad) = cut
                && !self.pv_cut
            {
                self.pv_cut = true;
                self.log.push(format!("PV cut short at an illegal turn: {bad}"));
            }
        }
        self.dirty = true;
    }
}

impl AnalysisView {
    fn off() -> AnalysisView {
        AnalysisView {
            state: AnalysisState::Off,
            engine: None,
            node: None,
            label: None,
            line: None,
            stored: false,
            log: Vec::new(),
            detail: None,
        }
    }
}

/// A score from the mover's side as an eval from gold's, with the
/// winner's turns to a proven result.
fn eval_for_gold(score: Score, mover: Color, turns: Option<u32>) -> Eval {
    let score = if mover == Color::Silver { score.flipped() } else { score };
    match score {
        Score::CentiRabbits(value) => Eval::CentiRabbits { value, chance: None },
        Score::Win => Eval::Decided { winner: Color::Gold, turns },
        Score::Loss => Eval::Decided { winner: Color::Silver, turns },
    }
}

/// Checks a PV turn by turn from the end of `game`, keeping the legal turns
/// up to the first that isn't (returned too) or that ends the game.
pub(crate) fn validate_pv(game: &Game, turns: &[String]) -> (Vec<PvTurn>, Option<String>) {
    let mut game = game.clone();
    let mut out = Vec::new();
    for turn in turns {
        let ply = game.ply_count();
        let mover = game.current_position().side_to_move();
        match game.play_notation(turn) {
            Ok(result) => {
                let mv = &game.moves()[ply];
                out.push(PvTurn {
                    label: game.move_label(ply),
                    notation: mv.notation(),
                    steps: steps_view(mover, mv),
                });
                if result.is_some() {
                    break;
                }
            }
            Err(_) => return (out, Some(turn.clone())),
        }
    }
    (out, None)
}

async fn sleep_until(t: Option<Instant>) {
    if let Some(t) = t {
        tokio::time::sleep_until(tokio::time::Instant::from_std(t)).await;
    }
}

/// One engine process. Keeps the engine's view of the game in sync with the
/// move list it's given, thinks on request, and reports everything back.
///
/// A `Think` while the engine is searching first stops the search and waits
/// for its `bestmove`, so moves never reach an engine mid-search (analysis
/// does this; a match never does). Of several `Think`s waiting, only the
/// newest is searched.
///
/// `game` holds options for this game over the engine's saved ones. New ones
/// (`SetOptions`) are sent when the engine isn't searching, only those that
/// changed.
async fn run_actor(
    spec: EngineSpec,
    game: Vec<EngineOption>,
    purpose: Purpose,
    origin: Origin,
    mut cmds: UnboundedReceiver<ActorCmd>,
    out: UnboundedSender<ControlMsg>,
) {
    let report = |request: u64, event: ActorEvent| {
        let _ = out.send(ControlMsg::FromActor { origin, request, event });
    };
    let mut engine = match Engine::start(&engine_config(&spec)).await {
        Ok(e) => e,
        Err(e) => {
            report(0, ActorEvent::Failed(format!("{} failed to start: {e}", spec.name)));
            return;
        }
    };
    let profile = Profile::detect(engine.id());
    // What the engine says about its options (errors, mostly) is passed on.
    let mut applied = merge_options(&spec.options, &game);
    let options = send_options(&mut engine, &applied, profile, purpose).await;
    match options.and(engine.is_ready(Duration::from_secs(10)).await) {
        Ok(said) => said.into_iter().for_each(|m| report(0, ActorEvent::Line(m))),
        Err(e) => {
            report(0, ActorEvent::Failed(format!("{} failed: {e}", spec.name)));
            return;
        }
    }
    let mut author = author_of(&engine, &spec);
    report(0, ActorEvent::Started { name: engine.name().to_string(), author: author.clone(), profile });
    // What the engine has been told, or None before its first `newgame`.
    let mut told: Option<Told> = None;
    let mut thinking: Option<u64> = None;
    let mut stop_sent = false;
    // Options for this game waiting for the search to end.
    let mut waiting: Option<Vec<EngineOption>> = None;
    // When to send `stop` again to a search restarted after a lost `stop`.
    let mut restop: Option<tokio::time::Instant> = None;
    loop {
        // Before anything the engine says of its next search is read.
        let now = author_of(&engine, &spec);
        if now != author {
            author = now;
            report(0, ActorEvent::Renamed { author: author.clone() });
        }
        let first = tokio::select! {
            cmd = cmds.recv() => match cmd {
                None => {
                    engine.quit(Duration::from_secs(2)).await.ok();
                    return;
                }
                Some(cmd) => cmd,
            },
            msg = engine.recv(), if thinking.is_some() => {
                let request = thinking.expect("guarded");
                match msg {
                    Ok(EngineMessage::BestMove(text)) => {
                        thinking = None;
                        report(request, ActorEvent::BestMove(text));
                        if let Some(options) = waiting.take()
                            && let Err(e) = apply_options(&mut engine, &mut applied, options, &report).await
                        {
                            report(0, ActorEvent::Failed(format!("{} failed: {e}", spec.name)));
                            return;
                        }
                    }
                    Ok(other) => {
                        let lost = stop_sent && profile.ends_search_without_move(&other);
                        report(request, ActorEvent::Line(other));
                        if lost && purpose == Purpose::Analysis {
                            // The search is over, with nothing to report.
                            thinking = None;
                        } else if lost {
                            // A player must still move: search again, and
                            // stop once the search is under way.
                            if let Err(e) = engine.go().await {
                                report(request, ActorEvent::Failed(format!("{} failed: {e}", spec.name)));
                                return;
                            }
                            restop = Some(tokio::time::Instant::now() + RESTOP_DELAY);
                        }
                    }
                    Err(e) => {
                        report(request, ActorEvent::Failed(format!("{} failed: {e}", spec.name)));
                        return;
                    }
                }
                continue;
            }
            _ = tokio::time::sleep_until(restop.unwrap_or_else(tokio::time::Instant::now)), if restop.is_some() => {
                restop = None;
                if thinking.is_some() {
                    engine.stop().await.ok();
                }
                continue;
            }
        };
        let mut queue = vec![first];
        while let Ok(cmd) = cmds.try_recv() {
            queue.push(cmd);
        }
        let newest = queue.iter().rposition(|c| matches!(c, ActorCmd::Think { .. }));
        for (i, cmd) in queue.into_iter().enumerate() {
            match cmd {
                ActorCmd::Think { .. } if Some(i) != newest => {}
                ActorCmd::Think { request, start, moves, tc, reserves } => {
                    let mut ready = Ok(());
                    if let Some(old) = thinking.take() {
                        ready = finish_search(&mut engine, profile, old, stop_sent, &report).await;
                    }
                    if ready.is_ok()
                        && let Some(options) = waiting.take()
                    {
                        ready = apply_options(&mut engine, &mut applied, options, &report).await;
                    }
                    if ready.is_ok() {
                        let start = start.map(|p| *p);
                        ready = prepare(&mut engine, &mut told, Told { start, moves }, tc, reserves).await;
                    }
                    if ready.is_ok() {
                        ready = engine.go().await;
                    }
                    if let Err(e) = ready {
                        report(request, ActorEvent::Failed(format!("{} failed: {e}", spec.name)));
                        return;
                    }
                    thinking = Some(request);
                    stop_sent = false;
                    restop = None;
                }
                ActorCmd::SetOptions(options) => {
                    let options = merge_options(&spec.options, &options);
                    if thinking.is_some() {
                        waiting = Some(options);
                    } else if let Err(e) = apply_options(&mut engine, &mut applied, options, &report).await {
                        report(0, ActorEvent::Failed(format!("{} failed: {e}", spec.name)));
                        return;
                    }
                }
                ActorCmd::Press(name) => {
                    // Mid-search, what it says comes with the search output
                    // (`isready` would wait on the search).
                    let pressed = match thinking {
                        Some(_) => engine.press(&name).await,
                        None => press(&mut engine, &name, &report).await,
                    };
                    if let Err(e) = pressed {
                        report(0, ActorEvent::Failed(format!("{} failed: {e}", spec.name)));
                        return;
                    }
                }
                ActorCmd::Stop => {
                    if thinking.is_some() && !stop_sent {
                        engine.stop().await.ok();
                        stop_sent = true;
                    }
                }
            }
        }
    }
}

/// Who `engine`'s evals are kept under, by what it says it is now. An
/// engine that gives no version is told apart by the release it was
/// installed from.
fn author_of(engine: &Engine, spec: &EngineSpec) -> String {
    let id = engine.id();
    let version = id.version.as_deref().or(spec.installed.as_ref().map(|i| i.version.as_str()));
    crate::library::engine_author(id.name.as_deref(), version, &spec.name)
}

/// Sends the options for `purpose`: for analysis, the profile's (unless the
/// user set the same option), then the user's own.
async fn send_options(
    engine: &mut Engine,
    options: &[EngineOption],
    profile: Profile,
    purpose: Purpose,
) -> Result<(), AeiError> {
    if purpose == Purpose::Analysis {
        for &(name, value) in profile.analysis_options() {
            if !options.iter().any(|o| o.name.eq_ignore_ascii_case(name)) {
                engine.set_option(name, value).await?;
            }
        }
    }
    for o in options {
        engine.set_option(&o.name, &o.value).await?;
    }
    Ok(())
}

/// The options to send: `saved` without those `game` sets, then `game`'s.
fn merge_options(saved: &[EngineOption], game: &[EngineOption]) -> Vec<EngineOption> {
    let mut merged: Vec<EngineOption> =
        saved.iter().filter(|s| !game.iter().any(|g| g.name == s.name)).cloned().collect();
    merged.extend(game.iter().cloned());
    merged
}

/// Sends the options in `options` that differ from those `applied` (an
/// option no longer listed keeps its value), records them, and passes on
/// what the engine says about them (`report`).
async fn apply_options(
    engine: &mut Engine,
    applied: &mut Vec<EngineOption>,
    options: Vec<EngineOption>,
    report: &impl Fn(u64, ActorEvent),
) -> Result<(), AeiError> {
    let changed: Vec<_> = options.iter().filter(|o| !applied.contains(o)).cloned().collect();
    *applied = options;
    if changed.is_empty() {
        return Ok(());
    }
    for o in &changed {
        engine.set_option(&o.name, &o.value).await?;
    }
    let said = engine.is_ready(Duration::from_secs(10)).await?;
    said.into_iter().for_each(|m| report(0, ActorEvent::Line(m)));
    Ok(())
}

/// Presses the button option `name` of an idle engine and passes on what
/// it says about it (`report`).
async fn press(engine: &mut Engine, name: &str, report: &impl Fn(u64, ActorEvent)) -> Result<(), AeiError> {
    engine.press(name).await?;
    let said = engine.is_ready(Duration::from_secs(10)).await?;
    said.into_iter().for_each(|m| report(0, ActorEvent::Line(m)));
    Ok(())
}

/// Stops the search for `request` and waits for its `bestmove` (or the
/// profile's sign that there won't be one), passing on what the engine says
/// meanwhile.
async fn finish_search(
    engine: &mut Engine,
    profile: Profile,
    request: u64,
    stop_sent: bool,
    report: &impl Fn(u64, ActorEvent),
) -> Result<(), AeiError> {
    if !stop_sent {
        engine.stop().await?;
    }
    let deadline = tokio::time::Instant::now() + STOP_TIMEOUT;
    loop {
        match engine.recv_until(deadline).await? {
            None => return Err(AeiError::Timeout("bestmove after stop")),
            Some(EngineMessage::BestMove(text)) => {
                report(request, ActorEvent::BestMove(text));
                return Ok(());
            }
            Some(other) => {
                let done = profile.ends_search_without_move(&other);
                report(request, ActorEvent::Line(other));
                if done {
                    return Ok(());
                }
            }
        }
    }
}

/// A game as the engine was told it: a set position (or the empty board),
/// then moves.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Told {
    start: Option<Position>,
    moves: Vec<String>,
}

/// Brings the engine up to date: a fresh `newgame` (with the time control,
/// and `setposition` for a set position) if the game isn't an extension of
/// what it was told, then any new moves, then the current clock.
async fn prepare(
    engine: &mut Engine,
    told: &mut Option<Told>,
    game: Told,
    tc: Option<TimeControl>,
    reserves: Option<[Duration; 2]>,
) -> Result<(), AeiError> {
    let known = match told {
        Some(t) if t.start == game.start && game.moves.starts_with(&t.moves) => t.moves.len(),
        _ => {
            if let Some(tc) = &tc {
                engine.set_time_control(tc).await?;
            }
            engine.new_game().await?;
            if let Some(p) = &game.start {
                engine.set_position(p).await?;
            }
            engine.is_ready(Duration::from_secs(30)).await?;
            0
        }
    };
    for m in &game.moves[known..] {
        engine.make_move(m).await?;
    }
    *told = Some(game);
    if let Some(r) = reserves {
        engine.set_clock(r, tc.is_some_and(|t| !t.is_whole_seconds())).await?;
    }
    Ok(())
}

/// A search log's depth to one decimal place, with `+` while an iteration
/// is unfinished (`12.0233+` -> `12.0+`, `+3.001` -> `3.0+`).
fn log_depth(depth: &str) -> String {
    let plus = if depth.contains('+') { "+" } else { "" };
    let digits = depth.trim_matches('+');
    match digits.parse::<f64>() {
        Ok(d) if d.fract() != 0.0 => format!("{d:.1}{plus}"),
        _ => format!("{digits}{plus}"),
    }
}

/// A line's eval after one engine message: a new score keeps the win
/// chance the engine gave with the last one, a chance (`info winrate`)
/// joins the last score (or makes one), and once the engine says the
/// result is proven (`info proven`, which sets `proven`), only another
/// such message changes it.
fn update_eval(eval: Option<Eval>, proven: &mut bool, search: &Search, mover: Color) -> Option<Eval> {
    if search.proven {
        *proven = true;
    } else if *proven {
        return eval;
    }
    let mut eval = eval;
    if let Some(score) = search.score {
        let chance = match eval {
            Some(Eval::CentiRabbits { chance, .. }) => chance,
            _ => None,
        };
        eval = Some(match eval_for_gold(score, mover, search.turns) {
            Eval::CentiRabbits { value, .. } => Eval::CentiRabbits { value, chance },
            decided => decided,
        });
    }
    if let Some(p) = search.win_rate {
        let gold = if mover == Color::Gold { p } else { 1.0 - p };
        let chance = Some((gold * 1000.0).round() as u16);
        eval = Some(match eval {
            Some(Eval::CentiRabbits { value, .. }) => Eval::CentiRabbits { value, chance },
            // No score yet: one from the chance, on the eval bar's scale.
            _ => Eval::CentiRabbits { value: centi_rabbits_for_chance(gold), chance },
        });
    }
    eval
}

/// Centi-rabbits for gold's chance of winning, on the eval bar's scale
/// (`gold_share` in `session.rs`), the chance kept within 0.1% to 99.9%.
fn centi_rabbits_for_chance(gold: f64) -> i32 {
    let p = gold.clamp(0.001, 0.999);
    (EVAL_BAR_SCALE * (p / (1.0 - p)).ln()).round() as i32
}

/// One engine message, read for display and for what it says about the
/// search (each field present only if the message carries it).
#[derive(Default)]
struct Search {
    kind: EngineOutputKind,
    /// Display text, e.g. `depth 12+` or the log line.
    text: String,
    depth: Option<String>,
    /// From the mover's side.
    score: Option<Score>,
    pv: Option<Vec<String>>,
    nodes: Option<u64>,
    /// Seconds.
    time: Option<f64>,
    /// The mover's chance of winning, 0 to 1.
    win_rate: Option<f64>,
    /// `score` is a proven result from `info proven`.
    proven: bool,
    /// The winner's turns to a proven result, its next one as 1.
    turns: Option<u32>,
    /// How many playouts the search's turn led the next best by
    /// (Clew's `runnerup_lead`).
    runner_up_lead: Option<u64>,
}

impl Search {
    /// Whether it says anything about the search.
    fn progress(&self) -> bool {
        self.depth.is_some()
            || self.score.is_some()
            || self.pv.is_some()
            || self.nodes.is_some()
            || self.time.is_some()
            || self.win_rate.is_some()
            || self.proven
            || self.runner_up_lead.is_some()
    }
}

/// Reads an engine message as the engine's profile says. `None` for
/// messages that aren't worth showing.
fn read_search(profile: Profile, msg: EngineMessage) -> Option<Search> {
    let mut out = Search::default();
    match msg {
        EngineMessage::Info(info) => {
            out.text = match info {
                Info::Depth { depth, in_progress } => {
                    let d = format!("{depth}{}", if in_progress { "+" } else { "" });
                    out.depth = Some(d.clone());
                    format!("depth {d}")
                }
                Info::Score(s) => {
                    out.score = Some(profile.info_score(s));
                    format!("score {s}")
                }
                Info::Pv(turns) => {
                    let text = format!("pv {}", turns.join(" | "));
                    out.pv = Some(turns);
                    text
                }
                Info::Nodes(n) => {
                    out.nodes = Some(n);
                    format!("nodes {n}")
                }
                Info::Time(t) => {
                    out.time = Some(t);
                    format!("time {t}")
                }
                Info::WinRate(p) => {
                    out.win_rate = Some(p);
                    format!("winrate {p}")
                }
                Info::Proven { win, turns } => {
                    out.score = Some(if win { Score::Win } else { Score::Loss });
                    out.proven = true;
                    out.turns = turns;
                    let n = turns.map_or_else(String::new, |n| format!(" {n}"));
                    format!("proven {}{n}", if win { "win" } else { "loss" })
                }
                Info::CurrMoveNumber(n) => format!("currmovenumber {n}"),
                Info::Other { key, value } => {
                    if key == "runnerup_lead" {
                        out.runner_up_lead = value.parse().ok();
                    }
                    format!("{key} {value}")
                }
            };
        }
        EngineMessage::Log(text) => {
            // Sharp's verbose output has a blank line after each iteration.
            if text.is_empty() {
                return None;
            }
            if profile.logs_search()
                && let Some(search) = SearchLog::parse(&text)
            {
                out.depth = Some(log_depth(&search.depth));
                out.score = Some(profile.log_score(&search.eval));
                out.turns = search.eval.turns();
                out.pv = Some(search.pv).filter(|pv| !pv.is_empty());
                out.time = search.time;
            }
            out.kind = EngineOutputKind::Log;
            out.text = text;
        }
        EngineMessage::Id { key, value } => {
            out.kind = EngineOutputKind::Log;
            out.text = format!("id {key} {value}");
        }
        EngineMessage::Unknown(line) => {
            out.kind = EngineOutputKind::Unexpected;
            out.text = line;
        }
        EngineMessage::ReadyOk | EngineMessage::AeiOk => return None,
        other => {
            out.kind = EngineOutputKind::Unexpected;
            out.text = format!("{other:?}");
        }
    }
    Some(out)
}

/// A match engine's message for its panel, from its own side: a score in
/// centi-rabbits, a win chance, or a forced win or loss.
pub(crate) fn engine_output(side: Color, profile: Profile, msg: EngineMessage) -> Option<EngineOutput> {
    let s = read_search(profile, msg)?;
    Some(EngineOutput {
        seq: 0,
        side,
        kind: s.kind,
        text: s.text,
        depth: s.depth,
        score: s.score.and_then(Score::centi_rabbits),
        chance: s.win_rate.map(|p| (p * 1000.0).round() as u16),
        decided: match s.score {
            Some(Score::Win) => Some(true),
            Some(Score::Loss) => Some(false),
            _ => None,
        },
        turns: s.turns,
        pv: s.pv,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::EventSink;
    use crate::dto::{EngineOption, RunEnd};
    use howdah_arimaa::{Piece, PieceKind};
    use serde_json::Value;

    #[test]
    fn sharps_search_log_fills_depth_and_score() {
        let log =
            |text: &str| engine_output(Color::Gold, Profile::Sharp, EngineMessage::Log(text.into())).unwrap();
        let out = log("Depth 12.0233+ Eval -1078 Time 2.8 Seed 47d0b298fc1972e4");
        assert_eq!(
            (out.kind, out.depth.as_deref(), out.score),
            (EngineOutputKind::Log, Some("12.0+"), Some(-107))
        );
        assert_eq!(out.text, "Depth 12.0233+ Eval -1078 Time 2.8 Seed 47d0b298fc1972e4");
        let won = log("Depth 7 Eval 999988 Time 0.1");
        assert_eq!(
            (won.depth.as_deref(), won.score, won.decided, won.turns),
            (Some("7"), None, Some(true), Some(2))
        );
        let lost = log("FS Depth: +3      Eval:  Loss1 Time: 0.01/0.00  PV: rd6s rd5s rd4s rd3s");
        assert_eq!((lost.decided, lost.turns), (Some(false), Some(1)));
        let id = log("ID Depth:  12     Eval:     90 Time: 2.37/4.89  PV: Ee2n Ee3n Ee4n Ee5n  ed7s qpss");
        assert_eq!((id.depth.as_deref(), id.score), (Some("12"), Some(9)));
        assert_eq!(id.pv.unwrap(), ["Ee2n Ee3n Ee4n Ee5n", "ed7s"]);
        let fs = log("FS Depth: +3.001  Eval:    158 Time: 0.02/8.21  PV: Ee2n Ee3n Ee4n Ee5n  dg7s qpss");
        assert_eq!(fs.depth.as_deref(), Some("3.0+"));
        assert!(engine_output(Color::Gold, Profile::Sharp, EngineMessage::Log(String::new())).is_none());
        let plain = log("Started new game");
        assert_eq!((plain.depth, plain.score), (None, None));
        // Other engines' logs are only logs.
        let other = engine_output(Color::Gold, Profile::Generic, EngineMessage::Log("Depth 7 Eval 3".into()))
            .unwrap();
        assert_eq!((other.depth, other.score), (None, None));
    }

    #[test]
    fn win_chances_and_proofs_reach_the_panel() {
        let info = |text: &str| {
            engine_output(Color::Silver, Profile::Generic, EngineMessage::Info(Info::parse(text))).unwrap()
        };
        let chance = info("winrate 0.637");
        assert_eq!((chance.score, chance.chance, chance.decided), (None, Some(637), None));
        let lost = info("proven loss 3");
        assert_eq!((lost.score, lost.chance, lost.decided, lost.turns), (None, None, Some(false), Some(3)));
        assert_eq!(info("score 120").decided, None);
    }

    #[test]
    fn evals_are_from_golds_side() {
        assert_eq!(
            eval_for_gold(Score::CentiRabbits(40), Color::Silver, None),
            Eval::CentiRabbits { value: -40, chance: None }
        );
        assert_eq!(
            eval_for_gold(Score::Win, Color::Silver, Some(2)),
            Eval::Decided { winner: Color::Silver, turns: Some(2) }
        );
        assert_eq!(
            eval_for_gold(Score::Win, Color::Gold, None),
            Eval::Decided { winner: Color::Gold, turns: None }
        );
    }

    #[test]
    fn clews_runner_up_lead_is_read() {
        let info = |text: &str| read_search(Profile::Clew, EngineMessage::Info(Info::parse(text))).unwrap();
        let s = info("runnerup_lead 75268");
        assert_eq!(s.runner_up_lead, Some(75268));
        assert!(s.progress());
        assert_eq!(info("runnerup Hg2n Ed2n").runner_up_lead, None);
        assert!(Profile::Clew.analysis_options().contains(&("runner_up", "1")));
    }

    #[test]
    fn win_chances_join_scores_and_proofs_stay() {
        let info =
            |text: &str| read_search(Profile::Generic, EngineMessage::Info(Info::parse(text))).unwrap();
        let mut proven = false;
        let mut eval = None;
        let mut feed = |eval: &mut Option<Eval>, text: &str, mover| {
            *eval = update_eval(*eval, &mut proven, &info(text), mover);
            *eval
        };
        // A chance alone gets a score on the eval bar's scale; silver's
        // chance is gold's complement.
        assert_eq!(
            feed(&mut eval, "winrate 0.25", Color::Silver),
            Some(Eval::CentiRabbits { value: 330, chance: Some(750) })
        );
        // A score keeps the chance, and the next chance keeps the score.
        assert_eq!(
            feed(&mut eval, "score -120", Color::Silver),
            Some(Eval::CentiRabbits { value: 120, chance: Some(750) })
        );
        assert_eq!(
            feed(&mut eval, "winrate 0.3", Color::Silver),
            Some(Eval::CentiRabbits { value: 120, chance: Some(700) })
        );
        // A proof holds against later scores and chances.
        assert_eq!(
            feed(&mut eval, "proven win 2", Color::Silver),
            Some(Eval::Decided { winner: Color::Silver, turns: Some(2) })
        );
        assert_eq!(
            feed(&mut eval, "score 1000", Color::Silver),
            Some(Eval::Decided { winner: Color::Silver, turns: Some(2) })
        );
        assert_eq!(
            feed(&mut eval, "winrate 0.9", Color::Silver),
            Some(Eval::Decided { winner: Color::Silver, turns: Some(2) })
        );
        assert_eq!(
            feed(&mut eval, "proven loss", Color::Gold),
            Some(Eval::Decided { winner: Color::Silver, turns: None })
        );
        assert_eq!(centi_rabbits_for_chance(0.5), 0);
        assert_eq!(centi_rabbits_for_chance(1.0), 2072);
    }

    #[test]
    fn pv_is_checked_turn_by_turn() {
        let mut game = Game::new();
        game.play_notation(SETUPS[0]).unwrap();
        game.play_notation(SETUPS[1]).unwrap();
        let pv: Vec<String> =
            ["Ee2n Ee3n Ee4n Ee5n", "ed7s", "Ee6s", "Ee5n"].iter().map(|t| t.to_string()).collect();
        let (turns, cut) = validate_pv(&game, &pv);
        assert_eq!(turns.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(), ["2g", "2s", "3g"]);
        assert_eq!(turns[1].steps.as_ref().unwrap().color, Color::Silver);
        assert_eq!(cut.as_deref(), Some("Ee5n"), "silver can't move gold's elephant alone");
    }

    /// The bundled test engine, built in the test binary's parent directory.
    fn test_engine(args: &[&str]) -> EngineSpec {
        // Built in the target directory, an ancestor of the test binary's
        // (`deps/` before Rust 1.100, a deeper build directory since).
        let exe = std::env::current_exe().unwrap();
        let name = if cfg!(windows) { "aei-test-engine.exe" } else { "aei-test-engine" };
        let program = exe
            .ancestors()
            .skip(1)
            .map(|d| d.join(name))
            .find(|p| p.exists())
            .unwrap_or_else(|| exe.parent().unwrap().join(name));
        assert!(
            program.exists(),
            "{} is missing: run `cargo build -p howdah-aei --bin aei-test-engine`",
            program.display()
        );
        EngineSpec {
            id: String::new(),
            name: "Test engine".into(),
            program: program.display().to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
            working_dir: None,
            options: vec![EngineOption { name: "threads".into(), value: "2".into() }],
            installed: None,
        }
    }

    const SETUPS: [&str; 2] = [
        "Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ca2 Db2 Hc2 Md2 Ee2 Hf2 Dg2 Ch2",
        "ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 ca7 db7 hc7 ed7 me7 hf7 dg7 ch7",
    ];

    /// Messages from an actor, up to the first that `stop` picks.
    async fn collect(
        rx: &mut UnboundedReceiver<ControlMsg>,
        mut stop: impl FnMut(u64, &ActorEvent) -> bool,
    ) -> Vec<(u64, ActorEvent)> {
        let mut seen = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let msg = tokio::time::timeout_at(deadline, rx.recv()).await.expect("actor went quiet").unwrap();
            let ControlMsg::FromActor { request, event, .. } = msg else { continue };
            let done = stop(request, &event);
            seen.push((request, event));
            if done {
                return seen;
            }
        }
    }

    fn logs(seen: &[(u64, ActorEvent)]) -> Vec<String> {
        seen.iter()
            .filter_map(|(_, e)| match e {
                ActorEvent::Line(EngineMessage::Log(text)) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn start(purpose: Purpose) -> (UnboundedSender<ActorCmd>, UnboundedReceiver<ControlMsg>) {
        start_with(purpose, Vec::new())
    }

    fn start_with(
        purpose: Purpose,
        game: Vec<EngineOption>,
    ) -> (UnboundedSender<ActorCmd>, UnboundedReceiver<ControlMsg>) {
        start_engine(purpose, game, &["--until-stop"])
    }

    fn start_engine(
        purpose: Purpose,
        game: Vec<EngineOption>,
        args: &[&str],
    ) -> (UnboundedSender<ActorCmd>, UnboundedReceiver<ControlMsg>) {
        let (cmd_tx, cmd_rx) = unbounded_channel();
        let (tx, rx) = unbounded_channel();
        let spec = test_engine(args);
        tokio::spawn(run_actor(spec, game, purpose, Origin::Analysis { run: 1 }, cmd_rx, tx));
        (cmd_tx, rx)
    }

    /// A stand-in for Sharp that loses the first `stop` (sent right after
    /// `go`) and moves on its own only after a minute.
    fn start_lost_stop(purpose: Purpose) -> (UnboundedSender<ActorCmd>, UnboundedReceiver<ControlMsg>) {
        start_engine(
            purpose,
            Vec::new(),
            &["--name", "bot_Sharp", "--mode", "lost-stop", "--delay-ms", "60000"],
        )
    }

    #[tokio::test]
    async fn a_player_whose_stop_was_lost_searches_again_and_moves() {
        let (cmds, mut rx) = start_lost_stop(Purpose::Play);
        collect(&mut rx, |_, e| matches!(e, ActorEvent::Started { .. })).await;
        cmds.send(ActorCmd::Think { request: 1, start: None, moves: vec![], tc: None, reserves: None })
            .unwrap();
        cmds.send(ActorCmd::Stop).unwrap();
        let seen =
            collect(&mut rx, |_, e| matches!(e, ActorEvent::BestMove(_) | ActorEvent::Failed(_))).await;
        assert!(logs(&seen).iter().any(|l| l.starts_with("Error: Bot tried to make illegal move")));
        assert!(matches!(seen.last(), Some((1, ActorEvent::BestMove(_)))), "moved after the lost stop");
    }

    #[tokio::test]
    async fn a_set_position_goes_with_setposition() {
        let (cmds, mut rx) = start(Purpose::Play);
        collect(&mut rx, |_, e| matches!(e, ActorEvent::Started { .. })).await;
        let rabbit = |color| Piece::new(color, PieceKind::Rabbit);
        let pieces = [(rabbit(Color::Gold), "a1"), (rabbit(Color::Silver), "h8")];
        let start =
            Position::from_pieces(Color::Silver, pieces.map(|(p, sq)| (p, sq.parse().unwrap()))).unwrap();
        let think = |request, moves: Vec<String>| ActorCmd::Think {
            request,
            start: Some(Box::new(start.clone())),
            moves,
            tc: None,
            reserves: None,
        };
        cmds.send(think(1, vec![])).unwrap();
        cmds.send(ActorCmd::Stop).unwrap();
        let seen =
            collect(&mut rx, |_, e| matches!(e, ActorEvent::BestMove(_) | ActorEvent::Failed(_))).await;
        let Some((1, ActorEvent::BestMove(first))) = seen.last() else { panic!("{:?}", logs(&seen)) };
        assert!(first.starts_with("rh8"), "silver moves from the set position: {first}");
        // The same game one move on: gold's turn, from the same start.
        cmds.send(think(2, vec![first.clone()])).unwrap();
        cmds.send(ActorCmd::Stop).unwrap();
        let seen =
            collect(&mut rx, |_, e| matches!(e, ActorEvent::BestMove(_) | ActorEvent::Failed(_))).await;
        let Some((2, ActorEvent::BestMove(second))) = seen.last() else { panic!("{:?}", logs(&seen)) };
        assert!(second.starts_with("Ra1"), "then gold: {second}");
        assert!(!logs(&seen).iter().any(|l| l.contains("Error")), "{:?}", logs(&seen));
    }

    #[tokio::test]
    async fn analysis_whose_stop_was_lost_is_over() {
        let (cmds, mut rx) = start_lost_stop(Purpose::Analysis);
        collect(&mut rx, |_, e| matches!(e, ActorEvent::Started { .. })).await;
        let think =
            |request| ActorCmd::Think { request, start: None, moves: vec![], tc: None, reserves: None };
        cmds.send(think(1)).unwrap();
        cmds.send(ActorCmd::Stop).unwrap();
        collect(
            &mut rx,
            |_, e| matches!(e, ActorEvent::Line(EngineMessage::Log(l)) if l.starts_with("Error:")),
        )
        .await;
        // The next search doesn't wait for a `bestmove` that isn't coming.
        cmds.send(think(2)).unwrap();
        let seen =
            collect(&mut rx, |_, e| matches!(e, ActorEvent::BestMove(_) | ActorEvent::Failed(_))).await;
        assert!(matches!(seen.last(), Some((2, ActorEvent::BestMove(_)))));
    }

    fn option(name: &str, value: &str) -> EngineOption {
        EngineOption { name: name.into(), value: value.into() }
    }

    #[tokio::test]
    async fn game_options_go_over_the_saved_ones_and_wait_for_a_search_to_end() {
        let (cmds, mut rx) = start_with(Purpose::Play, vec![option("threads", "4"), option("hash", "64")]);
        let seen = collect(&mut rx, |_, e| matches!(e, ActorEvent::Started { .. })).await;
        assert_eq!(logs(&seen), ["option threads=4", "option hash=64"]);
        let think =
            |request| ActorCmd::Think { request, start: None, moves: vec![], tc: None, reserves: None };
        let is_pv = |e: &ActorEvent| matches!(e, ActorEvent::Line(EngineMessage::Info(Info::Pv(_))));
        let is_best = |e: &ActorEvent| matches!(e, ActorEvent::BestMove(_));
        // Idle: sent at once, only what changed.
        cmds.send(ActorCmd::SetOptions(vec![option("threads", "4"), option("hash", "128")])).unwrap();
        cmds.send(think(1)).unwrap();
        let seen = collect(&mut rx, |_, e| is_pv(e)).await;
        assert_eq!(logs(&seen)[0], "option hash=128");
        // Mid-search (the test engine logs anything but `stop` as an error):
        // after the bestmove. Dropping `threads` from the game's options
        // goes back to the saved value.
        cmds.send(ActorCmd::SetOptions(vec![option("hash", "256")])).unwrap();
        cmds.send(ActorCmd::Stop).unwrap();
        let mut seen = collect(&mut rx, |_, e| is_best(e)).await;
        cmds.send(think(2)).unwrap();
        seen.extend(collect(&mut rx, |_, e| is_pv(e)).await);
        let logs = logs(&seen);
        assert!(logs.iter().all(|l| !l.contains("Error")), "{logs:?}");
        assert!(logs.contains(&"option threads=2".to_string()), "{logs:?}");
        assert!(logs.contains(&"option hash=256".to_string()), "{logs:?}");
    }

    #[tokio::test]
    async fn an_option_can_change_which_engine_it_is() {
        let (cmds, mut rx) = start_engine(
            Purpose::Analysis,
            vec![option("net", "r1")],
            &["--until-stop", "--identity", "net"],
        );
        // The saved options come before the first evals: they're the net's.
        let seen = collect(&mut rx, |_, e| matches!(e, ActorEvent::Started { .. })).await;
        let Some((_, ActorEvent::Started { author, .. })) = seen.last() else { unreachable!() };
        assert_eq!(author, "aei-test-engine r1");
        let think =
            |request| ActorCmd::Think { request, start: None, moves: vec![], tc: None, reserves: None };
        let is_pv = |e: &ActorEvent| matches!(e, ActorEvent::Line(EngineMessage::Info(Info::Pv(_))));
        cmds.send(think(1)).unwrap();
        collect(&mut rx, |_, e| is_pv(e)).await;
        // Mid-search: the old net's search ends first, then it's the new
        // one's, before any of its lines.
        cmds.send(ActorCmd::SetOptions(vec![option("net", "r2")])).unwrap();
        cmds.send(think(2)).unwrap();
        let seen = collect(&mut rx, |r, e| r == 2 && is_pv(e)).await;
        let renamed: Vec<_> = (0..seen.len())
            .filter(
                |&i| matches!(&seen[i].1, ActorEvent::Renamed { author } if author == "aei-test-engine r2"),
            )
            .collect();
        assert_eq!(renamed.len(), 1);
        assert!(seen[..renamed[0]].iter().all(|(r, _)| *r != 2));
        assert!(seen[renamed[0]..].iter().all(|(r, _)| *r != 1));
        // An option that doesn't change it says nothing.
        cmds.send(ActorCmd::SetOptions(vec![option("net", "r2"), option("hash", "1")])).unwrap();
        cmds.send(think(3)).unwrap();
        let seen = collect(&mut rx, |r, e| r == 3 && is_pv(e)).await;
        assert!(seen.iter().all(|(_, e)| !matches!(e, ActorEvent::Renamed { .. })));
    }

    #[tokio::test]
    async fn buttons_are_pressed_at_once_even_mid_search() {
        let (cmds, mut rx) = start(Purpose::Play);
        collect(&mut rx, |_, e| matches!(e, ActorEvent::Started { .. })).await;
        let think =
            |request| ActorCmd::Think { request, start: None, moves: vec![], tc: None, reserves: None };
        let is_pv = |e: &ActorEvent| matches!(e, ActorEvent::Line(EngineMessage::Info(Info::Pv(_))));
        // Idle: at once, with no value.
        cmds.send(ActorCmd::Press("clear_hash".into())).unwrap();
        cmds.send(think(1)).unwrap();
        let seen = collect(&mut rx, |_, e| is_pv(e)).await;
        assert_eq!(logs(&seen)[0], "option clear_hash");
        // Mid-search: at once, and the search goes on.
        cmds.send(ActorCmd::Press("clear_hash".into())).unwrap();
        let seen = collect(&mut rx, |_, e| matches!(e, ActorEvent::Line(EngineMessage::Log(_)))).await;
        assert_eq!(logs(&seen), ["option clear_hash"]);
        assert!(seen.iter().all(|(r, e)| *r == 1 && !matches!(e, ActorEvent::BestMove(_))));
        cmds.send(ActorCmd::Stop).unwrap();
        collect(&mut rx, |_, e| matches!(e, ActorEvent::BestMove(_))).await;
    }

    #[tokio::test]
    async fn options_go_after_the_handshake() {
        let (_cmds, mut rx) = start(Purpose::Analysis);
        let seen = collect(&mut rx, |_, e| matches!(e, ActorEvent::Started { .. })).await;
        assert_eq!(logs(&seen), ["option threads=2"]);
        assert!(matches!(seen.last().unwrap().1, ActorEvent::Started { profile: Profile::Generic, .. }));
    }

    #[tokio::test]
    async fn a_new_search_waits_for_the_old_ones_bestmove() {
        let (cmds, mut rx) = start(Purpose::Analysis);
        collect(&mut rx, |_, e| matches!(e, ActorEvent::Started { .. })).await;
        let moves: Vec<String> = SETUPS.iter().map(|s| s.to_string()).collect();
        let think = |request, n: usize| ActorCmd::Think {
            start: None,
            request,
            moves: moves[..n].to_vec(),
            tc: None,
            reserves: None,
        };
        let is_pv = |e: &ActorEvent| matches!(e, ActorEvent::Line(EngineMessage::Info(Info::Pv(_))));
        cmds.send(think(1, 1)).unwrap();
        let mut seen = collect(&mut rx, |_, e| is_pv(e)).await;
        // Mid-search: the test engine logs anything but `stop` as an error.
        cmds.send(think(2, 2)).unwrap();
        cmds.send(think(3, 1)).unwrap();
        cmds.send(think(4, 2)).unwrap();
        seen.extend(collect(&mut rx, |r, e| r == 4 && is_pv(e)).await);
        assert!(logs(&seen).iter().all(|l| !l.contains("Error")), "{:?}", logs(&seen));
        assert!(seen.iter().any(|(r, e)| *r == 1 && matches!(e, ActorEvent::BestMove(_))), "1 answered");
        assert!(seen.iter().all(|(r, _)| *r != 2 && *r != 3), "overtaken searches never start");
    }

    struct Recorder(Mutex<Vec<(String, Value)>>);
    impl EventSink for Recorder {
        fn emit(&self, event: &str, payload: Value) {
            lock(&self.0).push((event.to_string(), payload));
        }
    }

    #[tokio::test]
    async fn fast_navigation_only_reports_the_last_node() {
        let path = std::env::temp_dir().join(format!("arimaa-analysis-test-{}.json", std::process::id()));
        let mut registry = EngineRegistry::load(path.clone());
        let spec = registry.save(test_engine(&["--until-stop"])).unwrap();
        let _ = std::fs::remove_file(&path);
        let session = Arc::new(Mutex::new(Session::new()));
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let (controller, run) = new(recorder.clone(), session.clone(), Arc::new(Mutex::new(registry)));
        tokio::spawn(run);
        {
            let mut s = lock(&session);
            s.load(&format!("1g {}\n1s {}\n2g Ee2n Ee3n\n", SETUPS[0], SETUPS[1])).unwrap();
            s.set_analysis(Some(AnalysisEngine {
                id: spec.id.clone(),
                name: spec.name.clone(),
                options: vec![],
            }))
            .unwrap();
        }
        controller.poke();
        tokio::time::sleep(Duration::from_millis(300)).await;
        for ply in [0, 1, 2, 3, 1, 2] {
            lock(&session).goto(ply).unwrap();
            controller.poke();
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        let last = serde_json::to_value(lock(&session).analysis_target().unwrap().node).unwrap();
        let updates: Vec<Value> =
            lock(&recorder.0).iter().filter(|(e, _)| e == ANALYSIS_UPDATE).map(|(_, v)| v.clone()).collect();
        for u in &updates {
            if !u["line"].is_null() {
                assert_eq!(u["line"]["node"], u["node"], "a line from another node: {u}");
            }
            let log = u["log"].as_array().unwrap();
            assert!(log.iter().all(|l| !l.as_str().unwrap().contains("Error")), "{u}");
        }
        let end = updates.last().unwrap();
        assert_eq!((&end["node"], &end["state"]), (&last, &Value::from("searching")), "{end}");
        assert!(!end["line"]["pv"].as_array().unwrap().is_empty(), "{end}");
        assert_eq!(end["line"]["pv"][0]["label"], "2g");
        assert!(!end["line"]["eval"].is_null(), "{end}");

        lock(&session).set_analysis(None).unwrap();
        controller.poke();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let off = lock(&recorder.0).iter().rev().find(|(e, _)| e == ANALYSIS_UPDATE).unwrap().1.clone();
        assert_eq!(off["state"], "off");
    }

    #[tokio::test]
    async fn each_net_of_an_engine_keeps_its_own_evals() {
        let path = std::env::temp_dir().join(format!("arimaa-nets-test-{}.json", std::process::id()));
        let mut registry = EngineRegistry::load(path.clone());
        let spec = registry.save(test_engine(&["--until-stop", "--identity", "net"])).unwrap();
        let _ = std::fs::remove_file(&path);
        let session = Arc::new(Mutex::new(Session::new()));
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let (controller, run) = new(recorder.clone(), session.clone(), Arc::new(Mutex::new(registry)));
        tokio::spawn(run);
        {
            let mut s = lock(&session);
            s.load(&format!("1g {}\n1s {}\n2g Ee2n Ee3n\n", SETUPS[0], SETUPS[1])).unwrap();
            let options = vec![option("net", "r1")];
            s.set_analysis(Some(AnalysisEngine { id: spec.id.clone(), name: spec.name.clone(), options }))
                .unwrap();
            s.set_analysis_options(vec![option("net", "r1")]).unwrap();
        }
        controller.poke();
        tokio::time::sleep(Duration::from_millis(500)).await;
        // One position with the first net, the next with the second.
        let authors = |s: &mut Session| {
            let mut a: Vec<String> = s.take_unsaved_evals().into_iter().map(|(a, _, _)| a).collect();
            a.sort();
            a.dedup();
            a
        };
        assert_eq!(authors(&mut lock(&session)), ["aei-test-engine r1"]);
        lock(&session).set_analysis_options(vec![option("net", "r2")]).unwrap();
        controller.poke();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let mut s = lock(&session);
        // The first net's search may still have ended with a better line.
        let after = authors(&mut s);
        assert!(after.contains(&"aei-test-engine r2".to_string()), "{after:?}");
        assert_eq!(s.view_source().as_deref(), Some("aei-test-engine r2"));
    }

    #[tokio::test]
    async fn a_try_at_a_mistake_is_searched_and_nothing_is_given_away() {
        let path = std::env::temp_dir().join(format!("arimaa-retro-test-{}.json", std::process::id()));
        let mut registry = EngineRegistry::load(path.clone());
        let spec = registry.save(test_engine(&["--until-stop"])).unwrap();
        let _ = std::fs::remove_file(&path);
        let session = Arc::new(Mutex::new(Session::new()));
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let (controller, run) = new(recorder.clone(), session.clone(), Arc::new(Mutex::new(registry)));
        tokio::spawn(run);
        {
            let mut s = lock(&session);
            s.load(&format!("1g {}\n1s {}\n2g Ee2n Ee3n\n2s ed7s ed6s\n", SETUPS[0], SETUPS[1])).unwrap();
            let line = s.view().tree.iter().map(|m| m.id).collect::<Vec<_>>();
            let engine = AnalysisEngine { id: spec.id.clone(), name: spec.name.clone(), options: vec![] };
            s.set_analysis(Some(engine.clone())).unwrap();
            for (node, value, pv) in [(line[1], 0, "Ee2n"), (line[2], -300, "ed7s")] {
                let turn = crate::dto::PvTurn { label: String::new(), notation: pv.into(), steps: None };
                let found = AnalysisLine {
                    node,
                    depth: None,
                    eval: Some(Eval::CentiRabbits { value, chance: None }),
                    pv: vec![turn],
                    nodes: None,
                    time_ms: Some(60_000),
                    runner_up_lead: None,
                };
                let generation = s.generation();
                s.store_analysis(generation, &spec.id, &found);
            }
            s.set_engine_author(&spec.id, "test 1".into());
            s.set_analysis(None).unwrap();
            s.start_retro(Color::Gold, Some(engine)).unwrap();
            s.try_step("a2".parse().unwrap(), "a3".parse().unwrap()).unwrap();
            s.commit_turn(false).unwrap();
            assert_eq!(s.view().retro.unwrap().status, crate::dto::RetroStatus::Checking);
        }
        controller.poke();
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let r = lock(&session).view().retro.unwrap();
        assert!(!r.unchecked && r.status != crate::dto::RetroStatus::Checking, "judged: {r:?}");
        let updates = lock(&recorder.0);
        assert!(
            updates.iter().filter(|(e, _)| e == ANALYSIS_UPDATE).all(|(_, u)| u["line"].is_null()),
            "the searches' lines aren't sent"
        );
    }

    #[tokio::test]
    async fn a_sweep_visits_each_position_then_stops_its_engine() {
        let path = std::env::temp_dir().join(format!("arimaa-sweep-test-{}.json", std::process::id()));
        let mut registry = EngineRegistry::load(path.clone());
        let spec = registry.save(test_engine(&["--until-stop"])).unwrap();
        let _ = std::fs::remove_file(&path);
        let session = Arc::new(Mutex::new(Session::new()));
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let (controller, run) = new(recorder.clone(), session.clone(), Arc::new(Mutex::new(registry)));
        tokio::spawn(run);
        let line = {
            let mut s = lock(&session);
            s.load(&format!("1g {}\n1s {}\n2g Ee2n Ee3n\n2s ed7s ed6s\n", SETUPS[0], SETUPS[1])).unwrap();
            let engine = AnalysisEngine { id: spec.id.clone(), name: spec.name.clone(), options: vec![] };
            s.set_analysis(Some(engine)).unwrap();
            s.goto(1).unwrap();
            // The quick pass gets its least time; refinement the rest.
            s.start_sweep(Some(Duration::from_secs(2))).unwrap();
            s.view().tree.iter().map(|m| m.id).collect::<Vec<_>>()
        };
        controller.poke();
        tokio::time::sleep(Duration::from_millis(3600)).await;
        let s = lock(&session);
        assert!(s.view().sweep.is_none(), "the run is over");
        for &node in &line[1..3] {
            assert!(s.stored_analysis(s.generation(), &spec.id, node).is_some_and(|l| l.eval.is_some()));
        }
        assert!(s.analysis_target().is_none() && s.view().analysis_open, "stopped, still open");
        assert_eq!(s.view().run_end, Some(RunEnd::Done));
        let updates = lock(&recorder.0);
        let last = updates.iter().rev().find(|(e, _)| e == ANALYSIS_UPDATE).unwrap();
        assert_eq!(last.1["state"], "off", "{}", last.1);
    }

    /// An engine that keeps its tree reports only each search's own time
    /// and playouts; coming back to a position, its line counts the earlier
    /// search too, so it's kept over the earlier line, and in a run the
    /// next search takes only what it adds.
    #[tokio::test]
    async fn a_kept_tree_counts_earlier_searches_of_the_line() {
        let path = std::env::temp_dir().join(format!("arimaa-kept-tree-test-{}.json", std::process::id()));
        let mut registry = EngineRegistry::load(path.clone());
        let spec = registry.save(test_engine(&["--until-stop", "--name", "Clew"])).unwrap();
        let _ = std::fs::remove_file(&path);
        let session = Arc::new(Mutex::new(Session::new()));
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let (controller, run) = new(recorder.clone(), session.clone(), Arc::new(Mutex::new(registry)));
        tokio::spawn(run);
        let line = {
            let mut s = lock(&session);
            s.load(&format!("1g {}\n1s {}\n2g Ee2n Ee3n\n2s ed7s ed6s\n", SETUPS[0], SETUPS[1])).unwrap();
            let engine = AnalysisEngine { id: spec.id.clone(), name: spec.name.clone(), options: vec![] };
            s.set_analysis(Some(engine)).unwrap();
            s.goto(3).unwrap();
            s.view().tree.iter().map(|m| m.id).collect::<Vec<_>>()
        };
        let stored = |node| {
            let s = lock(&session);
            s.stored_analysis(s.generation(), &spec.id, node).cloned()
        };
        // Waits on what's stored rather than for set times, which slow CI
        // runners (macOS) overran.
        async fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                if let Some(v) = f() {
                    return v;
                }
                assert!(Instant::now() < deadline, "timed out waiting for {what}");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        controller.poke();
        until("the first search's line", || stored(line[2]).filter(|l| l.time_ms.is_some_and(|t| t >= 600)))
            .await;
        lock(&session).goto(2).unwrap();
        controller.poke();
        until("a line for the position before", || stored(line[1])).await;
        let before = stored(line[2]).unwrap();
        let back = Instant::now();
        lock(&session).goto(3).unwrap();
        controller.poke();
        // Waits for a line that has searched past the first: the second
        // search's first report, at 0 ms of its own, already has more
        // playouts in all but the same time.
        let t1 = before.time_ms.unwrap();
        let again = until("the line searched again", || {
            stored(line[2]).filter(|l| l.time_ms.is_some_and(|t| t > t1))
        })
        .await;
        let t2 = again.time_ms.unwrap();
        // On its own, the second search could only have replaced the line
        // after searching longer than the first, and longer than it ran.
        let ran = back.elapsed().as_millis() as u64;
        assert!(t2 > ran, "{t2} ms in all after {ran} ms back on the line");
        assert!(again.nodes.unwrap() > before.nodes.unwrap());
    }

    #[test]
    fn a_capped_search_runs_its_time_on_top_of_a_kept_tree() {
        let s = Duration::from_secs;
        assert_eq!(search_time(s(8), false, s(4)), s(4), "a doubling adds what it lacks");
        assert_eq!(search_time(s(8), false, Duration::ZERO), s(8));
        assert_eq!(search_time(s(5), false, s(10)), MIN_KEPT_SEARCH, "as capped searches ran before");
        assert_eq!(search_time(s(5), true, s(10)), s(5), "a capped search runs the pace");
    }

    /// An engine that says nothing before `stop` (a search too short for
    /// its first iteration) still leaves a line at every position.
    #[tokio::test]
    async fn a_sweep_keeps_the_line_an_engine_gives_on_stop() {
        let path = std::env::temp_dir().join(format!("arimaa-sweep-stop-test-{}.json", std::process::id()));
        let mut registry = EngineRegistry::load(path.clone());
        let spec = registry.save(test_engine(&["--until-stop", "--silent"])).unwrap();
        let _ = std::fs::remove_file(&path);
        let session = Arc::new(Mutex::new(Session::new()));
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let (controller, run) = new(recorder.clone(), session.clone(), Arc::new(Mutex::new(registry)));
        tokio::spawn(run);
        let line = {
            let mut s = lock(&session);
            s.load(&format!("1g {}\n1s {}\n2g Ee2n Ee3n\n2s ed7s ed6s\n", SETUPS[0], SETUPS[1])).unwrap();
            let engine = AnalysisEngine { id: spec.id.clone(), name: spec.name.clone(), options: vec![] };
            s.set_analysis(Some(engine)).unwrap();
            s.start_sweep(Some(Duration::from_secs(2))).unwrap();
            s.view().tree.iter().map(|m| m.id).collect::<Vec<_>>()
        };
        controller.poke();
        tokio::time::sleep(Duration::from_millis(3600)).await;
        let s = lock(&session);
        assert!(s.view().sweep.is_none(), "the run is over");
        for &node in &line[2..] {
            let kept = s.stored_analysis(s.generation(), &spec.id, node);
            assert!(kept.is_some_and(|l| l.eval.is_some() && !l.pv.is_empty()), "{node:?}: {kept:?}");
        }
    }
}
