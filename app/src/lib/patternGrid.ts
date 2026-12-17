// A pattern grid's squares: each the piece letters it allows, in the
// grid's `order`; '' is open (anything, or any piece, as the caller
// reads it). Shared by the setup search and the position search. The
// position search's squares can also allow nothing (`EMPTY`) or any
// piece (`ANY`), when its `order` has them.

/** A square's marker letters: it may be empty, or hold any piece. */
export const EMPTY = '.';
export const ANY = '?';

/** The letters of `square` and `letter` together, in `order`. */
const sorted = (letters: string, order: string) => [...order].filter((k) => letters.includes(k)).join('');

/** A square with `letter` among what it allows. Any piece takes the
 * place of the pieces, and a piece that of any piece; empty or any piece
 * is anything, an open square. */
export function addLetter(square: string, letter: string, order: string): string {
  let kept = square;
  if (letter === ANY) kept = square.replace(/[^.]/g, '');
  else if (letter !== EMPTY) kept = square.replace(ANY, '');
  const out = sorted(kept + letter, order);
  return out.includes(EMPTY) && out.includes(ANY) ? '' : out;
}

/** A square without `letter`: taking the last leaves it open. */
export function removeLetter(square: string, letter: string): string {
  return square.replace(letter, '');
}

/** Adds `letter` to a square, or takes it away if it's there. */
export const toggleLetter = (square: string, letter: string, order: string) =>
  square.includes(letter) ? removeLetter(square, letter) : addLetter(square, letter, order);

/** Where a square allowing `n` pieces draws each, as fractions of the
 * square: one fills it, more go small in a grid. */
export function layout(n: number): { x: number; y: number; s: number }[] {
  const cols = n <= 1 ? 1 : n <= 4 ? 2 : n <= 9 ? 3 : 4;
  const s = 1 / cols;
  const lines = Math.ceil(n / cols);
  return Array.from({ length: n }, (_, k) => ({
    x: (k % cols) * s,
    y: (Math.floor(k / cols) + (cols - lines) / 2) * s,
    s,
  }));
}

/** Squares that can't all be filled: more of them allow only `letters`
 * than there are of those pieces (`available`). */
export interface Conflict {
  letters: string;
  squares: number[];
  available: number;
}

/** The pattern's contradictions: each smallest set of letters with more
 * squares limited to it than there are of those pieces (`counts`, per
 * letter). Open squares never count. A group containing a smaller one
 * that already fails isn't listed, so only the squares at fault are. */
export function conflicts(squares: string[], counts: Record<string, number>): Conflict[] {
  // A square that may be empty never needs a piece; one allowing any
  // piece needs one of them all.
  const any = squares.some((s) => s.includes(ANY) && !s.includes(EMPTY));
  const letters = any ? Object.keys(counts) : [...new Set(squares.join(''))].filter((l) => l in counts);
  const all = (1 << letters.length) - 1;
  const masks = squares.map((s) =>
    !s || s.includes(EMPTY)
      ? 0
      : s.includes(ANY)
        ? all
        : [...s].reduce((m, l) => (letters.includes(l) ? m | (1 << letters.indexOf(l)) : m), 0),
  );
  const failing: number[] = [];
  const out: Conflict[] = [];
  const subsets = Array.from({ length: 1 << letters.length }, (_, m) => m).slice(1);
  const bits = (m: number) => m.toString(2).replace(/0/g, '').length;
  subsets.sort((a, b) => bits(a) - bits(b));
  for (const m of subsets) {
    if (failing.some((f) => (f & m) === f)) continue;
    const inside = masks.flatMap((k, i) => (k && (k & m) === k ? [i] : []));
    const available = letters.reduce((n, l, b) => (m & (1 << b) ? n + counts[l] : n), 0);
    if (inside.length > available) {
      failing.push(m);
      out.push({ letters: letters.filter((_, b) => m & (1 << b)).join(''), squares: inside, available });
    }
  }
  return out;
}
