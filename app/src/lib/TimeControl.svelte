<script lang="ts">
  // A time control as written, each field with its meaning as a tooltip.
  // Text that isn't one shows as it is. `arimaaCom` for an arimaa.com
  // game's, read as its server does.
  import { timeControlPieces } from './timeControl';

  let { tc, arimaaCom = false }: { tc: string; arimaaCom?: boolean } = $props();
  const pieces = $derived(timeControlPieces(tc, arimaaCom));
</script>

{#if pieces}<span class="tc"
    >{#each pieces as p, i (i)}{#if p.tip}<span title={p.tip}>{p.text}</span>{:else}{p.text}{/if}{/each}</span
  >{:else}{tc}{/if}
