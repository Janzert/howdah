//! The daemon's queue, driven directly, with `aei-test-engine`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use howdah_tourney::{Daemon, DaemonEvent, RunEnd, TestInfo, TestSpec, TestStatus, TourneyError};
use tokio::sync::broadcast::Receiver;

fn test_engine() -> PathBuf {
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
    assert!(program.exists(), "run `cargo build -p howdah-aei --bin aei-test-engine`");
    program
}

fn spec(name: &str, extra: &str, second_args: &[&str]) -> TestSpec {
    let program = test_engine().display().to_string().replace('\\', "/");
    let args: Vec<String> = second_args.iter().map(|a| format!("{a:?}")).collect();
    TestSpec::parse(&format!(
        "name = \"{name}\"\ntime_control = \"0s/30s/100/0/12t\"\n{extra}\n\
         [[engines]]\nname = \"one\"\nprogram = \"{program}\"\n\
         [[engines]]\nname = \"two\"\nprogram = \"{program}\"\nargs = [{}]\n",
        args.join(", ")
    ))
    .unwrap()
}

/// Events until `done` says so (or a minute passes).
async fn events_until(
    rx: &mut Receiver<DaemonEvent>,
    mut done: impl FnMut(&DaemonEvent) -> bool,
) -> Vec<DaemonEvent> {
    let mut seen = Vec::new();
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let e = rx.recv().await.unwrap();
            let stop = done(&e);
            seen.push(e);
            if stop {
                break;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out; saw {seen:#?}"));
    seen
}

fn changed<'a>(e: &'a DaemonEvent, id: &str) -> Option<&'a TestInfo> {
    match e {
        DaemonEvent::TestChanged { test } if test.id == id => Some(test),
        _ => None,
    }
}

fn finished(e: &DaemonEvent, id: &str) -> bool {
    changed(e, id).is_some_and(|t| t.status == TestStatus::Finished && t.running.is_empty())
}

