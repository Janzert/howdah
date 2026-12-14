<script lang="ts">
  // A time control's text in words, under its field (`aria-describedby`
  // the field to `id`). Nothing for an empty field.
  import { describeTimeControl } from './timeControl';

  let { value, id }: { value: string; id?: string } = $props();
  const words = $derived(value.trim() ? describeTimeControl(value) : null);
</script>

{#if words}
  <p class="tc-words" class:error={'error' in words} {id} aria-live="polite">
    {'error' in words ? words.error : words.lines.map((l) => `${l}.`).join(' ')}
  </p>
{/if}

<style>
  .tc-words {
    margin: 0;
    font-size: 12px;
    line-height: 1.35;
    color: var(--muted);
  }
  .error {
    color: var(--warn);
  }
</style>
