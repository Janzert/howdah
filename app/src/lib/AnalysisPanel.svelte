<script lang="ts">
  // The analysis section of the side panel: the source shown and its
  // engine (running or not), depth, eval and speed, the principal variation
  // as one chip per turn (hover previews the position after it, click adds
  // the PV up to it), and the engine's output.
  import { onMount } from 'svelte';
  import {
    enginesWithoutLines,
    sourceLabel,
    evalTitle,
    formatEval,
    formatRabbits,
    nodesPerSecond,
    pvMoves,
    RUN_MINUTES,
    runEndText,
    runMinutesText,
    shortEval,
    sweepText,
  } from './analysis';
  import { api, errorMessage } from './api';
  import AnalysisLinkNote from './AnalysisLinkNote.svelte';
  import Icon from './Icon.svelte';
  import type { AnalysisLine } from './bindings/AnalysisLine';
  import type { AnalysisMode } from './bindings/AnalysisMode';
  import type { AnalysisView } from './bindings/AnalysisView';
  import type { Color } from './bindings/Color';
  import type { EngineOption } from './bindings/EngineOption';
  import type { EngineSpec } from './bindings/EngineSpec';
  import type { PositionView } from './bindings/PositionView';
  import type { SessionView } from './bindings/SessionView';
  import MiniBoard from '@howdah/board/board/MiniBoard.svelte';
  import { on } from './events';
  import GameOptionsDialog from './GameOptionsDialog.svelte';
  import type { Theme } from '@howdah/board/theme';

  interface Props {
    view: SessionView;
    /** The latest update from the engine. */
    analysis: AnalysisView | null;
    /** The line shown for the board's node, and whether it's from an earlier visit. */
    line: AnalysisLine | null;
    stored: boolean;
    engines: EngineSpec[];
    theme: Theme;
    flipped: boolean;
    /** Match engines are thinking too, on the same CPU. */
    sharesCpu: boolean;
    /** The installed engine Start runs for the shown source; null when its
     * engine isn't installed. */
    startEngine: EngineSpec | null;
    /** Runs engine `id` (an engine id). */
    onEngine: (id: string) => void;
    /** Shows a source's stored lines. */
    onSource: (source: string) => void;
    /** A run over the game's time last chosen, in minutes (0: until stopped). */
    minutes: number;
    /** Switches to a run over the game of `minutes`, or to the shown position. */
    onMode: (mode: AnalysisMode, minutes: number) => void;
    /** Adds the PV up to turn `index` as a line. */
    onAdd: (line: AnalysisLine, index: number) => void;
    preview: (line: AnalysisLine, index: number) => Promise<PositionView>;
    /** Starts going through the game's mistakes. */
    onLearn: () => void;
    /** The side at the bottom of the board, whose mistakes come first. */
    bottom: Color;
    /** Runs a command, showing its error if it fails. */
    run: (p: Promise<unknown>) => Promise<boolean>;
  }
  let {
    view,
    analysis,
    line,
    stored,
    engines,
    theme,
    flipped,
    sharesCpu,
    startEngine,
    onEngine,
    onSource,
    minutes,
    onMode,
    onAdd,
    preview,
    onLearn,
    bottom,
    run,
  }: Props = $props();

  const running = $derived(view.analysisEngine != null);
  /** Installed engines the game has no lines from, after the sources. */
  const spare = $derived(enginesWithoutLines(engines, view.analysisSources));
  /** The picker's value: `s:` and a source, or `e:` and a running engine
   * that has no lines here yet. */
  const picked = $derived.by(() => {
    const shown = view.shownSource;
    if (shown != null && view.analysisSources.some((s) => s.source === shown)) return `s:${shown}`;
    if (view.analysisEngine != null) return `e:${view.analysisEngine}`;
    if (startEngine && spare.some((e) => e.id === startEngine.id)) return `e:${startEngine.id}`;
    return '';
  });

  function pick(value: string) {
    if (value.startsWith('s:')) onSource(value.slice(2));
    else if (value.startsWith('e:')) onEngine(value.slice(2));
  }

  // The mode menu: a run over the game with each time, or the position.
  const modeValue = $derived(view.analysisMode === 'position' ? 'p' : `g:${minutes}`);
  const runChoices = $derived(RUN_MINUTES.includes(minutes) ? RUN_MINUTES : [...RUN_MINUTES, minutes]);

  function pickMode(value: string) {
    if (value === 'p') onMode('position', minutes);
    else onMode('game', Number(value.slice(2)));
  }
  const marked = $derived(view.tree.filter((m) => m.depth === 0 && m.mark));
  const marks = $derived(marked.length);
  const provisional = $derived(marked.filter((m) => m.mark?.provisional).length);

  const engine = $derived(engines.find((e) => e.id === view.analysisEngine));
  let showOptions = $state(false);

  /** Runs an API call for the options dialog: an error message, or null. */
  async function attempt(call: Promise<void>): Promise<string | null> {
    try {
      await call;
      return null;
    } catch (e) {
      return errorMessage(e);
    }
  }

  const MAX_LINES = 200;
  let log = $state<string[]>([]);
  onMount(() => {
    const unlisten = on('analysis://update', (u) => {
      if (u.log.length === 0) return;
      log.push(...u.log);
      if (log.length > MAX_LINES) log.splice(0, log.length - MAX_LINES);
    });
    return () => {
      unlisten.then((f) => f());
    };
  });

  const phase = $derived(
    running ? (analysis?.state ?? 'starting') : analysis?.state === 'failed' ? 'failed' : 'stopped',
  );
  const nps = $derived(line ? nodesPerSecond(line) : null);
  const beforeSteps = $derived((view.turn?.steps.length ?? 0) > 0);

  const status = $derived.by(() => {
    switch (phase) {
      case 'starting':
        return `Starting ${analysis?.engine ?? 'the engine'}…`;
      case 'searching':
      case 'finished': {
        const parts = [phase === 'finished' ? `Done: ${analysis?.label ?? ''}` : `Searching ${analysis?.label ?? ''}`];
        if (stored && line?.depth) parts.push(`stored, depth ${line.depth}`);
        if (beforeSteps) parts.push('before your steps');
        return parts.join(' · ');
      }
      case 'idle':
        return 'The game is over here.';
      case 'failed':
        return analysis?.detail ?? 'The engine failed.';
      case 'off':
      case 'stopped': {
        const parts = [
          ...(view.runEnd ? [runEndText(view.runEnd, minutes)] : []),
          !line
            ? view.analysisSources.length
              ? 'Not searched here'
              : 'No stored analysis for this game'
            : line.depth
              ? `Stored, depth ${line.depth}`
              : 'Stored',
        ];
        if (!startEngine && view.shownSource != null) parts.push('its engine isn’t installed');
        return parts.join(' · ');
      }
    }
  });

  // While the pointer is over the PV, its chips hold still: the line it
  // entered stays shown (for the same node) until it leaves.
  let held = $state<AnalysisLine | null>(null);
  const pvLine = $derived(held && line && held.node === line.node ? held : line);
  $effect(() => {
    if (!line) held = null;
  });

  // The hover preview: the position after a turn of a line (the PV, or
  // the line from before the shown move).
  let hovered = $state<{ line: AnalysisLine; index: number; top: number; position: PositionView | null } | null>(null);
  const cache = new Map<string, PositionView>();
  /** The preview's height in pixels: a 220px board, padding and caption. */
  const PREVIEW_HEIGHT = 250;
  let panel: HTMLElement;

  // Adding a line shows its end, and the chip under the pointer may go
  // without a mouseleave: the preview goes with the shown move.
  const shown = $derived(`${view.cursor}|${view.tree.length}`);
  $effect(() => {
    void shown;
    hovered = null;
  });

  /** Adds a line up to `index` (a chip's click), closing the preview. */
  function add(l: AnalysisLine, index: number) {
    hovered = null;
    onAdd(l, index);
  }

  async function hover(l: AnalysisLine | null, index: number, chip: HTMLElement) {
    if (!l) return;
    // Beside the chip, but kept inside the window.
    const top =
      Math.max(8, Math.min(chip.getBoundingClientRect().top, window.innerHeight - PREVIEW_HEIGHT - 8)) -
      panel.getBoundingClientRect().top;
    const key = `${l.node}|${pvMoves(l, index).join(',')}`;
    hovered = { line: l, index, top, position: cache.get(key) ?? null };
    if (hovered.position) return;
    try {
      const position = await preview(l, index);
      cache.set(key, position);
      if (hovered?.index === index && hovered.line === l) hovered = { line: l, index, top, position };
    } catch {
      /* the line changed under the pointer; no preview */
    }
  }

  function scrollToEnd(node: HTMLElement, _lines: unknown) {
    const go = () => (node.scrollTop = node.scrollHeight);
    go();
    return { update: go };
  }
