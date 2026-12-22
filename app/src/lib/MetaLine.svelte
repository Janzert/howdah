<script lang="ts">
  // A meta line's parts joined with " · ", time controls explained field by field.
  import TimeControl from './TimeControl.svelte';
  import type { MetaPart } from './meta';

  let { parts }: { parts: MetaPart[] } = $props();
</script>

{#each parts as part, i (i)}{#if i > 0}{' · '}{/if}{#if typeof part === 'string'}{part}{:else}{#if part.label}{part.label}{' '}{/if}<TimeControl
      tc={part.tc}
      arimaaCom={part.arimaaCom}
    />{/if}{/each}
