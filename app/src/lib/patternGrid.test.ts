import { describe, expect, it } from 'vitest';
import { ANY, EMPTY, addLetter, conflicts, layout, removeLetter, toggleLetter } from './patternGrid';

describe('pattern grid squares', () => {
  it('adds, takes away and toggles letters in order', () => {
    const order = 'RCDHMErcdhme';
    expect(addLetter('', 'C', order)).toBe('C');
    expect(addLetter('D', 'C', order)).toBe('CD');
    expect(addLetter('CD', 'C', order)).toBe('CD');
    expect(addLetter('e', 'R', order)).toBe('Re');
    expect(removeLetter('CD', 'C')).toBe('D');
    expect(removeLetter('C', 'C')).toBe('');
    expect(removeLetter('', 'C')).toBe('');
    expect(toggleLetter('R', 'C', order)).toBe('RC');
    expect(toggleLetter('RC', 'C', order)).toBe('R');
    expect(toggleLetter('', 'e', order)).toBe('e');
  });
  it('keeps any piece apart from pieces, and empty with any piece open', () => {
    const order = `RCDHMErcdhme${EMPTY}${ANY}`;
    expect(addLetter('R', EMPTY, order)).toBe('R.');
    expect(addLetter('Rc.', ANY, order)).toBe('');
    expect(addLetter('Rc', ANY, order)).toBe('?');
    expect(addLetter('?', 'E', order)).toBe('E');
    expect(addLetter('?', EMPTY, order)).toBe('');
    expect(toggleLetter('R.', EMPTY, order)).toBe('R');
    expect(toggleLetter('?', ANY, order)).toBe('');
  });
  it('lays out one piece whole and more small', () => {
    expect(layout(1)).toEqual([{ x: 0, y: 0, s: 1 }]);
    expect(layout(2).map((p) => p.s)).toEqual([0.5, 0.5]);
    expect(layout(5)[4]).toMatchObject({ x: 1 / 3 });
    expect(layout(12).every((p) => p.s === 0.25)).toBe(true);
  });
});

describe('pattern conflicts', () => {
  const counts = { R: 8, C: 2, D: 2, H: 2, M: 1, E: 1, e: 1 };
  it('finds squares asking for more of a piece than there are', () => {
    const sq = ['E', 'E', '', 'R'];
    expect(conflicts(sq, counts)).toEqual([{ letters: 'E', squares: [0, 1], available: 1 }]);
  });
  it('finds sets of squares that together ask too much, and only those', () => {
    const sq = ['CD', 'CD', 'C', 'D', 'DC', 'R', 'R', ''];
    expect(conflicts(sq, counts)).toEqual([{ letters: 'CD', squares: [0, 1, 2, 3, 4], available: 4 }]);
    // Two elephants of different colors are fine; the rabbits aren't blamed.
    expect(conflicts(['E', 'e', 'R', 'R'], counts)).toEqual([]);
    expect(conflicts(['E', 'E', 'R'], counts).map((c) => c.letters)).toEqual(['E']);
    expect(conflicts(['ME', 'ME', 'ME'], counts)).toEqual([{ letters: 'ME', squares: [0, 1, 2], available: 2 }]);
  });
  it('never counts a square that may be empty, and counts any piece as all', () => {
    expect(conflicts(['E', 'E.', '?'], counts)).toEqual([]);
    const all = { E: 1, e: 1 };
    expect(conflicts(['?', 'E', '.'], all)).toEqual([]);
    expect(conflicts(['?', '?', 'E'], all)).toEqual([{ letters: 'Ee', squares: [0, 1, 2], available: 2 }]);
  });
});
