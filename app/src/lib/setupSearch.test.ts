import { describe, expect, it } from 'vitest';
import { ANY, choose, isOpen, problems, readPattern, squareWords, writePattern } from './setupSearch';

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
  it('replaces or adds a piece', () => {
    expect(choose(ANY, 'C', true)).toBe('C');
    expect(choose('R', 'C', false)).toBe('C');
    expect(choose('R', 'C', true)).toBe('RC');
    expect(choose('DC'.split('').sort().join(''), 'C', true)).toBe('D');
    expect(choose('C', 'C', true)).toBe(ANY);
    expect(choose('C', null, false)).toBe(ANY);
  });
  it('words squares and finds impossible patterns', () => {
    expect(squareWords(ANY)).toBe('any piece');
    expect(squareWords('CD')).toBe('cat or dog');
    expect(squareWords('RCD')).toBe('rabbit, cat or dog');
    expect(problems(readPattern('EE??????????????'))).toEqual(['2 elephants, but a side has 1']);
    expect(problems(readPattern('RRRRRRRR[RC]???????'))).toEqual([]);
  });
});
