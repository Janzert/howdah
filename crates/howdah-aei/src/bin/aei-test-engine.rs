//! A minimal AEI engine for tests: plays random legal moves, and can be told
//! to misbehave. Not a useful opponent.
//!
//! Usage: `aei-test-engine [--mode MODE] [--after N] [--delay-ms MS] [--seed S] [--name NAME] [--until-stop]
//! [--silent] [--grow-mb MB] [--think-ms MS] [--ignore-quit] [--child-pid-file PATH]
//! [--stray-ponder] [--identity OPTION]`
//!
//! `--name` sets the name it gives (`id name`), so it can stand in for an
//! engine with a `Profile`.
//! `--identity OPTION` makes that option change which engine it is, as one
//! picking a net would: set, it sends `id version VALUE`.
//! It logs each option it's sent (`log option NAME=VALUE`). With
//! `--until-stop`, every `go` searches until `stop` (as an engine analysing
//! does), sending `info depth/score/nodes/time/pv` every 20 ms (the time
//! since that `go`), and any command but
//! `stop`, `isready`, `quit` and `setoption` (valid at any time) during a
//! search is logged as an error. `--silent` sends that `info` only once
//! stopped, as an engine still in its first iteration does.
//!
//! `go ponder` does nothing, unless `--stray-ponder`: then it logs
//! `pondering` and sends a `bestmove` that isn't a move, as a careless
//! engine might, for a controller to ignore.
//!
//! Modes (applied once, on the engine's (N+1)-th move; N defaults to 0):
//! - `random` (default): random legal moves.
//! - `illegal`: sends a move that can't be played.
//! - `crash`: exits instead of moving.
//! - `hang`: never answers `go` (ignores `stop` too).
//! - `resign`: resigns.
//! - `garbage`: sends an unknown message before a normal move.
//! - `slow`: waits `--delay-ms` before moving, or until `stop`.
//! - `lost-stop`: as `slow`, but a `stop` ends the search without a move,
//!   as Sharp does when stopped right after `go`: it logs
//!   `Error: Bot tried to make illegal move:` and waits for commands.
//!
//! For the tourney's process and memory watchdog:
//! - `--grow-mb MB`: every `go` allocates (and touches) MB more memory and
//!   keeps it, as a leaking engine would.
//! - `--think-ms MS`: every move takes MS (or until `stop`).
//! - `--ignore-quit`: ignores `quit` and the end of its input, running on
//!   until killed.
//! - `--child-pid-file PATH`: starts a child process (itself, sleeping,
//!   `--sleeper`) and writes the child's pid to PATH, so a test can check
//!   that killing the engine kills what it started.

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use howdah_arimaa::notation::{MoveBody, format_placements, format_steps, parse_move_body};
use howdah_arimaa::{Color, Position, TurnBuilder, apply_setup, standard_setup};

