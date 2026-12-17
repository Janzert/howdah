import { describe, expect, it } from 'vitest';
import {
  EMPTY_FORM,
  choiceWords,
  dayStart,
  importWords,
  percent,
  resultWords,
  setupOpen,
  setupPieces,
  setupSquares,
  setupWords,
  sourceName,
  toFilter,
} from './library';
import { analysisFileName, exportName } from './files';

describe('library', () => {
  it('words results, old draws included', () => {
    expect(resultWords({ winner: 'g', termination: 'g' })).toBe('Gold won by goal');
    expect(resultWords({ winner: 's', termination: null })).toBe('Silver won');
    expect(resultWords({ winner: 'd', termination: 'n' })).toBe('Draw (no rabbits left)');
    expect(resultWords({ winner: null, termination: null })).toBe('No result');
  });

  it('reads dates as UTC days', () => {
    expect(dayStart('2018-11-01')).toBe(1541030400);
    expect(dayStart('2018-11-01', true)).toBe(1541116800);
    expect(dayStart('')).toBeNull();
  });

  it('counts the side and result only with a player', () => {
    const f = toFilter({ ...EMPTY_FORM, side: 'gold', outcome: 'won', opponent: ' Bob ', rated: 'unrated' });
    expect(f).toMatchObject({ player: null, side: null, outcome: null, opponent: 'Bob', rated: false });
    expect(toFilter({ ...EMPTY_FORM, player: 'Ann', side: 'gold' }).side).toBe('gold');
  });

  it('reads setup keys for either side', () => {
    const key = 'RRRCCRRRRHDMEDHR';
    expect(setupWords(key, 'gold')).toBe('elephant e2, camel d2, horses b2 g2, dogs c2 f2, cats d1 e1');
    expect(setupWords(key, 'silver')).toBe('elephant e7, camel d7, horses b7 g7, dogs c7 f7, cats d8 e8');
    expect(setupPieces(key, 'gold')).toHaveLength(16);
    expect(setupPieces(key, 'silver')[0]).toEqual({ file: 0, back: true, rank: 8, kind: 'rabbit' });
    expect(percent(1, 3)).toBe('33%');
    expect(percent(0, 0)).toBe('–');
  });

  it('passes the setups on', () => {
    const f = toFilter({ ...EMPTY_FORM, goldSetup: 'RRRCCRRRRHDMEDHR' });
    expect(f).toMatchObject({ goldSetup: 'RRRCCRRRRHDMEDHR', silverSetup: null });
  });

  it('asks for either color only with a gold setup alone', () => {
    const either = { ...EMPTY_FORM, goldSetup: 'RRR??RRRR???????', setupsEitherColor: true };
    expect(toFilter(either).setupsEitherColor).toBe(true);
    expect(toFilter({ ...either, silverSetup: 'RRRRRRRR????????' }).setupsEitherColor).toBeNull();
    expect(toFilter({ ...either, goldSetup: '' }).setupsEitherColor).toBeNull();
    expect(toFilter(EMPTY_FORM).setupsEitherColor).toBeNull();
  });

  it('passes a position on only when there is one', () => {
    expect(toFilter(EMPTY_FORM)).toMatchObject({ position: null, positionMatch: null });
    const short = `[${' '.repeat(35)}EM${' '.repeat(27)}]`;
    const f = toFilter({ ...EMPTY_FORM, position: short, positionSide: 'silver', positionMatch: 'pieces' });
    expect(f).toMatchObject({ position: { short, sideToMove: 'silver' }, positionMatch: 'pieces' });
    expect(f.positionChoices).toBeNull();
    const choices = [{ square: 27, pieces: 'EMh' }];
    const pieces = { ...EMPTY_FORM, position: short, positionMatch: 'pieces' as const, positionChoices: choices };
    expect(toFilter(pieces).positionChoices).toEqual(choices);
    expect(toFilter({ ...pieces, positionMatch: 'exact' }).positionChoices).toBeNull();
    expect(choiceWords(choices)).toBe('d4 E/M/h');
  });

  it('filters by source', () => {
    expect(toFilter({ ...EMPTY_FORM, fromDb: '4' }).fromDb).toBe(4);
    expect(toFilter(EMPTY_FORM).fromDb).toBeNull();
  });

  it('names sources', () => {
    expect(sourceName({ own: true, name: '' })).toBe('This computer');
    expect(sourceName({ own: false, name: 'base' })).toBe("arimaa.com's archive");
    expect(sourceName({ own: false, name: ' ' })).toBe('An imported file');
    expect(sourceName({ own: false, name: 'Ann' })).toBe('Ann');
  });

  it('words an import', () => {
    const none = {
      kind: 'records',
      name: 'games.txt',
      records: 3,
      gamesAdded: 0,
      gamesFilled: 0,
      gamesKept: 0,
      movesAdded: 0,
      annotationsAdded: 0,
      annotationConflicts: 0,
      evalsAdded: 0,
      evalsReplaced: 0,
      undecided: false,
      earlier: [],
      linesRemoved: 0,
    };
    expect(importWords(none)).toBe('games.txt: nothing new.');
    expect(importWords({ ...none, gamesKept: 1, movesAdded: 3, linesRemoved: 2 })).toBe(
      'games.txt: 1 game already here (3 moves added to them), 2 moves of earlier lines replaced.',
    );
    expect(importWords({ ...none, gamesAdded: 1, gamesKept: 2, movesAdded: 1, annotationsAdded: 3 })).toBe(
      'games.txt: 1 game added, 2 games already here (1 move and 3 comments added to them).',
    );
    expect(importWords({ ...none, gamesKept: 1, annotationConflicts: 1, evalsReplaced: 2 })).toBe(
      "games.txt: 1 game already here, 1 comment you'd both changed kept beside yours, under the file's name, " +
        '2 evals replaced by ones from more search.',
    );
  });

  it('names export files', () => {
    expect(exportName('99of9 vs Fritzlein', new Date('2026-11-19T12:00:00Z'))).toBe(
      'games-99of9-vs-fritzlein-2026-11-19.db',
    );
    expect(exportName('', new Date('2026-11-19T12:00:00Z'))).toBe('games-export-2026-11-19.db');
    expect(analysisFileName('Clew 1.0 r009', new Date('2026-12-04T12:00:00Z'))).toBe(
      'analysis-clew-1-0-r009-2026-12-04.json',
    );
  });
});

describe('setup patterns', () => {
  it('reads open squares and sets', () => {
    expect(setupSquares('RRR[CD][CD]RRRRH?ME?HR')).toHaveLength(16);
    expect(setupSquares('RRR[CD][CD]RRRRH?ME?HR')[3]).toBe('[CD]');
    expect(setupOpen('RRR??RRRR??????R').map((o) => `${o.file}${o.back ? 'b' : 'f'}`)).toEqual([
      '3b',
      '4b',
      '1f',
      '2f',
      '3f',
      '4f',
      '5f',
      '6f',
    ]);
    expect(setupPieces('RRR??RRRR??????R', 'gold')).toHaveLength(8);
  });
  it('words a pattern with its rabbits', () => {
    expect(setupWords('RRR??RRRR??????R', 'gold')).toBe('rabbits a1 a2 b1 c1 f1 g1 h1 h2, other pieces anywhere else');
    expect(setupWords('RRR??RRRRH?ME?HR', 'silver')).toBe(
      'elephant e7, camel d7, horses b7 g7, rabbits a7 a8 b8 c8 f8 g8 h7 h8, other pieces anywhere else',
    );
  });
});
