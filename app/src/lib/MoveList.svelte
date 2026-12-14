<script lang="ts">
  import { tick } from 'svelte';
  import { evalTitle, markTitle, shortEval } from './analysis';
  import { api } from './api';
  import { formatClock, formatShort } from '@howdah/board/clock';
  import { describeResult, lineEnd, scoreLimit } from './result';
  import { settings } from './settings.svelte';
  import type { MoveNodeView } from './bindings/MoveNodeView';
  import type { NodeId } from './bindings/NodeId';
  import type { SessionView } from './bindings/SessionView';

  interface Props {
    view: SessionView;
    onGoto: (ply: number) => void;
    onGotoNode: (id: NodeId) => void;
    /** Runs a command, showing its error if it fails. */
    run: (p: Promise<unknown>) => Promise<boolean>;
    /** `performance.now()` when the view arrived, for the live move's time. */
    receivedAt?: number;
    /** Current `performance.now()`, ticked by the parent while a clock runs. */
    now?: number;
  }
  let { view, onGoto, onGotoNode, run, receivedAt = 0, now = 0 }: Props = $props();

  let list: HTMLOListElement;
  let lastCursor = -1;
  let lastLive: SessionView['live'] = null;
  /** The shown move's row as last scrolled to, to tell whether the user
   * has scrolled away from it. */
  let shownRow: Element | null = null;
  /** The list's bottom edge in its content and the content's height, as
   * of its last scroll or change. */
  let bottom = 0;
  let height = 0;
  /** Whether the list was scrolled to its end. */
  const pinned = () => height - bottom < 2;

  function inView(el: Element | null): boolean {
    if (!el || !el.isConnected) return false;
    const r = el.getBoundingClientRect();
    const b = list.getBoundingClientRect();
    return r.bottom > b.top && r.top < b.bottom;
  }

  // Keep the shown move (or the move being entered) in view as it changes.
  // When it changes only because the board follows a match's new move, it
  // is kept in view only if it was: a user who scrolled away to read
  // earlier moves stays there.
  $effect(() => {
    const cursor = view.cursor;
    const live = view.live;
    void view.tree.length;
    const steps = view.turn?.steps.length ?? 0;
    tick().then(() => {
      if (!list) return;
      const moved = cursor !== lastCursor;
      const followed = moved && cursor === live && lastCursor === lastLive && live !== lastLive;
      const wasInView = pinned() || inView(shownRow);
      lastCursor = cursor;
      lastLive = live;
      // At the live move, the row of the move being played below it too.
      const target =
        list.querySelector(steps > 0 ? '.pending' : cursor === live ? '.in-progress' : '.current') ??
        list.querySelector('.current');
      if (steps > 0 || (moved && (!followed || wasInView))) target?.scrollIntoView({ block: 'nearest' });
      shownRow = list.querySelector('.current');
      // The list is one tab stop, the shown move: focus follows it there.
      if (moved && list.contains(document.activeElement)) {
        list.querySelector<HTMLElement>('button.move.current')?.focus({ preventScroll: true });
      }
    });
  });

  // The list changes height when panels open or close below it: keep its
  // bottom edge where it was, so the last rows in view (the move being
  // played, the game's end) stay in view. The edge is recorded at each
  // scroll, which also catches the browser pulling the list down when it
  // grows at the bottom of its scroll. A list scrolled to its end stays
  // there as rows are added below, such as a game's result.
  $effect(() => {
    const record = () => {
      if (list.clientHeight === 0) return;
      bottom = list.scrollTop + list.clientHeight;
      height = list.scrollHeight;
    };
    record();
    const resized = new ResizeObserver(() => {
      // Hidden (a closed tab) it has no height to keep anything in.
      if (list.clientHeight === 0) return;
      list.scrollTop = bottom - list.clientHeight;
      record();
    });
    // A change can land between the list changing height and the resize
    // being seen (the live move's time changes every 50 ms): it keeps the
    // recorded edge then, unless the list was at its end, for the resize
    // to keep.
    const changed = new MutationObserver(() => {
      if (list.clientHeight === 0) return;
      if (!pinned()) {
        height = list.scrollHeight;
        return;
      }
      const end = list.scrollHeight - list.clientHeight;
      if (list.scrollTop < end) list.scrollTop = end;
      record();
    });
    list.addEventListener('scroll', record, { passive: true });
    resized.observe(list);
    changed.observe(list, { childList: true, subtree: true, characterData: true });
    return () => {
      resized.disconnect();
      changed.disconnect();
      list.removeEventListener('scroll', record);
    };
  });

  // Fractions of a second under 10 s, as the clocks show them.
  const fractional = $derived(view.fractionalTimes);

  /** The move's time in the chosen mode, or null when it isn't known. */
  function timeOf(m: MoveNodeView): number | null {
    return settings.moveTimes === 'move' ? m.elapsedMs : m.gameTimeMs;
  }

  /** The time so far of the move being played, in the chosen mode, while
   * its side's clock runs: counted on from the live clock's elapsed time,
   * as the player bars count down. */
  const liveTime = $derived.by(() => {
    const clock = view.clock;
    if (!view.liveLabel || !clock?.running) return null;
    const elapsed = clock.turnElapsedMs + Math.max(0, now - receivedAt);
    if (settings.moveTimes === 'move') return elapsed;
    // The game time so far: the live move's, plus this move's.
    const live = view.live == null ? undefined : byId.get(view.live);
    const before = live ? live.gameTimeMs : 0;
    return before == null ? null : before + elapsed;
  });

  function steps(turn: NonNullable<SessionView['turn']>): string {
    return turn.steps.map((s) => s.notation).join(' ');
  }

  /** How the shown line's game ended, drawn under its final move. */
  const end = $derived(lineEnd(view.tree));

  const byId = $derived(new Map(view.tree.map((m) => [m.id, m])));

  /** The live node and its ancestors: a running match's line. */
  const liveLine = $derived.by(() => {
    const ids = new Set<NodeId>();
    const live = view.live == null ? undefined : byId.get(view.live);
    if (!live || live.result != null) return ids;
    for (let m: MoveNodeView | undefined = live; m; m = byId.get(m.parent)) ids.add(m.id);
    return ids;
  });

  /** Alternatives for the same ply, in order. */
  function siblings(m: MoveNodeView): MoveNodeView[] {
    return view.tree.filter((o) => o.parent === m.parent);
  }

  /** The moves from the start to `m`, as record lines. */
  function lineTo(m: MoveNodeView): string {
    const lines: string[] = [];
    for (let n: MoveNodeView | undefined = m; n; n = byId.get(n.parent)) lines.push(`${n.label} ${n.notation}`);
    return lines.reverse().join('\n') + '\n';
  }

  let menu = $state<{ m: MoveNodeView; x: number; y: number } | null>(null);

  function openMenu(e: MouseEvent, m: MoveNodeView) {
    e.preventDefault();
    menu = { m, x: e.clientX, y: e.clientY };
  }

  function act(f: () => Promise<unknown>) {
    // Start the action before closing the menu: the items read the move
    // from it.
    const done = f();
    menu = null;
    run(done);
  }

  function onWindowKey(e: KeyboardEvent) {
    if (menu && e.key === 'Escape') {
      e.stopPropagation();
      menu = null;
    }
  }