/// The log line for `setoption <rest>`: `log option NAME=VALUE`, or
/// `log option NAME` for a button.
fn option_log(rest: &str) -> String {
    let option = rest.strip_prefix("name ").unwrap_or(rest).replacen(" value ", "=", 1);
    format!("log option {option}")
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

struct Options {
    mode: String,
    after: u32,
    delay: Duration,
    seed: u64,
    until_stop: bool,
    silent: bool,
    name: String,
    grow_mb: usize,
    think: Duration,
    ignore_quit: bool,
    child_pid_file: Option<String>,
    stray_ponder: bool,
    identity: Option<String>,
}

fn parse_options() -> Options {
    let mut o = Options {
        mode: "random".into(),
        after: 0,
        delay: Duration::from_millis(0),
        seed: SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1,
        until_stop: false,
        silent: false,
        name: "aei-test-engine".into(),
        grow_mb: 0,
        think: Duration::ZERO,
        ignore_quit: false,
        child_pid_file: None,
        stray_ponder: false,
        identity: None,
    };
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut flag = |name: &str| match args.iter().position(|a| a == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    };
    if flag("--sleeper") {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }
    o.until_stop = flag("--until-stop");
    o.silent = flag("--silent");
    o.ignore_quit = flag("--ignore-quit");
    o.stray_ponder = flag("--stray-ponder");
    let mut i = 0;
    while i + 1 < args.len() {
        let v = &args[i + 1];
        match args[i].as_str() {
            "--mode" => o.mode = v.clone(),
            "--after" => o.after = v.parse().expect("--after N"),
            "--delay-ms" => o.delay = Duration::from_millis(v.parse().expect("--delay-ms MS")),
            "--seed" => o.seed = v.parse::<u64>().expect("--seed S") | 1,
            "--name" => o.name = v.clone(),
            "--identity" => o.identity = Some(v.clone()),
            "--grow-mb" => o.grow_mb = v.parse().expect("--grow-mb MB"),
            "--think-ms" => o.think = Duration::from_millis(v.parse().expect("--think-ms MS")),
            "--child-pid-file" => o.child_pid_file = Some(v.clone()),
            other => panic!("unknown option {other}"),
        }
        i += 2;
    }
    o
}

struct State {
    pos: Position,
    history: Vec<Position>,
}

impl State {
    fn new() -> State {
        State { pos: Position::empty(Color::Gold), history: Vec::new() }
    }

    fn in_setup(&self) -> bool {
        self.pos.occupied_by(self.pos.side_to_move()) == 0
    }

    fn apply(&mut self, text: &str) -> Result<(), String> {
        let (body, _) = parse_move_body(text).map_err(|e| e.to_string())?;
        self.pos = match body {
            MoveBody::Setup(p) => apply_setup(&self.pos, &p).map_err(|e| e.to_string())?,
            MoveBody::Steps(steps) => {
                let mut tb = TurnBuilder::new(&self.pos);
                for s in steps {
                    tb.try_step(s.step).map_err(|e| e.to_string())?;
                }
                tb.finish().map_err(|e| e.to_string())?.end
            }
            MoveBody::Empty => return Err("empty move".into()),
            MoveBody::Pass => return Err("AEI has no pass".into()),
        };
        self.history.push(self.pos.clone());
        Ok(())
    }

    fn random_move(&self, rng: &mut Rng) -> Option<String> {
        if self.in_setup() {
            return Some(format_placements(&standard_setup(self.pos.side_to_move())));
        }
        for _ in 0..200 {
            let mut tb = TurnBuilder::new(&self.pos);
            let wanted = 1 + rng.below(4);
            while tb.steps_left() > 0 {
                let steps = tb.legal_steps();
                if steps.is_empty() {
                    break;
                }
                let (step, _) = steps[rng.below(steps.len())];
                tb.try_step(step).expect("legal step");
                if tb.steps().len() >= wanted && tb.can_finish().is_ok() {
                    break;
                }
            }
            if tb.can_finish().is_err() {
                continue;
            }
            let effects: Vec<_> = tb.steps().iter().map(|s| s.effect).collect();
            let end = tb.finish().ok()?.end;
            if self.history.iter().filter(|p| **p == end).count() >= 2 {
                continue; // would be a third repetition
            }
            return Some(format_steps(&effects));
        }
        None
    }
}

#[derive(PartialEq)]
enum Wait {
    Stopped,
    TimedOut,
    Quit,
}

/// Waits up to `delay` for `stop` (or `quit`), ignoring anything else.
fn wait_for_stop(rx: &mpsc::Receiver<String>, delay: Duration) -> Wait {
    let until = Instant::now() + delay;
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(l) if l.trim() == "stop" => return Wait::Stopped,
            Ok(l) if l.trim() == "quit" => return Wait::Quit,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Wait::Quit,
            _ => {}
        }
    }
    Wait::TimedOut
}