async fn close(daemon: &Daemon) {
    daemon.shutdown(false);
    tokio::time::timeout(Duration::from_secs(30), daemon.closed()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn higher_priority_tests_go_first() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    let low = daemon.submit(spec("low", "max_pairs = 2\nconcurrency = 2", &[]), 0).unwrap();
    let high = daemon.submit(spec("high", "max_pairs = 2\nconcurrency = 2", &[]), 5).unwrap();
    assert_eq!((low.id.as_str(), high.id.as_str()), ("0001-low", "0002-high"));
    let mut rx = daemon.subscribe();
    daemon.set_slots(2);

    let mut low_done = false;
    let mut high_done = false;
    let events = events_until(&mut rx, |e| {
        low_done |= finished(e, &low.id);
        high_done |= finished(e, &high.id);
        low_done && high_done
    })
    .await;
    let starts: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            DaemonEvent::GameStarted { test, .. } => Some(test.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(starts.len(), 8, "{starts:?}");
    let last_high = starts.iter().rposition(|t| *t == high.id).unwrap();
    let first_low = starts.iter().position(|t| *t == low.id).unwrap();
    assert!(last_high < first_low, "{starts:?}");
    for t in daemon.list() {
        assert_eq!((t.status, t.end, t.summary.games), (TestStatus::Finished, Some(RunEnd::MaxPairs), 4));
    }
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_test_stays_paused_across_a_restart_and_resumes() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 1).unwrap();
    let mut rx = daemon.subscribe();
    let t = daemon.submit(spec("p", "max_pairs = 3", &[]), 0).unwrap();
    events_until(&mut rx, |e| matches!(e, DaemonEvent::GameFinished { .. })).await;
    daemon.pause(&t.id).unwrap();
    close(&daemon).await;
    let played = daemon.games(&t.id).unwrap().len();
    assert!((1..6).contains(&played), "{played}");

    let daemon = Daemon::start(tmp.path(), 1).unwrap();
    let info = daemon.info(&t.id).unwrap();
    assert_eq!((info.status, info.summary.games as usize), (TestStatus::Paused, played));
    let mut rx = daemon.subscribe();
    // Nothing starts while it's paused.
    assert!(tokio::time::timeout(Duration::from_millis(300), rx.recv()).await.is_err());
    daemon.resume(&t.id).unwrap();
    events_until(&mut rx, |e| finished(e, &t.id)).await;
    let mut games: Vec<(u32, u8)> = daemon.games(&t.id).unwrap().iter().map(|g| (g.pair, g.game)).collect();
    games.sort();
    assert_eq!(games, [(1, 1), (1, 2), (2, 1), (2, 2), (3, 1), (3, 2)]);
    assert!(daemon.record(&t.id, 3, 2).unwrap().contains("[Round \"3.2\"]"));
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_test_paused_during_its_last_games_ends_when_they_do() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 2).unwrap();
    let mut rx = daemon.subscribe();
    let t = daemon.submit(spec("last", "max_pairs = 1\nconcurrency = 2", &["--think-ms", "100"]), 0).unwrap();
    let mut started = 0;
    events_until(&mut rx, |e| {
        started += matches!(e, DaemonEvent::GameStarted { .. }) as u32;
        started == 2
    })
    .await;
    assert_eq!(daemon.pause(&t.id).unwrap().status, TestStatus::Paused);
    events_until(&mut rx, |e| finished(e, &t.id)).await;
    let info = daemon.info(&t.id).unwrap();
    assert_eq!(
        (info.status, info.end, info.summary.games),
        (TestStatus::Finished, Some(RunEnd::MaxPairs), 2)
    );
    close(&daemon).await;

    // A test an older daemon left paused with every game played: a
    // restart, or a resume, ends it as done.
    let state = tmp.path().join("tests").join(&t.id).join("state.json");
    let mut saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&state).unwrap()).unwrap();
    saved["status"] = "paused".into();
    saved["end"] = serde_json::Value::Null;
    std::fs::write(&state, saved.to_string()).unwrap();
    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    let info = daemon.info(&t.id).unwrap();
    assert_eq!((info.status, info.end), (TestStatus::Finished, Some(RunEnd::MaxPairs)));
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_halted_test_can_be_resumed_and_a_finished_one_extended() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 1).unwrap();
    let mut rx = daemon.subscribe();
    let bad = daemon.submit(spec("bad", "max_pairs = 5", &["--mode", "crash"]), 0).unwrap();
    events_until(&mut rx, |e| finished(e, &bad.id)).await;
    let info = daemon.info(&bad.id).unwrap();
    assert!(
        matches!(&info.end, Some(RunEnd::Halted(why)) if why.starts_with("two failed 3 times")),
        "{info:?}"
    );
    let resumed = daemon.resume(&bad.id).unwrap();
    assert_eq!(resumed.status, TestStatus::Active);
    events_until(&mut rx, |e| finished(e, &bad.id)).await;
    assert_eq!(daemon.games(&bad.id).unwrap().len(), 6);

    let ok = daemon.submit(spec("ok", "max_pairs = 1", &[]), 0).unwrap();
    events_until(&mut rx, |e| finished(e, &ok.id)).await;
    assert!(
        matches!(daemon.resume(&ok.id), Err(TourneyError::Refused(m)) if m.contains("raise its max pairs"))
    );
    let more = daemon.set_max_pairs(&ok.id, Some(2)).unwrap();
    assert_eq!(more.status, TestStatus::Active);
    events_until(&mut rx, |e| finished(e, &ok.id)).await;
    assert_eq!(daemon.games(&ok.id).unwrap().len(), 4);
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn games_at_once_can_change_and_stay_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 2).unwrap();
    let t = daemon.submit(spec("c", "max_pairs = 3\nconcurrency = 1", &["--think-ms", "100"]), 0).unwrap();
    assert_eq!(t.concurrency, 1);
    assert!(daemon.set_concurrency(&t.id, 0).unwrap_err().to_string().contains("at least 1"));
    assert_eq!(daemon.set_concurrency(&t.id, 2).unwrap().concurrency, 2);
    // The second slot takes a game too.
    let both = tokio::time::timeout(Duration::from_secs(20), async {
        while daemon.info(&t.id).unwrap().running.len() < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    both.await.expect("two games at once");
    daemon.pause(&t.id).unwrap();
    close(&daemon).await;

    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    assert_eq!(daemon.info(&t.id).unwrap().concurrency, 2, "kept in state.json");
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shutdown_can_be_called_off() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    let t = daemon.submit(spec("t", "max_pairs = 2", &[]), 0).unwrap();
    let mut rx = daemon.subscribe();
    daemon.set_slots(1);
    events_until(&mut rx, |e| matches!(e, DaemonEvent::GameStarted { .. })).await;
    daemon.shutdown(false);
    assert!(daemon.status().closing);
    daemon.cancel_shutdown().unwrap();
    assert!(!daemon.status().closing);
    // The slot goes on to the test's other games, whether it had already
    // decided to stop or not.
    events_until(&mut rx, |e| finished(e, &t.id)).await;
    assert_eq!(daemon.info(&t.id).unwrap().summary.games, 4);

    // Once the games are abandoned, or the daemon is done, it's too late.
    daemon.shutdown(true);
    assert!(daemon.cancel_shutdown().is_err());
    daemon.closed().await;
    assert!(daemon.cancel_shutdown().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    let mut relative = spec("rel", "max_pairs = 1", &[]);
    relative.engines[1].program = Path::new("bots/two").into();
    let err = daemon.submit(relative, 0).unwrap_err();
    assert!(err.to_string().contains("absolute path"), "{err}");
    assert!(matches!(daemon.info("nope"), Err(TourneyError::NoTest(_))));
    let t = daemon.submit(spec("t", "max_pairs = 1", &[]), 0).unwrap();
    assert!(daemon.resume(&t.id).is_err());
    assert!(daemon.set_max_pairs(&t.id, None).unwrap_err().to_string().contains("needs a pair limit"));
    daemon.stop(&t.id).unwrap();
    assert_eq!(daemon.info(&t.id).unwrap().end, Some(RunEnd::Stopped));
    daemon.shutdown(false);
    assert!(daemon.submit(spec("late", "max_pairs = 1", &[]), 0).is_err());
    daemon.closed().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_can_join_a_running_game() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    // Engine two (silver) takes its time over its fifth move (ply 9), so the
    // game waits on it when the viewer joins after gold's ply 8. (Joining
    // after silver's own move instead raced gold's quick reply.)
    let t = daemon
        .submit(spec("live", "max_pairs = 1", &["--mode", "slow", "--delay-ms", "1000", "--after", "4"]), 0)
        .unwrap();
    let mut rx = daemon.subscribe();
    daemon.set_slots(1);
    let mut seen: Vec<String> = Vec::new();
    let mut joined = None;
    events_until(&mut rx, |e| {
        if let DaemonEvent::MovePlayed { test, pair: 1, game: 1, ply, notation, .. } = e {
            assert_eq!(test, &t.id);
            assert_eq!(*ply, seen.len());
            seen.push(notation.clone());
            if *ply == 8 {
                joined = Some(daemon.live(&t.id, 1, 1).unwrap());
            }
        }
        matches!(e, DaemonEvent::GameFinished { entry, .. } if entry.game == 1)
    })
    .await;
    let live = joined.expect("joined the game");
    assert_eq!((live.gold.as_str(), live.silver.as_str()), ("one", "two"));
    assert_eq!(live.moves, seen[..9]);
    assert_eq!(live.used_ms.len(), 9);
    assert!(live.reserves_ms.is_some());
    // A finished game isn't live or running any more, even while its slot
    // may still be letting engines go; its record is there instead.
    assert!(daemon.live(&t.id, 1, 1).is_err());
    assert!(!daemon.info(&t.id).unwrap().running.contains(&(1, 1)));
    assert!(!daemon.status().running.iter().any(|g| g.test == t.id && (g.pair, g.game) == (1, 1)));
    let record = daemon.record(&t.id, 1, 1).unwrap();
    assert!(record.contains(&seen[9]));
    let entry = &daemon.games(&t.id).unwrap()[0];
    assert!(entry.result().is_some());
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_slots_let_their_engines_go() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    let mut rx = daemon.subscribe();
    let t = daemon.submit(spec("idle", "max_pairs = 2", &[]), 0).unwrap();
    daemon.set_slots(3);
    events_until(&mut rx, |e| finished(e, &t.id)).await;
    // Nothing more to play: within the slots' idle time (10 s), none of
    // them holds an engine.
    let mut engines = daemon.status().engines;
    for _ in 0..30 {
        if engines == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        engines = daemon.status().engines;
    }
    assert_eq!(engines, 0);
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn finished_tests_can_be_archived_or_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    let mut rx = daemon.subscribe();
    let kept = daemon.submit(spec("kept", "max_pairs = 1", &[]), 0).unwrap();
    let gone = daemon.submit(spec("gone", "max_pairs = 1", &[]), 0).unwrap();
    let err = daemon.remove(&kept.id, true).await.unwrap_err();
    assert!(err.to_string().contains("is active"), "{err}");
    daemon.set_slots(1);
    let (mut a, mut b) = (false, false);
    events_until(&mut rx, |e| {
        a |= finished(e, &kept.id);
        b |= finished(e, &gone.id);
        a && b
    })
    .await;

    // The slot still holds the last test's engines; taking it out lets
    // them go at once rather than after the idle time.
    let zip = daemon.remove(&kept.id, true).await.unwrap().unwrap();
    assert!(daemon.remove(&gone.id, false).await.unwrap().is_none());
    assert_eq!(daemon.status().engines, 0);
    events_until(
        &mut rx,
        |e| matches!(e, DaemonEvent::TestRemoved { test, archive: None } if *test == gone.id),
    )
    .await;
    assert!(daemon.list().is_empty());
    assert!(!kept.path.exists() && !gone.path.exists());
    assert_eq!(zip, tmp.path().join("archive/0001-kept.zip"));
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).unwrap();
    let names: Vec<String> = archive.file_names().map(str::to_string).collect();
    for name in [
        "0001-kept/test.toml",
        "0001-kept/results.jsonl",
        "0001-kept/state.json",
        "0001-kept/games/0001-2.txt",
    ] {
        assert!(names.iter().any(|n| n == name), "{name} not in {names:?}");
    }
    let mut results = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("0001-kept/results.jsonl").unwrap(), &mut results)
        .unwrap();
    assert_eq!(results.lines().count(), 2);
    assert!(matches!(daemon.remove(&kept.id, false).await, Err(TourneyError::NoTest(_))));

    // An archived test's number isn't used again.
    let next = daemon.submit(spec("next", "max_pairs = 1", &[]), 0).unwrap();
    assert_eq!(next.id, "0002-next");

    let archived = daemon.archived();
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].file, "0001-kept.zip");
    let was = archived[0].test.as_ref().unwrap();
    assert_eq!((was.name.as_str(), was.status, was.summary.games), ("kept", TestStatus::Finished, 2));
    assert_eq!(was.end, Some(RunEnd::MaxPairs));
    for bad in ["../0001-kept.zip", ".zip", "nope.zip", "0001-kept"] {
        assert!(matches!(daemon.delete_archived(bad), Err(TourneyError::NoTest(_))), "{bad}");
    }

    // Restored, it's as it was, and its zip is gone.
    let back = daemon.restore("0001-kept.zip").unwrap();
    assert_eq!((back.id.as_str(), back.status, back.summary.games), ("0001-kept", TestStatus::Finished, 2));
    assert!(daemon.archived().is_empty() && !zip.exists());
    assert_eq!(daemon.games(&back.id).unwrap().len(), 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let program = back.path.join("engines/one").read_dir().unwrap().next().unwrap().unwrap().path();
        assert_ne!(std::fs::metadata(program).unwrap().permissions().mode() & 0o111, 0);
    }

    // Archived again, it can't be restored over itself, and can be deleted.
    let zip = daemon.remove(&back.id, true).await.unwrap().unwrap();
    std::fs::create_dir(tmp.path().join("tests/0001-kept")).unwrap();
    let err = daemon.restore("0001-kept.zip").unwrap_err();
    assert!(err.to_string().contains("in the queue already"), "{err}");
    std::fs::remove_dir(tmp.path().join("tests/0001-kept")).unwrap();
    daemon.delete_archived("0001-kept.zip").unwrap();
    assert!(daemon.archived().is_empty() && !zip.exists());
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_undecided_test_carries_on_when_its_limit_rises() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    // As in run.rs: 3 pairs can't decide, so it ends after the first.
    let extra = "max_pairs = 3\n[sprt]\nelo0 = 0\nelo1 = 10\nundecided_below = 0.6";
    let t = daemon.submit(spec("short", extra, &[]), 0).unwrap();
    let mut rx = daemon.subscribe();
    daemon.set_slots(1);
    events_until(&mut rx, |e| finished(e, &t.id)).await;
    let info = daemon.info(&t.id).unwrap();
    assert_eq!((info.end, info.summary.games), (Some(RunEnd::Undecided), 2));

    // It can't be resumed as it is, but with room to decide it carries on.
    assert!(matches!(daemon.resume(&t.id), Err(TourneyError::Refused(_))));
    let info = daemon.set_max_pairs(&t.id, Some(3000)).unwrap();
    assert!(info.decide_chance.unwrap() > 0.6, "{:?}", info.decide_chance);
    assert_eq!((info.status, info.end), (TestStatus::Active, None));
    let p = info.projection.expect("a running SPRT test has a projection");
    assert!((p.pass + p.fail + p.undecided + p.done - 1.0).abs() < 1e-9, "{p:?}");

    // A cutoff above its chance ends it again (once running games finish).
    let mut rx = daemon.subscribe();
    let info = daemon.set_undecided_below(&t.id, Some(0.99)).unwrap();
    assert_eq!(info.undecided_below, Some(0.99));
    if info.status != TestStatus::Finished {
        events_until(&mut rx, |e| finished(e, &t.id)).await;
    }
    let info = daemon.info(&t.id).unwrap();
    assert_eq!((info.end, info.projection), (Some(RunEnd::Undecided), None));
    assert!(matches!(daemon.set_undecided_below(&t.id, Some(1.5)), Err(TourneyError::Refused(_))));

    // With the cutoff off it carries on, and stays off after a restart.
    let info = daemon.set_undecided_below(&t.id, None).unwrap();
    assert_eq!((info.status, info.undecided_below), (TestStatus::Active, None));
    daemon.stop(&t.id).unwrap();
    close(&daemon).await;
    let daemon = Daemon::start(tmp.path(), 0).unwrap();
    assert_eq!(daemon.info(&t.id).unwrap().undecided_below, None);
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_spsa_run_carries_on_across_a_restart_and_reports_its_parameters() {
    let tmp = tempfile::tempdir().unwrap();
    let program = test_engine().display().to_string();
    // Long enough, one game at a time, to be paused partway.
    let spec = TestSpec::parse(&format!(
        "name = \"tune\"\ntime_control = \"0s/30s/100/0/12t\"\n\
         [spsa]\niterations = 30\npairs_per_iteration = 1\n\
         [[spsa.params]]\nname = \"weight\"\nstart = 1.0\nmin = 0.0\nmax = 2.0\nc_end = 0.1\nr_end = 0.5\n\
         [[engines]]\nname = \"rand\"\nprogram = \"{}\"\n",
        program.replace(std::path::MAIN_SEPARATOR, "/")
    ))
    .unwrap();
    let daemon = Daemon::start(tmp.path(), 1).unwrap();
    let mut rx = daemon.subscribe();
    let t = daemon.submit(spec, 0).unwrap();
    assert_eq!(t.engines, ["rand+", "rand-"]);
    assert_eq!(t.max_pairs, Some(30));
    let spsa = t.spsa.as_ref().unwrap();
    assert_eq!((spsa.done, spsa.iterations, spsa.params[0].value), (0, 30, 1.0));
    let refused = daemon.set_max_pairs(&t.id, Some(10)).unwrap_err();
    assert!(refused.to_string().contains("SPSA"), "{refused}");
    events_until(&mut rx, |e| changed(e, &t.id).is_some_and(|t| t.spsa.as_ref().unwrap().done >= 1)).await;
    daemon.pause(&t.id).unwrap();
    close(&daemon).await;

    let daemon = Daemon::start(tmp.path(), 1).unwrap();
    let before = daemon.info(&t.id).unwrap().spsa.unwrap();
    assert!(before.done >= 1);
    let mut rx = daemon.subscribe();
    daemon.resume(&t.id).unwrap();
    let seen = events_until(&mut rx, |e| finished(e, &t.id)).await;
    let last = seen.iter().rev().find_map(|e| changed(e, &t.id)).unwrap();
    assert_eq!(last.end, Some(RunEnd::MaxPairs));
    assert_eq!(last.summary.games, 60);
    let after = last.spsa.as_ref().unwrap();
    assert_eq!(after.done, 30);
    let history = std::fs::read_to_string(last.path.join(howdah_tourney::SPSA_HISTORY_FILE)).unwrap();
    assert_eq!(history.lines().count(), 30);
    assert!((0.0..=2.0).contains(&after.params[0].value));
    // The last iteration's perturbation, once every iteration is done.
    assert!((after.params[0].c - 0.1).abs() < 1e-9, "{}", after.params[0].c);
    let steps = daemon.spsa_history(&t.id, 0).unwrap();
    assert_eq!(steps.len(), 30);
    assert_eq!(steps.last().unwrap().theta["weight"], after.params[0].value);
    let rest = daemon.spsa_history(&t.id, 28).unwrap();
    assert_eq!(rest, steps[28..]);
    close(&daemon).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pool_takes_new_engines_as_it_runs_and_keeps_them() {
    let tmp = tempfile::tempdir().unwrap();
    let daemon = Daemon::start(tmp.path(), 1).unwrap();
    let mut rx = daemon.subscribe();
    // One pair first; random movers' games take milliseconds, so waiting
    // for a game to end could find the whole pool played.
    let t = daemon.submit(spec("versions", "max_pairs = 1\n[pool]\nmin_pairs = 1", &[]), 0).unwrap();
    assert_eq!(t.pool.as_ref().unwrap().engines.len(), 2);
    events_until(&mut rx, |e| finished(e, &t.id)).await;

    let mut three = spec("x", "max_pairs = 1", &[]).engines[0].clone();
    three.name = "three".into();
    let info = daemon.add_engine(&t.id, three.clone()).unwrap();
    let names: Vec<&str> = info.pool.as_ref().unwrap().engines.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["one", "two", "three"]);
    assert!(daemon.add_engine(&t.id, three.clone()).unwrap_err().to_string().contains("three"));

    // More pairs: the new engine plays its matchups first. (A fresh
    // subscription: the first pair's last events may still be queued.)
    let mut rx = daemon.subscribe();
    let more = daemon.set_max_pairs(&t.id, Some(6)).unwrap();
    assert_eq!(more.status, TestStatus::Active);
    events_until(&mut rx, |e| finished(e, &t.id)).await;
    let info = daemon.info(&t.id).unwrap();
    let pool = info.pool.unwrap();
    // The new engine caught up on its matchups, a pair against each,
    // straight after the first pair.
    assert!(pool.engines[2].games >= 4, "{pool:#?}");
    let games = daemon.games(&t.id).unwrap();
    for pair in [2, 3] {
        let g = games.iter().find(|g| g.pair == pair).unwrap();
        assert!(g.engines.unwrap().contains(&2), "pair {pair}: {g:?}");
    }
    assert!(pool.anchor.is_some() && pool.engines.iter().all(|e| e.elo.is_some()));
    assert_eq!(info.summary.games, 12);

    // Retiring is by name, and only in a pool.
    let info = daemon.set_engine_retired(&t.id, "two", true).unwrap();
    assert!(info.pool.unwrap().engines[1].retired);
    assert!(daemon.set_engine_retired(&t.id, "nine", true).is_err());
    let plain = daemon.submit(spec("plain", "max_pairs = 1", &[]), 0).unwrap();
    assert!(daemon.add_engine(&plain.id, three).unwrap_err().to_string().contains("isn't a pool"));
    close(&daemon).await;

    // All of it is kept.
    let again = Daemon::start(tmp.path(), 0).unwrap();
    let pool = again.info(&t.id).unwrap().pool.unwrap();
    assert_eq!(pool.engines.len(), 3);
    assert!(pool.engines[1].retired && pool.engines[2].games >= 4);
    close(&again).await;
}
