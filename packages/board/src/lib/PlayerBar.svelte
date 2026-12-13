<script lang="ts">
  import PieceGlyph from './board/PieceGlyph.svelte';
  import { formatClock, formatFractional, sideTimes } from './clock';
  import { SQ } from './geometry';
  import type { Theme } from './theme';
  import type { ClockView, Color, PieceKind } from './types';

  interface Props {
    side: Color;
    name: string;
    rating?: string | null;
    /** The player is an engine. */
    engine?: boolean;
    /** The clocks shown (live, or worked out for a past move); null for none. */
    clock: ClockView | null;
    /** This side is to move in the shown position. */
    toMove: boolean;
    thinking?: boolean;
    /** The opponent's pieces off the board, strongest first. */
    captured: PieceKind[];
    /** This side's own pieces off the board (the other bar's captures),
     * strongest first. Given, the captures are split in two: the ones the
     * other side hasn't matched with a capture of the same kind, then the
     * matched ones. */
    traded?: PieceKind[];
    /** `performance.now()` when `clock` arrived, for local clock ticking. */
    receivedAt: number;
    /** Current `performance.now()`, updated by the parent's ticker. */
    now: number;
    theme: Theme;
    /** The player has left the table (a server's game). */
    away?: boolean;
  }
  let {
    side,
    name,
    rating = null,
    engine = false,
    clock,
    toMove,
    thinking = false,
    captured: lost,
    traded = [],
    receivedAt,
    now,
    theme,
    away = false,
  }: Props = $props();

  // The opponent's pieces this side has taken off the board (captures
  // include a side's own pieces lost on traps, so this is material, not who
  // made the capture). Rabbits are grouped with a count, since there can be
  // up to eight; other kinds (at most two) are repeated. Captures matched
  // by one of the same kind the other side made come second, apart.
  const opponent = $derived<Color>(side === 'gold' ? 'silver' : 'gold');
  const icons = (kinds: PieceKind[]) => {
    const groups: { kind: PieceKind; n: number }[] = [];
    for (const kind of kinds) {
      const last = groups[groups.length - 1];
      if (kind === 'rabbit' && last?.kind === kind) last.n++;
      else groups.push({ kind, n: 1 });
    }
    return groups;
  };
  const split = $derived.by(() => {
    const left = [...traded];
    const unmatched: PieceKind[] = [];
    const matched: PieceKind[] = [];
    for (const kind of lost) {
      const i = left.indexOf(kind);
      if (i < 0) unmatched.push(kind);
      else {
        left.splice(i, 1);
        matched.push(kind);
      }
    }
    return { unmatched: icons(unmatched), matched: icons(matched) };
  });
  // The words count every kind ("2 dogs"), not only rabbits. The tooltip
  // names only the pieces, since the bar says whose they are; the screen
  // reader's label spells it all out.
  const counted = $derived.by(() => {
    const groups: { kind: PieceKind; n: number }[] = [];
    for (const kind of lost) {
      const last = groups[groups.length - 1];
      if (last?.kind === kind) last.n++;
      else groups.push({ kind, n: 1 });
    }
    return groups;
  });
  const capturedNames = (color: string) =>
    counted.map((g) => (g.n > 1 ? `${g.n} ${color}${g.kind}s` : `${color}${g.kind}`)).join(', ');
  const capturedLabel = $derived(`captured: ${capturedNames(`${opponent} `)}`);
  const capturedTitle = $derived.by(() => {
    const names = capturedNames('');
    return names.charAt(0).toUpperCase() + names.slice(1);
  });

  // Colored by the time left for the turn, reserve included: counting
  // down while running, otherwise what the side's next turn will have.
  const times = $derived(clock ? sideTimes(clock, side, now - receivedAt) : null);
  const fractional = $derived(clock?.[side]?.fractional ?? false);
</script>