fn main() {
    let opts = parse_options();
    if let Some(path) = &opts.child_pid_file {
        let exe = std::env::current_exe().expect("own path");
        // Never waited for: it's left for whoever ends us to kill.
        #[allow(clippy::zombie_processes)]
        let child = std::process::Command::new(exe)
            .arg("--sleeper")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("child starts");
        std::fs::write(path, child.id().to_string()).expect("pid file written");
    }
    let mut hoard: Vec<Vec<u8>> = Vec::new();
    let mut rng = Rng(opts.seed);
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let mut out = std::io::stdout();
    let mut say = |line: &str| {
        writeln!(out, "{line}").ok();
        out.flush().ok();
    };
    let mut state = State::new();
    let mut moves_made = 0u32;

    while let Ok(line) = rx.recv() {
        let (cmd, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        match cmd {
            "aei" => {
                say("protocol-version 1");
                say(&format!("id name {}", opts.name));
                say("id author howdah");
                say(&format!("id version {}", opts.mode));
                say("aeiok");
            }
            "isready" => say("readyok"),
            "newgame" => state = State::new(),
            "setposition" => {
                let (side, board) = rest.split_once(' ').unwrap_or(("g", ""));
                let side = Color::from_letter(side.chars().next().unwrap_or('g')).unwrap_or(Color::Gold);
                match Position::from_short_string(side, board.trim()) {
                    Ok(p) => {
                        state.pos = p;
                        state.history.clear();
                    }
                    Err(e) => say(&format!("log Error: bad setposition: {e}")),
                }
            }
            "setoption" => {
                say(&option_log(rest));
                let set = rest.strip_prefix("name ").and_then(|r| r.split_once(" value "));
                if let Some((name, value)) = set
                    && opts.identity.as_deref() == Some(name)
                {
                    say(&format!("id version {value}"));
                }
            }
            "makemove" => {
                if let Err(e) = state.apply(rest) {
                    say(&format!("log Error: bad makemove {rest:?}: {e}"));
                }
            }
            "go" if rest == "ponder" => {
                if opts.stray_ponder {
                    say("log pondering");
                    say("bestmove stray-ponder-move");
                }
            }
            "go" => {
                if opts.grow_mb > 0 {
                    hoard.push(vec![1u8; opts.grow_mb << 20]);
                }
                if !opts.think.is_zero() && wait_for_stop(&rx, opts.think) == Wait::Quit && !opts.ignore_quit
                {
                    return;
                }
                let misbehave = moves_made == opts.after;
                moves_made += 1;
                say("info depth 1");
                say(&format!("log thinking about move {moves_made}"));
                match opts.mode.as_str() {
                    "crash" if misbehave => std::process::exit(3),
                    "hang" if misbehave => continue,
                    "resign" if misbehave => {
                        say("bestmove resign");
                        continue;
                    }
                    "illegal" if misbehave => {
                        say("bestmove Eh8n");
                        continue;
                    }
                    "garbage" if misbehave => say("this is not an AEI message"),
                    "lost-stop" if misbehave => match wait_for_stop(&rx, opts.delay) {
                        Wait::Quit => return,
                        Wait::Stopped => {
                            say("log Error: Bot tried to make illegal move: ");
                            continue;
                        }
                        Wait::TimedOut => {}
                    },
                    "slow" if misbehave && wait_for_stop(&rx, opts.delay) == Wait::Quit => return,
                    _ => {}
                }
                let best = state.random_move(&mut rng);
                if opts.until_stop {
                    let pv = best.clone().unwrap_or_default();
                    let mut depth = 1;
                    let began = std::time::Instant::now();
                    let info = |depth: u32| {
                        [
                            format!("info depth {depth}"),
                            format!("info score {}", depth * 10),
                            format!("info nodes {}", depth * 100),
                            format!("info time {:.3}", began.elapsed().as_secs_f64()),
                            format!("info pv {pv}"),
                        ]
                    };
                    loop {
                        if !opts.silent {
                            info(depth).iter().for_each(|l| say(l));
                        }
                        depth += 1;
                        match rx.recv_timeout(Duration::from_millis(20)) {
                            Ok(l) if l.trim() == "stop" => {
                                if opts.silent {
                                    info(depth).iter().for_each(|l| say(l));
                                }
                                break;
                            }
                            Ok(l) if l.trim() == "quit" => return,
                            Ok(l) if l.trim() == "isready" => say("readyok"),
                            Ok(l) if l.starts_with("setoption ") => {
                                say(&option_log(&l.trim()["setoption ".len()..]))
                            }
                            Ok(l) => say(&format!("log Error: {l:?} during a search")),
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        }
                    }
                }
                match best {
                    Some(m) => say(&format!("bestmove {m}")),
                    None => say("bestmove resign"),
                }
                // Keeps the hoard from being optimised away.
                std::hint::black_box(&hoard);
            }
            "stop" => {}
            "quit" if opts.ignore_quit => {}
            "quit" => return,
            _ => say(&format!("log Error: unknown command {line:?}")),
        }
    }
    // The end of input.
    if opts.ignore_quit {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }
}