</script>

<section class="analysis" bind:this={panel} aria-label="Analysis">
  {#if view.sweep}
    <div class="sweep">
      {#if view.sweep.phase === 'quick'}
        <progress max={view.sweep.total} value={view.sweep.done} aria-label="Game analysis"></progress>
      {/if}
      <span class="sweep-text" title="Click the graph to have a move searched next">{sweepText(view.sweep)}</span>
    </div>
  {/if}
  {#if line && phase !== 'failed'}
    <div class="stats">
      {#if line.eval}<span class="eval" title={evalTitle(line.eval)}>{formatEval(line.eval)}</span>{/if}
      {#if line.eval?.kind === 'centiRabbits' && line.eval.chance != null}<span>{formatRabbits(line.eval.value)}</span
        >{/if}
      {#if line.depth}<span>depth {line.depth}</span>{/if}
      {#if nps}<span>{nps} n/s</span>{/if}
    </div>
  {/if}
  <div class="status-row">
    <p class="status" class:failed={phase === 'failed'} role="status">{status}</p>
    {#if marks}
      <button
        class="small"
        title={provisional
          ? `Add the marks to the game, with the engine's better lines as variations. ${provisional} of them may change with more search.`
          : "Add the marks to the game, with the engine's better lines as variations"}
        onclick={() => run(api.annotateGame())}
        >Add {marks}
        {marks === 1 ? 'mark' : 'marks'}</button
      >
    {/if}
    {#if !view.retro && view.mistakes[0] + view.mistakes[1] > 0}
      <button
        class="small"
        title={bottom === 'gold'
          ? 'Look for better moves where Gold, at the bottom of the board, went wrong (? and ??); then Silver. Flip the board to start with Silver.'
          : 'Look for better moves where Silver, at the bottom of the board, went wrong (? and ??); then Gold. Flip the board to start with Gold.'}
        onclick={onLearn}>Review mistakes</button
      >
    {/if}
  </div>
  {#if view.priorAnalysis}
    {@const prior = view.priorAnalysis}
    <!-- What the engine would have played instead of the shown move. -->
    <div class="prior" role="group" aria-label="The engine's line before {prior.label}">
      <span class="prior-label">For {prior.label}</span>
      {#if !prior.line}
        <span class="prior-none">not searched</span>
      {:else}
        {@const before = prior.line}
        {#if before.eval}<span class="prior-eval" title={evalTitle(before.eval)}>{shortEval(before.eval)}</span>{/if}
        {#if prior.agrees}
          <span class="prior-none">the engine's choice too</span>
        {:else}
          {#each before.pv as turn, i (i)}
            <button
              class="chip"
              title="The engine's choice instead: add the line up to here"
              onclick={() => add(before, i)}
              onmouseenter={(e) => hover(before, i, e.currentTarget)}
              onmouseleave={() => (hovered = null)}
              onfocus={(e) => hover(before, i, e.currentTarget)}
              onblur={() => (hovered = null)}
            >
              <span class="label">{turn.label}</span>
              {turn.notation}
            </button>
          {/each}
        {/if}
      {/if}
    </div>
  {/if}
  {#if sharesCpu}<p class="note">Shares the CPU with the match engines.</p>{/if}
  <AnalysisLinkNote {view} />
  {#if pvLine && pvLine.pv.length && phase !== 'failed'}
    <div
      class="pv"
      role="group"
      aria-label="Principal variation"
      onmouseenter={() => (held = line)}
      onmouseleave={() => (held = null)}
    >
      {#each pvLine.pv as turn, i (i)}
        <button
          class="chip"
          title="Add the line up to here"
          onclick={() => add(pvLine, i)}
          onmouseenter={(e) => hover(pvLine, i, e.currentTarget)}
          onmouseleave={() => (hovered = null)}
          onfocus={(e) => hover(pvLine, i, e.currentTarget)}
          onblur={() => (hovered = null)}
        >
          <span class="label">{turn.label}</span>
          {turn.notation}
        </button>
      {/each}
    </div>
  {/if}
  {#if hovered?.position}
    <div class="preview" style:top="{hovered.top}px" aria-hidden="true">
      <MiniBoard position={hovered.position} {theme} {flipped} />
      <div class="caption">after {hovered.line.pv[hovered.index]?.label}</div>
    </div>
  {/if}
  {#if log.length}
    <details>
      <summary>Engine output</summary>
      <div class="log" use:scrollToEnd={log.length}>
        {#each log as text, i (i)}
          <div>{text}</div>
        {/each}
      </div>
    </details>
  {/if}
  <!-- At the bottom: the panel grows upward as the PV changes length, so
       the controls stay put. -->
  <header>
    <select
      class="engine"
      aria-label="Analysis source"
      title="Whose analysis to show: the engines with lines in this game, then the installed engines without any"
      value={picked}
      onchange={(e) => pick((e.target as HTMLSelectElement).value)}
    >
      {#if picked === ''}<option value="" disabled>source…</option>{/if}
      {#if view.analysisSources.length}
        <optgroup label="In this game">
          {#each view.analysisSources as s (s.source)}
            <option value="s:{s.source}" title={s.source}>{sourceLabel(engines, s)} ({s.lines})</option>
          {/each}
        </optgroup>
      {/if}
      {#if spare.length}
        <optgroup label="Engines">
          {#each spare as e (e.id)}
            <option value="e:{e.id}">{e.name}</option>
          {/each}
        </optgroup>
      {/if}
    </select>
    {#if running}
      <button class="small" onclick={() => run(api.setAnalysis(null))} title="Stop the engine, keeping what it found"
        >Stop</button
      >
    {:else if startEngine}
      <button class="small" onclick={() => onEngine(startEngine.id)} title="Run {startEngine.name} again">Start</button>
    {:else if engines.length}
      <select
        class="start-with"
        aria-label="Start an engine"
        value=""
        onchange={(e) => onEngine((e.target as HTMLSelectElement).value)}
      >
        <option value="" disabled>Start…</option>
        {#each engines as e (e.id)}
          <option value={e.id}>{e.name}</option>
        {/each}
      </select>
    {/if}
    <select
      class="mode"
      aria-label="Analysis mode"
      title="What the engine searches. Game: a quick look at every position of the main line, then more search where the evals or marks are unsettled, in the time chosen; the engine stops when it's done. Position: the position shown, until the board moves on."
      value={modeValue}
      onchange={(e) => pickMode((e.target as HTMLSelectElement).value)}
    >
      <optgroup label="Game">
        {#each runChoices as m (m)}
          <option value="g:{m}">Game, {runMinutesText(m)}</option>
        {/each}
      </optgroup>
      <option value="p">Position</option>
    </select>
    {#if engine}
      {@const n = view.analysisOptions.length}
      <button
        class="small options"
        aria-label="Engine options"
        title="Change the analysis engine's options, or use its buttons"
        onclick={() => (showOptions = true)}><Icon name="gear" size={14} />{n ? ` ${n}` : ''}</button
      >
    {/if}
  </header>
</section>
{#if showOptions && engine}
  <GameOptionsDialog
    {engine}
    scope="analysis"
    current={view.analysisOptions}
    running
    onApply={(options: EngineOption[]) => attempt(api.setAnalysisOptions(options))}
    onPress={(name) => attempt(api.pressEngineButton(null, name))}
    onClose={() => (showOptions = false)}
  />
{/if}

<style>
  .analysis {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 4px;
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 6px;
    font-size: 13px;
  }
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 2px;
    padding-top: 6px;
    border-top: 1px solid var(--border);
  }
  select {
    font: inherit;
    font-size: 12px;
    max-width: 150px;
    padding: 1px 4px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg);
    color: var(--text);
  }
  .engine {
    flex: 1;
    min-width: 6em;
  }
  .start-with,
  .mode {
    min-width: 0;
  }
  .small {
    font-size: 12px;
    padding: 1px 8px;
    white-space: nowrap;
  }
  .options {
    display: flex;
    align-items: center;
    margin-left: auto;
    padding: 1px 5px;
  }
  .sweep {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  .sweep progress {
    flex: 1;
    min-width: 0;
  }
  .sweep-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .stats {
    display: flex;
    gap: 10px;
    align-items: baseline;
    font-family: ui-monospace, 'DejaVu Sans Mono', monospace;
    font-size: 12px;
    color: var(--muted);
  }
  .eval {
    font-size: 15px;
    font-weight: 600;
    color: var(--text);
  }
  .status,
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .status.failed {
    color: var(--warn);
  }
  .status-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .status-row .status {
    /* Buttons that don't leave it room to read go under it. */
    flex: 1 1 11em;
    min-width: 0;
  }
  /* The engine's line before the shown move: one line, cut off at the
     edge (hover a move for its position). */
  .prior {
    display: flex;
    align-items: baseline;
    gap: 3px;
    overflow: hidden;
    white-space: nowrap;
    font-size: 12px;
    color: var(--muted);
  }
  .prior .chip {
    flex: none;
  }
  .prior-label {
    margin-right: 3px;
  }
  .prior-eval {
    margin-right: 3px;
    font-family: ui-monospace, 'DejaVu Sans Mono', monospace;
    font-size: 11px;
    color: var(--text);
  }
  .prior-none {
    font-style: italic;
  }
  .pv {
    display: flex;
    flex-wrap: wrap;
    gap: 3px;
    max-height: 120px;
    overflow-y: auto;
  }
  .chip {
    font-family: ui-monospace, 'DejaVu Sans Mono', monospace;
    font-size: 11px;
    padding: 1px 5px;
    border-radius: 4px;
  }
  .chip .label {
    color: var(--muted);
  }
  .preview {
    position: absolute;
    right: calc(100% + 18px);
    width: 220px;
    z-index: 10;
    padding: 4px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.25);
    pointer-events: none;
  }
  .preview :global(svg) {
    aspect-ratio: 1;
  }
  .caption {
    text-align: center;
    font-size: 11px;
    color: var(--muted);
  }
  details summary {
    font-size: 12px;
    color: var(--muted);
    cursor: pointer;
  }
  .log {
    font-family: ui-monospace, 'DejaVu Sans Mono', monospace;
    font-size: 11px;
    max-height: 110px;
    overflow-y: auto;
    color: var(--muted);
    word-break: break-word;
  }
</style>
