// The setup search's pattern, square by square: each square holds the
// piece letters it allows (`RCDHME` order; all six is any piece). Squares
// run a1 … h1 then a2 … h2, seen from gold's side, as setup keys do, and
// the pattern written out is the one the game filter takes (a letter,
// `?` or a set such as `[CD]` per square).
import type { Color } from './bindings/Color';
import { setupSquares } from './library';

/** The side the search looks at: gold's setups, silver's, or either's
 * (games where either side played the pattern). */
export type SetupSide = Color | 'either';

export const KIND_LETTERS = 'RCDHME';
export const ANY = KIND_LETTERS;

/** How many of each piece a side has. */
export const PIECE_COUNTS: Record<string, number> = { R: 8, C: 2, D: 2, H: 2, M: 1, E: 1 };

const WORDS: Record<string, [string, string]> = {
  R: ['rabbit', 'rabbits'],
  C: ['cat', 'cats'],
  D: ['dog', 'dogs'],
  H: ['horse', 'horses'],
  M: ['camel', 'camels'],
  E: ['elephant', 'elephants'],
};

const sorted = (letters: string) => [...KIND_LETTERS].filter((k) => letters.includes(k)).join('');

/** A pattern's (or key's) squares; anything unreadable is any piece. */
export function readPattern(pattern: string): string[] {
  const tokens = setupSquares(pattern.toUpperCase());
  return Array.from({ length: 16 }, (_, i) => {
    const t = tokens[i] ?? '?';
    if (t.startsWith('[')) return sorted(t) || ANY;
    if (KIND_LETTERS.includes(t)) return t;
    return ANY;
  });
}

/** The squares written as a pattern. */
export function writePattern(squares: string[]): string {
  return squares.map((s) => (s === ANY ? '?' : s.length === 1 ? s : `[${s}]`)).join('');
}

/** A square with `kind` among the pieces it allows (a square allowing
 * any piece becomes just that piece). */
export function addPiece(square: string, kind: string): string {
  return square === ANY ? kind : sorted(square + kind);
}

/** A square without `kind` among its pieces: taking the last leaves any
 * piece. */
export function removePiece(square: string, kind: string): string {
  if (square === ANY) return ANY;
  return sorted(square.replace(kind, '')) || ANY;
}

/** Adds `kind` to a square, or takes it away if it's there. */
export const togglePiece = (square: string, kind: string) =>
  square !== ANY && square.includes(kind) ? removePiece(square, kind) : addPiece(square, kind);

/** A square's allowed pieces in words: "any piece", "cat or dog". */
export function squareWords(square: string): string {
  if (square === ANY) return 'any piece';
  const names = [...square].map((k) => WORDS[k][0]);
  return names.length === 1 ? names[0] : `${names.slice(0, -1).join(', ')} or ${names.at(-1)}`;
}

/** What makes the pattern match no setup: more squares that must hold a
 * piece than the side has of it. */
export function problems(squares: string[]): string[] {
  const out: string[] = [];
  for (const k of KIND_LETTERS) {
    const n = squares.filter((s) => s === k).length;
    if (n > PIECE_COUNTS[k]) out.push(`${n} ${WORDS[k][1]}, but a side has ${PIECE_COUNTS[k]}`);
  }
  return out;
}

/** Whether every square allows any piece (every setup matches). */
export const isOpen = (squares: string[]) => squares.every((s) => s === ANY);