</script>

<!-- The move being played in a match: its number, and the steps
     entered so far when the user is entering it at the live node. -->
{#snippet inProgress(label: string)}
  <div class="pending in-progress">
    {#if settings.moveTimes !== 'off'}
      <span class="time">{liveTime == null ? '' : formatShort(liveTime, fractional)}</span>
    {/if}
    <span class="label">{label}</span>
    <span class="notation"
      >{view.cursor === view.live && view.turn && view.turn.steps.length > 0 ? steps(view.turn) : ''}</span
    >
  </div>
{/snippet}

<svelte:window onkeydowncapture={onWindowKey} onclick={() => (menu = null)} />

<!-- One tab stop, the shown move; the move keys (←/→, ↑/↓, Home, End) go
     through the game from there, and the menu key opens a move's menu. -->
<ol class="moves" class:timed={settings.moveTimes !== 'off'} bind:this={list} aria-label="Moves">
  <li class="start">
    {#each view.startSetups as s, i (s.label)}
      {@const last = i === view.startSetups.length - 1}
      <button
        class="move"
        class:current={last && view.ply === 0}
        tabindex={last && view.ply === 0 ? 0 : -1}
        onclick={() => onGoto(0)}
      >
        {#if settings.moveTimes !== 'off'}<span class="time"></span>{/if}
        <span class="label">{s.label}</span>
        <span class="notation">{s.notation}</span>
      </button>
    {:else}
      <button class="move" class:current={view.ply === 0} tabindex={view.ply === 0 ? 0 : -1} onclick={() => onGoto(0)}>
        {#if settings.moveTimes !== 'off'}<span class="time"></span>{/if}
        <span class="label">start</span>
      </button>
    {/each}
    {#if view.gameComment}<div class="comment game">{view.gameComment}</div>{/if}
  </li>
  {#each view.tree as m (m.id)}
    <li
      class="row"
      class:variation={m.depth > 0}
      class:off-line={!m.onLine}
      class:starts={m.startsVariation}
      style="--depth: {m.depth}"
    >
      {#if m.intro}<div class="comment intro">{m.intro}</div>{/if}
      {#if m.collapsible}
        <button
          class="fold"
          tabindex="-1"
          aria-label={m.folded ? `Unfold the variation from ${m.label}` : `Fold the variation from ${m.label}`}
          aria-expanded={m.folded === 0}
          onclick={() => run(api.toggleCollapsed(m.id))}>{m.folded ? '▸' : '▾'}</button
        >
      {/if}
      <button
        class="move"
        class:current={m.id === view.cursor}
        class:live={m.id === view.live}
        tabindex={m.id === view.cursor ? 0 : -1}
        onclick={() => onGotoNode(m.id)}
        oncontextmenu={(e) => openMenu(e, m)}
      >
        {#if settings.moveTimes !== 'off'}
          {@const t = timeOf(m)}
          <span
            class="time"
            title={t == null ? 'Time not known' : fractional && t < 10_000 ? formatShort(t, true) : formatClock(t)}
            >{t == null ? '' : formatShort(t, fractional)}</span
          >
        {/if}
        <span class="label">{m.label}</span>
        <span class="notation"
          >{m.notation}{#if m.glyphs.length}<span class="glyphs">{m.glyphs.join(' ')}</span>{/if}{#if m.mark}<span
              class="mark"
              class:blunder={m.mark.glyph === '??'}
              class:mistake={m.mark.glyph === '?'}
              class:good={m.mark.glyph === '!'}
              class:brilliant={m.mark.glyph === '!!'}
              class:provisional={m.mark.provisional}
              title={markTitle(m.mark)}>{m.mark.glyph}</span
            >{/if}{#if m.folded}<span class="folded">+{m.folded}</span>{/if}</span
        >
        {#if m.eval}<span class="eval" title={evalTitle(m.eval)}>{shortEval(m.eval)}</span>{/if}
      </button>
      {#if m.comment}<div class="comment">{m.comment}</div>{/if}
      {#if m.mark && m.mark.line.length}
        {@const mark = m.mark}
        <!-- The engine's better line, from the analysis: not in the game
             until one of its moves is clicked. -->
        <div
          class="engine-line"
          role="group"
          aria-label="The engine's line instead of {m.label}"
          title="The engine's line instead, {mark.line
            .map((t) => `${t.label} ${t.notation}`)
            .join(', ')}. Click a move to add the line up to it."
        >
          {#if mark.eval}<span class="engine-eval">{shortEval(mark.eval)}</span>{/if}
          {#each mark.line as t, i (i)}
            <button
              class="engine-turn"
              tabindex="-1"
              onclick={() =>
                run(
                  api.addLine(
                    m.parent,
                    mark.line.slice(0, i + 1).map((x) => x.notation),
                  ),
                )}><span class="engine-label">{t.label}</span> {t.notation}</button
            >
          {/each}
        </div>
      {/if}
      {#if m.id === view.live && view.liveLabel}
        {@render inProgress(view.liveLabel)}
      {:else if m.id === view.cursor && view.turn && view.turn.steps.length > 0}
        <div class="pending">
          {#if settings.moveTimes !== 'off'}<span class="time"></span>{/if}
          <span class="label">…</span>
          <span class="notation">{steps(view.turn)}</span>
        </div>
      {/if}
      {#if m.id === end?.node.id}
        {@const said = describeResult(end.result, scoreLimit(view.gameInfo.timeControls))}
        <div class="marker result">{said.title}. {said.reason}</div>
        {#if end.times}
          <div class="marker" title="The game's length and each side's time, setups included">
            Game {formatClock(end.times.game)} · Gold {formatClock(end.times.gold)} · Silver {formatClock(
              end.times.silver,
            )}
          </div>
        {/if}
      {/if}
    </li>
  {/each}
  {#if view.liveLabel && view.live != null && !byId.has(view.live)}
    <!-- No move played yet: the first setup is under way. -->
    <li>{@render inProgress(view.liveLabel)}</li>
  {:else if view.ply === 0 && view.turn && view.turn.steps.length > 0}
    <li class="pending">
      {#if settings.moveTimes !== 'off'}<span class="time"></span>{/if}
      <span class="label">…</span>
      <span class="notation">{steps(view.turn)}</span>
    </li>
  {/if}
  {#if view.endMarker && !end}
    <li class="marker">{view.endMarker}</li>
  {/if}
</ol>

{#if menu}
  {@const m = menu.m}
  {@const sibs = siblings(m)}
  {@const index = sibs.findIndex((s) => s.id === m.id)}
  {@const protectedLine = liveLine.has(m.id)}
  <div class="menu" role="menu" style="left: {menu.x}px; top: {menu.y}px">
    <button role="menuitem" onclick={() => act(() => api.makeMainLine(m.id))}>Make main line</button>
    {#if m.collapsible}
      <button role="menuitem" onclick={() => act(() => api.toggleCollapsed(m.id))}>
        {m.folded ? 'Unfold variation' : 'Fold variation'}
      </button>
    {/if}
    <button role="menuitem" disabled={index <= 0} onclick={() => act(() => api.promote(m.id))}>Move up</button>
    <button
      role="menuitem"
      disabled={index < 0 || index === sibs.length - 1}
      onclick={() => act(() => api.demote(m.id))}
    >
      Move down
    </button>
    <button role="menuitem" disabled={protectedLine} onclick={() => act(() => api.deleteFrom(m.id))}>
      Delete from here
    </button>
    <hr />
    <button role="menuitem" onclick={() => act(() => api.copyText(`${m.label} ${m.notation}`))}>Copy move</button>
    <button role="menuitem" onclick={() => act(() => api.copyText(lineTo(m)))}>Copy moves to here</button>
  </div>
{/if}

<style>
  .moves {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    overflow-x: hidden;
    font-family: ui-monospace, 'DejaVu Sans Mono', monospace;
    font-size: 13px;
    /* Windows' scrollbar takes its width from the rows (Linux overlays
       one); a thin one leaves room for a four-step move with its time,
       number and eval on one line. */
    scrollbar-width: thin;
    /* Wide enough for "100g". */
    --label-col: 2.5em;
    --gap: 6px;
  }
  .row {
    /* Variations are indented one step per level, with a guide line. */
    position: relative;
    margin-left: calc(var(--depth) * 14px);
  }
  .fold {
    position: absolute;
    left: -14px;
    top: 2px;
    width: 14px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font-size: 10px;
    line-height: 18px;
    cursor: pointer;
  }
  .fold:hover {
    color: inherit;
  }
  .folded {
    color: var(--muted);
  }
  .row.variation {
    border-left: 2px solid var(--border);
    font-size: 12px;
  }
  .row.starts {
    margin-top: 2px;
  }
  .move,
  .pending {
    display: flex;
    gap: var(--gap);
    width: 100%;
    padding: 3px 8px;
    text-align: left;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
    border-radius: 4px;
  }
  .off-line > .move {
    color: var(--muted);
  }
  .move:hover {
    background: var(--hover);
  }
  .move.current {
    background: var(--accent);
    color: var(--accent-text);
  }
  .label {
    flex: 0 0 var(--label-col);
    color: var(--muted);
  }
  /* Times are right-aligned before the move number; comments line up
     with the notation either way. */
  .moves {
    --time-col: 0px;
  }
  .moves.timed {
    --time-col: calc(3.2em + var(--gap));
  }
  .time {
    /* Wide enough for formatShort's five characters. */
    flex: 0 0 3.2em;
    text-align: right;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .current .time {
    color: inherit;
  }
  .current .label {
    color: inherit;
  }
  .mark {
    margin-left: 4px;
    font-weight: 600;
    color: var(--muted);
  }
  .mark.mistake {
    color: var(--warn);
  }
  .mark.blunder {
    color: #d9534f;
  }
  .mark.good {
    color: var(--accent);
  }
  .mark.brilliant {
    color: var(--clock-ok);
  }
  .current .mark {
    color: inherit;
  }
  /* More search may change it. */
  .mark.provisional {
    opacity: 0.55;
    font-weight: 400;
  }
  .eval {
    margin-left: auto;
    color: var(--muted);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .current .eval {
    color: inherit;
  }
  .notation {
    white-space: normal;
    word-break: break-word;
  }
  .glyphs,
  .folded {
    margin-left: 0.4em;
  }
  .glyphs {
    font-weight: bold;
  }
  .comment {
    padding: 0 8px 3px calc(8px + var(--time-col) + var(--label-col) + var(--gap));
    font-family: system-ui, sans-serif;
    font-size: 12px;
    color: var(--muted);
    white-space: pre-wrap;
  }
  .comment.game {
    padding-left: 8px;
  }
  .comment.intro {
    padding-top: 2px;
    padding-left: 8px;
    font-style: italic;
  }
  /* The engine's line under a marked move, dimmed and on one line, as
     a variation would be. */
  .engine-line {
    display: flex;
    gap: 6px;
    align-items: baseline;
    margin: 0 0 2px calc(var(--time-col) + 14px);
    padding: 0 8px 0 6px;
    border-left: 2px dashed var(--border);
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .engine-eval {
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .engine-turn {
    flex: none;
    padding: 0 2px;
    border: 0;
    border-radius: 3px;
    background: none;
    color: inherit;
    font: inherit;
    font-style: italic;
    cursor: pointer;
  }
  .engine-turn:hover {
    background: var(--hover);
    color: var(--text);
  }
  .engine-label {
    opacity: 0.7;
  }
  .pending {
    font-style: italic;
    color: var(--muted);
    cursor: default;
  }
  .marker {
    padding: 3px 8px;
    color: var(--muted);
  }
  .marker.result {
    color: inherit;
    font-weight: 600;
  }
  .menu {
    position: fixed;
    z-index: 50;
    display: flex;
    flex-direction: column;
    min-width: 180px;
    padding: 4px;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 4px 16px rgb(0 0 0 / 0.3);
    font-size: 13px;
  }
  .menu button {
    padding: 5px 10px;
    text-align: left;
    border: 0;
    border-radius: 4px;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .menu button:hover:not(:disabled) {
    background: var(--hover);
  }
  .menu button:disabled {
    color: var(--muted);
    cursor: default;
  }
  .menu hr {
    width: 100%;
    margin: 4px 0;
    border: 0;
    border-top: 1px solid var(--border);
  }
</style>
