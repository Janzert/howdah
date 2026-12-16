import { describe, expect, it } from 'vitest';
import { DEFAULTS, parse } from './settings.svelte';

const none = { theme: null, muted: null };

describe('settings parse', () => {
  it('falls back to the defaults', () => {
    expect(parse(null, none)).toEqual(DEFAULTS);
    expect(parse('not json', none)).toEqual(DEFAULTS);
  });

  it('keeps valid values and drops invalid ones', () => {
    const s = parse(
      JSON.stringify({
        appearance: 'dark',
        coordinates: 'all',
        lastMoveArrows: false,
        engineLineArrows: false,
        sound: false,
        board: 'marble',
        pieces: 'abstract',
        hoverInput: 'step',
        humanAtBottom: false,
        boardsInWindows: true,
        analysisEngine: 'sharp-1',
        analysisSource: 'Sharp 2026',
        analysisMode: 'position',
        analysisMinutes: 10,
        volume: 40,
        spectatorTicks: true,
        chatRoomSound: false,
        chatPresence: 'hidden',
        stepMs: 120,
        continueTurns: false,
        defaultSetup: 'RRRDDRRRRHCMECHR',
        moveTimes: 'game',
        leaveChatForGames: false,
        chatFontSize: 18,
        timeFormat: '24',
        checkForUpdates: false,
        autoUpdateGames: false,
      }),
      none,
    );
    expect(s).toEqual({
      appearance: 'dark',
      board: 'marble',
      pieces: 'abstract',
      coordinates: 'all',
      lastMoveArrows: false,
      engineLineArrows: false,
      sound: false,
      hoverInput: 'step',
      humanAtBottom: false,
      boardsInWindows: true,
      analysisEngine: 'sharp-1',
      analysisSource: 'Sharp 2026',
      analysisMode: 'position',
      analysisMinutes: 10,
      volume: 40,
      spectatorTicks: true,
      chatRoomSound: false,
      chatPresence: 'hidden',
      stepMs: 120,
      continueTurns: false,
      defaultSetup: 'RRRDDRRRRHCMECHR',
      moveTimes: 'game',
      leaveChatForGames: false,
      chatFontSize: 18,
      timeFormat: '24',
      checkForUpdates: false,
      autoUpdateGames: false,
    });
    const bad = parse(
      JSON.stringify({
        appearance: 'dim',
        defaultSetup: 'RRRDDRRRRHCMECHH',
        coordinates: 'diagonal',
        lastMoveArrows: 'no',
        engineLineArrows: 0,
        sound: 'yes',
        board: 'gone',
        pieces: 'gone',
        analysisEngine: 3,
        volume: 'loud',
        moveTimes: 'all',
        timeFormat: '24h',
        checkForUpdates: 'no',
        chatPresence: 'some',
      }),
      none,
    );
    expect(bad).toEqual(DEFAULTS);
    const out = parse(JSON.stringify({ volume: 250, stepMs: -5, chatFontSize: 99 }), none);
    expect([out.volume, out.stepMs, out.chatFontSize]).toEqual([100, 0, 24]);
  });

  it('reads the keys older versions used', () => {
    expect(parse(JSON.stringify({ hoverArrows: true }), none).hoverInput).toBe('arrows');
    expect(parse(null, { theme: 'abstract', muted: '1' })).toMatchObject({
      board: 'abstract',
      pieces: 'abstract',
      sound: false,
    });
    // The single theme from before boards and pieces were chosen apart.
    expect(parse(JSON.stringify({ theme: 'classic-marble' }), none)).toMatchObject({
      board: 'marble',
      pieces: 'classic',
    });
    expect(parse(JSON.stringify({ theme: 'abstract', pieces: 'classic' }), none)).toMatchObject({
      board: 'abstract',
      pieces: 'classic',
    });
    // The settings object wins over them.
    expect(parse(JSON.stringify({ sound: true }), { theme: null, muted: '1' }).sound).toBe(true);
  });
});
