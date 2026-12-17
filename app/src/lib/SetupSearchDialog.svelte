<script lang="ts">
  // The setup search: one side's two home rows (`PatternGrid`), each
  // square holding the pieces it may have (any of them matches; none is
  // any piece), for the game list's setup filter. It starts from nothing,
  // a named setup or a rabbit structure, and counts the games as the
  // pattern changes. Either color looks for the pattern in both sides'
  // setups, silver's read from gold's side (rank 8 as 1, 7 as 2), and
  // draws it as gold's.
  import PieceGlyph from '@howdah/board/board/PieceGlyph.svelte';
  import { SQ } from '@howdah/board/geometry';
  import PatternGrid from './PatternGrid.svelte';
  import { findTheme } from '@howdah/board/theme';
  import { api, errorMessage } from './api';
  import type { LibraryFilter } from './bindings/LibraryFilter';
  import type { PieceKind } from './bindings/PieceKind';
  import { settings } from './settings.svelte';
  import { RABBIT_NAMES, SETUP_NAMES, nameText } from './setupNames';
  import {
    ANY,
    KIND_LETTERS,
    conflictWords,
    gridSquares,
    isOpen,
    readPattern,
    setupConflicts,
    type SetupSide,
    squareWords,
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
  let gridRef = $state<ReturnType<typeof PatternGrid>>();

  const theme = $derived(findTheme(settings.board, settings.pieces));
  const pattern = $derived(writePattern(squares));
  const clash = $derived(setupConflicts(squares));
  const wrong = $derived(clash.map(conflictWords));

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

  function startFrom(value: string) {
    squares = readPattern(value);
  }
  const starts = [
    ...RABBIT_NAMES.map((r) => ({ label: r.name, pattern: r.pattern })),
    ...SETUP_NAMES.map((n) => ({ label: nameText(n), pattern: n.pattern })),
  ];
</script>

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
    Drag pieces onto squares; a square with several matches any of them, and an empty one any piece. Drag one off to
    take it away, or right-click a square to clear it. Or click a piece below, then squares. Keys: R C D H M E, Delete.
  </p>

  <PatternGrid
    bind:this={gridRef}
    squares={gridSquares(squares)}
    rows={rows.map((start) => Array.from({ length: 8 }, (_, f) => start + f))}
    rankLabels={rows.map(rank)}
    fileLabels={[...FILES]}
    order={KIND_LETTERS}
    pieceOf={(l) => ({ color: pieceColor, kind: KIND[l] })}
    words={(i) => `${squareName(i)}: ${squareWords(squares[i])}`}
    boardSquare={(i) => (pieceColor === 'silver' ? (i < 8 ? 56 + i : 40 + i) : i)}
    conflicts={clash.flatMap((c) => c.squares)}
    {tool}
    keyLetter={(e) => {
      const k = e.key.toUpperCase();
      return k.length === 1 && KIND_LETTERS.includes(k) ? k : null;
    }}
    {theme}
    label="{sideWords} home rows"
    onChange={(next) => (squares = next.map((sq) => sq || ANY))}
    onPick={(l) => (tool = tool === l ? null : l)}
  />

  <div class="palette" role="toolbar" aria-label="{pieceColor} pieces">
    {#each KIND_LETTERS as k (k)}
      <button
        type="button"
        class:selected={tool === k}
        aria-pressed={tool === k}
        title="{KIND[k]} ({k}): drag onto a square, or click to put it on squares with clicks"
        aria-label={KIND[k]}
        onpointerdown={(e) => gridRef?.startDrag(e, k)}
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
      {count.toLocaleString()} {count === 1 ? 'game matches' : 'games match'}.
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
  .palette svg {
    display: block;
    width: 100%;
    height: 100%;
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
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
