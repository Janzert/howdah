<script lang="ts">
  // The comings and goings between two chat messages on one line
  // (`foldPresence`): who came in, left, came and went, or left and came
  // back. Clicking it shows the events themselves.
  import { presenceText, type ChatItem } from '../chatroom';
  import ChatLine from './ChatLine.svelte';

  let { item, time }: { item: Extract<ChatItem, { type: 'presence' }>; time: (unix: number) => string } = $props();

  let open = $state(false);
  const first = $derived(item.events[0]);
  const last = $derived(item.events[item.events.length - 1]);
  const span = $derived(first.time === last.time ? time(first.time) : `${time(first.time)} to ${time(last.time)}`);
</script>

<div class="line">
  <time class="time" datetime={new Date(first.time * 1000).toISOString()}>{time(first.time)}</time>
  <button
    class="summary"
    aria-expanded={open}
    title="{span}: {item.events.length} comings and goings; click to {open ? 'hide' : 'show'} them"
    onclick={() => (open = !open)}
    ><span class="arrow" aria-hidden="true">{open ? '▾' : '▸'}</span> {presenceText(item)}</button
  >
</div>
{#if open}
  <div class="events">
    {#each item.events as e (e.id)}
      <ChatLine event={e} {time} />
    {/each}
  </div>
{/if}

<style>
  .line {
    display: flex;
    gap: 8px;
  }
  .time {
    flex: none;
    color: var(--muted);
    font-size: 0.86em;
    font-variant-numeric: tabular-nums;
    padding-top: 0.08em;
  }
  .summary {
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    font-style: italic;
    text-align: left;
    cursor: pointer;
  }
  .summary:hover {
    color: var(--text);
  }
  .arrow {
    font-style: normal;
  }
  .events {
    margin-left: 1.5em;
  }
</style>
