// Board themes and piece sets, chosen apart. A board theme is a
// `*.board.json` manifest in src/themes/<dir>/ (the board, the colors drawn
// over it and its sounds), a piece set a `*.pieces.json` one (the pieces
// and how frozen ones look), each beside its files; asset paths in a
// manifest are relative to it. `findTheme` puts one of each together as
// the `Theme` the board draws with. Adding either needs no code changes.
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
  /** `srcs` is keyed by piece letter (E M H D C R gold, e m h d c r
   * silver), drawn as seen with gold at the bottom. `turnedSrcs`
   * (optional, every letter) are drawn for a turned board, for pieces
   * that show which way they face (Wedges point at the opponent). */
  | { kind: 'image'; srcs: Record<string, string>; turnedSrcs?: Record<string, string>; scale?: number };

/** The colors drawn over a board: they belong to the board theme, which
 * they have to stand out against. */
export interface BoardUi {
  highlight: string;
  arrow: string;
  target: string;
  coord: string;
  pushPending: string;
  /** Last-move paths; defaults in `LAST_MOVE_COLORS`. */
  lastMove?: string;
  /** Last-move paths of pushed or pulled enemy pieces. */
  lastMoveDisplaced?: string;
}

export interface ThemeUi extends BoardUi {
  /** The frozen-piece marker, from the piece set; any field left out takes
   * its default. */
  frozen?: FrozenSpec;
  /** The ghost of a piece captured on the last move, from the piece set. */
  captured?: CapturedSpec;
}

/** The ghost left on a trap by a piece captured on the last move
 * (`board/LastMoveLayer.svelte`): the piece faded and grayed, so it
 * doesn't pass for a piece still on the board (or a frozen one). */
export interface CapturedSpec {
  /** The ghost's opacity, 0 to 1. */
  opacity?: number;
  /** How far its colors shift toward gray, 0 to 1. */
  grayscale?: number;
}

export const CAPTURED_DEFAULTS: Required<CapturedSpec> = { opacity: 0.55, grayscale: 0.6 };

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

/** A move to improve on (Learn from mistakes): red, over any board. */
export const MISTAKE_MOVE_COLOR = 'rgba(200, 30, 30, 0.7)';

/** A board theme: a `*.board.json` manifest. */
export interface BoardTheme {
  id: string;
  name: string;
  attribution: string | null;
  board: BoardSpec;
  ui: BoardUi;
  /** Sound files (MP3, or 8- or 16-bit PCM WAV) replacing the app's board
   * sounds (step, lastStep, capture, ownLoss, restore); any left out keep
   * the default. Data URLs once loaded. */
  sounds?: Partial<Record<BoardSoundName, string>>;
  /** How far the board sounds' pitch varies, either way: the `jitter` in
   * the sound lab's `preset.json` beside the theme's sounds. Set on load;
   * unset for a theme without one (the default sounds' then applies). */
  soundVariation?: number;
}

/** A piece set: a `*.pieces.json` manifest. */
export interface PieceSet {
  id: string;
  name: string;
  attribution: string | null;
  pieces: PieceSpec;
  /** Tunes the frozen-piece marker for these pieces. */
  frozen?: FrozenSpec;
  /** Tunes the captured-piece ghost for these pieces. */
  captured?: CapturedSpec;
}

/** What the board draws with: a board theme and a piece set together. */
export interface Theme {
  /** `<board id>/<piece set id>`. */
  id: string;
  name: string;
  attribution: string | null;
  board: BoardSpec;
  pieces: PieceSpec;
  ui: ThemeUi;
  sounds?: Partial<Record<BoardSoundName, string>>;
  soundVariation?: number;
}

const boardManifests = import.meta.glob<BoardTheme>('../themes/*/*.board.json', { eager: true, import: 'default' });
const pieceManifests = import.meta.glob<PieceSet>('../themes/*/*.pieces.json', { eager: true, import: 'default' });
const assetUrls = import.meta.glob<string>('../themes/**/*.{png,jpg,jpeg,svg,webp}', {
  eager: true,
  query: '?url',
  import: 'default',
});

// Inlined like the app's own sounds: MP3s, or WAVs (8- or 16-bit PCM).
const soundData = import.meta.glob<string>('../themes/**/*.{mp3,wav}', {
  eager: true,
  query: '?inline',
  import: 'default',
});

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

const isColor = (v: unknown) => typeof v === 'string';

function identityProblems(t: { id?: unknown; name?: unknown }): string[] {
  const problems: string[] = [];
  if (typeof t.id !== 'string' || !t.id) problems.push('`id` is missing');
  if (typeof t.name !== 'string' || !t.name) problems.push('`name` is missing');
  return problems;
}

/** What's wrong with a board theme's manifest, in words for its author:
 * the mistakes that would otherwise only show as black squares. Empty
 * when nothing is. */
export function boardThemeProblems(t: BoardTheme): string[] {
  const problems = identityProblems(t);
  const isList8 = (v: unknown) => Array.isArray(v) && v.length === 8 && v.every(isColor);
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
  for (const k of ['highlight', 'arrow', 'target', 'coord', 'pushPending'] as const) {
    if (!isColor(t.ui?.[k])) problems.push(`\`ui.${k}\` must be a color`);
  }
  return problems;
}

