<script lang="ts">
  // The setup search: one side's two home rows, each square holding the
  // pieces it may have (one, several, or any piece), for the game list's
  // setup filter. Pick squares (Shift or Ctrl adds to the choice), then
  // a piece below, or type its letter; "Several pieces" makes a piece
  // add to the square's choices instead of replacing them. It starts from
  // nothing, a named setup or a rabbit structure, and counts the games
  // as the pattern changes.
  import PieceGlyph from '@howdah/board/board/PieceGlyph.svelte';
  import { SQ } from '@howdah/board/geometry';
  import { findTheme } from '@howdah/board/theme';
  import { api, errorMessage } from './api';
  import type { Color } from './bindings/Color';
  import type { LibraryFilter } from './bindings/LibraryFilter';
  import type { PieceKind } from './bindings/PieceKind';
  import { settings } from './settings.svelte';
  import { RABBIT_NAMES, SETUP_NAMES, nameText } from './setupNames';
  import { ANY, KIND_LETTERS, choose, isOpen, problems, readPattern, squareWords, writePattern } from './setupSearch';

  interface Props {
    color: Color;
    /** The pattern to start from ('' for any setup). */
    pattern: string;
    asPlaced: boolean;
    /** The panel's other filters, for the count. */
    filter: LibraryFilter;
    onFind: (color: Color, pattern: string, asPlaced: boolean) => void;
    onClose: () => void;
  }
  let { color: startColor, pattern: startPattern, asPlaced: startPlaced, filter, onFind, onClose }: Props = $props();

  // svelte-ignore state_referenced_locally
  let color = $state<Color>(startColor);
  // svelte-ignore state_referenced_locally
  let squares = $state<string[]>(readPattern(startPattern));
  // svelte-ignore state_referenced_locally
  let mirrors = $state(!startPlaced);
  let several = $state(false);
  /** The squares chosen, and the one with the focus. */
  let picked = $state<number[]>([]);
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
   * silver's back row above its front row, files a to h left to right. */
  const rows = $derived(color === 'gold' ? [8, 0] : [0, 8]);
  const rank = (i: number) => (color === 'gold' ? (i < 8 ? 1 : 2) : i < 8 ? 8 : 7);
  const squareName = (i: number) => `${FILES[i % 8]}${rank(i)}`;

  let dialog: HTMLDialogElement;
  let found: { color: Color; pattern: string; asPlaced: boolean } | null = null;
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
      goldSetup: color === 'gold' ? pattern : null,
      silverSetup: color === 'silver' ? pattern : null,
      setupsAsPlaced: mirrors ? null : true,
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

  function pick(i: number, e: MouseEvent | KeyboardEvent) {
    cursor = i;
    if (e.shiftKey || e.ctrlKey || e.metaKey) {
      picked = picked.includes(i) ? picked.filter((p) => p !== i) : [...picked, i];
    } else {
      picked = [i];
    }
  }

  /** Puts a piece (or any piece) on the chosen squares. */
  function apply(kind: string | null, add = several) {
    const targets = picked.length ? picked : [cursor];
    squares = squares.map((s, i) => (targets.includes(i) ? choose(s, kind, add) : s));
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
      if (e.shiftKey) {
        cursor = next;
        if (!picked.includes(next)) picked = [...picked, next];
      } else {
        cursor = next;
        picked = [next];
      }
      focusSquare(next);
      return;
    }
    if (KIND_LETTERS.includes(key) && key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      apply(key, several || e.shiftKey);
    } else if (e.key === '?' || e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      apply(null);
    }
  }

  function startFrom(value: string) {
    if (value === '') squares = readPattern('');
    else squares = readPattern(value);
    picked = [];
  }
  const starts = [
    ...RABBIT_NAMES.map((r) => ({ label: r.name, pattern: r.pattern })),
    ...SETUP_NAMES.map((n) => ({ label: nameText(n), pattern: n.pattern })),
  ];

  /** The small pieces drawn on a square allowing several. */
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

<dialog bind:this={dialog} onclose={closed} aria-labelledby="setup-search-title">
  <h2 id="setup-search-title">Find setups</h2>
  <div class="top">
    <fieldset class="sides">
      <legend class="sr">Side</legend>
      <label><input type="radio" name="setup-search-side" value="gold" bind:group={color} /> Gold</label>
      <label><input type="radio" name="setup-search-side" value="silver" bind:group={color} /> Silver</label>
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
    Choose squares (Shift or Ctrl adds more), then a piece, or type its letter (R C D H M E; ? or Delete for any piece).
  </p>

  <div class="board" bind:this={grid} role="grid" aria-label="{color === 'gold' ? 'Gold' : 'Silver'} home rows">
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
            class:picked={picked.includes(i)}
            data-index={i}
            tabindex={i === cursor ? 0 : -1}
            aria-selected={picked.includes(i)}
            aria-label="{squareName(i)}: {squareWords(s)}"
            onclick={(e) => pick(i, e)}
            onkeydown={(e) => onKey(e, i)}
          >
            <svg viewBox="0 0 {SQ} {SQ}" aria-hidden="true">
              {#if s === ANY}
                <text x={SQ / 2} y={SQ / 2} class="any">?</text>
              {:else if s.length === 1}
                <PieceGlyph piece={{ color, kind: KIND[s] }} {theme} />
              {:else}
                {#each layout(s.length) as p, k (k)}
                  <g transform="translate({p.x}, {p.y}) scale({p.s})">
                    <PieceGlyph piece={{ color, kind: KIND[s[k]] }} {theme} />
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

  <div class="palette" role="group" aria-label="Put on the chosen squares">
    {#each KIND_LETTERS as k (k)}
      <button
        type="button"
        title="{KIND[k]} ({k})"
        aria-label={KIND[k]}
        onclick={(e) => apply(k, several || e.shiftKey)}
      >
        <svg viewBox="0 0 {SQ} {SQ}" aria-hidden="true"><PieceGlyph piece={{ color, kind: KIND[k] }} {theme} /></svg>
      </button>
    {/each}
    <button type="button" class="any-button" onclick={() => apply(null)}>Any piece</button>
    <label class="several"><input type="checkbox" bind:checked={several} /> Several pieces</label>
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
  }
  .row,
  .files {
    display: flex;
    align-items: center;
  }
  .rank {
    width: 16px;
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
  }
  .square.dark {
    background: var(--setup-dark, #d8caa9);
  }
  .square.picked {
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
  }
  .palette button:not(.any-button) {
    width: 40px;
    height: 40px;
    padding: 3px;
  }
  .several {
    margin-left: 6px;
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
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
