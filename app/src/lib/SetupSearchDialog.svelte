<script lang="ts">
  // The setup search: one side's two home rows, each square holding the
  // pieces it may have (any of them matches; none is any piece), for the
  // game list's setup filter. Pieces go on as in the position editor:
  // dragged from the palette onto a square, one at a time (a square can
  // take several), or a palette piece clicked and then squares, which
  // puts it on or takes it off. A piece dragged off the board leaves its
  // square, dragged to another square moves there, and a right click
  // clears a square. Keys: a piece's letter puts it on or takes it off
  // the focused square, Delete clears it, arrows move. It starts from
  // nothing, a named setup or a rabbit structure, and counts the games as
  // the pattern changes. Either color looks for the pattern in both
  // sides' setups, silver's read from gold's side (rank 8 as 1, 7 as 2),
  // and draws it as gold's.
  import PieceGlyph from '@howdah/board/board/PieceGlyph.svelte';
  import { SQ } from '@howdah/board/geometry';
  import { findTheme } from '@howdah/board/theme';
  import { api, errorMessage } from './api';
  import type { LibraryFilter } from './bindings/LibraryFilter';
  import type { PieceKind } from './bindings/PieceKind';
  import { settings } from './settings.svelte';
  import { RABBIT_NAMES, SETUP_NAMES, nameText } from './setupNames';
  import {
    ANY,
    KIND_LETTERS,
    addPiece,
    isOpen,
    problems,
    readPattern,
    removePiece,
    type SetupSide,
    squareWords,
    togglePiece,
    writePattern,
  } from './setupSearch';

  interface Props {
    color: SetupSide;
    /** The pattern to start from ('' for any setup). */
    pattern: string;
    asPlaced: boolean;
    /** The panel's other filters, for the count. */
    filter: LibraryFilter;
    onFind: (color: SetupSide, pattern: string, asPlaced: boolean) => void;
    onClose: () => void;
  }
  let { color: startColor, pattern: startPattern, asPlaced: startPlaced, filter, onFind, onClose }: Props = $props();

  // svelte-ignore state_referenced_locally
  let color = $state<SetupSide>(startColor);
  /** The pieces' color as drawn. */
  const pieceColor = $derived(color === 'silver' ? 'silver' : 'gold');
  // svelte-ignore state_referenced_locally
  let squares = $state<string[]>(readPattern(startPattern));
  // svelte-ignore state_referenced_locally
  let mirrors = $state(!startPlaced);
  /** The palette's tool: a piece letter clicks it on and off squares,
   * `clear` clears them; null only moves the focus. */
  let tool = $state<string | null>(null);
  /** The square with the focus. */
  let cursor = $state(8);

  const theme = $derived(findTheme(settings.board, settings.pieces));
  const pattern = $derived(writePattern(squares));
  const wrong = $derived(problems(squares));

  const KIND: Record<string, PieceKind> = {
    R: 'rabbit',
    C: 'cat',
    D: 'dog',
    H: 'horse',
    M: 'camel',
    E: 'elephant',
  };
  const FILES = 'abcdefgh';
  /** The rows as drawn, top first: gold's front row above its back row,
   * silver's back row above its front row, files a to h left to right;
   * either color's as gold's, with both sides' ranks. */
  const rows = $derived(color === 'silver' ? [0, 8] : [8, 0]);
  const rank = (i: number) =>
    color === 'silver' ? (i < 8 ? '8' : '7') : color === 'either' ? (i < 8 ? '1/8' : '2/7') : i < 8 ? '1' : '2';
  const squareName = (i: number) =>
    color === 'either'
      ? `${FILES[i % 8]}${i < 8 ? 1 : 2} or ${FILES[i % 8]}${i < 8 ? 8 : 7}`
      : `${FILES[i % 8]}${rank(i)}`;
  const sideWords = $derived(color === 'gold' ? 'Gold' : color === 'silver' ? 'Silver' : 'Either side');

  let dialog: HTMLDialogElement;
  let found: { color: SetupSide; pattern: string; asPlaced: boolean } | null = null;
  $effect(() => {
    dialog.showModal();
  });

  function close() {
    dialog.close();
  }
  function closed() {
    if (found) onFind(found.color, found.pattern, found.asPlaced);
    onClose();
  }
  function find() {
    found = { color, pattern, asPlaced: !mirrors };
    close();
  }

  // The games matching, counted a moment after the pattern stops changing.
  let count = $state<number | null>(null);
  let counting = $state(false);
  let countError = $state<string | null>(null);
  let generation = 0;
  $effect(() => {
    const f: LibraryFilter = {
      ...filter,
      goldSetup: color !== 'silver' ? pattern : null,
      silverSetup: color === 'silver' ? pattern : null,
      setupsAsPlaced: mirrors ? null : true,
      setupsEitherColor: color === 'either' ? true : null,
    };
    const open = isOpen(squares) || wrong.length > 0;
    const g = ++generation;
    counting = !open;
    countError = null;
    if (open) {
      count = null;
      return;
    }
    const timer = setTimeout(async () => {
      try {
        const page = await api.libraryGames($state.snapshot(f) as LibraryFilter, 0, 1);
        if (g === generation) count = page.total;
      } catch (e) {
        if (g === generation) countError = errorMessage(e);
      } finally {
        if (g === generation) counting = false;
      }
    }, 300);
    return () => clearTimeout(timer);
  });

  function change(i: number, f: (square: string) => string) {
    squares = squares.map((s, j) => (j === i ? f(s) : s));
  }

  /** What the tool does to a square clicked (or Enter on it). */
  function useTool(i: number) {
    cursor = i;
    if (tool === 'clear') change(i, () => ANY);
    else if (tool) {
      const kind = tool;
      change(i, (s) => togglePiece(s, kind));
    }
  }

  // Dragging: a piece from the palette (`from` null) or off a square. A
  // ghost follows the pointer; letting go over a square puts the piece
  // there, and a square's piece let go anywhere else leaves it. A press
  // without moving is a click: on the palette it picks the tool, on a
  // square it uses it.
  let drag = $state<{ kind: string; from: number | null; x: number; y: number; moved: boolean } | null>(null);
  let pressAt = { x: 0, y: 0 };

  function paletteDown(e: PointerEvent, kind: string) {
    if (e.button !== 0) return;
    e.preventDefault();
    pressAt = { x: e.clientX, y: e.clientY };
    drag = { kind, from: null, x: e.clientX, y: e.clientY, moved: false };
  }

  function squareDown(e: PointerEvent, i: number) {
    if (e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).focus();
    pressAt = { x: e.clientX, y: e.clientY };
    // Which of the square's pieces was pressed (each is drawn with its
    // letter); a square with one piece is all that piece.
    const s = squares[i];
    const hit = (e.target as Element).closest('[data-kind]')?.getAttribute('data-kind');
    const kind = s === ANY ? '' : (hit ?? (s.length === 1 ? s : ''));
    drag = { kind, from: i, x: e.clientX, y: e.clientY, moved: false };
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
      if (d.from == null) tool = tool === d.kind ? null : d.kind;
      else useTool(d.from);
      return;
    }
    if (!d.kind) return;
    const to = squareAt(e.clientX, e.clientY);
    if (to === d.from) return;
    if (d.from != null) change(d.from, (s) => removePiece(s, d.kind));
    if (to != null) {
      change(to, (s) => addPiece(s, d.kind));
      cursor = to;
    }
  }

  let grid: HTMLDivElement;
  function focusSquare(i: number) {
    grid.querySelector<HTMLButtonElement>(`[data-index="${i}"]`)?.focus();
  }

  function onKey(e: KeyboardEvent, i: number) {
    const key = e.key.toUpperCase();
    // Arrows move as drawn: left/right by file, up/down between the rows.
    const col = i % 8;
    const top = rows[0] === (i < 8 ? 0 : 8);
    let next: number | null = null;
    if (e.key === 'ArrowLeft' && col > 0) next = i - 1;
    else if (e.key === 'ArrowRight' && col < 7) next = i + 1;
    else if ((e.key === 'ArrowUp' && !top) || (e.key === 'ArrowDown' && top)) next = i < 8 ? i + 8 : i - 8;
    if (next != null) {
      e.preventDefault();
      cursor = next;
      focusSquare(next);
    } else if (KIND_LETTERS.includes(key) && key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      change(i, (s) => togglePiece(s, key));
    } else if (e.key === '?' || e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      change(i, () => ANY);
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      useTool(i);
    }
  }

  function startFrom(value: string) {
    squares = readPattern(value);
  }
  const starts = [
    ...RABBIT_NAMES.map((r) => ({ label: r.name, pattern: r.pattern })),
    ...SETUP_NAMES.map((n) => ({ label: nameText(n), pattern: n.pattern })),
  ];

  /** Where a square allowing several pieces draws each, small. */
  function layout(n: number): { x: number; y: number; s: number }[] {
    const cols = n <= 4 ? 2 : 3;
    const s = 1 / cols;
    const lines = Math.ceil(n / cols);
    return Array.from({ length: n }, (_, k) => ({
      x: (k % cols) * s * SQ,
      y: (Math.floor(k / cols) + (cols - lines) / 2) * s * SQ,
      s,
    }));
  }
