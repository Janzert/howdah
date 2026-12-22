import { describe, expect, it } from 'vitest';
import type { RetroView } from './bindings/RetroView';
import { otherSideText, retroAway, retroCount, retroText } from './retro';

const played = { label: '12g', notation: 'Ee2n', steps: null };
const tried = { label: '12g', notation: 'Ra2n', steps: null };

const view = (over: Partial<RetroView>): RetroView => ({
  side: 'gold',
  status: 'find',
  solving: true,
  position: 5,
  atPosition: true,
  played,
  choice: null,
  lastTry: null,
  unchecked: false,
  engine: 'Sharp',
  done: 1,
  total: 3,
  running: false,
  ...over,
});

describe('retroText', () => {
  it('names the move played and the side to improve on it', () => {
    expect(retroText(view({}))).toEqual({ head: '12g Ee2n was played', body: 'Find a better move for Gold.' });
  });

  it('says why a try isn’t taken', () => {
    const wrong = { status: 'wrong', lastTry: tried } as const;
    expect(retroText(view(wrong)).body).toBe('Not 12g Ra2n. Try another move for Gold.');
    expect(retroText(view({ ...wrong, unchecked: true, engine: null })).body).toContain('no engine to check it');
    expect(retroText(view({ ...wrong, unchecked: true })).body).toContain('Sharp gave no eval');
  });

  it('notices browsing away, but not while a try is checked', () => {
    expect(retroAway(view({ atPosition: false }))).toBe(true);
    expect(retroAway(view({ atPosition: false, status: 'checking' }))).toBe(false);
    expect(retroAway(view({ atPosition: false, status: 'right', solving: false }))).toBe(false);
  });

  it('ends by what was found', () => {
    const done = { status: 'done', solving: false, played: null } as const;
    expect(retroText(view({ ...done, done: 3 })).head).toBe('Done with Gold’s mistakes');
    expect(retroText(view({ ...done, done: 0, total: 0 })).head).toBe('No mistakes found for Gold');
    expect(retroText(view({ ...done, done: 3, running: true })).head).toBe('Waiting for the analysis');
    expect(retroText(view({ ...done, done: 2 })).head).toBe('More mistakes found');
    expect(otherSideText(view(done))).toBe('Review Silver’s mistakes');
  });
});

describe('retroCount', () => {
  it('counts the one being solved, and one just done once', () => {
    expect(retroCount(view({}))).toBe('2 / 3');
    expect(retroCount(view({ status: 'right', solving: false, done: 2 }))).toBe('2 / 3');
    expect(retroCount(view({ done: 0, total: 0 }))).toBe('');
  });
});
