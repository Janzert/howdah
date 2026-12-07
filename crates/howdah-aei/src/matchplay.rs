//! Playing a full game between two engines, with clocks. Follows AEI's
//! `pyrimaa/game.py`: the same options are sent, the same timeouts apply,
//! and every move is validated by `howdah-arimaa` before it reaches the other
//! engine.

use std::time::Duration;

use howdah_arimaa::{Color, Game, GameResult, Rounding, TimeControl, WinReason};
use tokio::time::Instant;

use crate::engine::{Engine, EngineId};
use crate::error::AeiError;
use crate::message::{EngineMessage, Info};

#[derive(Clone, Debug)]
pub struct MatchConfig {
    /// Each side's time control (gold, silver); `None` leaves that side
    /// untimed, and both `None` plays without clocks. Each engine is told
    /// its own side's (as the app's games do), and the game time limit and
    /// turn limit are the stricter of the two. Setup minimums apply as
    /// given: engine games usually want none
    /// (`TimeControl::with_setup_minimum`).
    pub time_controls: [Option<TimeControl>; 2],
    /// Send `stop` this long before a turn's deadline, so a slow engine
    /// still gets a move in; at most a quarter of the turn's allowance, so
    /// short turns aren't stopped at once.
    pub stop_margin: Duration,
    pub ready_timeout: Duration,
    /// Which sides (gold, silver) ponder: after its move an engine gets
    /// `go ponder`, which the opponent's `makemove` ends, and an
    /// `isready` before its next `go` gathers what it sent meanwhile
    /// (as pyrimaa's gameroom does, without the `isready`).
    pub ponder: [bool; 2],
}

impl MatchConfig {
    /// Both sides on `tc`.
    pub fn with_time_control(self, tc: Option<TimeControl>) -> Self {
        MatchConfig { time_controls: [tc; 2], ..self }
    }

    /// The game time limit: the shorter of the sides' (`G`, 0 = none).
    fn time_limit(&self) -> Option<Duration> {
        self.time_controls.iter().flatten().filter(|t| t.time_limit_ms > 0).map(TimeControl::time_limit).min()
    }

    /// The turn limit: the smaller of the sides' nonzero ones.
    fn turn_limit(&self) -> Option<u32> {
        self.time_controls.iter().flatten().map(|t| t.turn_limit).filter(|&t| t > 0).min()
    }
}

impl Default for MatchConfig {
    fn default() -> Self {
        MatchConfig {
            time_controls: [None; 2],
            stop_margin: Duration::from_secs(1),
            ready_timeout: Duration::from_secs(30),
            ponder: [false; 2],
        }
    }
}

/// Progress reports from [`play_match`].
#[derive(Clone, Debug, PartialEq)]
pub enum MatchEvent {
    Started {
        gold: EngineId,
        silver: EngineId,
    },
    TurnStarted {
        ply: usize,
        side: Color,
        reserve: Option<Duration>,
        allowance: Option<Duration>,
    },
    Info {
        side: Color,
        info: Info,
    },
    Log {
        side: Color,
        text: String,
    },
    /// A line the controller didn't expect (unknown message type, or a
    /// known one at the wrong time).
    Unexpected {
        side: Color,
        line: String,
    },
    MovePlayed {
        ply: usize,
        side: Color,
        notation: String,
        used: Duration,
        reserve: Option<Duration>,
    },
}

#[derive(Clone, Debug)]
pub struct MatchOutcome {
    pub game: Game,
    pub result: GameResult,
    /// Why the game ended, when it wasn't on the board (e.g. the illegal
    /// move or the engine error).
    pub detail: Option<String>,
    /// Remaining reserves (gold, silver), if the game was timed (an
    /// untimed side's stays zero).
    pub reserves: Option<[Duration; 2]>,
}

