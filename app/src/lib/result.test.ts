import { describe, expect, it } from 'vitest';
import type { GameResult } from './bindings/GameResult';
import type { SessionView } from './bindings/SessionView';
import type { MoveNodeView } from './bindings/MoveNodeView';
import { describeResult, justEnded, lineEnd, scoreLimit, shortResult } from './result';

function view(notations: string[], ply = notations.length, result: GameResult | null = null): SessionView {
  return {
    moves: notations.map((notation, i) => ({ ply: i + 1, label: `${i}`, notation })),
    ply,
    result,
    livePly: null,
  } as SessionView;
}

/** A match's view, its live node at the end of its moves. */
function live(notations: string[], result: GameResult | null = null): SessionView {
  return { ...view(notations, notations.length, result), livePly: notations.length };
}

const goal: GameResult = { winner: 'gold', reason: 'goal' };

describe('shortResult', () => {
  it('names the winner and how, in a word or two', () => {
    expect(shortResult(goal)).toBe('Gold wins by goal');
    expect(shortResult({ winner: 'silver', reason: 'immobilization' })).toBe('Silver wins by immobilization');
    expect(shortResult({ winner: 'gold', reason: 'illegalMove' })).toBe('Gold wins by illegal move');
  });
});

describe('describeResult', () => {
  it('names the winner and the reason', () => {
    expect(describeResult(goal)).toEqual({ title: 'Gold wins', reason: 'A gold rabbit reached the goal.' });
    expect(describeResult({ winner: 'silver', reason: 'timeout' }).reason).toBe('Gold ran out of time.');
    expect(describeResult({ winner: 'gold', reason: 'elimination' }).reason).toBe('All silver rabbits were captured.');
  });

  it('names the limit a win on score came from', () => {
    const score: GameResult = { winner: 'silver', reason: 'score' };
    expect(describeResult(score, 'turns').reason).toBe('The turn limit was reached; Silver wins on score.');
    expect(describeResult(score, 'time').reason).toBe('The game time limit ran out; Silver wins on score.');
    expect(describeResult(score).reason).toBe('The game reached its limit; Silver wins on score.');
  });
});

describe('scoreLimit', () => {
  it("reads the limit from the sides' time controls", () => {
    expect(scoreLimit(['30s/0/100/0/10t', '30s/0/100/0/10t'])).toBe('turns');
    expect(scoreLimit(['30s/5m/100/0/2h', null])).toBe('time');
    expect(scoreLimit(['30s/0/100/0/10t', '30s/5m/100/0/2h'])).toBeNull();
    expect(scoreLimit(['30s/5m', null])).toBeNull();
    expect(scoreLimit([null, 'nonsense'])).toBeNull();
  });
});

describe('justEnded', () => {
  it('announces a final move or a result without one (a timeout)', () => {
    expect(justEnded(view(['a', 'b']), view(['a', 'b', 'c'], 3, goal))).toBe(true);
    expect(justEnded(view(['a', 'b']), view(['a', 'b'], 2, goal))).toBe(true);
  });

  it('ignores reaching the end of a finished game, and loads', () => {
    expect(justEnded(view(['a', 'b', 'c'], 1), view(['a', 'b', 'c'], 3, goal))).toBe(false);
    expect(justEnded(view(['a', 'b']), view(['x', 'y', 'z'], 3, goal))).toBe(false);
    expect(justEnded(view(['a']), view(['a', 'b', 'c'], 3, goal))).toBe(false);
    expect(justEnded(null, view(['a'], 1, goal))).toBe(false);
  });

  it('announces the last moves of a match arriving together', () => {
    expect(justEnded(live(['a', 'b']), live(['a', 'b', 'c', 'd'], goal))).toBe(true);
    expect(justEnded(live(['a', 'b']), live(['a', 'x', 'c', 'd'], goal))).toBe(false);
  });

  it('ignores opening a server game that has just ended', () => {
    expect(justEnded(live([]), live(['a', 'b', 'c'], goal))).toBe(false);
  });

  it('announces once', () => {
    expect(justEnded(view(['a'], 1, goal), view(['a'], 1, goal))).toBe(false);
  });
});

describe('lineEnd', () => {
  const node = (label: string, elapsedMs: number | null, extra: Partial<MoveNodeView> = {}) =>
    ({ label, elapsedMs, onLine: true, result: null, ...extra }) as MoveNodeView;
  const resign: GameResult = { winner: 'silver', reason: 'resignation' };

  it("adds up each side's time to the move with the result", () => {
    const tree = [
      node('1g', 60_000),
      node('1s', 30_000),
      node('2g', 5_000),
      node('2g', 99_000, { onLine: false }),
      node('2s', 7_000, { result: resign }),
      node('3g', 1_000),
    ];
    const end = lineEnd(tree)!;
    expect(end.node).toBe(tree[4]);
    expect(end.result).toEqual(resign);
    expect(end.times).toEqual({ game: 102_000, gold: 65_000, silver: 37_000 });
  });

  it('gives no times when a move has none', () => {
    const end = lineEnd([node('1g', 60_000), node('1s', null, { result: resign })]);
    expect(end?.times).toBeNull();
  });

  it('is null for a line without a result', () => {
    expect(lineEnd([node('1g', 1), node('1s', 2)])).toBeNull();
  });
});
