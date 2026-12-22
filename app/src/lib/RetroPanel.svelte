<script lang="ts">
  // Learning from a side's mistakes (Session::start_retro): the backend
  // picks the positions and judges the moves tried; this says where things
  // stand and offers what can be done.
  import { api } from './api';
  import type { RetroAction } from './bindings/RetroAction';
  import type { RetroView } from './bindings/RetroView';
  import Icon from './Icon.svelte';
  import { otherSideText, retroAway, retroCount, retroText } from './retro';

  interface Props {
    retro: RetroView;
    run: (p: Promise<unknown>) => Promise<boolean>;
  }
  let { retro, run }: Props = $props();

  const text = $derived(retroText(retro));
  const away = $derived(retroAway(retro));
  const act = (action: RetroAction) => run(api.retroAction(action));
</script>

<section class="retro" aria-label="Learn from mistakes">
  <div class="head">
    <span class="dot {retro.side}"></span>
    <strong>Learn from mistakes</strong>
    <span class="count">{retroCount(retro)}</span>
    <button class="close" aria-label="Stop learning from mistakes" title="Close" onclick={() => act('close')}
      ><Icon name="close" size={14} /></button
    >
  </div>
  <div class="status {retro.status}" role="status" aria-live="polite">
    <p class="what">{text.head}</p>
    {#if text.body}<p>{text.body}</p>{/if}
  </div>
  <div class="buttons">
    {#if away}
      <button class="primary" onclick={() => act('resume')} title="Back to the position to solve">Resume</button>
    {/if}
    {#if retro.solving}
      <button onclick={() => act('answer')} title="Add the engine’s line to the move list and show its first move"
        >Show answer</button
      >
      <button onclick={() => act('skip')} title="Leave this one and go on to the next">Skip</button>
    {:else if retro.status !== 'done' || retro.done < retro.total}
      <button class="primary" onclick={() => act('next')}>Next</button>
    {:else}
      {#if retro.total}<button onclick={() => act('again')}>Do it again</button>{/if}
      <button onclick={() => act('otherSide')}>{otherSideText(retro)}</button>
    {/if}
  </div>
</section>

<style>
  .retro {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    font-size: 13px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .count {
    margin-left: auto;
    color: var(--muted);
    font-size: 12px;
  }
  .close {
    display: flex;
    padding: 2px;
  }
  .dot {
    flex: none;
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
  p {
    margin: 0;
  }
  .what {
    font-weight: 600;
  }
  .right .what {
    color: var(--clock-ok);
  }
  .wrong .what {
    color: var(--warn);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 2px;
  }
</style>
