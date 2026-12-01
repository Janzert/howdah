<script lang="ts">
  import type { Piece } from '../types';
  import { SQ } from '../geometry';
  import { GLYPH_SIZE_DEFAULTS, pieceLetter, type Theme } from '../theme';

  /** `flipped`: the board is turned (silver at the bottom), which turns
   * a flat-backed piece's back to face its own home row still. */
  let { piece, theme, flipped = false }: { piece: Piece; theme: Theme; flipped?: boolean } = $props();

  const letter = $derived(pieceLetter(piece));
  const C = SQ / 2;
</script>

{#if theme.pieces.kind === 'image'}
  {@const size = SQ * (theme.pieces.scale ?? 1)}
  {@const srcs = (flipped && theme.pieces.turnedSrcs) || theme.pieces.srcs}
  <image href={srcs[letter]} x={(SQ - size) / 2} y={(SQ - size) / 2} width={size} height={size} />
{:else}
  {@const c = piece.color === 'gold' ? theme.pieces.gold : theme.pieces.silver}
  {@const s = { ...GLYPH_SIZE_DEFAULTS, ...theme.pieces.sizes?.[piece.kind] }}
  <!-- The border sits inside the radius, so `radius` is the disc's full size. -->
  {@const r = s.radius - s.stroke / 2}
  <!-- A flat back moves the letter forward, toward the middle of what's left. -->
  {@const shift = s.flatBack < 1 ? (r * (1 - Math.max(-0.9, s.flatBack))) / 2 : 0}
  <!-- Which way is forward on the board: up (-1) or down (1). -->
  {@const forward = (piece.color === 'silver') !== flipped ? 1 : -1}
  {#if s.flatBack < 1}
    <!-- The disc cut flat on the side facing its own home row: drawn for a
         gold piece at the bottom, turned for one whose home is at the top. -->
    {@const d = Math.max(-0.9, s.flatBack) * r}
    {@const w = Math.sqrt(r * r - d * d)}
    <path
      d="M {C - w} {C + d} A {r} {r} 0 {d > 0 ? 1 : 0} 1 {C + w} {C + d} Z"
      transform={forward > 0 ? `rotate(180 ${C} ${C})` : undefined}
      fill={c.fill}
      stroke={c.stroke}
      stroke-width={s.stroke}
      stroke-linejoin="round"
    />
  {:else}
    <circle cx={C} cy={C} {r} fill={c.fill} stroke={c.stroke} stroke-width={s.stroke} />
  {/if}
  <text
    x={C}
    y={C + forward * shift * 0.6}
    text-anchor="middle"
    dominant-baseline="central"
    fill={c.text}
    font-size={s.radius * 1.05}
    font-weight="700"
    font-family="system-ui, sans-serif">{letter.toUpperCase()}</text
  >
{/if}
