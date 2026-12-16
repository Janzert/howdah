// Setups the community has names for, and the patterns that pick them
// out. Keys and patterns are the setup explorer's: 16 squares a1 … h1
// then a2 … h2, seen from gold's side (silver's ranks 8 and 7 read as 1
// and 2), and a setup's mirror image has the same name. Names come from
// what players called them; more are added as players ask.
import { isSetupKey, mirrorKey } from './setupPresets';

export interface SetupName {
  /** What players call it. */
  name: string;
  /** Which of the setups by that name, when it isn't the main one. */
  variant?: string;
  /** Sixteen squares, each a piece letter, `?` for any piece or a set
   * such as `[CD]`; a setup matches when every square does. */
  pattern: string;
  /** A sentence on it, for tooltips. */
  note: string;
  /** A single setup (not a family) still played as such, which the
   * Setups menu puts on the board and Settings offers as the default.
   * Names without it still name setups in the explorer and the menu. */
  main?: boolean;
}

/** Most specific first: a setup takes the first name it matches. */
export const SETUP_NAMES: SetupName[] = [
  {
    name: 'Omar',
    pattern: 'RRRRRRRRDHCMECHD',
    note: "arimaa.com's default setup, from its JavaScript client.",
    main: true,
  },
  {
    name: '99of9',
    pattern: 'RRRDDRRRRHCMECHR',
    note: 'Elephant and camel in the centre, a horse on each wing, cats behind the traps: the main 99of9.',
    main: true,
  },
  {
    name: '99of9',
    variant: 'dogs behind the traps',
    pattern: 'RRRCCRRRRHDMEDHR',
    note: '99of9 with the cats and dogs swapped.',
  },
  {
    name: '99of9',
    variant: 'cats and dogs moved',
    pattern: 'RRR[CD][CD]RRRRH[CD]ME[CD]HR',
    note: '99of9 with its cats and dogs in other places.',
  },
  {
    name: 'Fritzlein',
    pattern: 'RCRDDRCRRHRMERHR',
    note: 'Four rabbits forward, between the heavy pieces.',
    main: true,
  },
  {
    name: 'Fritzlein',
    variant: 'cats and dogs moved',
    pattern: 'R[CD]R[CD][CD]R[CD]RRHRMERHR',
    note: 'Fritzlein with its cats and dogs in other places.',
  },
  {
    name: 'Browni',
    pattern: 'RRRRRCRRRHCDEDMH',
    note: 'Camel and a horse on the wing beside the elephant.',
  },
  {
    name: 'Browni',
    variant: 'cats and dogs moved',
    pattern: 'RRRR[RCD][RCD]RRRHCDE[CD]MH',
    note: 'Browni with a cat or dog moved.',
  },
  {
    name: 'Old default',
    pattern: 'RRRRRRRRHDCMECDH',
    note: 'The gameroom\'s default before its JavaScript client, called the "standard setup" in 2008.',
  },
];

/** Rabbit structures with names: the squares with rabbits (`R`), any
 * other piece elsewhere (`?`). A setup or a group has the name when its
 * rabbits stand on just these squares, either way round. */
export const RABBIT_NAMES: { name: string; pattern: string; note: string }[] = [
  {
    name: '99of9 rabbits',
    pattern: 'RRR??RRRR??????R',
    note: 'Rabbits on a2 and h2, the back row full but for d1 and e1: the rabbits of the 99of9 setup.',
  },
];

/** Which squares of a key or pattern hold rabbits, as 16 letters. */
function rabbitMask(key: string): string | null {
  const squares = key.toUpperCase().match(/\[[^\]]*\]|./g) ?? [];
  if (squares.length !== 16) return null;
  return squares.map((t) => (t === 'R' ? 'R' : '?')).join('');
}

/** The name of a setup's or a group's rabbit structure, if it has one. */
export function rabbitName(key: string): { name: string; note: string } | null {
  const m = rabbitMask(key);
  if (!m) return null;
  const mirrored = mirrorKey(m);
  return RABBIT_NAMES.find((n) => n.pattern === m || n.pattern === mirrored) ?? null;
}

/** A pattern's squares, each the letters it allows; null if it isn't 16. */
export function parsePattern(pattern: string): string[] | null {
  const squares: string[] = [];
  const tokens = pattern.match(/\[[RCDHME]+\]|[RCDHME?]|./g) ?? [];
  for (const t of tokens) {
    if (t === '?') squares.push('RCDHME');
    else if (t.startsWith('[')) squares.push(t.slice(1, -1));
    else if (/^[RCDHME]$/.test(t)) squares.push(t);
    else return null;
  }
  return squares.length === 16 ? squares : null;
}

const parsed = SETUP_NAMES.map((n) => parsePattern(n.pattern));

function fits(squares: string[] | null, key: string): boolean {
  return squares !== null && squares.every((allowed, i) => allowed.includes(key[i]));
}

/** The name of a setup (`key`, either way round), if it has one. */
export function setupName(key: string): SetupName | null {
  const k = key.toUpperCase();
  if (!isSetupKey(k)) return null;
  const m = mirrorKey(k);
  const i = parsed.findIndex((p) => fits(p, k) || fits(p, m));
  return i < 0 ? null : SETUP_NAMES[i];
}

/** A name as shown, with its variant. */
export function nameText(n: SetupName): string {
  return n.variant ? `${n.name} (${n.variant})` : n.name;
}

/** The named single setups, for the Setups menu: name and key. */
export function mainSetups(): { name: string; key: string; note: string }[] {
  return SETUP_NAMES.filter((n) => n.main).map((n) => ({ name: n.name, key: n.pattern, note: n.note }));
}

/** Whether `name` belongs to a named setup, which no preset may take. */
export function isNamedSetup(name: string): boolean {
  const n = name.trim().toLowerCase();
  return SETUP_NAMES.some((s) => s.name.toLowerCase() === n);
}
