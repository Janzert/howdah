import { describe, expect, it } from 'vitest';
import { mp3Gapless, untrimmed } from './mp3';
import { dataUrlBytes } from './wav';

const bundled = import.meta.glob<string>(['../sounds/board/*.mp3', '../sounds/app/*.mp3', '../themes/**/*.mp3'], {
  eager: true,
  query: '?inline',
  import: 'default',
});

describe('mp3', () => {
  it('reads the gapless header of every bundled sound', () => {
    expect(Object.keys(bundled).length).toBe(19);
    for (const [path, url] of Object.entries(bundled)) {
      const g = mp3Gapless(dataUrlBytes(url));
      expect(g, path).not.toBeNull();
      expect(g!.sampleRate, path).toBe(48000);
      expect(g!.frameSamples, path).toBe(1152);
      // LAME's delay (576) and the decoder's (529).
      expect(g!.skip, path).toBe(1105);
      expect(g!.length, path).toBeGreaterThan(0);
      expect(g!.length, path).toBeLessThan(g!.frames * 1152);
    }
  });

  it('has a sound for every app-wide event', () => {
    const files = Object.keys(import.meta.glob('../sounds/app/*.mp3')).map((p) => p.slice(p.lastIndexOf('/') + 1));
    const events = [
      'setupDone',
      'illegal',
      'yourTurn',
      'gameStart',
      'win',
      'loss',
      'timeout',
      'tick',
      'join',
      'leave',
      'chat',
      'notification',
    ];
    expect(files.sort()).toEqual(events.map((e) => `${e}.mp3`).sort());
  });

  // step.mp3's numbers: 13 frames, the sound 12733 samples (its WAV's
  // length) starting 1105 in.
  const step = { sampleRate: 48000, frameSamples: 1152, frames: 13, skip: 1105, length: 12733 };

  it('leaves a buffer the decoder trimmed', () => {
    expect(untrimmed(step, 12733, 48000)).toBeNull();
    expect(untrimmed(step, Math.round((12733 * 44100) / 48000), 44100)).toBeNull();
  });

  it('cuts the silence from one it left whole (WebKit)', () => {
    expect(untrimmed(step, 13 * 1152, 48000)).toEqual({ start: 1105, length: 12733 });
    // Resampled to the output's rate.
    const cut = untrimmed(step, Math.round((13 * 1152 * 44100) / 48000), 44100)!;
    expect(cut.start).toBe(Math.round((1105 * 44100) / 48000));
    expect(Math.abs(cut.length - (12733 * 44100) / 48000)).toBeLessThanOrEqual(1);
  });

  it('leaves a length it does not recognize', () => {
    expect(untrimmed(step, 14000, 48000)).toBeNull();
  });

  it('refuses what is not an MP3 with a gapless header', () => {
    expect(mp3Gapless(new Uint8Array(64))).toBeNull();
    expect(mp3Gapless(new TextEncoder().encode('RIFF....WAVEfmt '))).toBeNull();
  });
});
