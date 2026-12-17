<script lang="ts">
  // A pattern square's marker, drawn in a square's 100 units as a piece
  // is: `EMPTY`, a slashed ring (nothing stands here), or `ANY`, a dashed
  // ring with a question mark (some piece, whichever). Dark lines on a
  // pale halo, so they show on any board theme.
  import { ANY } from './patternGrid';

  let { letter }: { letter: string } = $props();
</script>

{#if letter === ANY}
  <g class="mark">
    <circle class="halo" cx="50" cy="50" r="31" />
    <circle class="line" cx="50" cy="50" r="31" stroke-dasharray="12 8" />
    <text class="halo-text" x="50" y="51">?</text>
    <text x="50" y="51">?</text>
  </g>
{:else}
  <g class="mark">
    <circle class="halo" cx="50" cy="50" r="27" />
    <line class="halo" x1="31" y1="69" x2="69" y2="31" />
    <circle class="line" cx="50" cy="50" r="27" />
    <line class="line" x1="31" y1="69" x2="69" y2="31" />
  </g>
{/if}

<style>
  .mark {
    fill: none;
    stroke-linecap: round;
  }
  .halo {
    stroke: rgba(255, 255, 255, 0.85);
    stroke-width: 14;
  }
  .line {
    stroke: #2b2b2b;
    stroke-width: 7;
  }
  text {
    fill: #2b2b2b;
    font:
      700 44px system-ui,
      sans-serif;
    text-anchor: middle;
    dominant-baseline: central;
  }
  .halo-text {
    fill: none;
    stroke: rgba(255, 255, 255, 0.85);
    stroke-width: 8;
    stroke-linejoin: round;
  }
</style>