/// Plays one game from the start. Engines must have completed the
/// handshake. They are left running afterwards, so the caller can reuse or
/// quit them. Errors are returned only for failures before the first move;
/// a failure during the game loses it for the engine that failed.
pub async fn play_match(
    gold: &mut Engine,
    silver: &mut Engine,
    config: &MatchConfig,
    on_event: impl FnMut(MatchEvent),
) -> Result<MatchOutcome, AeiError> {
    play_match_from(gold, silver, config, &Game::new(), on_event).await
}

/// [`play_match`] on from `opening`, the moves of a game from the start
/// (not a set position) that hasn't ended. Each engine gets them as
/// `makemove`s after `newgame`, so it knows the history (repetitions
/// included), and play goes on from there with full clocks: the game
/// time limit counts from now, the turn limit from the game's start.
/// The outcome's game includes the opening, which has no events.
pub async fn play_match_from(
    gold: &mut Engine,
    silver: &mut Engine,
    config: &MatchConfig,
    opening: &Game,
    mut on_event: impl FnMut(MatchEvent),
) -> Result<MatchOutcome, AeiError> {
    debug_assert!(opening.start_position().is_none() && opening.result().is_none());
    let mut engines = [gold, silver];
    let tcs = config.time_controls;
    for (engine, tc) in engines.iter_mut().zip(tcs) {
        if let Some(tc) = tc {
            engine.set_time_control(&tc).await?;
        }
        engine.new_game().await?;
        for m in opening.moves() {
            engine.make_move(&m.notation()).await?;
        }
        engine.is_ready(config.ready_timeout).await?;
    }
    on_event(MatchEvent::Started { gold: engines[0].id().clone(), silver: engines[1].id().clone() });

    let mut game = opening.clone();
    let mut reserves = tcs
        .iter()
        .any(Option::is_some)
        .then(|| tcs.map(|t| t.map_or(Duration::ZERO, |t| t.starting_reserve())));
    let game_start = Instant::now();
    let game_deadline = config.time_limit().map(|g| game_start + g);
    let turn_limit = config.turn_limit();
    let mut detail = None;
    let mut pondering = [false; 2];

    while game.result().is_none() {
        let ply = game.ply_count();
        let side = game.current_position().side_to_move();
        let me = side.index();
        let engine = &mut *engines[me];

        let tc = tcs[me];
        let mut deadline = None;
        let mut allowance = None;
        if let (Some(tc), Some(res)) = (tc, reserves) {
            engine.set_clock(res, !tc.is_whole_seconds()).await.ok();
            let a = if Game::is_setup_ply(ply) {
                tc.setup_allowance(res[me])
            } else {
                tc.turn_allowance(res[me])
            };
            allowance = Some(a);
            let d = Instant::now() + a;
            deadline = Some(game_deadline.map_or(d, |g| d.min(g)));
        }
        let reserve = reserves.filter(|_| tc.is_some()).map(|r| r[me]);
        on_event(MatchEvent::TurnStarted { ply, side, reserve, allowance });

        // A ponder ended with the opponent's `makemove`: whatever the
        // engine sent since, a stray `bestmove` included, is read here and
        // not taken for this turn's move.
        let flushed = if std::mem::take(&mut pondering[me]) {
            match engine.is_ready(config.ready_timeout).await {
                Ok(messages) => {
                    for msg in messages {
                        report(side, msg, &mut on_event);
                    }
                    Ok(())
                }
                Err(e) => Err(e),
            }
        } else {
            Ok(())
        };
        let start = Instant::now();
        let reply = match flushed {
            Err(e) => Err(e),
            Ok(()) => match engine.go().await {
                Ok(()) => {
                    let margin = allowance.map_or(config.stop_margin, |a| config.stop_margin.min(a / 4));
                    wait_for_move(engine, side, deadline, margin, &mut on_event).await
                }
                Err(e) => Err(e),
            },
        };
        let used = start.elapsed();
        let opponent = side.opponent();

        let text = match reply {
            Err(e) => {
                detail = Some(format!("{} ({}) failed: {e}", engine.name(), side_name(side)));
                game.end_game(GameResult { winner: opponent, reason: WinReason::Forfeit }).ok();
                break;
            }
            Ok(None) => {
                let past_game_limit = game_deadline.is_some_and(|g| Instant::now() >= g);
                let result = if past_game_limit {
                    GameResult { winner: game.score_winner(), reason: WinReason::Score }
                } else {
                    GameResult { winner: opponent, reason: WinReason::Timeout }
                };
                detail = Some(format!("{} ({}) ran out of time", engine.name(), side_name(side)));
                game.end_game(result).ok();
                break;
            }
            Ok(Some(text)) => text,
        };

        if text.trim().eq_ignore_ascii_case("resign") {
            game.end_game(GameResult { winner: opponent, reason: WinReason::Resignation }).ok();
            break;
        }
        if let Err(e) = game.play_notation(&text) {
            detail = Some(format!("{} ({}) played {text:?}: {e}", engine.name(), side_name(side)));
            game.end_game(GameResult { winner: opponent, reason: WinReason::IllegalMove }).ok();
            break;
        }
        if let (Some(tc), Some(res)) = (tc, reserves.as_mut()) {
            res[me] = if Game::is_setup_ply(ply) {
                tc.reserve_after_setup(res[me], used)
            } else {
                tc.reserve_after(res[me], used, Rounding::Exact)
            };
        }

        let notation = game.moves().last().expect("a move was just played").notation();
        for engine in engines.iter_mut() {
            // A broken engine shows up as a failure on its next turn.
            engine.make_move(&notation).await.ok();
        }
        let reserve = reserves.filter(|_| tc.is_some()).map(|r| r[me]);
        on_event(MatchEvent::MovePlayed { ply, side, notation, used, reserve });
        if config.ponder[me] && game.result().is_none() {
            // A failure shows up on the engine's next turn.
            pondering[me] = engines[me].go_ponder().await.is_ok();
        }

        if let Some(limit) = turn_limit
            && game.result().is_none()
            && side == Color::Silver
            && (ply / 2 + 1) as u32 >= limit
        {
            let winner = game.score_winner();
            game.end_game(GameResult { winner, reason: WinReason::Score }).ok();
            detail = Some(format!("turn limit of {limit} reached"));
        }
    }

    let result = game.result().expect("the loop ends with a result");
    Ok(MatchOutcome { game, result, detail, reserves })
}

