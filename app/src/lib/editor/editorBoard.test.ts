import { describe, expect, it } from 'vitest';
import { EditorBoard, letterOf, palettePieces, pieceOf } from './editorBoard';

const sq = (name: string) => (Number(name[1]) - 1) * 8 + 'abcdefgh'.indexOf(name[0]);
const at = (b: EditorBoard, name: string) => {
  const p = b.squares[sq(name)];
  return p ? letterOf(p) : null;
};

/** The short format with pieces on the given squares (`Ra2 eh8`). */
function short(spec: string): string {
  const b = new EditorBoard();
  for (const w of spec.split(' ').filter(Boolean)) b.put(sq(w.slice(1)), pieceOf(w[0])!);
  return b.toShort();
}

describe('EditorBoard', () => {
  it('reads and writes the short format', () => {
    const s = short('Ra2 Ed4 eh8 rh7');
    expect(s).toHaveLength(66);
    expect(s.startsWith('[       e       r')).toBe(true);
    const b = EditorBoard.fromShort(s);
    expect(b.toShort()).toBe(s);
    expect([at(b, 'a2'), at(b, 'd4'), at(b, 'h8'), at(b, 'a1')]).toEqual(['R', 'E', 'e', null]);
  });

  it('moves pieces with their ids and replaces what stood there', () => {
    const b = EditorBoard.fromShort(short('Ra2 Ed4'));
    const id = b.ids[sq('d4')];
    b.move(sq('d4'), sq('a2'));
    expect(at(b, 'a2')).toBe('E');
    expect(b.ids[sq('a2')]).toBe(id);
    expect(b.pieceViews()).toHaveLength(1);
    b.put(sq('c3'), pieceOf('c')!);
    expect(new Set(b.pieceViews().map((p) => p.id)).size).toBe(2);
    b.remove(sq('c3'));
    b.clear();
    expect(b.pieceViews()).toEqual([]);
  });

  it('mirrors and swaps colors', () => {
    const b = EditorBoard.fromShort(short('Ra2 Dc3 eh8'));
    b.mirror();
    expect([at(b, 'h2'), at(b, 'f3'), at(b, 'a8')]).toEqual(['R', 'D', 'e']);
    b.swapColors();
    expect([at(b, 'h7'), at(b, 'f6'), at(b, 'a1')]).toEqual(['r', 'd', 'E']);
  });

  it('lists a side’s pieces strongest first', () => {
    expect(palettePieces('silver').map(letterOf).join('')).toBe('emhdcr');
  });

  it('lets a square allow several pieces, for a search', () => {
    const b = EditorBoard.fromShort(short('Ed4'));
    const d4 = sq('d4');
    b.addChoice(d4, pieceOf('M')!);
    b.addChoice(d4, pieceOf('h')!);
    b.addChoice(d4, pieceOf('M')!);
    expect(b.choices()).toEqual([{ square: d4, pieces: 'EMh' }]);
    expect(b.toShort()).toBe(short('Ed4'));
    // Moved, mirrored and swapped with the square; put replaces it all.
    b.move(d4, sq('c3'));
    b.swapColors();
    expect(b.choices()).toEqual([{ square: sq('c6'), pieces: 'emH' }]);
    b.mirror();
    expect(b.choices()).toEqual([{ square: sq('f6'), pieces: 'emH' }]);
    // To a pattern and back.
    const p = b.toPattern();
    expect([p[sq('f6')], p[sq('a1')]]).toEqual(['emH', '']);
    const back = EditorBoard.fromPattern(p);
    expect([at(back, 'f6'), back.choices()]).toEqual(['e', [{ square: sq('f6'), pieces: 'emH' }]]);
    b.put(sq('f6'), pieceOf('R')!);
    expect(b.choices()).toEqual([]);
    // An empty square takes the first piece as its own.
    b.addChoice(sq('a1'), pieceOf('C')!);
    expect([at(b, 'a1'), b.choices().length]).toEqual(['C', 0]);
  });
  it('keeps the search marks through patterns, mirrors and swaps', () => {
    const p: string[] = Array(64).fill('');
    p[sq('c3')] = 'R.';
    p[sq('e5')] = '?';
    const b = EditorBoard.fromPattern(p);
    expect([at(b, 'c3'), at(b, 'e5')]).toEqual(['R', null]);
    expect(b.choices()).toEqual([
      { square: sq('c3'), pieces: 'R.' },
      { square: sq('e5'), pieces: '?' },
    ]);
    expect(b.toShort()).toBe(short('Rc3'));
    b.swapColors();
    b.mirror();
    expect(b.choices()).toEqual([
      { square: sq('d4'), pieces: '?' },
      { square: sq('f6'), pieces: 'r.' },
    ]);
    expect(EditorBoard.fromPattern(b.toPattern()).toPattern()).toEqual(b.toPattern());
    b.put(sq('f6'), pieceOf('E')!);
    b.remove(sq('d4'));
    expect(b.choices()).toEqual([]);
  });
});
