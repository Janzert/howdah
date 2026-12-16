import { beforeEach, describe, expect, it } from 'vitest';
import type { PieceKind } from './bindings/PieceKind';
import type { PieceView } from './bindings/PieceView';
import {
  ARIMAA_COM_SETUPS,
  BUILT_IN_SETUP,
  deletePreset,
  isSetupKey,
  lastSetup,
  mirrorKey,
  presets,
  rememberSetup,
  renamePreset,
  savePreset,
  setupKey,
} from './setupPresets';

const KINDS: Record<string, PieceKind> = {
  R: 'rabbit',
  C: 'cat',
  D: 'dog',
  H: 'horse',
  M: 'camel',
  E: 'elephant',
};

/** `color`'s pieces placed as `key` reads, the way the backend does. */
function pieces(key: string, color: 'gold' | 'silver'): PieceView[] {
  const [first, second] = color === 'gold' ? [0, 1] : [7, 6];
  return [...key].map((c, i) => ({
    id: i,
    piece: { color, kind: KINDS[c] },
    square: (i < 8 ? first : second) * 8 + (i % 8),
    frozen: false,
  }));
}

function stubStorage() {
  const items = new Map<string, string>();
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: {
      getItem: (k: string) => items.get(k) ?? null,
      setItem: (k: string, v: string) => void items.set(k, String(v)),
      removeItem: (k: string) => void items.delete(k),
      clear: () => items.clear(),
    },
  });
}

const NINETY_NINE = 'RRRDDRRRRHCMECHR';
const FRITZ = 'RCRDDRCRRHRMERHR';

describe('setup keys', () => {
  it('checks the letters and counts', () => {
    expect(isSetupKey(NINETY_NINE)).toBe(true);
    expect(isSetupKey('RRRDDRRRRHCMECHH')).toBe(false);
    expect(isSetupKey('rrrddrrrrhcmechr')).toBe(false);
    expect(isSetupKey('RRRDDRRR')).toBe(false);
  });

  it('reads either color from its own side', () => {
    expect(setupKey(pieces(NINETY_NINE, 'gold'), 'gold')).toBe(NINETY_NINE);
    const both = [...pieces(FRITZ, 'gold'), ...pieces(NINETY_NINE, 'silver')];
    expect(setupKey(both, 'silver')).toBe(NINETY_NINE);
    expect(setupKey(both, 'gold')).toBe(FRITZ);
  });

  it('needs all sixteen pieces at home', () => {
    const ps = pieces(NINETY_NINE, 'gold');
    expect(setupKey(ps.slice(1), 'gold')).toBeNull();
    ps[0].square = 20;
    expect(setupKey(ps, 'gold')).toBeNull();
  });

  it("has arimaa.com's defaults, gold's elephant on d2 and silver's on e7", () => {
    expect(isSetupKey(ARIMAA_COM_SETUPS.gold) && isSetupKey(ARIMAA_COM_SETUPS.silver)).toBe(true);
    expect(ARIMAA_COM_SETUPS.gold[11]).toBe('E');
    expect(ARIMAA_COM_SETUPS.silver[12]).toBe('E');
  });

  it('mirrors each row', () => {
    expect(mirrorKey('RRRRRRRRHDCMECDH')).toBe('RRRRRRRRHDCEMCDH');
    expect(mirrorKey(mirrorKey(FRITZ))).toBe(FRITZ);
  });
});

describe('presets', () => {
  beforeEach(stubStorage);

  it('saves, replaces by name, renames and deletes', () => {
    savePreset(' Mine ', NINETY_NINE);
    savePreset('Fritz', FRITZ);
    expect(presets()).toEqual([
      { name: 'Mine', key: NINETY_NINE },
      { name: 'Fritz', key: FRITZ },
    ]);
    savePreset('MINE', FRITZ);
    expect(presets()).toEqual([
      { name: 'MINE', key: FRITZ },
      { name: 'Fritz', key: FRITZ },
    ]);
    renamePreset('Fritz', 'Fritz 2');
    expect(presets().map((p) => p.name)).toEqual(['MINE', 'Fritz 2']);
    renamePreset('Fritz 2', 'mine');
    expect(presets()).toEqual([{ name: 'mine', key: FRITZ }]);
    deletePreset('mine');
    expect(presets()).toEqual([]);
  });

  it("keeps the named setups' names from presets", () => {
    savePreset(` ${BUILT_IN_SETUP.toLowerCase()} `, ARIMAA_COM_SETUPS.gold);
    savePreset('99OF9', ARIMAA_COM_SETUPS.gold);
    expect(presets()).toEqual([]);
    savePreset('Mine', ARIMAA_COM_SETUPS.gold);
    renamePreset('Mine', BUILT_IN_SETUP);
    expect(presets().map((p) => p.name)).toEqual(['Mine']);
  });

  it('ignores bad keys and names', () => {
    savePreset('', NINETY_NINE);
    savePreset('bad', 'RRRR');
    expect(presets()).toEqual([]);
  });

  it('remembers the last setup per color', () => {
    expect(lastSetup('gold')).toBeNull();
    rememberSetup('gold', NINETY_NINE);
    rememberSetup('silver', FRITZ);
    expect(lastSetup('gold')).toBe(NINETY_NINE);
    expect(lastSetup('silver')).toBe(FRITZ);
  });

  it('survives an unreadable store', () => {
    localStorage.setItem('setup.presets', '{not json');
    expect(presets()).toEqual([]);
    localStorage.setItem('setup.presets', JSON.stringify({ presets: [{ name: 'x', key: 'bad' }, 3] }));
    expect(presets()).toEqual([]);
  });
});
