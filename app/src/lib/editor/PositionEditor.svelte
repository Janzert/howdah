<script lang="ts">
  // The position editor (docs/UI-SURVEY.md, section 6): pieces from a
  // palette per side onto the board, off it by dragging them away or with
  // a right click; the side to move and move number; the starting setup,
  // clearing and symmetry tools; typed placements as in 4steps; and the
  // short format kept in step with the board. The backend checks every
  // change (`check_position`); the frontend only lays pieces out. When
  // searching, the board is a `PatternGrid`, as in the setup search: a
  // square can allow several pieces (drawn small), nothing or any piece
  // (the marks beside the tools), and Find these pieces matches any of
  // them.
  import { onMount, untrack } from 'svelte';
  import { api, errorMessage } from '../api';
  import type { Color } from '../bindings/Color';
  import type { Piece } from '../bindings/Piece';
  import type { PositionCheck } from '../bindings/PositionCheck';
  import type { PositionSpec } from '../bindings/PositionSpec';
  import type { Square } from '../bindings/Square';
  import type { SquareChoice } from '../bindings/SquareChoice';
  import { TRAPS } from '@howdah/board/geometry';
  import PatternGrid from '../PatternGrid.svelte';
  import PatternMark from '../PatternMark.svelte';
  import { ANY, EMPTY, conflicts, type Conflict } from '../patternGrid';
  import Board from '@howdah/board/board/Board.svelte';
  import { BoardModel } from '@howdah/board/board/boardModel.svelte';
  import PieceGlyph from '@howdah/board/board/PieceGlyph.svelte';
  import { registerEditor } from '../devHooks';
  import { settings } from '../settings.svelte';
  import type { Theme } from '@howdah/board/theme';
  import { EditorBoard, letterOf, palettePieces, pieceOf } from './editorBoard';

  interface Props {
    initial: PositionSpec;
    /** Squares allowing several pieces to start with (a search's). */
    initialChoices?: SquareChoice[];
    theme: Theme;
    flipped: boolean;
    /** Starts free play (analysis) from the position. */
    onAnalyse?: (position: PositionSpec) => Promise<string | null>;
    /** Opens the new-game dialog for the position. */
    onPlay?: (position: PositionSpec) => void;
    /** Searching the game database instead (the Game database panel): the games
     * reaching the position, or with its pieces on their squares. In
     * place of Analyse and Play, and needing no playable position. */
    onSearch?: (position: PositionSpec, match: 'exact' | 'pieces', choices: SquareChoice[]) => void;
    onClose: () => void;
  }
  let {
    initial,
    initialChoices = [],
    theme,
    flipped = $bindable(),
    onAnalyse,
    onPlay,
    onSearch,
    onClose,
  }: Props = $props();

  /** The editor's own board model: the window's game keeps updating its own. */
  const model = new BoardModel();

  type Tool =
    { kind: 'pointer' } | { kind: 'delete' } | { kind: 'piece'; piece: Piece } | { kind: 'mark'; mark: string };

  /** The search's square marks, for the tools. */
  const MARKS = [
    { mark: EMPTY, name: 'Empty', title: 'Nothing on the square. With pieces: empty or one of them' },
    { mark: ANY, name: 'Any piece', title: 'Some piece on the square, whichever' },
  ];

  let board = new EditorBoard();
  let side = $state<Color>('gold');
  let moveNumber = $state(2);
  let tool = $state<Tool>({ kind: 'pointer' });
  let check = $state<PositionCheck | null>(null);
  /** Searching, each square's allowed piece letters, as the grid shows them. */
  let pattern = $state<string[]>(Array(64).fill(''));
  let gridRef = $state<ReturnType<typeof PatternGrid>>();
  let error = $state<string | null>(null);
  /** The short-format box, while the user edits it. */
  let positionText = $state('');
  let editingText = $state(false);
  let typed = $state('');
  let busy = $state(false);
  let boardRef = $state<ReturnType<typeof Board>>();
  let checkSeq = 0;

  const spec = (): PositionSpec => board.spec(side, moveNumber);
  const marked = $derived(onSearch ? [] : [...new Set(check?.problems.flatMap((p) => p.squares) ?? [])]);
  const playable = $derived(check != null && check.problems.length === 0 && !busy);
  const left = $derived(new Map(check?.left ?? []));

  function load(p: PositionSpec, fresh = true) {
    if (fresh) board = EditorBoard.fromShort(p.short);
    side = p.sideToMove;
    moveNumber = p.moveNumber;
    changed();
  }

  /** Shows the board as it now stands and has the backend check it. */
  function changed() {
    model.snap(board.pieceViews());
    if (onSearch) pattern = board.toPattern();
    const seq = ++checkSeq;
    api
      .checkPosition(spec())
      .then((c) => {
        if (seq !== checkSeq) return;
        check = c;
        if (!editingText) positionText = c.short;
      })
      .catch((e) => (error = errorMessage(e)));
  }

  // The side to move and move number count as changes too.
  $effect(() => {
    void side;
    void moveNumber;
    untrack(changed);
  });

  onMount(() => {
    board = EditorBoard.fromShort(initial.short);
    for (const c of initialChoices)
      for (const l of c.pieces) {
        const p = pieceOf(l);
        if (p) board.addChoice(c.square, p);
        else if (l === EMPTY || l === ANY) board.marks[c.square] += l;
      }
    load(board.spec(initial.sideToMove, initial.moveNumber), false);
    if (import.meta.env.DEV) {
      registerEditor(() => ({
        short: check?.short ?? '',
        label: check?.label ?? '',
        problems: check?.problems.map((p) => p.message) ?? [],
        tool: tool.kind === 'piece' ? letterOf(tool.piece) : tool.kind === 'mark' ? tool.mark : tool.kind,
        choices: board.choices().map((c) => `${'abcdefgh'[c.square % 8]}${Math.floor(c.square / 8) + 1} ${c.pieces}`),
      }));
      return () => registerEditor(null);
    }
  });

  function onSquareDown(sq: Square, button: number): boolean {
    if (button === 2) {
      if (board.squares[sq]) {
        board.remove(sq);
        changed();
      }
      return true;
    }
    // The marks are only the search grid's.
    if (button !== 0 || tool.kind === 'pointer' || tool.kind === 'mark') return false;
    const here = board.squares[sq];
    if (tool.kind === 'delete' || (here && here.kind === tool.piece.kind && here.color === tool.piece.color)) {
      board.remove(sq);
    } else {
      board.put(sq, tool.piece);
    }
    changed();
    return true;
  }

  function onDrop(from: Square, to: Square): Promise<boolean> {
    board.move(from, to);
    changed();
    return Promise.resolve(true);
  }

  function onDropOff(from: Square) {
    board.remove(from);
    changed();
  }

  // Dragging from the palette: a ghost follows the pointer, and letting go
  // over the board places the piece. A press without moving picks the tool.
  let paletteDrag = $state<{ piece: Piece; x: number; y: number; moved: boolean } | null>(null);
  let pressAt = { x: 0, y: 0 };

  function paletteDown(e: PointerEvent, piece: Piece) {
    if (e.button !== 0) return;
    e.preventDefault();
    pressAt = { x: e.clientX, y: e.clientY };
    paletteDrag = { piece, x: e.clientX, y: e.clientY, moved: false };
  }

  function windowMove(e: PointerEvent) {
    if (!paletteDrag) return;
    paletteDrag.x = e.clientX;
    paletteDrag.y = e.clientY;
    if (Math.hypot(e.clientX - pressAt.x, e.clientY - pressAt.y) > 5) paletteDrag.moved = true;
  }

  function windowUp(e: PointerEvent) {
    const d = paletteDrag;
    if (!d) return;
    paletteDrag = null;
    if (!d.moved) {
      const same = tool.kind === 'piece' && tool.piece.kind === d.piece.kind && tool.piece.color === d.piece.color;
      tool = same ? { kind: 'pointer' } : { kind: 'piece', piece: d.piece };
      return;
    }
    const sq = boardRef?.squareAtClient(e.clientX, e.clientY);
    if (sq != null) {
      board.put(sq, d.piece);
      changed();
    }
  }

  async function startingSetup() {
    load({ ...(await api.defaultPosition()), moveNumber });
  }

  function clear() {
    board.clear();
    changed();
  }

  function mirror() {
    board.mirror();
    changed();
  }

  function swapColors() {
    board.swapColors();
    side = side === 'gold' ? 'silver' : 'gold';
    changed();
  }

  /** Reads the position box (Enter, or leaving it). */
  async function readText() {
    editingText = false;
    if (check && positionText.trim() === check.short) return;
    try {
      load(await api.parsePosition(positionText));
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function applyTyped() {
    if (!typed.trim()) return;
    try {
      load(await api.editPosition(spec(), typed));
      typed = '';
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function copy(text: string | undefined) {
    if (!text) return;
    try {
      await api.copyText(text);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function analyse() {
    if (!onAnalyse) return;
    busy = true;
    error = await onAnalyse(spec());
    busy = false;
  }

  // The search's grid: rows top first as the board is turned.
  const FILES = 'abcdefgh';
  const ORDER = `RCDHMErcdhme${EMPTY}${ANY}`;
  const gridRows = $derived(
    Array.from({ length: 8 }, (_, r) => {
      const rank = flipped ? r : 7 - r;
      return Array.from({ length: 8 }, (_, f) => rank * 8 + (flipped ? 7 - f : f));
    }),
  );
  const pieceWords = (l: string) => {
    if (l === EMPTY) return 'empty';
    if (l === ANY) return 'any piece';
    const p = pieceOf(l)!;
    return `${p.color} ${p.kind}`;
  };
  function squareWords(i: number): string {
    const name = `${FILES[i % 8]}${Math.floor(i / 8) + 1}`;
    const ps = [...pattern[i]].map(pieceWords);
    return `${name}: ${ps.length ? ps.join(' or ') : 'anything'}`;
  }
  /** Squares asking for more of some pieces than there are. */
  const COUNTS: Record<string, number> = { R: 8, C: 2, D: 2, H: 2, M: 1, E: 1, r: 8, c: 2, d: 2, h: 2, m: 1, e: 1 };
  const clash = $derived(onSearch ? conflicts(pattern, COUNTS) : []);
  function clashWords(c: Conflict): string {
    const what =
      c.letters.length === Object.keys(COUNTS).length ? 'piece' : [...c.letters].map(pieceWords).join(' or ');
    return `${c.squares.length} squares need a ${what}, but there ${c.available === 1 ? 'is' : 'are'} ${c.available}`;
  }
  /** A square allows several things or any piece, which only Find these
   * pieces takes (a square that must be empty is one Find position takes
   * as it is). */
  const several = $derived(pattern.some((sq) => sq.length > 1 || sq === ANY));

  function isTool(t: Tool, piece?: Piece): boolean {
    if (piece) return tool.kind === 'piece' && tool.piece.kind === piece.kind && tool.piece.color === piece.color;
    if (t.kind === 'mark') return tool.kind === 'mark' && tool.mark === t.mark;
    return tool.kind === t.kind;
  }

  /** The grid's tool, as a letter it puts on squares (or `clear`). */
  const gridTool = $derived(
    tool.kind === 'piece'
      ? letterOf(tool.piece)
      : tool.kind === 'mark'
        ? tool.mark
        : tool.kind === 'delete'
          ? 'clear'
          : null,
  );

  /** Picks a palette letter's tool, or drops it when it's the tool. */
  function pick(l: string) {
    const piece = pieceOf(l);
    const t: Tool = piece ? { kind: 'piece', piece } : { kind: 'mark', mark: l };
    tool = isTool(t, piece ?? undefined) ? { kind: 'pointer' } : t;
  }
</script>

<svelte:window onpointermove={windowMove} onpointerup={windowUp} />

{#snippet palette(color: Color)}
  <div class="palette" role="toolbar" aria-label="{color} pieces">
    {#each palettePieces(color) as piece (piece.kind)}
      {@const n = left.get(letterOf(piece)) ?? 0}
      <button
        class="spare"
        class:selected={isTool(tool, piece)}
        aria-pressed={isTool(tool, piece)}
        aria-label="{color} {piece.kind}, {n} left"
        title="{color} {piece.kind}: drag onto the board, or click to place with clicks"
        onpointerdown={(e) => (onSearch ? gridRef?.startDrag(e, letterOf(piece)) : paletteDown(e, piece))}
        onkeydown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            tool = isTool(tool, piece) ? { kind: 'pointer' } : { kind: 'piece', piece };
          }
        }}
      >
        <!-- base down whichever side, as in the player bars' captures -->
        <svg viewBox="0 0 100 100" aria-hidden="true"
          ><PieceGlyph {piece} {theme} flipped={piece.color === 'silver'} /></svg
        >
        <span class="count" class:over={n < 0} class:none={n === 0}>{n}</span>
      </button>
    {/each}
  </div>
{/snippet}

<main class="editor" aria-label="Position editor">
  <section class="board-area">
    {@render palette(flipped ? 'gold' : 'silver')}
    <div class="board-wrap">
      <div class="board-box" class:placing={tool.kind === 'piece'} class:deleting={tool.kind === 'delete'}>
        {#if onSearch}
          <PatternGrid
            bind:this={gridRef}
            squares={pattern}
            rows={gridRows}
            rankLabels={gridRows.map((row) => String(Math.floor(row[0] / 8) + 1))}
            fileLabels={[...(flipped ? 'hgfedcba' : FILES)]}
            order={ORDER}
            pieceOf={(l) => pieceOf(l)!}
            words={squareWords}
            boardSquare={(i) => i}
            conflicts={clash.flatMap((c) => c.squares)}
            tool={gridTool}
            keyLetter={(e) => (e.key.length === 1 && ORDER.includes(e.key) ? e.key : null)}
            fill
            {flipped}
            {theme}
            label="Pieces to find"
            onChange={(next) => {
              board = EditorBoard.fromPattern(next);
              changed();
            }}
            onPick={pick}
          />
        {:else}
          <Board
            bind:this={boardRef}
            {model}
            {theme}
            {flipped}
            interactive={true}
            pushPending={null}
            lastMove={null}
            coordinates={settings.coordinates === 'none' ? 'traps' : settings.coordinates}
            hoverInput="off"
            positionKey=""
            {marked}
            onStep={() => Promise.resolve(false)}
            {onDrop}
            {onDropOff}
            {onSquareDown}
            legalTargets={() => Promise.resolve([])}
            planRoute={() => Promise.resolve(null)}
          />
        {/if}
      </div>
      {#if onSearch}
        <div class="marks" role="toolbar" aria-label="Square marks">
          {#each MARKS as m (m.mark)}
            <button
              class="spare mark"
              class:selected={isTool({ kind: 'mark', mark: m.mark })}
              aria-pressed={isTool({ kind: 'mark', mark: m.mark })}
              aria-label={m.name}
              title="{m.title}: drag onto a square, or click to place with clicks"
              onpointerdown={(e) => gridRef?.startDrag(e, m.mark)}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  pick(m.mark);
                }
              }}
            >
              <svg viewBox="0 0 100 100" aria-hidden="true"><PatternMark letter={m.mark} /></svg>
            </button>
            <span class="mark-name" aria-hidden="true">{m.name}</span>
          {/each}
        </div>
      {/if}
    </div>
    {@render palette(flipped ? 'silver' : 'gold')}
  </section>

  <aside class="panel">
    <h2>Position editor</h2>
    <div class="tools-row" role="toolbar" aria-label="Tools">
      <button
        aria-pressed={isTool({ kind: 'pointer' })}
        onclick={() => (tool = { kind: 'pointer' })}
        title="Drag pieces to move them, or off the board to remove them"
      >
        Move
      </button>
      <button
        aria-pressed={isTool({ kind: 'delete' })}
        onclick={() => (tool = { kind: 'delete' })}
        title="Click pieces to remove them (a right click always does)"
      >
        Remove
      </button>
    </div>
    {#if !onSearch}
      <fieldset class="side">
        <legend>To move</legend>
        <label><input type="radio" bind:group={side} value="gold" /> <span class="dot gold"></span> Gold</label>
        <label><input type="radio" bind:group={side} value="silver" /> <span class="dot silver"></span> Silver</label>
        <label class="number" title="The move number of the first turn (2 is the first turn after the setups)">
          Move <input
            type="number"
            min="2"
            bind:value={moveNumber}
            onchange={() => (moveNumber = Math.max(2, Math.floor(moveNumber || 2)))}
          />
        </label>
      </fieldset>
    {/if}

    <div class="tools-row">
      <button onclick={startingSetup} title="Both sides' default setups">Starting setup</button>
      <button onclick={clear}>Clear board</button>
      <button onclick={() => (flipped = !flipped)} title="Turn the board around">Flip</button>
      <button onclick={mirror} title="Swap the a and h files (the same position, mirrored)">Mirror</button>
      <button
        onclick={swapColors}
        title="Swap gold and silver and turn the board over, with the other side to move: the same position for the other color"
      >
        Swap colors
      </button>
    </div>

    <div class="status" role="status" aria-live="polite">
      {#if check == null}
        Checking…
      {:else if onSearch}
        <span
          >Search the game database for this position ({side} to move), or for its pieces alone. A square with several pieces
          matches any of them: drop another on it, drag one off, or right-click to clear it. A blank square is anything: mark
          it Empty or Any piece with the marks beside the board to say more. Keys: R C D H M E for gold, r c d h m e for silver,
          . empty, ? any piece, Delete.</span
        >
        {#if clash.length}
          <ul class="problems" aria-label="Contradictions">
            {#each clash as c (c.letters)}<li>No game matches: {clashWords(c)}.</li>{/each}
          </ul>
        {/if}
      {:else if check.problems.length === 0}
        <span class="ok">Ready: {check.label}, {side} to move</span>
      {:else}
        <ul class="problems" aria-label="Problems">
          {#each check.problems as p (p.message)}<li>{p.message}</li>{/each}
        </ul>
      {/if}
    </div>

    {#if !onSearch}
      <label class="field">
        Position (short format)
        <textarea
          class="mono"
          rows="3"
          bind:value={positionText}
          spellcheck="false"
          onfocus={() => (editingText = true)}
          onblur={readText}
          onkeydown={(e) => {
            if (e.key === 'Enter' && !e.shiftKey) {
              e.preventDefault();
              void readText();
            }
            if (e.key === 'Escape') {
              editingText = false;
              positionText = check?.short ?? '';
            }
          }}></textarea>
      </label>
      <div class="tools-row">
        <button
          onclick={() => copy(check?.short)}
          title="Copy the short format, as AEI's setposition and the record's Position tag take it">Copy</button
        >
        <button onclick={() => copy(check?.long)} title="Copy the board diagram (the long format)">Copy diagram</button>
        <button
          onclick={() => copy(check?.setup)}
          title="Copy as two setup moves placing every piece (and 2g pass when silver moves first), as arimaa.com's puzzle pages write positions. The move number isn't kept."
        >
          Copy as setup moves
        </button>
      </div>
      <p class="hint">
        Paste a short position (<code>g [rrrrrrrr…]</code>), a board diagram or setup moves (<code>1g …</code>,
        <code>1s …</code>), then press Enter.
      </p>

      <label class="field">
        Type pieces
        <input
          class="mono"
          bind:value={typed}
          placeholder="Ed4 rc6 Ra2x Hb2n s"
          spellcheck="false"
          onkeydown={(e) => {
            if (e.key === 'Enter') void applyTyped();
          }}
        />
      </label>
      <p class="hint">
        <code>Ed4</code> places, <code>Hb2n</code> moves, <code>Ra2x</code> removes, <code>g</code>/<code>s</code> sets the
        side to move.
      </p>
    {/if}

    {#if error}<p class="error" role="alert">{error}</p>{/if}

    <div class="spacer"></div>
    {#if onSearch}
      <fieldset
        class="side"
        disabled={several}
        title={several
          ? 'Only Find position needs the side to move'
          : 'Find position finds the position with this side to move; Find these pieces either'}
      >
        <legend>Find position with</legend>
        <label><input type="radio" bind:group={side} value="gold" /> <span class="dot gold"></span> Gold to move</label>
        <label
          ><input type="radio" bind:group={side} value="silver" /> <span class="dot silver"></span> Silver to move</label
        >
      </fieldset>
    {/if}
    <div class="actions">
      {#if onSearch}
        <button
          class="primary"
          disabled={check == null || several || clash.length > 0}
          onclick={() => onSearch(spec(), 'exact', [])}
          title={several
            ? 'A square allows several pieces: find these pieces instead'
            : 'The games reaching this position, with this side to move'}
        >
          Find position
        </button>
        <button
          disabled={!pattern.some((sq) => sq !== '') || clash.length > 0}
          onclick={() => onSearch(spec(), 'pieces', board.choices())}
          title="The games where these pieces stand on these squares (any of a square's pieces, or nothing or any piece as marked), whatever else is on the board"
        >
          Find these pieces
        </button>
      {:else}
        <button
          class="primary"
          disabled={!playable}
          onclick={analyse}
          title="Free play from this position, to analyse it"
        >
          Analyse
        </button>
        <button
          disabled={!playable}
          onclick={() => onPlay?.(spec())}
          title="A new game from this position: against an engine, or with a clock"
        >
          Play…
        </button>
      {/if}
      <button
        onclick={onClose}
        title={onSearch ? 'Leave the editor without searching' : 'Leave the editor without starting from this position'}
        >Cancel</button
      >
    </div>
  </aside>

  {#if paletteDrag?.moved}
    <svg
      class="ghost"
      viewBox="0 0 100 100"
      style:left="{paletteDrag.x}px"
      style:top="{paletteDrag.y}px"
      aria-hidden="true"
    >
      <PieceGlyph piece={paletteDrag.piece} {theme} {flipped} />
    </svg>
  {/if}
</main>

<style>
  .editor {
    display: grid;
    grid-template-columns: 1fr minmax(260px, 320px);
    height: 100vh;
    overflow: hidden;
  }
  .board-area {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 12px 16px;
    min-width: 0;
    min-height: 0;
  }
  .board-wrap {
    flex: 1;
    width: 100%;
    container-type: size;
    display: flex;
    justify-content: center;
    align-items: center;
    min-height: 0;
  }
  .board-box {
    position: relative;
    width: min(100cqw, 100cqh);
    height: min(100cqw, 100cqh);
  }
  .board-box.placing :global(svg) {
    cursor: copy;
  }
  .board-box.deleting :global(svg) {
    cursor: not-allowed;
  }
  .palette {
    display: flex;
    gap: 4px;
  }
  .spare {
    position: relative;
    width: 52px;
    height: 52px;
    padding: 2px;
    touch-action: none;
    cursor: grab;
  }
  .spare svg {
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  .spare.selected {
    background: var(--accent);
    border-color: var(--accent);
  }
  .count {
    position: absolute;
    right: 2px;
    bottom: 1px;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }
  .count.none {
    opacity: 0.6;
  }
  .count.over {
    color: var(--warn);
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    background: var(--panel);
    border-left: 1px solid var(--border);
    min-height: 0;
    overflow-y: auto;
  }
  h2 {
    margin: 0;
    font-size: 16px;
  }
  .tools-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .marks {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    margin-left: 8px;
  }
  .mark-name {
    margin-bottom: 10px;
    font-size: 11px;
    color: var(--muted);
    text-align: center;
  }
  .board-wrap:has(.marks) .board-box {
    width: min(100cqw - 72px, 100cqh);
    height: min(100cqw - 72px, 100cqh);
  }
  [aria-pressed='true'] {
    background: var(--accent);
    color: var(--accent-text);
  }
  .side {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
    margin: 0;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .side label {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .number input {
    width: 4.5em;
  }
  .dot {
    display: inline-block;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1px solid rgba(0, 0, 0, 0.4);
  }
  .dot.gold {
    background: #e3b23c;
  }
  .dot.silver {
    background: #c9ced6;
  }
  .status {
    font-size: 13px;
    min-height: 1.5em;
  }
  .ok {
    color: var(--clock-ok);
  }
  .problems {
    margin: 0;
    padding-left: 18px;
    color: var(--warn);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 13px;
  }
  .mono {
    font-family: ui-monospace, monospace;
    font-size: 12px;
  }
  textarea.mono {
    resize: vertical;
    white-space: pre-wrap;
    word-break: break-all;
  }
  .hint {
    margin: -4px 0 0;
    font-size: 12px;
    color: var(--muted);
  }
  .error {
    margin: 0;
    color: var(--warn);
    font-size: 13px;
  }
  .spacer {
    flex: 1;
  }
  .actions {
    display: flex;
    gap: 6px;
  }
  .ghost {
    position: fixed;
    width: 64px;
    height: 64px;
    transform: translate(-50%, -50%);
    pointer-events: none;
    filter: drop-shadow(0 6px 6px rgba(0, 0, 0, 0.35));
    z-index: 10;
  }
</style>
