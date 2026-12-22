# Analysis mode: design

Status: the first version is built (2026-10-03): build steps 1 to 5. The
design was reviewed with Brian, and availability, setups and partial
turns were settled (see "Decided"). Where the build differs from the
sections below, "As built" says how. A rework (sources, viewing
without an engine, game and position modes, analysis files) is
drafted in "Rework"; its first four steps (sources; open apart from
running; modes; analysis files) are built (2026-12-03/04), the rest
isn't.

Analysis mode runs an engine on the position the board shows, without
playing. It restarts as you move around the game, and its best line can
be added to the game as a variation. It's item 5 of the suggested order
in `UI-SURVEY.md` (section 5 there has the ideas from other clients), and
it builds on the variation tree (`VARIATIONS.md`).

## Goals

- `l` (or a button) turns analysis on and off. While it's on, an engine
  searches the shown position until you move away, then starts on the new
  one. The panel's Options sets the engine's options for analysis in
  that window and has its button options (`docs/ENGINES.md`).
- The panel shows depth, eval and the principal variation (PV), with an
  eval bar beside the board and the PV's first turn drawn on the board.
- Hovering a PV turn previews the position after it; clicking it adds the
  PV up to that turn as a variation, and `space` plays the first turn.
- What the engine found at a node stays with the node, so coming back
  shows it at once while the search goes deeper.
- Sharp and OpFor work without the user knowing their options.
- The model allows several engines at once and whole-game analysis
  later, though the first version runs one engine on the shown position.

Not goals for the first version: threat mode, side-by-side engines,
whole-game analysis (since started, see "Whole-game analysis"), and
saving evals in records. Each gets a short section below so
the first version doesn't block it.

## What the engines give us

From `ENGINES.md`, as they bear on analysis:

- **Searching until `stop`:** OpFor does this when no time control and no
  depth are set (the defaults). Sharp has no `go infinite`;
  `setoption name ignoretc value true` makes a plain `go` search until
  `stop`. Both may still answer early: OpFor stops by itself on a found
  win or a single legal move. An early `bestmove` ends the search; it
  isn't an error.
- **Progress:** OpFor sends standard `info depth/time/nodes/score/pv` at
  each new depth and each new best move. Sharp sends only a summary at
  the end unless `verbose` is set (our build allows it), and then
  `log ID …`/`log FS …` lines with a PV, which `SearchLog` parses.
- **`stop` latency:** Sharp answers at once; OpFor in 0.2-0.3 s since
  its `SEARCH_SLICE` change.
- **Scores** are from the mover's side. OpFor's are centi-rabbits, with a
  win near ±32,650 (`WIN_SCORE` 64000 / 1.96). Sharp's are about 10 per
  centi-rabbit, with wins near ±1,000,000 (`SearchEval::Decided`).
- **Positions:** analysis sends `newgame` plus a `makemove` per move, as
  matches do, which gives the engine the history it needs for
  repetition (and older Sharp builds ignore the side in `setposition`).
  A game from a set position starts with `setposition` (`ENGINES.md`).

### Engine profiles

An analysis run needs options that a match doesn't (`ignoretc`,
`verbose`) and must read scores in the engine's own scale. Rather than
make users find these, the controller picks a **profile** from the
engine's `id name` after the handshake:

| Profile | Analysis options | Score |
|---|---|---|
| Sharp | `ignoretc true`, `verbose true` | log eval / 10; `Decided` is a win or loss |
| OpFor | none | `info score`; ≥ 32,000 is a win |
| Clew | `runner_up 1`, `keep_tree 1`, `max_memory 2000` | `info score` and `winrate`; `info proven`; `runnerup_lead` kept on the line; a kept tree's searches added up |
| Generic | none | `info score` as centi-rabbits; no win detection |

`EngineSpec` also gets an `options` list (name, value) sent after the
handshake for both play and analysis, for `threads`, `hash` and anything
a profile doesn't cover. A user option overrides a profile option of the
same name. The engines dialog edits the list as plain `name = value`
rows.

The profile is the one place engine quirks live; the Sharp-specific
`log_score` in `controller.rs` moves into it.

## What gets analysed