</script>

<svelte:window onpointermove={windowMove} onpointerup={windowUp} />

<dialog bind:this={dialog} onclose={closed} aria-labelledby="setup-search-title">
  <h2 id="setup-search-title">Find setups</h2>
  <div class="top">
    <fieldset class="sides">
      <legend class="sr">Side</legend>
      <label><input type="radio" name="setup-search-side" value="gold" bind:group={color} /> Gold</label>
      <label><input type="radio" name="setup-search-side" value="silver" bind:group={color} /> Silver</label>
      <label title="Games where either side played it"
        ><input type="radio" name="setup-search-side" value="either" bind:group={color} /> Either</label
      >
    </fieldset>
    <label class="start">
      Start from
      <select
        value="keep"
        onchange={(e) => {
          startFrom(e.currentTarget.value);
          e.currentTarget.value = 'keep';
        }}
      >
        <option value="keep" disabled>Choose…</option>
        <option value="">Any setup</option>
        <optgroup label="Rabbits">
          {#each starts.slice(0, RABBIT_NAMES.length) as s (s.label)}<option value={s.pattern}>{s.label}</option>{/each}
        </optgroup>
        <optgroup label="Named setups">
          {#each starts.slice(RABBIT_NAMES.length) as s (s.label)}<option value={s.pattern}>{s.label}</option>{/each}
        </optgroup>
      </select>
    </label>
  </div>

  <p class="hint">
    Drag pieces onto squares; a square with several matches any of them. Drag one off to take it away, or right-click a
    square to clear it. Or click a piece below, then squares. Keys: R C D H M E, Delete.
  </p>

  <div class="board" class:placing={tool != null} bind:this={grid} role="grid" aria-label="{sideWords} home rows">
    {#each rows as start (start)}
      <div class="row" role="row">
        <span class="rank" aria-hidden="true">{rank(start)}</span>
        {#each Array.from({ length: 8 }, (_, f) => start + f) as i (i)}
          {@const s = squares[i]}
          <button
            type="button"
            role="gridcell"
            class="square"
            class:dark={(i % 8) % 2 === (i < 8 ? 0 : 1)}
            class:target={drag?.moved && drag.kind !== ''}
            data-index={i}
            tabindex={i === cursor ? 0 : -1}
            aria-label="{squareName(i)}: {squareWords(s)}"
            onpointerdown={(e) => squareDown(e, i)}
            oncontextmenu={(e) => {
              e.preventDefault();
              change(i, () => ANY);
            }}
            onkeydown={(e) => onKey(e, i)}
          >
            <svg viewBox="0 0 {SQ} {SQ}" aria-hidden="true">
              {#if s === ANY}
                <text x={SQ / 2} y={SQ / 2} class="any">?</text>
              {:else if s.length === 1}
                <g data-kind={s}><PieceGlyph piece={{ color: pieceColor, kind: KIND[s] }} {theme} /></g>
              {:else}
                {#each layout(s.length) as p, k (k)}
                  <g data-kind={s[k]} transform="translate({p.x}, {p.y}) scale({p.s})">
                    <PieceGlyph piece={{ color: pieceColor, kind: KIND[s[k]] }} {theme} />
                  </g>
                {/each}
              {/if}
            </svg>
          </button>
        {/each}
      </div>
    {/each}
    <div class="files" aria-hidden="true">
      <span class="rank"></span>
      {#each FILES as f (f)}<span>{f}</span>{/each}
    </div>
  </div>

  <div class="palette" role="toolbar" aria-label="{pieceColor} pieces">
    {#each KIND_LETTERS as k (k)}
      <button
        type="button"
        class:selected={tool === k}
        aria-pressed={tool === k}
        title="{KIND[k]} ({k}): drag onto a square, or click to put it on squares with clicks"
        aria-label={KIND[k]}
        onpointerdown={(e) => paletteDown(e, k)}
        onkeydown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            tool = tool === k ? null : k;
          }
        }}
      >
        <svg viewBox="0 0 {SQ} {SQ}" aria-hidden="true"
          ><PieceGlyph piece={{ color: pieceColor, kind: KIND[k] }} {theme} /></svg
        >
      </button>
    {/each}
    <button
      type="button"
      class="clear-tool"
      class:selected={tool === 'clear'}
      aria-pressed={tool === 'clear'}
      title="Click squares to clear them"
      onclick={() => (tool = tool === 'clear' ? null : 'clear')}>Any piece</button
    >
  </div>

  <label class="mirrors"><input type="checkbox" bind:checked={mirrors} /> Mirror images count too</label>

  <p class="count" aria-live="polite">
    {#if wrong.length}
      <span class="warn">No setup matches: {wrong.join('; ')}.</span>
    {:else if isOpen(squares)}
      Every setup matches; put a piece on a square to narrow it.
    {:else if countError}
      <span class="warn">{countError}</span>
    {:else if counting}
      Counting…
    {:else if count != null}
      {count.toLocaleString()} {count === 1 ? 'game' : 'games'} match.
    {/if}
  </p>

  <div class="buttons">
    <button type="button" onclick={() => startFrom('')} disabled={isOpen(squares)}>Clear</button>
    <span class="spacer"></span>
    <button type="button" onclick={close}>Cancel</button>
    <button type="button" class="primary" onclick={find} disabled={isOpen(squares) || wrong.length > 0}
      >Find games</button
    >
  </div>

  {#if drag?.moved && drag.kind}
    <svg class="ghost" viewBox="0 0 {SQ} {SQ}" style:left="{drag.x}px" style:top="{drag.y}px" aria-hidden="true">
      <PieceGlyph piece={{ color: pieceColor, kind: KIND[drag.kind] }} {theme} />
    </svg>
  {/if}
</dialog>

<style>
  dialog {
    width: min(520px, 94vw);
  }
  dialog::backdrop {
    background: rgba(0, 0, 0, 0.25);
  }
  h2 {
    margin: 0 0 10px;
    font-size: 18px;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 16px;
    flex-wrap: wrap;
  }
  .sides {
    display: flex;
    gap: 12px;
    border: none;
    padding: 0;
    margin: 0;
  }
  .start {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .hint {
    margin: 10px 0;
    color: var(--muted);
    font-size: 12px;
  }
  .board {
    display: inline-flex;
    flex-direction: column;
    touch-action: none;
    user-select: none;
  }
  .row,
  .files {
    display: flex;
    align-items: center;
  }
  .rank {
    width: 24px;
    color: var(--muted);
    font-size: 11px;
  }
  .files span:not(.rank) {
    width: 52px;
    text-align: center;
    color: var(--muted);
    font-size: 11px;
  }
  .square {
    width: 52px;
    height: 52px;
    padding: 2px;
    border: none;
    border-radius: 0;
    background: var(--setup-light, #e9dfc8);
    outline-offset: -3px;
    cursor: grab;
  }
  .square.dark {
    background: var(--setup-dark, #d8caa9);
  }
  /* Keep the board's colours on hover, a shade darker. */
  .square:hover:not(:disabled) {
    background: var(--setup-light, #e9dfc8);
    filter: brightness(0.93);
  }
  .square.dark:hover:not(:disabled) {
    background: var(--setup-dark, #d8caa9);
  }
  .placing .square {
    cursor: pointer;
  }
  .square.target:hover {
    box-shadow: inset 0 0 0 3px var(--accent);
  }
  .square svg,
  .palette svg {
    display: block;
    width: 100%;
    height: 100%;
  }
  .any {
    text-anchor: middle;
    dominant-baseline: central;
    font-size: 40px;
    fill: #000;
    opacity: 0.25;
  }
  .palette {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: 12px;
    touch-action: none;
  }
  .palette button:not(.clear-tool) {
    width: 40px;
    height: 40px;
    padding: 3px;
    cursor: grab;
  }
  .palette button.selected {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .mirrors {
    display: block;
    margin-top: 12px;
  }
  .count {
    min-height: 1.4em;
    margin: 10px 0 0;
  }
  .warn {
    color: var(--warn);
  }
  .buttons {
    display: flex;
    gap: 6px;
    margin-top: 14px;
    align-items: center;
  }
  .spacer {
    flex: 1;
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
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
