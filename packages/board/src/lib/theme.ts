// Board/piece themes. A theme is a `*.theme.json` manifest in
// src/themes/<dir>/ plus its image files; asset paths in the manifest are
// relative to the manifest. Adding a theme needs no code changes.
import type { Piece, PieceKind } from './types';
import type { BoardSoundName } from './sound';

export interface GridRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type BoardSpec =
  | {
      kind: 'procedural';
      /** The checkerboard's colors, unless `ranks` is given. */
      light: string;
      dark: string;
      trap: string;
      /** How traps are marked in `trap`'s color: the whole square (the
       * default), a ring around the piece's place, or a frame just inside
       * the square's edge. */
      trapStyle?: 'fill' | 'ring' | 'frame';
      line?: string;
      /** A color for each rank, 1 to 8, in place of the checkerboard. */
      ranks?: string[];
      /** Colors laid over the files: one for each file, a to h (empty for
       * none), or one for each class of file: the outer two on each side
       * (a, b, g, h), the trap files (c, f) and the centre two (d, e). */
      files?: string[] | { outer?: string; trap?: string; center?: string };
    }
  /** `grid` locates the 8×8 playing area inside the image, in image pixels. */
  | { kind: 'image'; src: string; width: number; height: number; grid: GridRect };

export interface GlyphColors {
  fill: string;
  stroke: string;
  text: string;
}

/** A procedural piece's size: `radius` is the disc's outer radius and
 * `stroke` its border width, in board units (a square is 100). */
export interface GlyphSize {
  radius?: number;
  stroke?: number;
  /** Cuts the disc flat on the side facing the piece's own home row, this
   * far from the centre as a share of the radius (0.5: halfway out); 1 is a
   * whole disc. For rabbits, which can't step back. */
  flatBack?: number;
}

export const GLYPH_SIZE_DEFAULTS: Required<GlyphSize> = { radius: 42, stroke: 4, flatBack: 1 };

export type PieceSpec =
  | {
      kind: 'procedural';
      gold: GlyphColors;
      silver: GlyphColors;
      /** Per-kind sizes, so strength can show at a glance; any kind or
       * field left out takes `GLYPH_SIZE_DEFAULTS`. */
      sizes?: Partial<Record<PieceKind, GlyphSize>>;
    }
  /** `srcs` is keyed by piece letter (E M H D C R gold, e m h d c r silver). */
  | { kind: 'image'; srcs: Record<string, string>; scale?: number };

export interface ThemeUi {
  highlight: string;
  arrow: string;
  target: string;
  coord: string;
  pushPending: string;
  /** Last-move paths; defaults in `LAST_MOVE_COLORS`. */
  lastMove?: string;
  /** Last-move paths of pushed or pulled enemy pieces. */
  lastMoveDisplaced?: string;
  /** The frozen-piece marker; any field left out takes its default. */
  frozen?: FrozenSpec;
}

/** The frozen-piece marker: the piece frosted over, inside an icy outline
 * (`board/FrozenFilter.svelte`). */
export interface FrozenSpec {
  /** How far the piece's colors shift toward ice, 0 to 1. */
  cool?: number;
  /** Opacity of the light rim just inside the piece's edge, 0 to 1. */
  rim?: number;
  /** Opacity of the frost specks, 0 to 1. */
  specks?: number;
  /** The soft glow around the piece (any CSS color). */
  glow?: string;
  /** The line around the piece. */
  outline?: string;
}

export const FROZEN_DEFAULTS: Required<FrozenSpec> = {
  cool: 0.18,
  rim: 0.9,
  specks: 0.4,
  glow: 'rgba(228, 242, 251, 0.9)',
  outline: '#9db7cb',
};

export const LAST_MOVE_COLORS = { lastMove: 'rgba(255, 205, 40, 0.6)', lastMoveDisplaced: 'rgba(235, 90, 40, 0.75)' };

/** The analysis engine's next move, drawn like the last move. */
export const PV_MOVE_COLORS = { move: 'rgba(40, 125, 225, 0.65)', displaced: 'rgba(150, 70, 215, 0.75)' };

