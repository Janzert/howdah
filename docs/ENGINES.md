# Engines

How the AEI engines the app has been run with behave, and what the
controller does about it. The protocol is `AEI_PROTOCOL.md` in
[AEI](https://github.com/Janzert/AEI), whose `pyrimaa/aei.py` is a
working Python controller. Engine quirks live in one place in the code,
`howdah_aei::Profile`, picked from the engine's `id name`.

## What the controller relies on

- **Stdio only.** Engines are run directly (no shell). AEI's socket
  channel and the legacy 2008cc mode aren't supported; add them if an
  engine needs them.

- **Positions go as `newgame` plus a `makemove` per move**, and a game
  from a set position (the position editor) starts with `setposition`
  after `newgame`. The move list gives the engine the history it needs
  for repetition, so `setposition` is never used for a position reached
  by moves. When the new move list extends the last one (from the same
  start), only the new moves are sent.
- **Moves are sent in normal form**, with capture tokens (`Eg4s rh4x`).
  Sharp and pyrimaa's `simple_engine` both accept it.
- **Clocks:** the time-control options (`tcmove`, `tcreserve`, ...) at
  `newgame`, then `greserve`/`sreserve` before every `go`, as pyrimaa does.
  `tcsetup` is the least move time the setup gets: arimaa.com's minute in
  games with a person, 0 (the plain move time) in engine-only games unless
  howdah-tourney's spec sets `setup_minimum`. Sharp and OpFor don't know it
  and log an unknown-option warning, which is harmless.
  Engines that keep their own reserve (Sharp does) need the latter.
  Times go in whole seconds (reserves rounded down, as pyrimaa sends
  them) unless the time control has fractions of a second (`0.5s/30s`):
  then every time goes as a decimal to the millisecond (`tcmove 0.5`,
  `greserve 29.871`). The AEI spec says only that times are in seconds.
  Sharp and OpFor read every time option as a decimal; pyrimaa's own
  tools write and read whole seconds only.
- **Every engine move is checked** through the core before it's played.
  An illegal move, a crash, a hang past the deadline or garbage loses the
  game; the game itself is never corrupted.
- **Analysis** (`docs/ANALYSIS.md`) needs `go` to search until `stop`,
  progress while it searches, and an answer to `stop`. A new search stops
  the old one and waits up to 2 s for its `bestmove`, so moves never reach
  an engine mid-search. An early `bestmove` (a proven win, a single legal
  move, a setup) isn't an error.
- **Pondering** (engine matches only: `MatchConfig::ponder`, a tourney
  engine's `ponder = true`): after its move the engine gets `go ponder`,
  and the opponent's `makemove` ends it, as in pyrimaa's gameroom and
  Sharp (which sends no `bestmove` for a ponder). Before the engine's
  next `go`, an `isready` gathers what it sent meanwhile, so a stray
  `bestmove` from the ponder is reported, not played. The app's games
  don't ponder yet.
- **Ending engines:** `quit`, then a kill after a timeout. Engines are
  also killed when their `Engine` is dropped, but that needs our
  destructors to run, which they don't when the app is killed or exits
  through `process::exit` (as Tauri does on closing). The engine then only
  sees its stdin close: Sharp exits on that, and OpFor does since
  2026-10-09 (before, it ran on as an orphan, even mid-search). On Linux
  the engine also gets `PR_SET_PDEATHSIG` (SIGKILL when the thread that
  spawned it exits, so spawn from a long-lived runtime thread). On
  Windows every engine runs in a job object that kills it (and whatever
  it started) when the job's handle closes, which happens when we exit
  however we exit. macOS relies on the engine exiting at end of input.
  An engine started in its own process group (`own_process_group`, as
  the tourney does) is ended with its whole group: after `quit` and the
  timeout, after a clean exit, on `kill` and on drop.
- **Memory** (`howdah_aei::process`): `Engine::resident_memory` reads
  the engine process's resident memory (the working set on Windows), and
  `EngineConfig::memory_limit` asks the kernel to kill an engine past a
  cap: a systemd user scope on Linux when `systemd-run` works, the job
  object's per-process limit on Windows, nothing on macOS. Only the
  tourney uses them so far, with a watchdog that restarts engines that
  grow and forfeits a game past a limit (`docs/TOURNAMENTS.md`, "As
  built (engine processes and memory)"); the app's matches and analysis
  could take the same pieces if an engine leaks there.
- **Scores** are read from the mover's side and shown on one scale,
  centi-rabbits (a rabbit up in the opening is about +100), with proven
  wins kept apart.
- **Win chances and proven results** (added to AEI's spec in
  2026-11, `AEI_PROTOCOL.md`): `info winrate <p>` is the mover's chance of winning, 0 to 1,
  sent beside `info score`; `info proven win <n>` / `proven loss <n>`
  says the result is proven, ending in the mover's `n`th turn from this
  one (1 is this turn; the opponent's for a loss; `n` optional).
  Each is its own `info` line, so older controllers skip them. Howdah
  keeps a chance with the score (`Eval::CentiRabbits.chance`, gold's, in
  tenths of a percent) and shows it in its place (`Gold 64%`, rabbits
  beside it); the eval bar, the graph and the move marks use it as
  gold's share. A chance with no score gets one on the eval bar's scale,
  300 ln(p / (1 − p)) (`EVAL_BAR_SCALE`), which an engine that thinks in
  chances should use for its `score` too. After `proven`, later scores
  in the same search don't change the eval.

## bot_Sharp

[arimaasharp](https://github.com/lightvector/arimaasharp) by David Wu,
C++: the strongest bot as of 2015 and the reference strong engine for play
and engine-vs-engine tests. We use our fork,
[Janzert/arimaasharp](https://github.com/Janzert/arimaasharp), which builds
with CMake and current compilers and allows `verbose` outside dev builds.
Run it as `sharp aei`. Built and checked on Linux with GCC 13 and on
Windows with clang-cl; the fork's CI builds it and runs its self-tests on
Linux, macOS and Windows.

- **Search output is `log` lines**, not `info`. By default only a summary
  when the search ends: `log Depth 12.0233+ Eval 71 Time 2.81 Seed …`.
  The `verbose` option adds a line per finished iteration (`log ID Depth:
  …`) and per new best move (`log FS Depth: …`), both with the PV.
  Upstream allows `verbose` only in dev builds; the build we use removes
  that check. It takes only `true`/`false`. `SearchLog` parses all three
  kinds; analysis sets `verbose`, matches don't.
- **PVs** separate turns with two spaces and mark a turn that ends before
  its fourth step with `qpss`.
- **Evals** are from the mover's side, about 1000 per rabbit (measured: a
  rabbit up in the opening is about +1000 with either side to move).
  Proven results are ±1,000,000 less the steps to the end, written
  `Win2`/`Loss1` in verbose lines (the summary gives the raw value).
  The number is the winner's turns to it, its next one as 1, as in
  `info proven` (`writeEval` in `program/arimaaio.cpp`; checked on goal
  positions: Win1, Win2, Win3, Loss1 and Loss2 all matched).
- **No `go infinite`.** `setoption name ignoretc value true` (allowed in
  release builds) makes `go` search until `stop`, which it answers at once.
- **`depth`** stops the search at that many steps (raised to at least 4,
  capped at 96, `AUTO_DEPTH`; 0 or less is no limit in release builds).
  The time control still applies, and Sharp keeps its own reserve
  without one, so a fixed-depth search also needs `ignoretc`. Iterations
  start at the steps left in the turn (4 at its start) and go up a step
  at a time. At a depth of 8 or less (outside dev builds) Sharp adds a
  brief last iteration one step deeper over only the best root moves
  (about 10, `numMoves/500 + 10`), and the move comes from it: `depth 6`
  logs `ID Depth` 4 to 7 and ends with `Depth 7`, and `depth 8` and
  `depth 9` both end at 9 (`searchID` and `genFSearchMoves` in
  `search/search.cpp`, unchanged from upstream). The `Depth` in its logs
  is the last iteration plus the fraction of its root moves finished,
  so `12.0233+` is 2% of the way through iteration 13.
- **A `stop` right after `go`** (within a few ms, before its search thread
  starts) gets no `bestmove`: the search reports a null move, which Sharp
  logs as `Error: Bot tried to make illegal move:` before waiting for
  commands again. `Profile::ends_search_without_move` recognizes it:
  analysis takes the search as over (fast arrow-key navigation hit it in
  the app), and a match player is sent `go` again and, 100 ms later,
  `stop` again (a "move now" right after `go`). Our fork answers such a
  `stop` with a move from a quick one-turn search instead (arimaasharp
  65e797e, after v2026.10.6), so only older builds need this.
- **`setposition`** wants exactly `[` + 64 squares + `]`. Up to v2026.10.10
  it ignored the side (with `s` it still searched for gold); our fork
  honors it since arimaasharp d9f8171 (2026-10-10), so a set position
  with silver to move needs a newer build.
- **Clock:** it keeps its own reserve (a default of 60 s showed in its log),
  so it needs `greserve`/`sreserve` as well as the time control.
- `threads` and `hash` work.
- For a setup it answers with a `bestmove` and no PV.
- Not looked into: at `2s/0` (no reserve) it moved in about 0.02 s at
  depth 3-4 instead of using its 2 s; at `3s/10s` it used 2.8 s.

## bot_OpFor

[OpFor](https://github.com/Janzert/OpFor), D (the D2 port builds with
LDC).

- **Standard `info` lines**, one field each (`depth`, `time`, `nodes`,
  `score`, `pv`), at each new depth and each new best move. Later PV turns
  start with a side letter (`… b ed7s w Ee6n`).
- **Scores** are centi-rabbits from the mover's side; proven wins are
  about ±32,650 (`WIN_SCORE` 64000 divided by 1.96).
- **With no time control and no depth limit** (the defaults), `go`
  searches until `stop`. It stops by itself on a proven win or a single
  legal move.
- **`stop`** takes about 0.05 s, or 0.1 s with 4 threads, since its
  search runs in 0.1 s slices (it was 0.2-0.3 s before the search
  threads' stop check went from 200 ms to 1 ms, and 0.5-1.2 s with 1 s
  slices).
- **`depth`** stops the search at that many steps (at least 4); 0 or
  less (or `infinite`) is no limit. A time control still applies, as in
  Sharp, so a fixed-depth search is one without a time control, which
  Howdah sends only to a timed side. Before OpFor e6c4d74 a depth turned
  the time control off, and before 615011e `0` searched to depth 4.
- `setposition` honors the side. On an immobilized position it answers
  with an empty `bestmove`; the app treats such positions as over anyway.

## Simple engines

- `aei-test-engine` (`crates/howdah-aei/src/bin`): random legal moves,
  with misbehaviour modes and `--until-stop` for the tests.
- pyrimaa's `simple_engine` and the other simple AEI engines: run as
  `python3 -m pyrimaa.simple_engine` with the AEI checkout as the working
  directory. Good for integration tests.

## Engine manifests (2026-10-06)

Howdah doesn't bundle engines. Each engine release publishes a manifest
(AEI's `ENGINE_MANIFEST.md`: downloads per platform with SHA-256 digests,
arguments, options), and Howdah installs from it. `howdah-aei`'s
`manifest` module reads and checks manifests, and the app's
`engine_install.rs` does the rest. Built: adding (URL or file),
suggesting, installing, updating and removing, and the manifest's
options as fields in the engine's settings, with buttons in the options
dialogs of a game's and of analysis's engine. Not yet: file and directory
pickers, and using a download-less manifest with a program the
user picks. The design:

- **Where manifests come from:** each engine's repo keeps an
  `engine.json` with everything but the release (version `dev`, no
  downloads): name, description, arguments and options, next to the code
  that reads those options. Its release workflow fills in the version and
  the downloads with their digests. Without downloads it's also the
  manifest for a developer's own build.
- **Depth:** a fixed search depth is AEI's optional `depth` option, so
  it's listed in each engine's manifest like any other option, with a
  description of how that engine treats it, and Howdah doesn't treat it
  specially. A depth-limited analysis search ends by itself and shows as
  finished.
- **Adding:** the Engines dialog adds a manifest from a URL or a file.
  Howdah keeps the manifest's contents and where it came from in its own
  config; the file isn't needed again. A short built-in list of known
  manifest URLs (Sharp's, OpFor's and Clew's, as GitHub
  `releases/latest/download/engine.json`) shows them in the dialog with a
  Download button from the first run.
- **Installing** (only when the user clicks): fetch this platform's file
  over https, check its digest, unpack a `zip` or `tar.gz` refusing
  entries that leave the directory, mark the program executable, and add
  it to the engine list with the manifest's arguments, working directory
  and options. Each version goes in its own directory under the app's
  data dir (`engines/<id>/<version>/`), so an update doesn't replace a
  running engine and can be undone.
- **Updating:** fetch the manifest again from its `update_url` (or the
  URL it was added from) when the user asks; offer the newer version,
  never install it unasked. An update is added as a new engine, with the
  earlier one's options, beside the earlier version (named with its
  version when the manifest's name is taken, which the user can change),
  and the dialog then offers to remove the earlier one. Reinstalling the
  same version updates its entry instead.
- **Deleting** an engine installed from a manifest also deletes its
  version's directory, unless another engine runs from it. The dialog
  asks for a second click, since a "latest release" manifest may not
  offer that version again.
- **Options:** the manifest's options give the Engines dialog names,
  types, bounds and descriptions (`check`, `spin`, `float`, `combo`,
  `string`, `file` and `path` with pickers, `button` for actions). The
  edit form shows a field for each (`lib/engineOptions.ts`): a checkbox,
  a number box with the bounds, a list of choices or a text box. A blank
  field keeps the engine's default, and only values that differ from the
  default are saved, so the options Howdah sets for a known engine (Sharp's
  `ignoretc` for analysis) stay unless the user changes them. Options the
  manifest doesn't list stay as `name = value` lines. The same fields set
  options for one game, from New game or during the game (the engine
  panel's Options): they go over the saved settings, and a change during
  the game reaches the engine before its next move, without restarting
  it. The analysis panel's Options does the same for analysis in that
  window (kept while the same engine is picked), and the search starts
  again with the change. `button` options are actions, not settings, so
  they aren't in the Engines dialog: the game's and the analysis options
  dialogs show them as buttons (`press_engine_button`, sent as
  `setoption name <name>` with no value). A press goes to the engine at
  once, even mid-search, since it's meant to make the engine do something
  then; the search isn't stopped. When AEI gains a way for an engine to
  list its options (a `protocol-version 2` engine answering an
  `options` request), the engine's own list wins and the manifest's
  descriptions fill in.
- **A manifest without downloads** (a developer's own build, or no file
  for this platform) gets no Download button: the user points Howdah at
  the program, and the manifest supplies its arguments and options.
- **Engines added by path** keep working as before, with no manifest.
- Engine-specific behaviour (`Profile`) stays in code, keyed by the
  engine's `id name`, not in manifests.

## Engine releases

Sharp ([arimaasharp](https://github.com/Janzert/arimaasharp)) and
[OpFor](https://github.com/Janzert/OpFor) each have a
`.github/workflows/release.yml`. A `v*` tag builds Linux (on Ubuntu
22.04), Windows and macOS arm64, smoke-tests each build over AEI (Sharp
also runs its self-tests), packages `<engine>/<program>` with the
LICENSE and README, writes `engine.json` with the digests, publishes the
release, and downloads the files back to check them. Run by hand
(`workflow_dispatch`), it publishes nothing.

- **Versions** are the release date, `vYYYY.M.D` without zero padding
  (`v2026.10.6`; a fourth number for a second release that day), echoing
  championship names such as bot_OpFor2010. Zero padding would break
  semver parsers, and PEP 440 normalizes it away.
- **Portability:** the Linux builds need glibc 2.34 or later (Ubuntu
  22.04, Debian 12, RHEL 9). Sharp links the C runtime statically on
  Windows and libstdc++ statically on Linux, so neither Windows build
  needs the VC++ runtime DLLs. There's no macOS x86_64 build: macOS 27 is
  Apple Silicon only.
- Sharp's workflow is packaging only, with no change to its source.
- [Clew](https://github.com/Janzert/arimaa-clew) releases the same way,
  with its nets in the archives and a `net` option that lists them. Its
  Linux build needs glibc 2.38 or later (Ubuntu 24.04, Debian 13), for
  ONNX Runtime, and its Windows archive carries the VC++ runtime DLLs.
