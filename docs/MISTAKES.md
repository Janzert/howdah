# Learn from your mistakes: design

Status: built 2026-12-22 (`app/src-tauri/src/session/retro.rs`,
`RetroPanel.svelte`). A user asked for lichess's
"Learn from your mistakes": after a game is analysed, go through the
positions where you went wrong and look for a better move. It works with
whichever engine's analysis is shown.

## What lichess does

Read from lila at d956509 (`ui/analyse/src/retrospect/retroCtrl.ts` and
`retroView.ts`, `nodeFinder.ts`, `ui/lib/src/ceval/winningChances.ts`,
`modules/tree/src/main/Advice.scala`). lila is AGPL and Howdah is MIT, so
this takes the behaviour, not code.

- **Where.** A mode of the analysis board, not a new page. A button by
  the game's mistake counts opens a small box; the board, move list and
  graph stay.
- **Which moves.** Main-line moves of one side that changed the winning
  chance by more than 0.10 and have an engine line to show (or that lost
  a mate in 3 or less). That is its mistakes and blunders; inaccuracies
  (from 0.05) are left out. In the opening, a move that was played in more
  than one master game is dropped, and such moves are accepted as answers.
- **Whose.** The side at the bottom of the board. Flipping the board
  starts over for the other side.
- **Asking.** It shows the position before the mistake, with the move
  played as a red arrow: "12. Nf3 was played. Find a better move for
  White", with *View the solution* and *Skip this move*.
- **Judging a try.** The engine's move, a listed opening move or
  checkmate is right at once. The move played in the game is wrong at
  once. Anything else is searched by the browser's engine until it
  finishes, passes 1M nodes or 3 s, and is right if it's less than 0.04
  worse in winning chance than the stored eval of the position *before*
  the move.
- **Wrong:** "You can do better", back to the position, and the try is
  taken out of the move list. Tries are unlimited.
- **Right, or solution viewed:** the board stays on that move, free to
  explore with the engine as usual, until *Next*. Skipped and viewed
  positions count as done, the same as solved ones. There's no score.
- **Browsing away** while solving pauses it: "You browsed away", *Resume
  learning*.
- **At the end:** *Do it again*, or *Review Black's mistakes*. With the
  analysis still running it waits for more; with none found it says so.
- **Hidden while solving:** the engine's lines and arrows, the eval gauge,
  glyphs on the board, and in the move list the solution and comment of
  every mistake not done yet ("Learn from this mistake" instead).

So everything in the request, the later additions included (skip, and
exploring the solution), is lichess's behaviour.

## What Howdah has already

- `judge_move` marks moves by the same measure, a drop in the eval bar's
  share. Its `?` and `??` (0.10 and 0.15) are lichess's set exactly.
- The better line is the stored PV of the position before the move.
- Puzzles (`check_puzzle_move`, `PuzzlePanel`) are the same kind of mode:
  a frontier, a try checked when the turn is committed, try again, show
  answer, next. `same_move` compares the positions reached, so the order
  of a turn's steps doesn't matter.
- The coordinator can search one node for a set time (`AnalysisTarget`).

## Design

Follow lichess except where noted. The mode is a panel in the same
window, where `PuzzlePanel` goes, not a new tab.

- **Start.** A "Review mistakes" button in the analysis panel, by
  "Add N marks", once either side has a `?` or `??`. It starts with the
  side at the bottom of the board. Not offered where analysis isn't
  allowed, in a match in progress, or in a puzzle.
- **State** is in `Session` beside `puzzle` (`Retro`: side, source,
  current mistake, done set, status) and `SessionView.retro`, so it's
  tested without the UI. It isn't saved, as on lichess.
- **The list** comes from the shown source's evals, main line only, in
  game order. It must judge from the evals alone: `judge_move` skips a
  move that has a glyph, so after "Add marks" it would find nothing. The
  judging part splits out of it. Moves found while a run goes on join.