export interface Theme {
  id: string;
  name: string;
  attribution: string | null;
  board: BoardSpec;
  pieces: PieceSpec;
  ui: ThemeUi;
  /** WAV files replacing the app's board sounds (step, lastStep, capture,
   * ownLoss, restore); any left out keep the default. Data URLs once loaded. */
  sounds?: Partial<Record<BoardSoundName, string>>;
  /** How far the board sounds' pitch varies, either way: the `jitter` in
   * the sound lab's `preset.json` beside the theme's sounds. Set on load;
   * unset for a theme without one (the default sounds' then applies). */
  soundVariation?: number;
}

const manifests = import.meta.glob<Theme>('../themes/*/*.theme.json', { eager: true, import: 'default' });
const assetUrls = import.meta.glob<string>('../themes/**/*.{png,jpg,jpeg,svg,webp}', {
  eager: true,
  query: '?url',
  import: 'default',
});

// Inlined like the app's own sounds, which `lib/sound.ts` decodes itself.
const soundData = import.meta.glob<string>('../themes/**/*.wav', { eager: true, query: '?inline', import: 'default' });

// The sound lab's settings for each theme's sounds, saved beside them.
const soundPresets = import.meta.glob<{ settings?: { jitter?: unknown } }>('../themes/**/preset.json', {
  eager: true,
  import: 'default',
});

/** The pitch variation in the preset beside a theme's sound `rel`, if any. */
function soundVariation(manifestPath: string, rel: string): number | undefined {
  const file = manifestPath.slice(0, manifestPath.lastIndexOf('/') + 1) + rel;
  const jitter = soundPresets[file.slice(0, file.lastIndexOf('/') + 1) + 'preset.json']?.settings?.jitter;
  return typeof jitter === 'number' && Number.isFinite(jitter) && jitter >= 0 ? jitter : undefined;
}

function resolveSound(manifestPath: string, rel: string): string | undefined {
  const dir = manifestPath.slice(0, manifestPath.lastIndexOf('/') + 1);
  const data = soundData[dir + rel];
  if (!data) console.warn(`theme sound not found: ${dir + rel}`);
  return data;
}

function resolveAsset(manifestPath: string, rel: string): string {
  const dir = manifestPath.slice(0, manifestPath.lastIndexOf('/') + 1);
  const url = assetUrls[dir + rel];
  if (!url) console.warn(`theme asset not found: ${dir + rel}`);
  return url ?? '';
}

const PIECE_KINDS: PieceKind[] = ['rabbit', 'cat', 'dog', 'horse', 'camel', 'elephant'];
const FILE_CLASSES = ['outer', 'trap', 'center'];
const TRAP_STYLES = ['fill', 'ring', 'frame'];

/** What's wrong with a theme manifest, in words for its author: the
 * mistakes that would otherwise only show as black squares or missing
 * pieces. Empty when nothing is. */