{#snippet time(ms: number, running: boolean)}
  {#if fractional}
    {@const shown = formatFractional(ms, running)}
    {shown.text}<span class="spare" aria-hidden="true">{shown.spare}</span>
  {:else}
    {formatClock(ms)}
  {/if}
{/snippet}

{#snippet capGroup(groups: { kind: PieceKind; n: number }[])}
  {#each groups as g, i (i)}
    <span class="cap">
      <!-- base down whichever side: a silver piece drawn as on a
           turned board, where its home row is at the bottom -->
      <svg viewBox="0 0 {SQ} {SQ}" aria-hidden="true">
        <PieceGlyph piece={{ color: opponent, kind: g.kind }} {theme} flipped={opponent === 'silver'} />
      </svg>
      {#if g.n > 1}<span class="count">×{g.n}</span>{/if}
    </span>
  {/each}
{/snippet}

<div class="bar" class:active={toMove}>
  <span class="dot {side}"></span>
  <span class="name" title={name}>
    {name}
    {#if rating}<span class="rating" title="Rating">{rating}</span>{/if}
    {#if engine}<span class="tag">engine</span>{/if}
    {#if away}<span class="tag away" title="Not at the table; the clock keeps running">away</span>{/if}
  </span>
  {#if thinking}<span class="thinking">thinking…</span>{/if}
  {#if lost.length > 0}
    <span class="captured" role="img" aria-label={capturedLabel} title={capturedTitle}>
      {@render capGroup(split.unmatched)}
      {#if split.matched.length > 0}
        <span class="matched">{@render capGroup(split.matched)}</span>
      {/if}
    </span>
  {/if}
  <span class="spacer"></span>
  {#if times}
    <span
      class="clock {times.level}"
      class:running={times.running}
      title={times.used
        ? clock?.past
          ? 'time this move took · reserve after it'
          : 'time the last move took · reserve'
        : times.fullReserve != null
          ? `move time · reserve this turn can use (${formatClock(times.fullReserve)} in all)`
          : clock?.past
            ? 'move time · reserve at this move'
            : 'move time · reserve'}
    >
      <span class="move" class:used={times.used}>{@render time(times.move, times.running)}</span>
      <span class="sep">·</span>
      <span class="reserve">{@render time(times.reserve, times.running)}</span>
    </span>
  {/if}
</div>

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    row-gap: 2px;
    align-items: center;
    gap: 8px;
    padding: 4px 8px;
    border-radius: 6px;
    min-height: 28px;
    font-size: 14px;
  }
  .bar.active {
    background: var(--hover);
  }
  .dot {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1px solid rgba(0, 0, 0, 0.4);
    flex: none;
  }
  .dot.gold {
    background: #e3b23c;
  }
  .dot.silver {
    background: #c9ced6;
  }
  /* The bar's height must not change as pieces are captured: the board is
     sized from the height the bars leave, so a bar that wrapped to a second
     row shrank the board mid-game. So the captures never decide whether the
     bar wraps (their flex basis is 0): they take the room left beside the
     clock first, up to their full width, then the name shortens (from its
     full width down to 4em), then the captures' icons shrink, and last
     they're cut off (the tooltip and label still list them all). Only the
     name's 4em and the clock wrap the bar, at widths too narrow for both. */
  .name {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    flex: 1000 1 4em;
    max-width: max-content;
    /* The captures' height, so a wrapped bar's row doesn't grow with the first. */
    line-height: 24px;
  }
  .tag.away {
    color: var(--warn);
  }
  .rating {
    font-size: 12px;
    font-weight: 400;
    color: var(--muted);
    margin-left: 4px;
  }
  .tag {
    font-size: 10px;
    font-weight: 400;
    color: var(--muted);
    border: 1px solid var(--border);
    border-radius: 3px;
    padding: 0 3px;
    margin-left: 4px;
  }
  .thinking {
    font-size: 12px;
    color: var(--muted);
    animation: pulse 1.2s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.4;
    }
  }
  .captured {
    display: flex;
    align-items: center;
    gap: 0 4px;
    flex: 1000000 1 0;
    max-width: max-content;
    min-width: 0;
    overflow: hidden;
  }
  /* Icons and counts are laid out together, so only the icons shrink. */
  .cap {
    display: contents;
  }
  .cap svg {
    flex: 0 1 24px;
    width: 24px;
    min-width: 10px;
    height: 24px;
  }
  /* The traded pieces, after the material difference: laid out with it,
     so they shrink alike, and faded. */
  .matched {
    display: contents;
  }
  .matched .cap svg {
    opacity: 0.5;
  }
  .count {
    flex: none;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    margin-left: -3px;
  }
  /* Takes what's left once the name and the captures have their full
     widths. */
  .spacer {
    flex: 1;
  }
  .thinking,
  .clock {
    white-space: nowrap;
    flex: none;
  }
  .clock {
    font-family: ui-monospace, 'DejaVu Sans Mono', monospace;
    font-size: 15px;
    color: var(--muted);
    padding: 1px 6px;
    border-radius: 4px;
  }
  .clock.running {
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border);
  }
  /* An idle clock stays muted until it's short of time. */
  .clock.running.ok {
    color: var(--clock-ok);
  }
  .clock.warn {
    color: var(--clock-warn);
  }
  .clock.low {
    color: var(--warn);
  }
  .sep {
    opacity: 0.5;
  }
  .spare {
    visibility: hidden;
  }
  /* The time the last move took stands out from the clocks' other times. */
  .move.used {
    color: var(--text);
  }
</style>
