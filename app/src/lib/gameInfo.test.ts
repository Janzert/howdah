import { describe, expect, it } from 'vitest';
import type { GameInfoView } from './bindings/GameInfoView';
import { gameInfoText, gameLink, recordDate, timeControlsParts } from './gameInfo';
import { metaText } from './meta';

const none: GameInfoView = {
  timeControls: [null, null],
  arimaaCom: false,
  event: null,
  date: null,
  rated: null,
  gameId: null,
};

describe('gameInfoText', () => {
  it('says nothing without tags', () => {
    expect(gameInfoText(none)).toBeNull();
  });

  it('joins what the tags say', () => {
    const info = { ...none, event: 'Casual game', timeControls: ['2m/2m', '2m/2m'], rated: false, gameId: '671438' };
    expect(gameInfoText(info as GameInfoView)).toBe('Casual game · 2m/2m · unrated · #671438');
  });

  it("names each side's time control when they differ", () => {
    expect(metaText(timeControlsParts(['2m/2m', '30s/5m']))).toBe('Gold 2m/2m · Silver 30s/5m');
    expect(metaText(timeControlsParts([null, '30s/5m']))).toBe('Silver 30s/5m');
  });

  it("marks an arimaa.com game's time controls", () => {
    expect(timeControlsParts(['2m/2m', '2m/2m'], true)).toEqual([{ tc: '2m/2m', arimaaCom: true }]);
    expect(timeControlsParts(['2m/2m', '2m/2m'])).toEqual([{ tc: '2m/2m' }]);
  });

  it('keeps a date with unknown parts as written', () => {
    expect(recordDate('2014.??.??')).toBe('2014.??.??');
    expect(recordDate('2014.01.04')).toContain('2014');
  });
});

describe('gameLink', () => {
  it('is the viewer page, which the chat room opens on a board', () => {
    expect(gameLink('672605')).toBe('http://arimaa.com/arimaa/games/jsShowGame.cgi?gid=672605');
  });
});