/// Reads until `bestmove`, reporting everything else. `Ok(None)` means the
/// deadline passed without a move; `stop` is sent `margin` before it.
async fn wait_for_move(
    engine: &mut Engine,
    side: Color,
    deadline: Option<Instant>,
    margin: Duration,
    on_event: &mut impl FnMut(MatchEvent),
) -> Result<Option<String>, AeiError> {
    let stop_at = deadline.map(|d| d.checked_sub(margin).unwrap_or(d));
    let mut stop_sent = false;
    loop {
        let wake = if stop_sent { deadline } else { stop_at };
        let msg = match wake {
            Some(t) => engine.recv_until(t).await?,
            None => Some(engine.recv().await?),
        };
        match msg {
            None if !stop_sent && stop_at.is_some_and(|s| Some(s) != deadline) => {
                engine.stop().await?;
                stop_sent = true;
            }
            None => return Ok(None),
            Some(EngineMessage::BestMove(text)) => return Ok(Some(text)),
            Some(other) => report(side, other, on_event),
        }
    }
}

/// Passes on a message that isn't the move being waited for.
fn report(side: Color, msg: EngineMessage, on_event: &mut impl FnMut(MatchEvent)) {
    match msg {
        EngineMessage::Info(info) => on_event(MatchEvent::Info { side, info }),
        EngineMessage::Log(text) => on_event(MatchEvent::Log { side, text }),
        EngineMessage::Unknown(line) => on_event(MatchEvent::Unexpected { side, line }),
        other => on_event(MatchEvent::Unexpected { side, line: format!("{other:?}") }),
    }
}

fn side_name(side: Color) -> &'static str {
    match side {
        Color::Gold => "gold",
        Color::Silver => "silver",
    }
}
