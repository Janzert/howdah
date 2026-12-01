import { describe, expect, it } from 'vitest';
import {
  boardThemeProblems,
  boardThemes,
  findBoardTheme,
  findPieceSet,
  findTheme,
  pieceSetProblems,
  pieceSets,
  splitThemeId,
  type BoardTheme,
  type PieceSet,
} from './theme';

function abstractBoard(): BoardTheme {
  return structuredClone(findBoardTheme('abstract'));
}

function abstractPieces(): PieceSet {
  return structuredClone(findPieceSet('abstract'));
}

describe('themes', () => {
  it('every bundled board theme and piece set loads without problems', () => {
    expect(boardThemes.length).toBeGreaterThan(0);
    expect(pieceSets.length).toBeGreaterThan(0);
    for (const t of boardThemes) expect(boardThemeProblems(t), t.id).toEqual([]);
    for (const t of pieceSets) expect(pieceSetProblems(t), t.id).toEqual([]);
  });

  it('puts any board with any pieces', () => {
    const t = findTheme('stone', 'abstract');
    expect(t.id).toBe('stone/abstract');
    expect(t.board.kind).toBe('image');
    expect(t.pieces.kind).toBe('procedural');
    expect(t.sounds?.step).toBeTruthy();
    expect(findTheme('stone', 'abstract')).toBe(t);
  });

  it('takes the defaults for missing or unknown ids', () => {
    expect(findTheme(null).id).toBe('stone/classic');
    expect(findTheme('toString', 'gone').id).toBe('stone/classic');
  });

  it('joins the attributions', () => {
    expect(findTheme('abstract', 'abstract').attribution).toBeNull();
    expect(findTheme('marble', 'classic').attribution).toBe(
      'Classic arimaa.com board artwork (public domain). Classic arimaa.com piece artwork (public domain).',
    );
  });

  it('an old single theme id names its board and pieces', () => {
    expect(splitThemeId('classic-marble')).toEqual({ board: 'marble', pieces: 'classic' });
    expect(splitThemeId('placeholder')).toEqual({ board: 'abstract', pieces: 'abstract' });
    expect(splitThemeId('toString')).toBeNull();
  });
});

describe('boardThemeProblems', () => {
  it('names a rank list of the wrong length', () => {
    const t = abstractBoard();
    if (t.board.kind === 'procedural') t.board.ranks = ['#fff', '#eee'];
    expect(boardThemeProblems(t)).toEqual(['`board.ranks` must list 8 colors, rank 1 to 8']);
  });

  it('takes a file per file or per class, and names a wrong class', () => {
    const t = abstractBoard();
    if (t.board.kind !== 'procedural') throw new Error('abstract is procedural');
    t.board.files = ['', '', '', '', '', '', '', '#fff'];
    expect(boardThemeProblems(t)).toEqual([]);
    t.board.files = ['#fff'];
    expect(boardThemeProblems(t)).toHaveLength(1);
    t.board.files = { middle: '#fff' } as never;
    expect(boardThemeProblems(t)).toEqual(["`board.files.middle` isn't a file class (outer, trap, center)"]);
  });

  it('names a missing overlay color', () => {
    const t = abstractBoard();
    delete (t.ui as Partial<typeof t.ui>).arrow;
    expect(boardThemeProblems(t)).toEqual(['`ui.arrow` must be a color']);
  });
});

describe('pieceSetProblems', () => {
  it('names a bad piece size', () => {
    const t = abstractPieces();
    if (t.pieces.kind !== 'procedural') throw new Error('abstract is procedural');
    t.pieces.sizes = { rabbit: { radius: 60 }, cat: { stroke: 40, radius: 30 }, wolf: {} } as never;
    expect(pieceSetProblems(t)).toEqual([
      '`pieces.sizes.rabbit`.radius must be a number over 0 and at most 50 (half a square)',
      '`pieces.sizes.cat`.stroke must be a number from 0 up to the radius',
      "`pieces.sizes.wolf` isn't a piece kind (rabbit, cat, dog, horse, camel, elephant)",
    ]);
  });

  it('names a turned image missing', () => {
    const t = structuredClone(findPieceSet('wedges'));
    if (t.pieces.kind !== 'image') throw new Error('wedges are images');
    delete t.pieces.turnedSrcs?.r;
    expect(pieceSetProblems(t)).toEqual(['`pieces.turnedSrcs` has no image for r']);
  });
});
