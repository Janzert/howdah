<script lang="ts">
  // A board of squares for a search, each allowing a few pieces (any of
  // them matches; none is open): the setup search's two home rows and the
  // position search's whole board. Pieces go on as in the position
  // editor: dragged from a palette (`startDrag`) onto a square, one at a
  // time (a square takes several, drawn small), or a palette piece picked
  // as the `tool` and squares clicked, which puts it on or takes it off.
  // A piece dragged off the grid leaves its square, dragged to another
  // square moves there, and a right click clears a square. Keys: a
  // piece's letter (`keyLetter`) puts it on or takes it off the focused
  // square, Delete clears it, arrows move. The board theme is drawn
  // under the squares, cropped to the rows shown, and squares in a
  // contradiction (`conflicts`) are tinted red. The position search's
  // markers (`EMPTY`, `ANY`, in its `order`) go on and off as pieces do
  // and are drawn by `PatternMark`.
  import PieceGlyph from '@howdah/board/board/PieceGlyph.svelte';
  import BoardSurface from '@howdah/board/board/BoardSurface.svelte';
  import { SQ, squareXY } from '@howdah/board/geometry';
  import type { Theme } from '@howdah/board/theme';
  import type { Piece } from './bindings/Piece';
  import PatternMark from './PatternMark.svelte';
  import { ANY, EMPTY, addLetter, layout, removeLetter, toggleLetter } from './patternGrid';

  const isMark = (l: string) => l === EMPTY || l === ANY;

  interface Props {
    /** Each square's letters ('' open), by the caller's square index. */
    squares: string[];
    /** The squares as drawn, a row at a time, top first. */
    rows: number[][];
    /** Each row's label, and the columns' (left to right). */
    rankLabels: string[];
    fileLabels: string[];
    /** The letters a square takes, in the order they're drawn. */
    order: string;
    pieceOf: (letter: string) => Piece;
    /** A square's name and pieces, for its accessible name. */
    words: (index: number) => string;
    /** The board square (0 = a1) each square stands for, as drawn. */
    boardSquare: (index: number) => number;
    /** Squares in a contradiction, drawn red. */
    conflicts?: number[];
    /** The palette's tool: a letter clicks it on and off squares, `clear`
     * clears them; null only moves the focus. */
    tool: string | null;
    /** The letter a key press puts on a square, if any. */
    keyLetter: (e: KeyboardEvent) => string | null;
    /** Fills the width it's given (else squares of `--pattern-sq`). */
    fill?: boolean;
    flipped?: boolean;
    theme: Theme;
    label: string;
    onChange: (squares: string[]) => void;
    /** A palette piece pressed and let go without moving. */
    onPick: (letter: string) => void;
  }
  let {
    squares,
    rows,
    rankLabels,
    fileLabels,
    order,
    pieceOf,
    words,
    boardSquare,
    conflicts = [],
    tool,
    keyLetter,
    fill = false,
    flipped = false,
    theme,
    label,
    onChange,
    onPick,
  }: Props = $props();

  // svelte-ignore state_referenced_locally
  let cursor = $state(rows[rows.length - 1][0]);
  let grid: HTMLDivElement;

  /** The board's part under the squares, in board units. */
  const crop = $derived.by(() => {
    const at = rows.flat().map((i) => squareXY(boardSquare(i), flipped));
    const x = Math.min(...at.map((p) => p.x));
    const y = Math.min(...at.map((p) => p.y));
    return `${x} ${y} ${Math.max(...at.map((p) => p.x)) + SQ - x} ${Math.max(...at.map((p) => p.y)) + SQ - y}`;
  });

  function change(i: number, f: (square: string) => string) {
    onChange(squares.map((s, j) => (j === i ? f(s) : s)));
  }

  /** What the tool does to a square clicked (or Enter on it). */
  function useTool(i: number) {
    cursor = i;
    if (tool === 'clear') change(i, () => '');
    else if (tool) {
      const letter = tool;
      change(i, (s) => toggleLetter(s, letter, order));
    }
  }

  // Dragging: a piece from the palette (`from` null) or off a square. A
  // ghost follows the pointer; letting go over a square puts the piece
  // there, and a square's piece let go anywhere else leaves it. A press
  // without moving is a click: on the palette it picks the tool, on a
  // square it uses it.
  let drag = $state<{ letter: string; from: number | null; x: number; y: number; moved: boolean } | null>(null);
  let pressAt = { x: 0, y: 0 };

  /** Starts dragging a palette piece (from its `pointerdown`). */
  export function startDrag(e: PointerEvent, letter: string) {
    if (e.button !== 0) return;
    e.preventDefault();
    pressAt = { x: e.clientX, y: e.clientY };
    drag = { letter, from: null, x: e.clientX, y: e.clientY, moved: false };
  }

  function squareDown(e: PointerEvent, i: number) {
    if (e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).focus();
    pressAt = { x: e.clientX, y: e.clientY };
    // Which of the square's pieces was pressed (each is drawn with its
    // letter); a square with one piece is all that piece.
    const s = squares[i];
    const hit = (e.target as Element).closest('[data-letter]')?.getAttribute('data-letter');
    drag = { letter: hit ?? (s.length === 1 ? s : ''), from: i, x: e.clientX, y: e.clientY, moved: false };
  }

  function windowMove(e: PointerEvent) {
    if (!drag) return;
    drag.x = e.clientX;
    drag.y = e.clientY;
    if (Math.hypot(e.clientX - pressAt.x, e.clientY - pressAt.y) > 5) drag.moved = true;
  }

  /** The square under a point, if any. */
  function squareAt(x: number, y: number): number | null {
    const el = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-index]');
    return el && grid.contains(el) ? Number(el.dataset.index) : null;
  }

  function windowUp(e: PointerEvent) {
    const d = drag;
    if (!d) return;
    drag = null;
    if (!d.moved) {
      if (d.from == null) onPick(d.letter);
      else useTool(d.from);
      return;
    }
    if (!d.letter) return;
    const to = squareAt(e.clientX, e.clientY);
    if (to === d.from) return;
    let next = squares;
    if (d.from != null) next = next.map((s, j) => (j === d.from ? removeLetter(s, d.letter) : s));
    if (to != null) {
      next = next.map((s, j) => (j === to ? addLetter(s, d.letter, order) : s));
      cursor = to;
    }
    onChange(next);
  }

  function focusSquare(i: number) {
    grid.querySelector<HTMLButtonElement>(`[data-index="${i}"]`)?.focus();
  }

  function onKey(e: KeyboardEvent, i: number) {
    // Arrows move as drawn.
    const r = rows.findIndex((row) => row.includes(i));
    const c = rows[r].indexOf(i);
    let next: number | null = null;
    if (e.key === 'ArrowLeft' && c > 0) next = rows[r][c - 1];
    else if (e.key === 'ArrowRight' && c < rows[r].length - 1) next = rows[r][c + 1];
    else if (e.key === 'ArrowUp' && r > 0) next = rows[r - 1][c];
    else if (e.key === 'ArrowDown' && r < rows.length - 1) next = rows[r + 1][c];
    const letter = e.ctrlKey || e.metaKey || e.altKey ? null : keyLetter(e);
    if (next != null) {
      e.preventDefault();
      cursor = next;
      focusSquare(next);
    } else if (letter) {
      e.preventDefault();
      change(i, (s) => toggleLetter(s, letter, order));
    } else if (e.key === '?' || e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      change(i, () => '');
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      useTool(i);
    }
  }
