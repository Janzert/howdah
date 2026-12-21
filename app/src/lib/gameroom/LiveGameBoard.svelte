<script lang="ts">
  // One live game shown small beside the chat room's log (`livePreviews`):
  // the players with their clocks, the position, and how the game stands,
  // with Watch to open it on a board and a button to hide it. A finished
  // game stays on its final position, with its result, until hidden.
  import type { Color } from '../bindings/Color';
  import MiniBoard from '@howdah/board/board/MiniBoard.svelte';
  import { formatClock, sideTimes } from '@howdah/board/clock';
  import { findTheme } from '@howdah/board/theme';
  import Icon from '../Icon.svelte';
  import { barProps } from '../playerBar';
  import { shortResult } from '../result';
  import { settings } from '../settings.svelte';
  import { livePreviews, type GamePreview } from './livePreview.svelte';
  import { gameroom } from './store.svelte';

  let { preview }: { preview: GamePreview } = $props();

  const theme = $derived(findTheme(settings.board, settings.pieces));
  const view = $derived(preview.view);
  const watch = $derived(preview.watch);

  // Moves slide at the board's speed setting.
  $effect(() => preview.model.setBaseSpeed(settings.stepMs));

  let now = $state(performance.now());
  $effect(() => {
    if (!view?.shownClock?.running) return;
    const timer = setInterval(() => (now = performance.now()), 500);
    return () => clearInterval(timer);
  });

  function player(side: Color) {
    if (!view) return null;
    const bar = barProps(view, side);
    const times = bar.clock && sideTimes(bar.clock, side, now - preview.at);
    return {
      ...bar,
      clock: times ? `${formatClock(times.move)} · ${formatClock(times.reserve)}` : null,
      running: times?.running ?? false,
    };
  }

  const status = $derived.by(() => {
    if (preview.error) return preview.error;
    if (!view) return 'Opening the game…';
    if (view.result) return null;
    if (watch?.state === 'reconnecting') return 'Reconnecting to arimaa.com…';
    if (watch?.state === 'failed') return watch.detail ?? 'Lost the game';
    if (watch?.state === 'ended') return watch.detail ?? 'The game ended';
    return null;
  });

  const result = $derived(view?.result ? shortResult(view.result) : null);

  function watchOnBoard() {
    void gameroom.open(preview.gid);
  }
</script>

{#snippet bar(side: Color)}
  {@const p = player(side)}
  <div class="bar" class:to-move={p?.toMove}>
    <span class="dot {side}"></span>
    <span class="name">{p?.name ?? (side === 'gold' ? 'Gold' : 'Silver')}</span>
    {#if p?.rating}<span class="rating">{p.rating}</span>{/if}
    <span class="spacer"></span>
    {#if p?.clock}<span class="clock" class:running={p.running}>{p.clock}</span>{/if}
  </div>
{/snippet}

<aside class="live-board" aria-label="Game {preview.gid}">
  {@render bar('silver')}
  <div class="board">
    {#if view}<MiniBoard position={view.position} {theme} flipped={false} model={preview.model} />{/if}
  </div>
  {@render bar('gold')}
  {#if result}
    <p class="status" role="status"><strong>{result}</strong></p>
  {:else if status}<p class="status" role="status">{status}</p>{/if}
  <div class="actions">
    <button onclick={watchOnBoard} disabled={gameroom.busy || !view} title="Open the game on a board">Watch</button>
    <span class="spacer"></span>
    <button
      class="bare close"
      onclick={() => livePreviews.close(preview.gid)}
      title="Hide the board"
      aria-label="Hide game {preview.gid}'s board"><Icon name="close" size={14} /></button
    >
  </div>
</aside>

<style>
  .live-board {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    font-size: 13px;
  }
  .board {
    aspect-ratio: 1;
    border-radius: 4px;
    overflow: hidden;
    background: var(--panel);
  }
  .bar {
    display: flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
    padding: 2px 6px;
    border-radius: 6px;
  }
  .bar.to-move {
    background: var(--hover);
    font-weight: 600;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .rating {
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
  }
  .spacer {
    flex: 1;
  }
  .clock {
    font-variant-numeric: tabular-nums;
    color: var(--muted);
    font-weight: 400;
    white-space: nowrap;
  }
  .clock.running {
    color: var(--text);
  }
  .status {
    margin: 0;
    color: var(--muted);
  }
  .status strong {
    color: var(--text);
  }
  .actions {
    display: flex;
    align-items: center;
  }
  .actions button:not(.bare) {
    padding: 2px 10px;
    font-size: 12px;
  }
  .close {
    display: flex;
    padding: 4px;
    border-radius: 6px;
    color: var(--muted);
  }
</style>
