// Setup presets: setups the user has saved under a name, and the last
// setup confirmed with each color. Kept in this browser's storage, per
// viewer, as keys: 16 letters seen from gold's side (a1 … h1, then
// a2 … h2; for silver rank 8, then rank 7), the setup explorer's way of
// writing a setup, so one preset sets up either color.
import type { Color } from './bindings/Color';
import type { PieceKind } from './bindings/PieceKind';
import type { PieceView } from './bindings/PieceView';

export interface SetupPreset {
  name: string;
  key: string;
}

interface Stored {
  presets: SetupPreset[];
  last: Partial<Record<Color, string>>;
}

const STORE_KEY = 'setup.presets';

const LETTERS: Record<PieceKind, string> = {
  rabbit: 'R',
  cat: 'C',
  dog: 'D',
  horse: 'H',
  camel: 'M',
  elephant: 'E',
};

/** arimaa.com's default setups, which setups start from unless the
 * `defaultSetup` setting names another: gold's elephant on d2, silver's
 * on e7 (`howdah_arimaa::DEFAULT_SETUP_KEYS`). */
export const ARIMAA_COM_SETUPS: Record<Color, string> = {
  gold: 'RRRRRRRRDHCEMCHD',
  silver: 'RRRRRRRRDHCMECHD',
};

/** The built-in setup's name: the community's for arimaa.com's default
 * (after its client's author). Presets can't take it. */
export const BUILT_IN_SETUP = 'Omar';

/** Whether `name` is the built-in setup's, which no preset may have. */
export function isBuiltInName(name: string): boolean {
  return name.trim().toLowerCase() === BUILT_IN_SETUP.toLowerCase();
}

/** The counts a setup's letters must have. */
const COUNTS: Record<string, number> = { R: 8, C: 2, D: 2, H: 2, M: 1, E: 1 };

/** Whether `key` is 16 piece letters with a full side's counts. */
export function isSetupKey(key: string): boolean {
  if (!/^[RCDHME]{16}$/.test(key)) return false;
  const n: Record<string, number> = {};
  for (const c of key) n[c] = (n[c] ?? 0) + 1;
  return Object.entries(COUNTS).every(([c, k]) => n[c] === k);
}

/** The key of `color`'s pieces on its two home ranks; null unless all 16
 * are there. */
export function setupKey(pieces: PieceView[], color: Color): string | null {
  const [first, second] = color === 'gold' ? [0, 1] : [7, 6];
  const out = new Array<string>(16).fill('.');
  for (const p of pieces) {
    if (p.piece.color !== color) continue;
    const rank = Math.floor(p.square / 8);
    const row = rank === first ? 0 : rank === second ? 1 : -1;
    if (row < 0) return null;
    out[row * 8 + (p.square % 8)] = LETTERS[p.piece.kind];
  }
  const key = out.join('');
  return isSetupKey(key) ? key : null;
}

/** The same setup with the a and h files swapped. */
export function mirrorKey(key: string): string {
  const flip = (row: string) => [...row].reverse().join('');
  return flip(key.slice(0, 8)) + flip(key.slice(8));
}

function load(): Stored {
  try {
    const raw = JSON.parse(localStorage.getItem(STORE_KEY) ?? 'null');
    const presets = Array.isArray(raw?.presets)
      ? raw.presets.filter(
          (p: unknown): p is SetupPreset =>
            typeof (p as SetupPreset)?.name === 'string' && isSetupKey((p as SetupPreset)?.key),
        )
      : [];
    const last: Stored['last'] = {};
    for (const c of ['gold', 'silver'] as const) {
      if (typeof raw?.last?.[c] === 'string' && isSetupKey(raw.last[c])) last[c] = raw.last[c];
    }
    return { presets, last };
  } catch {
    return { presets: [], last: {} };
  }
}

function save(s: Stored) {
  try {
    localStorage.setItem(STORE_KEY, JSON.stringify(s));
  } catch {
    /* not kept */
  }
}

/** The saved presets, in the order they were first saved. */
export function presets(): SetupPreset[] {
  return load().presets;
}

/** Saves `key` as `name`, replacing a preset of the same name (case
 * ignored) in its place. */
export function savePreset(name: string, key: string) {
  name = name.trim();
  if (!name || isBuiltInName(name) || !isSetupKey(key)) return;
  const s = load();
  const i = s.presets.findIndex((p) => p.name.toLowerCase() === name.toLowerCase());
  if (i >= 0) s.presets[i] = { name, key };
  else s.presets.push({ name, key });
  save(s);
}

export function deletePreset(name: string) {
  const s = load();
  s.presets = s.presets.filter((p) => p.name !== name);
  save(s);
}

/** Renames a preset; a preset already called `to` is replaced. */
export function renamePreset(from: string, to: string) {
  to = to.trim();
  const s = load();
  const p = s.presets.find((p) => p.name === from);
  if (!p || !to || isBuiltInName(to)) return;
  s.presets = s.presets.filter((q) => q === p || q.name.toLowerCase() !== to.toLowerCase());
  p.name = to;
  save(s);
}

/** The setup last confirmed with `color`, if any. */
export function lastSetup(color: Color): string | null {
  return load().last[color] ?? null;
}

export function rememberSetup(color: Color, key: string) {
  if (!isSetupKey(key)) return;
  const s = load();
  s.last[color] = key;
  save(s);
}
