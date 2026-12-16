import { describe, expect, it } from 'vitest';
import {
  ANY,
  addPiece,
  isOpen,
  problems,
  readPattern,
  removePiece,
  squareWords,
  togglePiece,
  writePattern,
} from './setupSearch';

describe('setup search patterns', () => {
  it('reads and writes patterns and keys', () => {
    const p = 'RRR[DC][CD]RRRRH?ME?HR';
    const squares = readPattern(p);
    expect(squares[3]).toBe('CD');
    expect(squares[9]).toBe('H');
    expect(squares[10]).toBe(ANY);
    expect(writePattern(squares)).toBe('RRR[CD][CD]RRRRH?ME?HR');
    expect(writePattern(readPattern('RRRRRRRRDHCMECHD'))).toBe('RRRRRRRRDHCMECHD');
    expect(isOpen(readPattern(''))).toBe(true);
    expect(writePattern(readPattern(''))).toBe('?'.repeat(16));
  });
  it('adds, takes away and toggles pieces', () => {
    expect(addPiece(ANY, 'C')).toBe('C');
    expect(addPiece('D', 'C')).toBe('CD');
    expect(addPiece('CD', 'C')).toBe('CD');
    expect(removePiece('CD', 'C')).toBe('D');
    expect(removePiece('C', 'C')).toBe(ANY);
    expect(removePiece(ANY, 'C')).toBe(ANY);
    expect(togglePiece('R', 'C')).toBe('RC');
    expect(togglePiece('RC', 'C')).toBe('R');
    expect(togglePiece(ANY, 'E')).toBe('E');
  });
  it('words squares and finds impossible patterns', () => {
    expect(squareWords(ANY)).toBe('any piece');
    expect(squareWords('CD')).toBe('cat or dog');
    expect(squareWords('RCD')).toBe('rabbit, cat or dog');
    expect(problems(readPattern('EE??????????????'))).toEqual(['2 elephants, but a side has 1']);
    expect(problems(readPattern('RRRRRRRR[RC]???????'))).toEqual([]);
  });
});
