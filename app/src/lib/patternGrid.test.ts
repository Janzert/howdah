import { describe, expect, it } from 'vitest';
import { addLetter, layout, removeLetter, toggleLetter } from './patternGrid';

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
  it('lays out one piece whole and more small', () => {
    expect(layout(1)).toEqual([{ x: 0, y: 0, s: 1 }]);
    expect(layout(2).map((p) => p.s)).toEqual([0.5, 0.5]);
    expect(layout(5)[4]).toMatchObject({ x: 1 / 3 });
    expect(layout(12).every((p) => p.s === 0.25)).toBe(true);
  });
});