/** What's wrong with a piece set's manifest, in words for its author: the
 * mistakes that would otherwise only show as missing pieces. Empty when
 * nothing is. */
export function pieceSetProblems(t: PieceSet): string[] {
  const problems = identityProblems(t);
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
    if (p.turnedSrcs !== undefined) {
      const missing = 'EMHDCRemhdcr'.split('').filter((l) => typeof p.turnedSrcs?.[l] !== 'string');
      if (missing.length) problems.push(`\`pieces.turnedSrcs\` has no image for ${missing.join(' ')}`);
    }
  } else {
    problems.push('`pieces.kind` must be "procedural" or "image"');
  }
  for (const [k, v] of Object.entries(t.captured ?? {})) {
    if (!(k in CAPTURED_DEFAULTS)) problems.push(`\`captured.${k}\` isn't a setting (opacity, grayscale)`);
    else if (typeof v !== 'number' || !(v >= 0 && v <= 1))
      problems.push(`\`captured.${k}\` must be a number from 0 to 1`);
  }
  return problems;
}

function loadBoard(path: string, raw: BoardTheme): BoardTheme {
  for (const problem of boardThemeProblems(raw)) console.warn(`board theme ${path}: ${problem}`);
  const t: BoardTheme = structuredClone(raw);
  if (t.board.kind === 'image') t.board.src = resolveAsset(path, t.board.src);
  if (t.sounds) {
    const sounds: BoardTheme['sounds'] = {};
    for (const [name, rel] of Object.entries(t.sounds) as [BoardSoundName, string][]) {
      const data = resolveSound(path, rel);
      if (data) sounds[name] = data;
      t.soundVariation ??= soundVariation(path, rel);
    }
    t.sounds = sounds;
  }
  return t;
}

function loadPieces(path: string, raw: PieceSet): PieceSet {
  for (const problem of pieceSetProblems(raw)) console.warn(`piece set ${path}: ${problem}`);
  const t: PieceSet = structuredClone(raw);
  if (t.pieces.kind === 'image') {
    for (const srcs of [t.pieces.srcs, t.pieces.turnedSrcs ?? {}]) {
      for (const k of Object.keys(srcs)) srcs[k] = resolveAsset(path, srcs[k]);
    }
  }
  return t;
}

const byName = (a: { name: string }, b: { name: string }) => a.name.localeCompare(b.name);

export const boardThemes: BoardTheme[] = Object.entries(boardManifests)
  .map(([path, raw]) => loadBoard(path, raw))
  .sort(byName);

export const pieceSets: PieceSet[] = Object.entries(pieceManifests)
  .map(([path, raw]) => loadPieces(path, raw))
  .sort(byName);

export const DEFAULT_BOARD = 'stone';
export const DEFAULT_PIECES = 'classic';
/** Drawn in code, so always there. */
export const FALLBACK_BOARD = 'abstract';
export const FALLBACK_PIECES = 'abstract';

/** The board and pieces of the single themes from before the two were
 * chosen apart, by their ids, so a saved choice survives. */
const COMBINED: Record<string, { board: string; pieces: string }> = {
  'classic-stone': { board: 'stone', pieces: 'classic' },
  'classic-marble': { board: 'marble', pieces: 'classic' },
  abstract: { board: 'abstract', pieces: 'abstract' },
  placeholder: { board: 'abstract', pieces: 'abstract' },
};

/** The board theme and piece set an old single theme id stood for, if
 * it's one. */
export function splitThemeId(id: string): { board: string; pieces: string } | null {
  return Object.hasOwn(COMBINED, id) ? COMBINED[id] : null;
}

function pick<T extends { id: string }>(list: T[], id: string | null, preferred: string, fallback: string): T {
  return list.find((t) => t.id === id) ?? list.find((t) => t.id === preferred) ?? list.find((t) => t.id === fallback)!;
}

export function findBoardTheme(id: string | null): BoardTheme {
  return pick(boardThemes, id, DEFAULT_BOARD, FALLBACK_BOARD);
}

export function findPieceSet(id: string | null): PieceSet {
  return pick(pieceSets, id, DEFAULT_PIECES, FALLBACK_PIECES);
}

// One `Theme` object per pair, so a board shown again keeps the same one.
const composed = new Map<string, Theme>();

/** The board theme and piece set with these ids together (either missing
 * or unknown takes the default). */
export function findTheme(board: string | null, pieces: string | null = null): Theme {
  const b = findBoardTheme(board);
  const p = findPieceSet(pieces);
  const id = `${b.id}/${p.id}`;
  let t = composed.get(id);
  if (!t) {
    const attributions = [...new Set([b.attribution, p.attribution])].filter((a): a is string => !!a);
    t = {
      id,
      name: `${b.name} board, ${p.name} pieces`,
      attribution: attributions.length ? attributions.join(' ') : null,
      board: b.board,
      pieces: p.pieces,
      ui: { ...b.ui, frozen: p.frozen, captured: p.captured },
      sounds: b.sounds,
      soundVariation: b.soundVariation,
    };
    composed.set(id, t);
  }
  return t;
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
