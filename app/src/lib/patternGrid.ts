// A pattern grid's squares: each the piece letters it allows, in the
// grid's `order`; '' is open (anything, or any piece, as the caller
// reads it). Shared by the setup search and the position search.

/** The letters of `square` and `letter` together, in `order`. */
const sorted = (letters: string, order: string) => [...order].filter((k) => letters.includes(k)).join('');

/** A square with `letter` among the pieces it allows. */
export function addLetter(square: string, letter: string, order: string): string {
  return sorted(square + letter, order);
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
