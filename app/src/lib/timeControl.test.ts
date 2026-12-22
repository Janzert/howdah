import { describe, expect, it } from 'vitest';
import {
  arimaaComExplicit,
  describeTimeControl,
  durationWords,
  parseTime,
  parseTimeControl,
  timeControlPieces,
} from './timeControl';

describe('parseTime', () => {
  it('reads times as the backend does', () => {
    expect(parseTime('15s')).toBe(15_000);
    expect(parseTime('2m30s')).toBe(150_000);
    expect(parseTime('2m30')).toBe(150_000);
    expect(parseTime('1h5', 'h')).toBe(3_900_000);
    expect(parseTime('1:30')).toBe(90_000);
    expect(parseTime('1:30', 'h')).toBe(5_400_000);
    expect(parseTime(':30')).toBe(30_000);
    expect(parseTime('0.5s')).toBe(500);
    expect(parseTime('1.5m')).toBe(90_000);
    expect(parseTime('1d')).toBe(86_400_000);
    expect(parseTime('4')).toBe(240_000);
  });

  it('refuses what the backend refuses', () => {
    expect(parseTime('x')).toBeNull();
    expect(parseTime('3q')).toBeNull();
    expect(parseTime('0.0001s')).toBeNull();
    expect(parseTime('1:2:3:4:5')).toBeNull();
    expect(parseTime('1.s')).toBeNull();
  });
});

describe('parseTimeControl', () => {
  it('fills in the defaults', () => {
    expect(parseTimeControl('2/2')).toEqual({
      tc: { moveMs: 120_000, reserveMs: 120_000, percent: 100, maxReserveMs: 0, gameMs: 0, turnLimit: 0, maxTurnMs: 0 },
    });
    expect(parseTimeControl('30s/5m/')).toMatchObject({ tc: { percent: 100 } });
    expect(parseTimeControl('1m/4m/100/0/90t')).toMatchObject({ tc: { turnLimit: 90, gameMs: 0 } });
    expect(parseTimeControl('1m/4m/100/0/4')).toMatchObject({ tc: { gameMs: 4 * 3_600_000 } });
  });

  it("reads an arimaa.com game's two fields as its server does", () => {
    expect(parseTimeControl('2/2', true)).toMatchObject({ tc: { percent: 0 } });
    expect(parseTimeControl('2/2/100', true)).toMatchObject({ tc: { percent: 100 } });
    expect(timeControlPieces('2/2/100/5', true)).toEqual(timeControlPieces('2/2/100/5'));
    expect(arimaaComExplicit('2m/5m')).toBe('2m/5m/0');
    expect(arimaaComExplicit('2m/5m/100')).toBe('2m/5m/100');
    expect(arimaaComExplicit('0/0/0/0/0')).toBe('0/0/0/0/0');
  });

  it('says what is wrong', () => {
    expect(parseTimeControl('1m')).toEqual({ error: 'A time control has 2 to 6 fields' });
    expect(parseTimeControl('1m/')).toEqual({ error: 'A time control needs a starting reserve' });
    expect(parseTimeControl('1m/4m/x')).toEqual({ error: 'Percent "x" isn\'t a whole number' });
    expect(parseTimeControl('1m/4q')).toEqual({ error: 'Reserve "4q" isn\'t a time' });
    expect(parseTimeControl('1m/4m/100/0/at')).toEqual({ error: 'Turn limit "at" isn\'t a number of turns' });
  });
});

describe('durationWords', () => {
  it('spells times out', () => {
    expect(durationWords(150_000)).toBe('2 minutes 30 seconds');
    expect(durationWords(1_000)).toBe('1 second');
    expect(durationWords(1_500)).toBe('1.5 seconds');
    expect(durationWords(3_600_000)).toBe('1 hour');
    expect(durationWords(86_400_000 * 21)).toBe('21 days');
    expect(durationWords(90_061_000)).toBe('1 day 1 hour 1 minute 1 second');
  });
});

describe('timeControlPieces', () => {
  it('gives each field its meaning', () => {
    expect(timeControlPieces('15s/2m30s/100/0/1h/2m30s')).toEqual([
      { text: '15s', tip: '15 seconds given for each move' },
      { text: '/' },
      { text: '2m30s', tip: '2 minutes 30 seconds of starting reserve' },
      { text: '/' },
      { text: '100', tip: "All of a move's unused time is added to the reserve" },
      { text: '/' },
      { text: '0', tip: 'No limit on the reserve' },
      { text: '/' },
      { text: '1h', tip: 'The game ends after 1 hour' },
      { text: '/' },
      { text: '2m30s', tip: 'At most 2 minutes 30 seconds for any one turn' },
    ]);
  });

  it('words the other cases', () => {
    const tips = (tc: string) => timeControlPieces(tc)!.flatMap((p) => (p.tip ? [p.tip] : []));
    expect(tips('2/2')[1]).toBe('2 minutes of starting reserve');
    expect(tips('1d/14d/75/14d/90t')).toEqual([
      '1 day given for each move',
      '14 days of starting reserve',
      "75% of a move's unused time is added to the reserve",
      'Unused time builds the reserve up to 14 days at most',
      'The game ends after 90 turns each',
    ]);
    expect(timeControlPieces('nonsense')).toBeNull();
  });
});

describe('describeTimeControl', () => {
  it('describes every field, defaults included', () => {
    expect(describeTimeControl('30s/2m')).toEqual({
      lines: [
        '30 seconds given for each move',
        '2 minutes of starting reserve',
        "All of a move's unused time is added to the reserve",
        'No limit on the reserve',
        'No limit on the length of the game',
        'No limit on the time for one turn',
      ],
    });
  });

  it("calls arimaa.com's postal control no time limit", () => {
    expect(describeTimeControl('0/0/0/0/0')).toEqual({ lines: ['No time limit'] });
  });
});