</script>

<svelte:window onpointermove={windowMove} onpointerup={windowUp} />

<div
  class="pattern"
  class:fill
  class:placing={tool != null}
  style:--cols={rows[0].length}
  style:--rows={rows.length}
  bind:this={grid}
  role="grid"
  aria-label={label}
>
  <svg class="surface" viewBox={crop} preserveAspectRatio="none" aria-hidden="true">
    <BoardSurface {theme} {flipped} coordinates="none" />
  </svg>
  {#each rows as row, r (r)}
    <div class="row" role="row">
      <span class="rank" style:grid-row={r + 1} aria-hidden="true">{rankLabels[r]}</span>
      {#each row as i, c (i)}
        {@const s = squares[i]}
        <button
          type="button"
          role="gridcell"
          class="square"
          class:conflict={conflicts.includes(i)}
          class:target={drag?.moved && drag.letter !== ''}
          style:grid-row={r + 1}
          style:grid-column={c + 2}
          data-index={i}
          tabindex={i === cursor ? 0 : -1}
          aria-label={conflicts.includes(i) ? `${words(i)}, contradicts other squares` : words(i)}
          onpointerdown={(e) => squareDown(e, i)}
          oncontextmenu={(e) => {
            e.preventDefault();
            change(i, () => '');
          }}
          onkeydown={(e) => onKey(e, i)}
        >
          <svg viewBox="0 0 {SQ} {SQ}" aria-hidden="true">
            {#if s}
              {#each layout(s.length) as p, k (k)}
                <g data-letter={s[k]} transform="translate({p.x * SQ}, {p.y * SQ}) scale({p.s})">
                  {#if isMark(s[k])}
                    <PatternMark letter={s[k]} />
                  {:else}
                    <PieceGlyph piece={pieceOf(s[k])} {theme} {flipped} />
                  {/if}
                </g>
              {/each}
            {/if}
          </svg>
        </button>
      {/each}
    </div>
  {/each}
  {#each fileLabels as f, k (k)}
    <span class="file" style:grid-column={k + 2} aria-hidden="true">{f}</span>
  {/each}
</div>

{#if drag?.moved && drag.letter}
  <svg class="ghost" viewBox="0 0 {SQ} {SQ}" style:left="{drag.x}px" style:top="{drag.y}px" aria-hidden="true">
    {#if isMark(drag.letter)}
      <PatternMark letter={drag.letter} />
    {:else}
      <PieceGlyph piece={pieceOf(drag.letter)} {theme} {flipped} />
    {/if}
  </svg>
{/if}

<style>
  .pattern {
    --sq: var(--pattern-sq, 52px);
    display: inline-grid;
    grid-template-columns: 24px repeat(var(--cols), var(--sq));
    grid-template-rows: repeat(var(--rows), var(--sq)) auto;
    touch-action: none;
    user-select: none;
  }
  .pattern.fill {
    display: grid;
    width: 100%;
    grid-template-columns: 24px repeat(var(--cols), minmax(0, 1fr));
    grid-template-rows: repeat(var(--rows), auto) auto;
  }
  .row {
    display: contents;
  }
  .surface {
    grid-column: 2 / -1;
    grid-row: 1 / span var(--rows);
    width: 100%;
    height: 100%;
  }
  .rank {
    grid-column: 1;
    align-self: center;
    color: var(--muted);
    font-size: 11px;
  }
  .file {
    grid-row: calc(var(--rows) + 1);
    text-align: center;
    color: var(--muted);
    font-size: 11px;
  }
  .square {
    position: relative;
    width: 100%;
    height: 100%;
    padding: 2px;
    border: none;
    border-radius: 0;
    background: transparent;
    outline-offset: -3px;
    cursor: grab;
  }
  .fill .square {
    aspect-ratio: 1;
    min-width: 0;
  }
  .square:hover:not(:disabled) {
    background: rgba(0, 0, 0, 0.08);
  }
  .square.conflict {
    background: rgba(220, 40, 40, 0.3);
    box-shadow: inset 0 0 0 3px rgba(200, 30, 30, 0.85);
  }
  .square.conflict:hover:not(:disabled) {
    background: rgba(220, 40, 40, 0.4);
  }
  .placing .square {
    cursor: pointer;
  }
  .square.target:hover {
    box-shadow: inset 0 0 0 3px var(--accent);
  }
  .square svg {
    display: block;
    width: 100%;
    height: 100%;
  }
  .ghost {
    position: fixed;
    width: 52px;
    height: 52px;
    transform: translate(-50%, -50%);
    pointer-events: none;
    filter: drop-shadow(0 6px 6px rgba(0, 0, 0, 0.35));
    z-index: 10;
  }
</style>