export function themeProblems(t: Theme): string[] {
  const problems: string[] = [];
  const isColor = (v: unknown) => typeof v === 'string';
  const isList8 = (v: unknown) => Array.isArray(v) && v.length === 8 && v.every(isColor);
  if (typeof t.id !== 'string' || !t.id) problems.push('`id` is missing');
  if (typeof t.name !== 'string' || !t.name) problems.push('`name` is missing');
  const b = t.board;
  if (b?.kind === 'procedural') {
    for (const k of ['light', 'dark', 'trap'] as const) {
      if (!isColor(b[k])) problems.push(`\`board.${k}\` must be a color`);
    }
    if (b.ranks !== undefined && !isList8(b.ranks)) {
      problems.push('`board.ranks` must list 8 colors, rank 1 to 8');
    }
    if (Array.isArray(b.files)) {
      if (!isList8(b.files)) problems.push('`board.files` must list 8 colors, a to h (or use outer, trap, center)');
    } else if (b.files !== undefined) {
      for (const [k, v] of Object.entries(b.files)) {
        if (!FILE_CLASSES.includes(k)) problems.push(`\`board.files.${k}\` isn't a file class (outer, trap, center)`);
        else if (!isColor(v)) problems.push(`\`board.files.${k}\` must be a color`);
      }
    }
    if (b.trapStyle !== undefined && !TRAP_STYLES.includes(b.trapStyle)) {
      problems.push(`\`board.trapStyle\` must be one of ${TRAP_STYLES.join(', ')}`);
    }
  } else if (b?.kind !== 'image') {
    problems.push('`board.kind` must be "procedural" or "image"');
  }
  const p = t.pieces;
  if (p?.kind === 'procedural') {
    for (const side of ['gold', 'silver'] as const) {
      for (const k of ['fill', 'stroke', 'text'] as const) {
        if (!isColor(p[side]?.[k])) problems.push(`\`pieces.${side}.${k}\` must be a color`);
      }
    }
    for (const [kind, size] of Object.entries(p.sizes ?? {})) {
      const at = `\`pieces.sizes.${kind}\``;
      if (!PIECE_KINDS.includes(kind as PieceKind)) {
        problems.push(`${at} isn't a piece kind (${PIECE_KINDS.join(', ')})`);
        continue;
      }
      const { radius, stroke, flatBack } = { ...GLYPH_SIZE_DEFAULTS, ...size };
      if (typeof radius !== 'number' || !(radius > 0 && radius <= 50)) {
        problems.push(`${at}.radius must be a number over 0 and at most 50 (half a square)`);
      }
      if (typeof stroke !== 'number' || !(stroke >= 0 && stroke < radius)) {
        problems.push(`${at}.stroke must be a number from 0 up to the radius`);
      }
      if (typeof flatBack !== 'number' || !(flatBack >= -0.9 && flatBack <= 1)) {
        problems.push(`${at}.flatBack must be a number from -0.9 to 1`);
      }
    }
  } else if (p?.kind === 'image') {
    const missing = 'EMHDCRemhdcr'.split('').filter((l) => typeof p.srcs?.[l] !== 'string');
    if (missing.length) problems.push(`\`pieces.srcs\` has no image for ${missing.join(' ')}`);
  } else {
    problems.push('`pieces.kind` must be "procedural" or "image"');
  }
  return problems;
}

function load(path: string, raw: Theme): Theme {
  for (const problem of themeProblems(raw)) console.warn(`theme ${path}: ${problem}`);
  const t: Theme = structuredClone(raw);
  if (t.board.kind === 'image') t.board.src = resolveAsset(path, t.board.src);
  if (t.pieces.kind === 'image') {
    for (const k of Object.keys(t.pieces.srcs)) t.pieces.srcs[k] = resolveAsset(path, t.pieces.srcs[k]);
  }
  if (t.sounds) {
    const sounds: Theme['sounds'] = {};
    for (const [name, rel] of Object.entries(t.sounds) as [BoardSoundName, string][]) {
      const data = resolveSound(path, rel);
      if (data) sounds[name] = data;
      t.soundVariation ??= soundVariation(path, rel);
    }
    t.sounds = sounds;
  }
  return t;
}

export const themes: Theme[] = Object.entries(manifests)
  .map(([path, raw]) => load(path, raw))
  .sort((a, b) => a.name.localeCompare(b.name));

export const DEFAULT_THEME = 'classic-stone';
export const FALLBACK_THEME = 'abstract';

/** Old theme ids, so a saved choice survives a rename. */
const RENAMED: Record<string, string> = { placeholder: 'abstract' };

export function findTheme(id: string | null): Theme {
  if (id && Object.hasOwn(RENAMED, id)) id = RENAMED[id];
  return (
    themes.find((t) => t.id === id) ??
    themes.find((t) => t.id === DEFAULT_THEME) ??
    themes.find((t) => t.id === FALLBACK_THEME)!
  );
}

export function pieceLetter(p: Piece): string {
  const l = { elephant: 'E', camel: 'M', horse: 'H', dog: 'D', cat: 'C', rabbit: 'R' }[p.kind];
  return p.color === 'gold' ? l : l.toLowerCase();
}

/** SVG viewBox showing the whole board image, with the playing grid at 0..800. */
export function viewBox(t: Theme): string {
  if (t.board.kind !== 'image') return '0 0 800 800';
  const { width, height, grid } = t.board;
  const sx = 800 / grid.width;
  const sy = 800 / grid.height;
  return `${-grid.x * sx} ${-grid.y * sy} ${width * sx} ${height * sy}`;
}