- **Trying** enters a turn as usual. Tries are kept out of the record
  unless right: a wrong one is deleted if it's new and has no moves after
  it. The next step after a full turn mustn't start the reply (as for
  puzzles, `full_turn`).
- **Right at once:** the engine's choice (by position), or a win.
  **Wrong at once:** the move played, or a loss. Anything else is
  searched.
- **Hiding** is more than on lichess, since Howdah shows the answer in
  more places. While solving: the PV and its arrows, the eval bar, the
  "For 12g" line, the engine output, `Space` (adds the engine's move) and
  the explorer. The move list is the game alone: no engine line under any
  move, and no variation whatever its source, except a try being checked
  (Brian, 2026-12-22; at first only what stood beside a mistake not done
  was hidden, and the other side's lines still showed). Between mistakes
  they're back, apart from those beside mistakes still to do. The marks
  themselves, the evals and the graph stay.
- **Show answer** adds the engine's line as a variation (up to 8 turns, as
  marks do) and plays its first move on the board, going back to the
  mistake's position first if something else is shown
  (`SessionUpdate.animation_from`). From there, and after a right try,
  everything hidden is back and the board is an ordinary analysis board.
- **Flipping the board** only flips it (lichess starts over and forgets
  what was done). The other side is offered at the end, and turns the
  board.

### Judging a try: the one real difference

Lichess compares the eval after the try with the eval before it. That
suits Stockfish. Here the two have different sides to move, and Arimaa
engines disagree with themselves across that: over the engine's *own*
choices, the share moves by 0.081 at the 90th percentile for Sharp at 1 s
and 0.12 for OpFor (`ANALYSIS.md`, "Measured noise"), and there are
stretches where every Sharp move seems to lose 0.13. With a margin of
0.04, good tries would often be refused, and by luck.

So compare **the try with the engine's choice, both after the move**:
same side to move, same engine, same search time. The swing cancels.

- Right if the try's share is within 0.04 of the choice's.
- Both get 3 s. The choice's position is searched while the user
  thinks, so a try usually waits for one search, not two; nothing of it
  is shown.
- The move played is searched then as well. If it's within the margin
  too, it wasn't a mistake: it's dropped from the list, as lichess drops
  opening moves the masters play, or if it's the one being looked at, the
  panel says so. Only when the stored evals had no more search than this
  check gets, so a quick look never overrules a deep one. With nothing
  else to search, the next mistake is checked ahead of time. If the user
  has already tried a move, the mistake stays. This should remove many of
  the false `?`s from Sharp and OpFor.
- These searches come before a run over the game, which goes on after.
- The engine is the shown source's. If that isn't installed (an analysis
  from a file or link), the analysis engine picked last does both
  searches, which is fair since they're compared only with each other.
  With no engine at all, only the engine's choice and wins are right, and
  the panel says so.

The 0.04 and the 3 s are lichess's. **Measured 2026-12-22:** 26 positions
an engine from games between strong humans, the tries being the move
played and another engine's choice at 1 s (47 or 48 an engine). The
verdict at 3 s against the one by the same rule (after the choice, 0.04)
at 15 s:

| Engine | Agree | Good tries refused | Poor ones accepted | Agree, by lichess's rule |
|---|---|---|---|---|
| Sharp | 44/47 | 2/33 | 1/14 | 42/47 |
| OpFor | 34/47 | 10/40 | 3/7 | 35/47 |
| Clew (CPU, r026 3.0e18) | 44/48 | 3/21 | 1/27 | 43/48 |

So 0.04 and 3 s are good enough for Sharp and Clew. OpFor's evals move
more and it refuses about a quarter of the good tries; 0.06 would suit it
better (40/47), but lets in more poor ones with Sharp (5/14), so there's
one margin for now. In a sample this small the two rules can't be told
apart, so comparing with the choice rests on the argument above, not on
this.

### Left out

- The opening exemption: Arimaa has no opening book to speak of.
- Scores, saved progress, and practice across several games.
