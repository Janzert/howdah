import { describe, expect, it } from 'vitest';
import { findTheme, themeProblems, themes, type Theme } from './theme';

function abstract(): Theme {
  return structuredClone(findTheme('abstract'));
}

describe('themes', () => {
  it('every bundled theme loads without problems', () => {
    expect(themes.length).toBeGreaterThan(0);
    for (const t of themes) expect(themeProblems(t), t.id).toEqual([]);
  });

  it('a saved theme id from before a rename finds the new theme', () => {
    expect(findTheme('placeholder').id).toBe('abstract');
    expect(findTheme('toString').id).toBe('classic-stone');
  });
});

describe('themeProblems', () => {
  it('names a rank list of the wrong length', () => {
    const t = abstract();
    if (t.board.kind === 'procedural') t.board.ranks = ['#fff', '#eee'];
    expect(themeProblems(t)).toEqual(['`board.ranks` must list 8 colors, rank 1 to 8']);
  });

  it('takes a file per file or per class, and names a wrong class', () => {
    const t = abstract();
    if (t.board.kind !== 'procedural') throw new Error('abstract is procedural');
    t.board.files = ['', '', '', '', '', '', '', '#fff'];
    expect(themeProblems(t)).toEqual([]);
    t.board.files = ['#fff'];
    expect(themeProblems(t)).toHaveLength(1);
    t.board.files = { middle: '#fff' } as never;
    expect(themeProblems(t)).toEqual(["`board.files.middle` isn't a file class (outer, trap, center)"]);
  });

  it('names a bad piece size', () => {
    const t = abstract();
    if (t.pieces.kind !== 'procedural') throw new Error('abstract is procedural');
    t.pieces.sizes = { rabbit: { radius: 60 }, cat: { stroke: 40, radius: 30 }, wolf: {} } as never;
    expect(themeProblems(t)).toEqual([
      '`pieces.sizes.rabbit`.radius must be a number over 0 and at most 50 (half a square)',
      '`pieces.sizes.cat`.stroke must be a number from 0 up to the radius',
      "`pieces.sizes.wolf` isn't a piece kind (rabbit, cat, dog, horse, camel, elephant)",
    ]);
  });
});