The **target** is the node the board shows (the session's cursor node),
given to the engine as `path(node)` in notation.

- **The in-progress turn is ignored for now.** AEI has no way to say
  "these steps are already taken": `setposition` with the mid-turn board
  would give the engine four fresh steps. So the engine keeps analysing
  the turn's start while you enter steps, and the panel says so ("12s,
  before your steps"). The PV arrows hide once you take a step, like the
  last-move trails. An AEI change to send a partial turn is planned (see
  "Later"); no current engine would handle it yet.
- **Setups are searched like any other move.** Silver's setup is a real
  search: the engine answers the setup gold chose. Gold's is less
  useful, but it isn't worth a special case either. The engine gets
  `newgame` (and gold's setup, at ply 1) and a plain `go`; its PV, if it
  sends one, is the setup's placements, and its `bestmove` usually ends
  the search at once (state `finished`). The board draws no arrows for a
  setup; the preview and "add as variation" work as for a turn.
- **A terminal node** (goal, elimination, immobilization) isn't searched;
  the panel shows the result instead. After a resignation or timeout the
  position is still analysed, which is what "analyse" in the game-end
  dialog wants.
- **Third repetitions** need nothing special: the engine has the history.

## When analysis is available

Analysis is available **whenever the user isn't a player in an online
game**:

- **Local games, matches included.** In human vs engine it's the user's
  own business. In bot vs bot the user may well want a different engine's
  view of the game being played. In a running match the analysis engine
  shares the CPU with the match engines, which weakens their play under a
  clock; the panel notes this while both run, and the `threads` option
  keeps it in check.
- **Spectated arimaa.com games** (use case 3). The gameroom already
  delays what spectators see, so that commentary on the live position
  can't help the players; analysis is no different.
- **Refused** while the user plays an arimaa.com game (use case 2), and
  turned off when such a game starts. After it ends, analysis is
  available again. Built: `Session::plays_online` (a match with a
  remote side and a human one, without a result) makes `set_analysis`
  refuse an engine, `start_match` turns analysis off for such a game,
  and `SessionView.analysisAllowed` disables the Analysis button.
  Leaving the game mid-play ("Leave game") ends the match while the
  game goes on at arimaa.com; analysis stays refused then until another
  game is loaded (decided with Brian, 2026-10-06). Howdah doesn't check
  the server for live games before allowing it. Postal games are no
  exception (decided 2026-10-06): analysis is off in them too, to start
  with; that can change if the community wants it.

In a match the target is still the shown node, so with the board
following the live position, analysis follows the game move by move.
The game-end dialog's **Analyse** button closes the dialog and turns
analysis on at the final position.

Analysis never plays a move in a match. Adding a PV (below) at the live
node on the user's turn adds a plan, not the live move; to play it, the
user enters it on the board.

## Controller

Analysis runs in the existing coordinator task (`controller.rs`), next to
the match engines, with its own engine actor.

- **The actor is shared with matches.** `run_actor` already keeps an
  engine's move list in sync incrementally (`prepare`: `newgame` when the
  new list isn't an extension of the old one, then the missing
  `makemove`s). An analysis `Think` is the same command with no time
  control and no clock. Two changes:
  - the actor sends the profile's and the user's options once, after
    the handshake; and
  - a `Think` that arrives while the engine is searching first sends
    `stop` and waits for its `bestmove` (10 s, then the engine is treated
    as failed), so `makemove`/`newgame` never land mid-search. A match
    never does this, so play is unchanged.
- **The session says what to analyse:** `Session::analysis_target()`
  returns the generation, the node, its ply and `path(node)` in notation,
  or `None` (analysis off, or a terminal node). The coordinator compares
  it with the running request on every poke, as `sync` already does for
  `engine_turn`.
- **Analysis has its own actor**, separate from the match engines', even
  when it runs the same program: a second process with its own options
  and no clock.
- **Fast navigation coalesces.** Holding `→` pokes once per move. The
  coordinator only keeps the latest target: while a stop is in flight,
  newer targets replace the waiting one, and only the last is sent. No
  timer-based debounce is needed, since a search that's restarted at once
  costs little.
- **Staleness** uses the existing request ids: output from an old
  request is dropped, so a slow `stop` can't paint the previous
  position's PV on the new one.
- **Turning analysis off** quits the engine process. Keeping it alive
  between uses would save the start-up (Sharp's is quick, OpFor's under a
  second), but an idle engine holding its hash table isn't worth it.
  Revisit if starting feels slow.
- **Failure** (crash, garbage, a hang on `stop`) turns analysis off and
  shows why in the panel. Nothing in the game changes.

## Results

Engine output is turned into one **`AnalysisLine`** per update:

```rust
pub struct AnalysisLine {
    pub node: NodeId,              // the target it belongs to
    pub depth: Option<String>,     // as the engine writes it, e.g. "12+"
    pub score: Option<Score>,      // from gold's side
    pub pv: Vec<PvTurn>,           // validated, from `node`
    pub nodes: Option<u64>,
    pub time: Option<Duration>,
}

pub enum Score {
    CentiRabbits(i32),
    Win,  // gold wins
    Loss, // silver wins
}
```

- **Gold's side, everywhere.** Engines report from the mover's side; the
  controller flips silver-to-move scores. The eval bar, the panel and a
  `%eval` the Record dialog can export (`VARIATIONS.md`, from gold's side)
  then all agree. The match engine panel keeps showing each engine's own
  view, which reads naturally there.
- **The PV is validated** turn by turn from the target position with
  `TurnBuilder` (through `Game::play_notation` on a copy), so arrows,
  previews and "add as variation" only ever see legal moves. Validation
  stops at the first turn that doesn't parse or isn't legal, or after a
  turn ending the game; the rest is dropped and logged once. Each
  `PvTurn` carries its label (`12s`), its notation (with capture tokens
  filled in) and its steps for drawing.
- **Results stay with nodes.** The session keeps the deepest
  `AnalysisLine` per node (`evals: HashMap<NodeId, AnalysisLine>`, dropped
  with the node on delete and cleared with a new game). Coming back to a
  node shows its stored line immediately, marked as stored, until the new
  search passes its depth. This is also what whole-game analysis will
  fill. It's in memory only for now. (Since adaptive runs, "deepest" is
  "from the most search": the longer time when both lines give one, else
  the greater depth; `more_search`.)

## Boundary

- **Commands:**
  - `set_analysis(on: bool)`: refused while the user plays an online
    game.
  - `add_line(from: NodeId, moves: Vec<String>)`: adds the moves as a
    line from `from` (reusing existing children, as `add_notation` does)
    and shows its last node. In a match it never plays the live move:
    lines added at the live node are plans. It isn't analysis-specific:
    pasting a line
    will use it too. Clicking a PV turn sends the PV's notation up to that
    turn, taken from the `AnalysisLine` the UI is showing, so a PV that
    changes between hover and click can't add something else.
  - `preview_line(from: NodeId, moves: Vec<String>) -> PositionView`: a
    query for the hover preview.
- **Events:** `analysis://update` carries the current `AnalysisView`
  (state, engine name, the target's label, the `AnalysisLine`, and any new
  log lines). Updates are a snapshot, not deltas, and the coordinator
  sends at most one every 100 ms per run, so a chatty engine can't flood
  the UI. `CLAUDE.md` suggests a Tauri `Channel` for streams like this;
  an event is used instead because the dev bridge already forwards
  events, and one analysis stream at 10 Hz is far from what events can
  carry. Revisit with several engines.
- **`SessionView`** gets `analysis: bool` (on or off) and, for the board,
  the stored line of the shown node if there is one, so the eval bar
  doesn't flash empty while navigating.
- **`AnalysisView.state`**: `starting`, `searching`, `finished` (the
  engine answered on its own, as it usually does for a setup), `idle` (a
  terminal node, with the result), `failed` (with the detail).

## UI

- **Panel.** The engine panel area shows an analysis section while
  analysis is on: engine name, depth, eval and nodes per second in the
  header; below it the PV as one clickable chip per turn (`12s ed7s
  ed6s …`); and the engine log folded under a disclosure. When it shows a
  stored line it says so ("stored, depth 14").
- **Eval bar** beside the board, on the side away from the move list:
  gold's share fills from gold's end, so it follows the board when it's
  flipped. Centi-rabbits map through a logistic, `1 / (1 + e^(-cr/k))`,
  with `k` to be tuned (300 puts a rabbit up at about 58%). A win fills it
  and shows `W`/`L` in place of the number. Until the shown position has
  an eval (no stored line, and the search hasn't reported yet, as when a
  live move comes in while a long sweep search finishes), the bar shows
  no fill, hatched, rather than an even game; the hidden fill waits at
  the nearest earlier move's eval (`earlierEval`), so the first eval
  grows from there.
- **PV arrows.** The first PV turn's steps are drawn the way last-move
  trails are (`lastMoveTrails`, dashed for pushes and pulls), in an
  engine color, over the last-move layer. They show while the board is at
  rest on the analysed node with no steps taken. lichess draws up to
  three moves; Arimaa turns are already up to four steps, so one turn is
  probably enough.
- **Interactive PV.**
  - Hovering a turn shows a small read-only board with the position after
    it (from `preview_line`), next to the panel. The main board doesn't
    change, so the mouse can sweep along the PV without animations.
  - Clicking a turn calls `add_line` with the PV up to that turn, and the
    board animates through the added moves as for a multi-ply jump.
  - `space` adds the first PV turn and shows it. While a match engine is
    thinking, `space` stays "move now" for that engine; at other times in
    a match it adds the turn as a plan, like a click.
- **Match panels.** In a match with engines, the analysis section sits
  below the match engines' sections and is labelled as analysis, with a
  note that it shares the CPU with them.
- **Keys.** `l` toggles analysis and `space` adds the best turn; both go
  into `lib/shortcuts.ts` (and so the help overlay). `x` (threat mode)
  waits.
- **Game-end dialog.** "Analyse" as described above.

## Later

These aren't in the first version, but the design above leaves room:

- **Partial turns over AEI.** A change to AEI will let a controller hand
  an engine the steps already taken in a turn, so analysis can follow
  them as they're entered. No current engine would handle it yet.
  - For context: the only "standard" Arimaa representation of a partial
    turn is the long position format, which can carry the move number,
    side and the steps played so far. It's specified that way, but
    probably no one implemented the partial-move part, and it isn't
    suited to AEI anyway.
  - The least disruptive change is a new AEI command that engines
    without support reject or ignore.
  - If the protocol version is bumped anyway, a flag on `makemove`
    marking the move as partial is cleaner. Engines would announce
    support through the version, and the controller would only send
    partial moves to engines that have it.
  - Until an engine supports it, analysis keeps searching the turn's
    start (as above). OpFor is the natural first engine to support it.
- **Threat mode (`x`):** analyse as if the side to move passed. That needs
  the position with the other side to move, which only `setposition` can
  give. It loses the history (so repetition isn't seen), and Sharp ignores
  the side, so it would need a change in our Sharp fork first.
  OpFor honors the side.
- **Several engines:** the controller keys runs by a slot id instead of
  holding one, `AnalysisView` carries the slot, and each slot gets a panel
  section and an arrow color. AEI has no multi-PV, so this is how lines are
  compared.
- **Whole-game analysis, next steps:** an adaptive run (see "Adaptive
  runs" under "Whole-game analysis"), and a run that uses a
  second engine so the shown position stays analysed. Caching by position
  hash (across transpositions and games) belongs with the game database.
- **A CPU budget:** stop after N seconds or at a depth (a setting), for
  laptops on battery.

## Whole-game analysis

The start of it, built 2026-10-31. **Analyse game** in the panel runs over
the main line, and `stop_sweep` ends it. It first gave each position a
set time; since 2026-11-14 it takes a time for the whole game
(`start_sweep(budget)`) and spends it adaptively (see "Adaptive runs").

- **One engine.** The run uses the analysis engine, so while it runs
  `analysis_target()` is the run's position (with its `time`), not the
  shown node. The board stays free, and showing a position with a stored
  line still shows that line. After the run, analysis goes back to the
  shown node.
- **Which positions.** `Session::start_sweep` takes the main line as it
  stands (up to the live node in a match), without terminal positions.
  Setups get their quick look, for an engine that scores them (Clew
  does; Sharp answers at once with no score, which settles them), but
  the moves from them aren't refined, since setups get no marks. Time
  already spent on a position counts, so a run started again goes on
  from there. Moves added later
  aren't in the run, except a game in progress's new moves; moves deleted
  drop out of it.
- **Keeping pace with a game in progress** (2026-12-01). A new move cuts
  the search under way short, so the new position gets its quick look
  at once; the cut search is credited with the time it had, as one
  search of that length (`Run::cut`, `sweep_cut`), never the sum of
  several tries. Until the game ends, the run plans only searches that
  fit in the time the next move is likely to take (`Run::set_pace`):
  the side to move's median over its last 5 timed moves
  (`Session::median_move_time`, from the moves' `%emt`; setups and
  untimed moves left out), else the last move's time
  (`Match::last_move_time`; moves caught up on all at once don't set
  it). The median is the mover's own (2026-12-05): the last move was
  the other player's, which in a game between a person and a quick bot
  was the wrong pace on nearly every turn. A game joined on arimaa.com
  has no times for the moves before it but the last (`lastmoveused`),
  so a side's pace starts with its first move seen. When none fits it searches the live position until the next
  move, so a long think deepens the position being thought about.
  Queued searches that no longer fit are dropped. Once the game is
  over the limit goes and the doublings carry on in full.
  Before, a doubling search ran out first: in a run until stopped that
  could be minutes, and a game still in its setups seemed stuck on them.
  Cutting alone was worse: the cut search came again in full after each
  move and, longer than the gaps, never finished (a game watched from
  the start stayed on 1g).
  A simulation (the run's code with a modelled engine, over 24
  arimaa.com games' recorded move times, blitz to 2-minute, evals as a
  random walk) compared it with the run before: the new move's quick
  look came at once (p90 0.5 s, against 8 to 27 s, with 5 to 43% of
  moves never getting one before the next) and the longest search a
  position got was as long or longer (median 4 to 22.5 s, against 1 to
  16 s). 12 to 17% of the time goes to searches cut short. A search can
  still be cut several times in a row when the moves' pace varies.
  (That simulation used the last move's time as the pace.)
- **A position's time** starts when the engine is up. When it's over the
  coordinator sends `stop` and waits for the `bestmove`, taking in what
  the engine says meanwhile, then stores the line and moves on. That
  output is often the only line a quick look gets: OpFor may not finish
  its first iteration in a quarter second midgame, and says where it got
  to only on `stop` (2026-11-20: moving on at once, without it, left 26
  of 41 positions with no line). An engine that doesn't answer within
  `STOP_TIMEOUT` (10 s) is left to the next `Think`, which fails as usual
  if it won't stop, so a lost `stop` can't hang the run. The time charged
  is up to the `stop`. A search ending by itself (a proven win) moves on
  at once.
- **Results** go in `evals`, as every search's do, so they show on return
  to a node. `MoveNodeView.eval` gives the move list its evals (after that
  move, from gold's side) and `EvalGraph.svelte` plots the main line's,
  by the eval bar's share. `SessionView.sweep` is the progress.
- **Evals are kept per engine** (`evals`, by engine id), since depths
  and evals don't compare across engines. What's shown is the analysis
  engine's (after analysis is turned off, the last one's), and going back
  to an engine brings its results back. Comparing engines can read the
  same store (Brian wants this eventually; see "Several engines").

### Marks

Moves that lose ground get `?!`, `?` or `??` in the move list
(`MoveNodeView.mark`), and moves that turn out better than the engine's
own choice `!?`, `!` or `!!` (2026-12-04, after botdesk's analysis page,
which marks both as lichess does). Other clients were checked first (2026-10-31):
lichess grades by the drop in winning chance and exports a glyph, a
comment and the engine's line as a variation; En Croissant's report adds
annotations and variations; Scid adds variations, optionally only on
blunders; KaTrain marks moves and adds a line only when asked. Here:

- **Derived, then added on request.** Marks come from the stored evals
  (`Session::judge_move`) and aren't part of the game, so a better engine
  or a longer run just replaces them. **Add N marks** (`annotate_game`)
  writes the main line's into the game as glyphs, plus each engine line
  (up to 8 turns) as a variation, folded if it's longer than one turn,
  with an intro naming the engine and its eval. The main line doesn't
  change. A move with a move glyph already is left as it is, so a user's
  own judgment wins.
- **Previewed before they're added** (2026-11-15). Each marked move shows
  the engine's line (`MoveMark.line`, up to 8 turns, with the eval before
  the move) dimmed on one line under it, as soon as the mark exists, not
  only after a run. Clicking one of its moves adds the line up to there
  (`add_line`), and a move whose line the game already has shows none.
- **The line from before the shown move** (`SessionView.priorAnalysis`,
  2026-11-15): the analysis panel shows, on one line, what the engine
  would have played instead of the shown move, from the stored line of
  the position before it, or that it was the engine's choice too, or
  that the position wasn't searched. It needs no second search: the
  board's own search goes on as before. Arimaa engines rarely agree with
  the move played (Sharp in a 3-minute run over game 671901 between two
  strong humans: 10 of 74 moves), so this is wanted for most moves, not
  only marked ones.
- **Thresholds** are changes in the eval bar's share, from the mover's
  side (`sweep::DROP_THRESHOLDS`, `GAIN_THRESHOLDS`): 0.05, 0.10 and 0.15
  each way, lichess's and botdesk's (2026-12-04, from the survey below;
  0.10, 0.15 and 0.25 before). The bar's curve means the same drop in
  rabbits counts for less when far ahead.
- **Praise** compares the eval after the move with the engine's eval of
  its own choice: a move that beat it found something the search missed.
  Such a mark gets no preview line and `annotate_game` adds only its
  glyph, since the engine's line is the worse one there.
- **Measured noise** (2026-12-04). The engine's own choices show how far
  an eval moves between two searches with no mistake in between. Clew
  over 11 games at 30 minutes a game (botdesk's runs): its own choices
  moved by 0.031 at the 90th percentile and 0.042 at the 95th, and 7 of
  257 by 0.05 or more. Sharp at 1 s a position over four of those games:
  0.081 and 0.092, 5 of 40 by 0.05 or more. OpFor at 1 s: 0.12 and 0.16,
  14 of 42, partly from proven wins and losses it reports at 1 s and
  drops a move later. So lichess's thresholds suit Clew, but mark noise
  as `?!` for Sharp and OpFor at a second a position; since both are
  weaker than strong humans, with blind spots of their own, the
  thresholds are set for Clew. Real gains are rare: other moves beat the engine's choice by
  0.10 or more 2 times in 509 for Clew, 1 in 207 for Sharp and 2 in 209
  for OpFor.
- **Where the marks land** (2026-12-04): games 672433 and 672348, each
  with three Clew analyses (15, 30 and 45 minutes a game) and Sharp and
  OpFor at 1 s and 10 s a position, all marked at 0.10, 0.15 and 0.25.
  Clew's runs agree: 6 moves are marked by two of the three, and its
  45- and 15-minute runs share 6 of their 7 and 8 marks. Sharp agrees
  with itself (8 of its 9 marks at 1 s come back at 10 s, which marks 12)
  but not with Clew (2 of those 6). OpFor agrees with neither (10 of its
  19 marks at 1 s come back at 10 s, which marks 14; 3 of Clew's 6).
  Longer searches don't make Sharp's marks fewer. Most of Sharp's extra
  marks come from the side to move: around 672433's move 38 its gold
  share at 10 s is 0.82, 0.69, 0.83, 0.71 from one position to the next,
  so each move from either side drops by about 0.13 and gets `?!`.
  Clew's evals there don't swing (0.64, 0.61, 0.64, 0.65). On average
  the engine's own choices lose 0.012 (Sharp) and 0.021 (OpFor) of the
  share, against 0.00 for Clew, but in such stretches it's ten times
  that. Comparing a move with the engine's choice after both (same side
  to move) would cancel the swing, at a search more for each move that
  isn't the engine's choice. Praise is fragile too: 672433's 41g gets
  `!!` from Clew's 30-minute run and OpFor at 1 s, while Clew's other
  two runs, Sharp and OpFor at 10 s all pick 41g themselves.
- **Survey of Clew's marks by search size** (2026-12-04): Clew with
  net r025 over 13 games (1380 positions), each
  position searched to 16k, 64k, 256k and 1M playouts, judged against
  the 1M search. The noise (the engine's own choices) stays about the
  same from 16k on: 0.035 at the 95th percentile, and 5 to 11 of about
  250 by 0.05 or more. Lichess's thresholds mark 27% of the 1340 moves
  (`?!` 170, `?` 76, `??` 108, praise 9); 0.10, 0.15 and 0.25 mark 14%.
  Both are as stable: at 256k about a tenth of the marks are extra and
  a twelfth missed against 1M, at 16k about a quarter either way. So the
  search's size matters far more than the thresholds, which only choose
  how many marks there are. botdesk's rule against marks in a decided
  game (both sides of the move at 0.97 or beyond) can't fire at these
  thresholds, so Howdah has none. Big gaps to Clew's runner-up (0.10 or
  more, a move reaching another position) are mostly recaptures.
- **The engine's own choice is never marked**, since then the eval only
  changed its mind between searches. Turns are compared by their steps in
  any order.
- **Limits.** Evals from short visits count like a run's, a mark needs the
  evals on both sides of the move, and setups aren't judged.

### Adaptive runs

Status: the first version is built (2026-11-14; "As built" below). It
replaced the fixed time a position with a quick pass over the game and
then more search where it's most likely to change the graph or the marks.

**What other clients do** (checked 2026-11-14). Most give every position
the same budget: lichess and chess.com a fixed one, so neighbouring
evals compare; Fritz's Blunder Check and Full Analysis a time a move
(its help calls it a "minimum time") and a mistake threshold, skipping
positions it already knows; En Croissant and Scid a depth or time a
move. Go clients split the run in two. KaTrain uses a small budget
(`fast_visits` 25) for quick looks and `max_visits` 500 otherwise, and
leaves going deeper to the user: one position, "equalize visits" over the
candidates, or a deeper run over the whole game (F2). LizzieYzy's Flash
Analyze runs every position at once through KataGo's analysis engine
for a quick graph. GNU Backgammon is the one that adapts by itself: its
move filters search more deeply only the moves close to the best, and
(by a 2003 list post, not confirmed as current) it forces full depth
when the move played is doubtful, so every error is judged at the same
level. That last point matters here too: a mark compares two evals.

**Two phases.**

1. **A quick pass** over the main line, forward, at a short time or a
   small depth: a rough graph and provisional marks within seconds.
2. **Refinement** from a priority queue. Each visit to a position doubles
   its time over its last one. The run ends when a total budget is spent
   or nothing is left worth searching.

The user picks the total ("about 5 minutes"), not seconds a position.
A longer budget on a game already analysed just goes on refining.

**Priority.** Each position gets a score from these signals, roughly in
order of value; the weights are first guesses, to tune as below.

- **Self-consistency.** If the move played was the engine's own first PV
  turn, the next position's eval should be about this one's. A gap means
  one of the two searches was shallow. It costs nothing: the data is in
  `evals`.
- **Spikes.** A position whose eval is far from both neighbours', on the
  same side, usually hides a tactic one search missed.
- **A mark that could change.** A move whose drop or gain is near one
  of the marks' thresholds could gain or lose a mark with more search. A
  move far from every threshold, or one matching the PV's first turn
  (which is never marked), is settled as far as marks go.
- **Unsettled search.** The best turn changed in the last iteration or
  two, or the score moved a lot between depths. OpFor's `info` lines at
  each depth and Sharp's `log ID` lines give this, so the stored line
  needs a little of the search's history (the last two iterations' score
  and first turn), not only the deepest result.
- **How close the game is.** Weighted by the eval bar's share: an even
  position counts most, +8 little, and a proven result needs no more
  search. The marks already work on the share, so this fits them.

**Moves are refined in pairs.** When a move is in question, the
positions before and after it are both searched to about the same time,
so a mark never compares a deep eval with a shallow one. When a visit
moves an eval a lot, both its neighbours go back in the queue.

**Order, and the engines' tables.** Both engines start cold after
`newgame`: OpFor marks its tables stale and clears them at the next `go`
(`new_game`, `clear_stale_tables`), and Sharp makes a new `AsyncBot`.
The actor sends `newgame` whenever a position's moves don't extend the
last ones, so a run that goes backward or jumps around starts every
search cold. Going forward only sends `makemove`s and keeps the tables.
So the quick pass goes forward, and refinement takes its positions in
batches, the best few at a time, each batch in game order.

**UI.**

- The graph and the move list update as positions are refined.
- Marks show as provisional until the positions on both sides of the
  move are settled.
- Clicking a move or a point of the graph moves that position to the
  front of the queue.
- Progress reads as the phase and what's left ("quick pass 40/88",
  "refining, 3:10 left"), not one count.

**Measuring.** Take a set of games and analyse each deeply as the
reference. Run the adaptive run and the current sweep at the same total
time and compare them with it: marks right and wrong, and how far the
evals are. The weights and the quick pass's time are tuned the same way.

**MCTS engines.** The plan carries over to network engines that search
by MCTS (Clew, and others like it), with two signals read differently.

- **What fits as is.** Clew's `info score` is its win chance put through
  the eval bar's own curve (300 ln(p / (1 − p))), so the bar's share is
  its win rate, and the marks' thresholds and the closeness weighting mean
  the same for it. Its `info proven win` is a decided result.
- **Order matters more.** Clew keeps its tree across `makemove`
  (nodes are found by position) and, without `keep_tree` (below),
  drops it on `newgame`, as the others drop their tables. But what carries over is the search itself:
  after the turn the engine expected, the next position already has
  most of the visits under it. So the forward quick pass and the batches
  in game order count for more here.
- **Doubling suits it.** Strength grows smoothly with visits, where
  alpha-beta gains a ply at a time.
- **Kept trees** (2026-12-03). With `keep_tree` on (which
  `Profile::Clew` sends for analysis, with `max_memory` 2000 MB as a cap;
  a user's option of the same name wins), Clew keeps its tree across
  `newgame` and `setposition`, by the moves' history, so a position
  searched again goes on from its last search, and later positions
  start with what earlier ones found under them. Its `info nodes` and
  `info time` then count only the new search, while `runnerup_lead`
  counts the root's playouts in all. The coordinator adds what the same
  process already searched of the line (`Analysis.kept`, by start and
  moves; forgotten when the engine restarts or stops keeping its tree,
  `Profile::keeps_tree`), so a line's `nodes` and `timeMs` are totals:
  a returning search's line is kept over the earlier one, and
  `choice_open` compares like with like. A run's timed search asks for
  a position's time in all, and the engine searches only what that adds
  (`set_stop_time`, at least `MIN_KEPT_SEARCH`; a search capped at a
  game's pace runs its whole time on top); `Run::done` and
  `Run::cut` charge the time run and count the total as searched. Checked
  against Clew c652361: a 0.3 s repeat of a 1.5 s search reported
  4,482 playouts and 0.301 s, with the runner-up's visits grown past
  the first search's. Without kept trees, each doubling searched the
  position again from nothing, which botdesk measured as about half of
  a run's playouts.
- **Unsettled search, read another way.** MCTS has no iterations: Clew's
  `info depth` is its playouts' average depth in steps and `seldepth`
  the deepest, as Lc0 reports them, and both creep up smoothly, so a
  score change between depths says little. Its signs are the best turn's share of the root's
  visits and its lead in value over the second, the value drifting across
  reports, and the most visited turn not being the best valued. Clew
  now reports its runner-up turn while analysing (with `runner_up` on,
  which `Profile::Clew` sends): the turn, how many playouts the best
  leads it by (`runnerup_lead`), both turns' visits and its win
  chance. The run reads the lead (see "As built").
- **Errors look different.** Its evals are smoother than alpha-beta's,
  with fewer horizon effects; its misses are the value head's blind spots,
  often slow tactics and goal threats. Self-consistency still catches
  them, and stays the best single signal.
- **A cheaper quick pass.** A single visit is the value head's eval, and
  a few dozen are a fraction of a second, so the quick pass can be much
  smaller than an alpha-beta engine's.
- **Surprise.** A move played that the policy gave little weight to is
  worth a look even when the evals agree. AEI can't carry the policy's
  prior for a given move; the engine could log the root's priors, or
  Howdah could use the move's share of the visits at the position before.
- **Batching.** Flash Analyze is fast because KataGo's analysis engine
  evaluates many positions in one GPU batch. AEI is one position at a
  time per process, so the most here is two processes splitting the
  quick pass. Batching across positions would need an AEI extension, not
  worth it yet.

The budget stays a time, which every engine understands. A count per
engine family (visits for MCTS, a depth for the others) could come later,
for comparison runs that need to be repeatable.

**Later.** A second engine process (within the 8-thread limit) could do
the quick pass while the first refines, like Flash Analyze.

**A game in progress** (decided 2026-11-14). A run started on a match
without a result (a watched arimaa.com game or a local match; analysis
is refused while the user plays) follows it:

- It covers the main line up to the live node, and grows with it: each
  new position gets its quick look first, and is in the pairs and
  priorities after that. Plans after the live node aren't the game.
- The budget picked covers the positions there at the start; each new
  one adds an allowance of four quick passes' time, derived rather than
  a setting, which pays for its quick look and the refinement it sets off.
  (Replaced 2026-12-04: the budget waits for the game's end; see the
  rework's step 3.)
- When nothing is queued it searches the live position until the next
  move (stored like any search), and it doesn't end while the game goes
  on. Once the game has a result it spends what's left and ends.
- While a match engine thinks, it searches only the live position, so it
  takes as little as it can from a player on a clock; refinement waits
  for the gaps between moves. In fast engine matches it falls behind.
- A takeback on the server drops the positions no longer on the line.

**Decided** (2026-11-14):

- The budget is a time, the same for every engine; the quick pass gets a
  tenth of it spread over the positions, between 0.25 s and 5 s each.
- The shown position gets no priority; the board shows its stored line as
  before. A click on the eval graph moves that move to the front instead.
- Provisional marks show lighter, with "provisional" in their tooltip;
  **Add N marks** still works and its tooltip says how many are provisional.
- Left for later: the "unsettled search" signal (it needs each search's
  iterations kept, and an output line from Clew), the policy-surprise
  signal, a second engine process, and the measuring harness.

**Until stopped** (added 2026-11-14, decided with Brian). The panel's
time menu starts with "Until stopped" (`start_sweep(None)`), the default;
the budgets follow it:

- The quick pass gets a fixed 0.5 s a position (`UNTIL_STOPPED_QUICK`),
  since there's no budget to take a tenth of.
- Refinement goes on as usual. When every move is settled it doesn't end:
  it deepens every position a level at a time, the least searched first,
  and among those the ones nearest to mattering. The progress line says
  "Settled, deepening" then, so the user can tell more time now changes
  little. It ends only if no position is left to search (all proven).
- Progress counts up ("Refining, 12:30 so far") instead of down. Visits
  keep doubling, so a single search can run for minutes; Stop is
  immediate.
- In a game in progress it follows the moves as a budgeted run does,
  without allowances, and doesn't end when the game does.

**How good half a second is** (measured 2026-11-14): 25 positions of a
53-move rated game between two 2200+ players, every fourth ply, each
searched for 12 s from a fresh `newgame`, with the eval and first PV turn
recorded at each report. Against the end of that search, in the eval
bar's share. Each cell is mean / p90 error, positions off by more than
0.10, and how many of the 25 had the same best turn as at 12 s:

| Time | Sharp (2 threads) | OpFor (1 thread) | Clew (8 threads) |
|---|---|---|---|
| 0.25 s | 0.031 / 0.054, 2, 6 | 0.043 / 0.094, 1, 6 | 0.025 / 0.048, 0, 8 |
| 0.5 s | 0.019 / 0.032, 0, 11 | 0.047 / 0.100, 4, 6 | 0.025 / 0.048, 0, 8 |
| 1 s | 0.009 / 0.020, 0, 13 | 0.055 / 0.109, 6, 8 | 0.021 / 0.054, 0, 9 |
| 2 s | 0.007 / 0.017, 0, 18 | 0.031 / 0.072, 1, 12 | 0.014 / 0.024, 0, 13 |
| 4 s | 0.005 / 0.011, 0, 19 | 0.013 / 0.036, 0, 15 | 0.006 / 0.008, 0, 19 |

Sharp is close to its 12 s eval from half a second on. OpFor isn't
settled until about 4 s, and its error doesn't fall steadily (iterations
swing by depth parity), so at 0.5 s an OpFor quick pass marks more moves
that refinement then has to clear. Clew reports at 0.1 s and then every
half second, so its 0.25 s and 0.5 s rows are its 0.1 s eval: already as
good as Sharp's at a quarter second, never off by 0.10, and falling
steadily; its choice of turn settles later than its eval. The reference is
the same search, which flatters the long times; a real quick pass has
warm tables (or, for Clew, its tree) from the position before, so it does
a little better than these fresh searches. A per-profile quick time
(OpFor longer) is the obvious refinement if OpFor's quick passes prove
wasteful.

On the same game, an until-stopped run with Clew settled every move after
149 s of search (a 58 s quick pass and about 90 s of refinement), with
five marks, none provisional. A two-minute run with Sharp still had ten
of its eleven marks provisional.

**As built** (`sweep.rs` holds the scheduling, pure and unit-tested; the
session gives it the main line as `Entry`s from `sweep_entries`):

- **Priorities** come from the stored evals only: self-consistency (the
  engine's own choice played), the drop's nearness to a threshold or how
  far a move beat the engine's choice (otherwise; times how open that
  choice still was, for an engine that says: Clew's `runnerup_lead`,
  how many playouts its turn led the next best by, over its playouts,
  `choice_open`; a search that had all but settled won't find the move
  played by doubling), and spikes, each
  weighted by closeness, 4p(1 − p) of the share, the higher of the two
  positions'. A position's priority is divided by 1 + log2 of its search
  time over the quick pass's, so long-searched positions count for less.
  Below 0.02 a move is settled. A position whose search left no eval
  counts 1 (as much as an even game's biggest gap), since neither move
  beside it can be judged, until it has had eight quick passes' time
  (`UNEVALUATED_QUICKS`; an engine may never give one there).
- **Batches** are the best four the remaining budget pays for, each at
  double its time so far (at least the quick pass's), in game order with
  a focused pair first. A pair is refined less-searched side first. When
  no doubling fits, the last of the budget goes to the best position if
  it buys at least a quick pass more than it had.
- **The search under way is kept** until its time is up (`Run.current`):
  its own stored line grows as it goes, which must not count as its
  quick look and move the run on early. A search the engine ends by
  itself (a proven result) settles that position for the run.
- **Time is charged** as taken (`sweep_done`'s `elapsed`), from when the
  engine was given the position.
- **Provisional** is `sweep::unsettled` on the move's pair: the run's own
  view while one is going, otherwise the stored times against a one-second
  quick pass.
- **The panel** picks the time in minutes (1, 2, 5, 10, 30; 5 by
  default) and shows "Quick pass 40/88" with a bar, then "Refining, 3:10
  left" or "Following the game, 1:20 left" (`SweepView`, `sweepText`).
- **Checked** in the browser pane with Sharp on a 53-move rated game
  between two 2200+ players (104 positions, two minutes): a quick pass
  of 26 s, then refinement to the end of the budget, ten of eleven marks
  still provisional at that length; a graph click had its pair searched
  right after the search under way. Live mode was checked with a human
  against OpFor in the bridge: new positions joined with their allowance,
  and the run searched the live position while OpFor thought.

## Rework: sources, viewing, modes (draft, 2026-12-03)

A second pass over analysis mode, drafted for review. Nothing here is
built yet. Brian's starting points (2026-12-03):

- A game's analysis can come from several engines, and the design
  keeps room for several running at once, though that comes later.
- Analysis can be imported and exported as a whole, computed
  elsewhere: a game analysed by an outside batch run, say.
- Analysis can be viewed without an engine running, or even
  installed, and stopping the engine leaves what it found on screen.
- Opening analysis starts a whole-game run with the time last used;
  analysing the shown position is a mode to switch to.
- The source shown is the one used last. Later the eval graph gets a
  mode that shows several engines at once.
- Opening analysis on a game already analysed shows what's stored,
  with a way to start the engine again.

### Where the first version stands in the way

- **Lines are kept by the engine list's id, not by who found them.**
  `Session.evals` is keyed by engine id, while the database keeps lines
  by author (`id name` and `id version`). A stored line only comes back
  through an engine on this computer whose author is known
  (`engine_authors`, `local_engines`), so lines from an engine that
  isn't installed, from another computer or from an import never show.
- **Open and running are one state.** `SessionView.analysisEngine` is
  both "the panel is open" and "an engine is running": the panel, the
  eval bar and the eval graph show only while it's set (or just after a
  failure), so stopping the engine hides everything it found.
  `evals_engine` already outlives the engine, but nothing shows it.
- **One engine.** `Session.analysis` holds one engine and
  `analysis_target()` gives one target; the run over the game belongs
  to it.

### Sources

A **source** is who found a line: the author the database already keys
lines by. Everything the session keeps, looks up, shows and exports is
by source; an engine in the list is one way to make lines for a source.

- `Session.evals` becomes `HashMap<Source, HashMap<NodeId, AnalysisLine>>`.
  A running engine's lines go under its author, known once it has
  started (`ActorEvent::Started`), as now. Lines that arrive before
  that wait, as unsaved ones do now.
- **Lookups bring every source.** The saver's lookups (`take_eval_lookups`,
  `merge_stored_eval`) return each author's line for a position, not
  only those of engines on this computer. `local_engines` still maps an
  engine id to its author, so the panel can offer to run an installed
  engine for a source, and show its lines before it starts.
- **The author is the whole source.** Nothing else (options such as
  `threads` or `hash`) splits a source. Clew's strength is mostly in
  its net, so Clew names the net in its `id version` (decided,
  2026-12-03), rather than Howdah adding it. Existing lines keep their
  authors. An engine with an option that changes what it is (its net,
  say) sends its `id version` again after the `setoption`, before its
  next `readyok` (AEI's `id`): Howdah goes by the last one it was sent,
  so each net is a source of its own, also when the option changes
  during analysis (`ActorEvent::Renamed`).
- **The shown source** (`evals_engine` now, renamed `shown_source`) is
  the one the eval bar, graph, move list evals, marks and the panel show.
  It's the source used last, kept as a setting (`analysisSource`, an
  author) across games and windows. Running an engine shows its source;
  picking a source in the panel shows it without starting anything.
  When the game has no lines from it, the last-used installed engine's
  source is shown instead (`analysisEngine`, as `l` picks now), which a
  game run then fills; the setting doesn't change. The picker lists the
  sources the game does have.
- Turning a line into `%eval` for a record, judging moves (`judge_move`)
  and the run's priorities read the shown source, as they read the
  analysis engine's lines now.

**As built** (step 1, 2026-12-03):

- `Session.evals` and `evals_unsaved` are keyed by author. The
  controller still passes the engine id (`store_analysis`,
  `stored_analysis`), which `source_of` turns into its author. Until
  that's known, lines go under `UNNAMED` and the id; `set_engine_author`
  moves them to the author, and they're saved from then on. They never
  reach the database or the view's `shownSource` under that name.
- `Library::get_evals` reads every author (`position_data_by_all`).
  The saver also gives the session the authors `local_engines`
  remembers (`know_engine_authors`), so the engine used last shows its
  lines before it runs in this session.
- `shown_source` picks, in order: the running engine's source; the
  chosen source (`preferred_source`) if the game has lines from it;
  else the last-used engine's source (`preferred_engine`, once its
  author is known), with lines or not, so opening analysis runs it.
  With neither, nothing shows until a source is picked. (Step 1 first
  fell back to the source with the most lines; step 2 dropped that, as
  it opened on a source whose engine might not be installed instead
  of starting the user's engine.)
- The frontend keeps both choices as settings. `analysisSource`
  follows the running engine's `shownSource`. Each board sends both
  with `set_analysis_source`, the engine as `analysisEngine` resolves
  it to an installed one. Both are kept across games in the session.

### Open, running, stopped

Analysis on a board is **closed** or **open**, and while it's open an
engine is **running** or not.

- `l` and the Analysis button open and close it. Open shows the panel,
  eval bar, graph and move list evals for the shown source, with or
  without an engine. Closing stops the engine and hides them all.
- **Stop** stops the engine (it quits, as turning analysis off does
  now) and leaves everything open. **Start** runs it again, in the
  panel's mode. A failure leaves it open, with the reason in the panel.
- **The panel's picker lists sources:** those with lines in this game,
  then the installed engines without any. A source with an installed
  engine can be started; one without says so ("stored; engine not
  installed") and its Start offers the installed engines instead,
  which starts a new source.
- **Opening** in game mode (below) starts a run unless there's nothing
  to run: no engine installed for the shown source, or a run of the
  last budget finding nothing to do (`start_sweep` already counts time
  spent on each position, from stored lines too, and reports a game as
  settled). Then it opens on what's stored. In position mode it starts
  the engine when one is installed.
- **Refused while the user plays online**, as now: it can't open, and
  nothing stored shows (`analysis_allowed`).
- **Across new games** it stays open, as analysis stays on now. A
  running engine in position mode goes on to the new game's shown
  position; a game run ends with its game, and the new game opens as
  above.
- `SessionView` gets `analysis: AnalysisState` (`closed`, or `open`
  with the shown source, the mode, and the running engine if any) in
  place of `analysisEngine`.

**As built** (step 2, 2026-12-03):

- `Session.analysis_open`, kept across games, is the open state.
  `SessionView.analysisOpen` is it while analysis is allowed. The
  running engine stays `analysisEngine`, and the shown source stays
  `shownSource`. The `AnalysisState` field above wasn't needed, and
  the mode comes with step 3.
- `set_analysis_open` opens with nothing running, or closes (stopping
  the engine). `set_analysis(Some)` runs an engine and opens.
  `set_analysis(None)` is now Stop, which leaves it open, and a failure
  does the same.
- `analysisSources`: the sources with lines in the game, most lines
  first, each with the engine ids known to write as it (from
  `engine_authors`). The frontend lists them, then the installed
  engines without lines (`enginesWithoutLines`). Picking a source shows
  it (`analysisSource`) and stops an engine that writes as another.
  Picking an engine runs it.
- Start runs `engineForSource`: the installed engine of the shown
  source, preferring the one used last. With none installed, the
  status says so and Start becomes a menu of the installed engines.
  Opening (`l`, the Analysis button, a game's end, an analysis board)
  starts that engine. With none, it opens on what's stored, if the
  game has anything.
- Analyse game shows only while an engine runs (game mode, step 3,
  changes that). Its Stop is "Stop game", next to the engine's Stop.

### Modes

- **Game** (the default): a run over the main line, as **Analyse game**
  does now, with the budget last used (a setting, `analysisBudget`:
  minutes, or until stopped; the panel's minutes menu forgets it now).
  In a game in progress it follows the new moves (`sweep_live`), as
  now. A graph click asks for a move next (`focus_sweep`).
- **Position**: the first version's analysis, the shown position
  searched until the board moves on.
- A two-way switch in the panel's header changes mode. While an engine
  runs, switching moves it to the other mode at once; while stopped it
  only changes what Start does.
- **When a game run ends** (budget spent or settled) the engine stops,
  and the mode stays game (decided, 2026-12-03). The first version went
  back to the shown position instead.

**As built** (step 3, 2026-12-03):

- `Session.analysis_mode` (`AnalysisMode`: `game` or `position`) and
  `analysis_budget` are kept across games. The frontend keeps them as
  settings (`analysisMode`, game by default; `analysisMinutes`, 5 by
  default, 0 until stopped), and each board sends them once as it
  starts (`set_analysis_mode`). After that the panel changes them, so a
  choice in one window doesn't switch an engine running in another.
- The switch is one menu, next to Start: "Game, 1 min" … "Game, no
  limit", then "Position". It replaces Analyse game, its minutes menu
  and Stop game. A new time applies from the next run.
- In game mode, running an engine (`set_analysis`), switching to game
  while one runs, and a new game while one runs each start a run
  (`begin_game_run`). With nothing to do in the budget the engine
  doesn't run: `SessionView.runEnd` is `settled`. A run that ends
  (`refresh_sweep`) stops its engine, and `runEnd` is `done`. The
  panel's status says which until an engine starts again.
- The backend's `Session` starts in position mode, as the first
  version did, so its tests and the bridge's calls keep working; the
  frontend sets game mode on each board.
- `start_sweep` and `stop_sweep` stay as commands, though the panel no
  longer uses them.
- **A game with no moves** (an analysis board, a set position) has
  nothing to run over: an engine starting in game mode there turns the
  board to position mode instead (2026-12-04), unless the user just
  picked game mode in the menu. A game in progress is run over from its
  start, and the remembered setting doesn't change.
- **A game in progress** (decided with Brian, 2026-12-04): the time
  limit starts when the game ends. Until then the run has no budget, as a
  run until stopped: each new position gets a fixed quick look
  (`LIVE_QUICK`, 1 s), refinement goes on between moves within the pace,
  and settled moves are deepened. Time spent during the game is kept
  apart (`spent_live`); at the end the whole limit is left, and the
  progress line says "12:30 so far, 5:00 after the game" until then.
  The per-move allowance is gone. With every move settled when the game
  ends, the limit is still spent, deepening them all as a run until
  stopped does (`Run.after_live`, 2026-12-05): a game deepened all along
  otherwise had nothing left worth the limit, and the run stopped at the
  end. A run started on a finished game still stops at once when
  everything is settled.
- **Capped searches**: when no refinement fits the pace (the next
  doubling is longer than the side to move usually takes), the positions most worth
  it are searched for the pace instead, rather than the time going to
  the live position. Its time is added to what a kept tree holds
  (`Run::capped_search`, `AnalysisTarget.added`), unlike other searches'
  time in all: the position had been searched longer than the pace
  already, so asking for the pace in all ran only `MIN_KEPT_SEARCH`,
  and Clew switched positions every 100 ms or so until the next move
  (fixed 2026-12-05). One that a capped search added nothing to (an
  engine that doesn't keep its tree, searching no longer than before)
  gets no more at that pace. A capped search under way when the game
  ends finishes first.

### Import and export

The unit is **a game's analysis by one source**: the game, the source,
and a line per position. A run's details (the budget, the time spent,
the options) come with it when there was a run.

There are three ways out already, none of them quite this:

- **A game database export** (`Database::export`, evals by engine)
  carries lines with their provenance, but it's a SQLite file, mostly
  for whole collections, and holds nothing about a run.
- **A record with `%eval`/`%win`** loses the PV, depth and source.
- **An outside run's own file**, such as the page data of a batch
  analyser, is close in content but shaped for drawing a page.

Proposed: **an analysis file**, JSON, one game and one source:

```json
{
  "format": "howdah-analysis",
  "version": 1,
  "source": { "author": "Clew 1.0 r009-3207", "name": "Clew", "version": "1.0 r009-3207" },
  "game": "<the game as a record, tags included>",
  "run": { "budgetS": 1800, "elapsedS": 1800, "status": "done" },
  "lines": [
    { "ply": 12, "depth": "65536", "eval": { "cr": 58, "chance": 571 },
      "nodes": 65536, "pv": ["Ed4n Ed5n Hb3n Hb4n", "…"], "timeMs": 30000 }
  ]
}
```

- `lines` hold `StoredEval`'s fields, so a line reads and writes as the
  database's payload does, and each carries the engine's PV. There's
  one for each main line position the source searched (`ply`). Lines
  at positions in the game's own variations (side lines in the record)
  can come later, giving `path`, the moves from the start, in place of
  `ply`.
- The game is a record so any reader can replay it with its own record
  parser, and an import can match it as `import_records` does (`GameId`,
  then fingerprint and players).
- **Import**: the game is added if missing, and the lines go into
  `position_data` under the source's author, with an origin named for
  the file (or one per source, as `annotator_uuid` does for
  annotators), so Sources… can remove them again. A line replaces a
  stored one only when it's from more search.
- **Export**: from a board, the shown source's analysis of the game.
  Many games at once (a JSON Lines file, a game per line) can follow
  for the Games panel.
- **Producers outside Howdah** write the same file, keeping anything of
  their own (a page's boards, marks, a summary, a search log) under
  other keys, which an import ignores. Marks aren't imported: they
  follow from the lines, by the reader's own thresholds.
- **Chance-only evals.** An engine that reports only a winning chance
  needs a score to store: `Eval::CentiRabbits` has `chance` beside a
  required `value`. Either the producer writes the engine's score too
  (Clew sends both), or `Eval` gets a chance-only case. The first is
  simpler.

**As built** (step 4, 2026-12-04):

- `analysis_file.rs` reads and writes the file. `source` holds only
  `author` (other keys, such as a `name` and `version`, are ignored),
  and `run` is kept as written; Howdah reads only its `status` and
  `nextAt` (below, "Preliminary results") and writes none: a run's
  details aren't kept once it ends. A line's fields other
  than `ply` may be missing; `pv` is the turns in notation, checked when
  shown as the database's are.
- `ply` counts positions along the record's main line from its start
  (0: the first, before `1g` in a whole game). A line past the main
  line's end refuses the file.
- **Export**: the board's ⋯ menu has Export analysis… while analysis is
  open and the shown source has lines in the game
  (`Session::export_analysis`, `export_analysis`). The record is the
  whole game, variations and comments included, without evals. The
  app saves it through the Save dialog; the browser preview downloads it.
- **Import**: the game database's Import… takes `.json` files beside
  databases and records (`Library::import` tells them by a leading `{`).
  `Database::import_analysis` merges the game as a record import does
  and the lines under one origin per source. A line replaces a stored
  one only when it's from more search. Both the merge (`better`) and the
  app (`more_search`) now compare `nodes` first, then depth, then
  `timeMs` (decided with Brian, 2026-12-04): a source is one engine
  version, so its node counts compare across machines, where times
  don't. Runs over the game still count a position's search by its
  time, as that only decides what to search next.

- **From a chat link** (2026-12-04): a link in the chat room or its
  archive to a page with `analysis.json` beside it (botdesk's analyses)
  or to the file itself gets "Open analysis on a board" under it. The
  link still opens in the browser. Whether it's one is found by asking
  for the file's first KB (a range request; https only, and only for
  links ending in `/`, `/index.html` or `.json`), once a link per
  window. The button fetches the file, imports it into the game
  database as Import… would (keeping lines already there from the
  source), and opens the game on a board with analysis open on the
  file's source, which becomes the chosen one.
- **Preliminary results** (2026-12-06): a file from a link whose
  `run.status` is `running`, `quick` or `preliminary` comes from a run
  that goes on (botdesk publishes its first stage, then updates it), and
  `run.nextAt`, if given, says when the next copy is expected (unix
  seconds; botdesk writes it). Any other status, or none, is a finished
  run. Such a file is remembered (`analysis_link::LinkStore`,
  `analysis-links.json` beside the game database) with its game and
  source until a fetch finds its run finished. While a board shows that
  game's lines from that source, the analysis panel says they're
  preliminary and when newer ones are expected, with Check now
  (`AnalysisLinkNote`). The file is fetched again each time the game or
  source is shown and, while it's shown, when the next copy is due: a
  minute after `nextAt` for its publishing, and never within a minute of
  the last fetch. A fetch that finds the same copy back, or fails,
  doubles that minute, and after four it's fetched only when asked; nor
  by itself two days after the first import, when the run has stopped
  without saying.

### Several engines (later)

What the above keeps open:

- Lines are by source, so several engines' lines sit side by side.
- `Session.analysis` becomes runs by engine id (slots, as in "Later"),
  `AnalysisView` names its source, and the commands that start and stop
  a run take an engine id. They can take one now, while there is only
  ever one run.
- **The graph's compare mode** plots a series per chosen source
  (`SessionView` would carry each one's main line evals); the bar, the
  move list and the marks stay with the shown source.

### Build order (rework)

1. **Sources.** `evals` by author, lookups of every author, the shown
   source as a setting. Lines from
   engines not installed then show.
2. **Open apart from running.** `AnalysisState`, Stop that keeps the
   view, the source picker, opening with no engine.
3. **Modes.** The game/position switch, the remembered budget, opening
   into a game run unless there's nothing to run, a run that stops when
   done.
4. **Analysis files.** Export and import in Howdah; then outside
   producers write it.
5. Later: several engines at once, and the graph's compare mode.

### Decided (2026-12-03)

- Several engines running at once stays open for later; lines by
  source come first.
- The shown source defaults to the one used last, falling back to the
  last-used installed engine's when the game has none from it.
- A game already analysed opens on what's stored, with Start to run
  the engine again.
- A finished game run stops the engine.
- A source is the author (`id name`, `id version`) alone; Clew puts its
  net in `id version`.
- Analysis files carry a line, with its PV, for each main line
  position; positions in the game's variations can come later.
- Direct import of an outside batch run's analyses is wanted; the
  producer can change its format to the analysis file's.

## Build order

1. **Engine profiles and options:** `EngineSpec.options`, profile
   detection from `id name`, options sent after the handshake, and the
   Sharp score scale moved into the profile. Tests with the test engine
   (options arrive; the generic profile) and parsing tests for each
   profile's scores.
2. **The actor:** `stop`-and-wait before a new `Think` while searching,
   with a test that a `Think` mid-search never sends `makemove` before the
   `bestmove`.
3. **Session and controller:** `analysis_target`, `set_analysis`, and
   the analysis run in the coordinator (alongside a match's engines),
   with coalescing and staleness, PV validation into `AnalysisLine`, and
   `evals`. Session tests for the target rules; a controller test with the
   test engine that navigates quickly and checks only the last target's
   output arrives.
4. **Boundary and panel:** the commands and event, ts-rs types, the
   analysis panel, the `l` key, and the game-end "Analyse". Checked in the
   browser pane against Sharp and OpFor.
5. **Board:** the eval bar, PV arrows, hover preview, click and `space`.

## As built

Differences from the design above, and details it left open:

- **Engine choice.** `set_analysis(engine_id)` takes the engine to use
  (`null` turns analysis off) instead of `on: bool`. The panel has an
  engine picker; `l` and the Analysis button use the engine picked last
  (`settings.analysisEngine`), or the first in the list.
- **Profiles** live in `howdah-aei` (`Profile`, `Score`), not the app, so
  a CLI gets them too. Only Sharp's `log` lines are read as search
  progress. The actor sends the options, then `isready`, and passes on
  what the engine said about them, so a rejected option shows in the log.
- **Evals** are `Eval::CentiRabbits { value }` or `Eval::Decided { winner }`,
  from gold's side. The panel shows rabbits (`+0.35`); the eval bar uses
  `k` = 300.
- **A `bestmove` without a PV** becomes a one-turn line. Sharp sends no
  PV for a setup, so this is what shows (and what `Space` adds) there.
- **Analysis stays on** across new games and loaded records; only the
  target changes. Turning it off quits the engine, as proposed.
- **The hover preview** is a small board beside the panel, as proposed,
  kept inside the window. While the pointer is over the PV, the chips
  hold the line it entered (for the same node), so a chip doesn't turn
  into another move as the engine's PV changes; eval and depth keep
  updating.
- **`Space`** is "move now" while a match engine thinks; otherwise it
  adds the analysis's first turn (not while steps are being entered).
- **Coalescing** happens in the actor: when commands queue up behind a
  `stop`, only the newest `Think` is searched.
- **Checked** in the browser pane with Sharp and OpFor (2026-10-03):
  evals agree in scale (a horse up: Sharp +4.55, OpFor +3.71 a ply
  later), 13 quick arrow-key moves with OpFor ended on the right node
  with no failure, stored lines show at once on returning, the game-end
  Analyse button and a missing engine's failure message work.
- **Checked in the real app** (`tauri dev`, WebKitGTK, in Xephyr) with
  Sharp and OpFor (2026-10-03): panel, eval bar (also flipped), PV
  arrows, the hover preview, chip clicks, `Space`, the engine log and
  switching engines work. It found two bugs, both fixed: Sharp failing
  when stopped right after `go` (`ENGINES.md`), and the board keeping the
  setup draft when `Space` added a different setup.

## Decided

- Analysis is available whenever the user isn't a player in an online
  game: in free play, in every local match (human vs engine and bot vs
  bot), and when spectating, since arimaa.com already delays what
  spectators see.
- Setups are searched like any other move: silver's needs a real search
  to answer gold's setup, and gold's isn't worth a special case.
- Partial turns will come through an AEI change, later. Until then
  analysis searches the turn's start.
- Confirmed with Brian (2026-10-03), after the first version:
  - Evals are shown in rabbits (`+0.35`), everywhere: the match engine
    panel too (still from that engine's side, since it's labelled by
    engine).
  - The eval bar's `k` = 300 stays, to tune by use.
  - Analysis stays on across new games, unless the new game is one where
    it isn't allowed (an online game the user plays).
  - `Space` adds the analysis engine's best turn when no match engine is
    thinking.

## Open questions

- **Which AEI change for partial turns:** a new command, or a `makemove`
  flag with a protocol version bump (see "Later"). Not needed for the
  first version.
