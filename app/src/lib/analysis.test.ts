import { describe, expect, it } from 'vitest';
import {
  budgetSeconds,
  linkNoteText,
  runEndText,
  analysisEngine,
  engineForSource,
  enginesWithoutLines,
  barEval,
  earlierEval,
  evalGraph,
  evalTitle,
  formatChance,
  formatEval,
  formatRabbits,
  goldShare,
  markTitle,
  nodesPerSecond,
  pvMoves,
  shortEval,
  sourceLabel,
  sweepText,
} from './analysis';
import type { AnalysisLine } from './bindings/AnalysisLine';
import type { EngineSpec } from './bindings/EngineSpec';
import type { Eval } from './bindings/Eval';
import type { MoveNodeView } from './bindings/MoveNodeView';

const line = (over: Partial<AnalysisLine> = {}): AnalysisLine => ({
  node: 3,
  depth: '12',
  eval: { kind: 'centiRabbits', value: 35, chance: null },
  pv: [
    { label: '3g', notation: 'Ee2n Ee3n', steps: null },
    { label: '3s', notation: 'ee7s', steps: null },
  ],
  nodes: 2_400_000,
  timeMs: 2000,
  runnerUpLead: null,
  ...over,
});

describe('analysis display', () => {
  it('reads evals from gold’s side', () => {
    expect(formatEval({ kind: 'centiRabbits', value: 35, chance: null })).toBe('+0.35');
    expect(formatEval({ kind: 'centiRabbits', value: -120, chance: null })).toBe('−1.20');
    expect(formatEval({ kind: 'centiRabbits', value: 0, chance: null })).toBe('0.00');
    expect(formatEval({ kind: 'decided', winner: 'silver', turns: null })).toBe('Silver wins');
    expect(formatEval({ kind: 'decided', winner: 'gold', turns: 2 })).toBe('Gold wins in 2');
    expect(evalTitle({ kind: 'decided', winner: 'gold', turns: 2 })).toBe(
      "Gold wins (in 2 of gold's turns), proven by the engine",
    );
    expect(formatEval(null)).toBe('');
    expect(formatRabbits(-5)).toBe('−0.05');
  });

  it('reads a win chance as gold’s', () => {
    const e: Eval = { kind: 'centiRabbits', value: 166, chance: 637 };
    expect(formatEval(e)).toBe('Gold 64%');
    expect(shortEval(e)).toBe('64%');
    expect(goldShare(e)).toBe(0.637);
    expect(evalTitle(e)).toBe("Gold's chance of winning 64%; +1.66 in rabbits");
    expect(evalTitle({ kind: 'centiRabbits', value: -35, chance: null })).toBe("−0.35 rabbits, from gold's side");
    expect(formatChance(996)).toBe('99.6%');
    expect(formatChance(4)).toBe('0.4%');
    expect(formatChance(10)).toBe('1%');
    expect(formatChance(1000)).toBe('100.0%');
  });

  it('fills the eval bar from gold’s end', () => {
    expect(goldShare(null)).toBe(0.5);
    expect(goldShare({ kind: 'centiRabbits', value: 0, chance: null })).toBe(0.5);
    expect(goldShare({ kind: 'centiRabbits', value: 100, chance: null })).toBeCloseTo(0.58, 2);
    expect(goldShare({ kind: 'centiRabbits', value: -100, chance: null })).toBeCloseTo(0.42, 2);
    expect(goldShare({ kind: 'decided', winner: 'gold', turns: null })).toBe(1);
    expect(goldShare({ kind: 'decided', winner: 'silver', turns: null })).toBe(0);
  });

  it('sends the PV up to the clicked turn', () => {
    expect(pvMoves(line(), 0)).toEqual(['Ee2n Ee3n']);
    expect(pvMoves(line(), 1)).toEqual(['Ee2n Ee3n', 'ee7s']);
  });

  it('shortens nodes per second', () => {
    expect(nodesPerSecond(line())).toBe('1.2M');
    expect(nodesPerSecond(line({ nodes: 5000, timeMs: 1000 }))).toBe('5k');
    expect(nodesPerSecond(line({ timeMs: 0 }))).toBeNull();
    expect(nodesPerSecond(line({ nodes: null }))).toBeNull();
  });

  it('picks the engine used last, or the first', () => {
    const e = (id: string): EngineSpec => ({ id, name: id, program: id, args: [], workingDir: null, options: [] });
    expect(analysisEngine([e('a'), e('b')], 'b')?.id).toBe('b');
    expect(analysisEngine([e('a'), e('b')], 'gone')?.id).toBe('a');
    expect(analysisEngine([], 'a')).toBeNull();
  });

  it("runs the shown source's engine, if it's installed", () => {
    const e = (id: string): EngineSpec => ({ id, name: id, program: id, args: [], workingDir: null, options: [] });
    const sources = [
      { source: 'A 1', lines: 5, engines: ['a', 'a2'] },
      { source: 'Gone 1', lines: 3, engines: ['gone'] },
    ];
    expect(engineForSource([e('a'), e('a2'), e('b')], sources, 'A 1', 'a2')?.id).toBe('a2');
    expect(engineForSource([e('a'), e('a2'), e('b')], sources, 'A 1', 'b')?.id).toBe('a');
    expect(engineForSource([e('a'), e('b')], sources, 'Gone 1', 'b')).toBeNull();
    expect(engineForSource([e('a'), e('b')], sources, null, 'b')?.id).toBe('b');
    expect(enginesWithoutLines([e('a'), e('b')], sources).map((x) => x.id)).toEqual(['b']);
  });

  it('names a source by its installed engines, else by itself', () => {
    const e = (id: string, name: string): EngineSpec => ({
      id,
      name,
      program: id,
      args: [],
      workingDir: null,
      options: [],
    });
    const source = { source: 'Clew 0.1.0 clew a0100c98', lines: 5, engines: ['r25', 'gone'] };
    expect(sourceLabel([e('r9', 'Clew r009'), e('r25', 'Clew r025')], source)).toBe('Clew r025');
    expect(sourceLabel([e('r9', 'Clew r009')], source)).toBe('Clew 0.1.0 clew a0100c98');
  });
});

describe('evalGraph', () => {
  const move = (id: number, ply: number, value: number | null, depth = 0) =>
    ({
      id,
      ply,
      depth,
      label: `${ply}g`,
      eval: value == null ? null : { kind: 'centiRabbits', value, chance: null },
    }) as unknown as MoveNodeView;

  it('is empty without evals', () => {
    expect(evalGraph([move(1, 1, null)])).toEqual([]);
  });

  it('keeps the main line and spaces the moves by ply', () => {
    const tree = [move(1, 1, null), move(2, 3, 0), move(9, 4, 500, 1), move(3, 4, 100), move(4, 7, -100)];
    const graph = evalGraph(tree);
    expect(graph.map((p) => p.id)).toEqual([2, 3, 4]);
    expect(graph.map((p) => p.at)).toEqual([0, 0.25, 1]);
    expect(graph[0].share).toBe(0.5);
  });

  it('survives a single move', () => {
    expect(evalGraph([move(2, 3, 0)])[0].at).toBe(0);
  });
});

describe('shortEval', () => {
  it('shows a win as on the eval bar', () => {
    expect(shortEval({ kind: 'decided', winner: 'silver', turns: null } as Eval)).toBe('L');
    expect(shortEval({ kind: 'decided', winner: 'gold', turns: 2 })).toBe('W2');
    expect(shortEval({ kind: 'centiRabbits', value: 35, chance: null })).toBe('+0.35');
  });
});

describe('markTitle', () => {
  it('names the mark and the better move', () => {
    expect(markTitle({ glyph: '??', best: 'Ee2n', provisional: false, eval: null, line: [] })).toBe(
      'Blunder, by the engine. Best was Ee2n',
    );
    expect(markTitle({ glyph: '?!', best: null, provisional: true, eval: null, line: [] })).toBe(
      'Dubious, by the engine (provisional: more search may change it)',
    );
  });
  it('praises a move better than the engine’s choice', () => {
    expect(markTitle({ glyph: '!!', best: 'Ee2n', provisional: false, eval: null, line: [] })).toBe(
      'Brilliant, by the engine. Better than its choice, Ee2n',
    );
    expect(markTitle({ glyph: '!?', best: null, provisional: false, eval: null, line: [] })).toBe(
      'Interesting, by the engine',
    );
  });
});

describe('sweepText', () => {
  const view = {
    done: 40,
    total: 88,
    queued: 0,
    remainingMs: 190_400,
    afterGameMs: null,
    spentMs: 750_000,
    settled: false,
    live: false,
  };
  it('words each phase', () => {
    expect(sweepText({ ...view, phase: 'quick' })).toBe('Quick pass 40/88');
    expect(sweepText({ ...view, phase: 'refining' })).toBe('Refining, 3:10 left');
    expect(sweepText({ ...view, phase: 'following', live: true })).toBe('Following the game, 3:10 left');
  });
  it('counts up in a run until stopped', () => {
    const open = { ...view, remainingMs: null };
    expect(sweepText({ ...open, phase: 'refining' })).toBe('Refining, 12:30 so far');
    expect(sweepText({ ...open, phase: 'refining', settled: true })).toBe('Settled, deepening, 12:30 so far');
    expect(sweepText({ ...open, phase: 'following', live: true })).toBe('Following the game, 12:30 so far');
  });
  it('says what a game in progress has spent, and what waits for its end', () => {
    const live = { ...view, remainingMs: null, afterGameMs: 300_000, live: true };
    expect(sweepText({ ...live, phase: 'following' })).toBe('Following the game, 12:30 so far, 5:00 after the game');
  });
});

describe('barEval', () => {
  const searched: Eval = { kind: 'centiRabbits', value: 0, chance: null };
  it('gives the winner the bar when the position ends the game', () => {
    for (const reason of ['goal', 'elimination', 'immobilization'] as const) {
      expect(barEval({ winner: 'silver', reason }, searched)).toEqual({
        kind: 'decided',
        winner: 'silver',
        turns: null,
      });
    }
    expect(barEval({ winner: 'gold', reason: 'goal' }, null)).toEqual({ kind: 'decided', winner: 'gold', turns: null });
  });
  it("keeps the search's eval for a result decided off the board", () => {
    for (const reason of ['timeout', 'resignation', 'illegalMove', 'score', 'forfeit'] as const) {
      expect(barEval({ winner: 'gold', reason }, searched)).toBe(searched);
    }
    expect(barEval(null, searched)).toBe(searched);
    expect(barEval(null, null)).toBeNull();
  });
});

describe('earlierEval', () => {
  const node = (id: number, parent: number, value: number | null) =>
    ({
      id,
      parent,
      eval: value == null ? null : { kind: 'centiRabbits', value, chance: null },
    }) as unknown as MoveNodeView;
  // 1 (+50) - 2 (none) - 3 (none); a variation 4 (+300) - 5 (none) from 2.
  const tree = [node(1, 0, 50), node(2, 1, null), node(3, 2, null), node(4, 2, 300), node(5, 4, null)];

  it('walks back along the line to a move with an eval', () => {
    expect(earlierEval(tree, 3)).toEqual({ kind: 'centiRabbits', value: 50, chance: null });
    expect(earlierEval(tree, 5)).toEqual({ kind: 'centiRabbits', value: 300, chance: null });
  });

  it("leaves out the node's own eval, and finds none before the first", () => {
    expect(earlierEval(tree, 4)).toMatchObject({ value: 50 });
    expect(earlierEval(tree, 1)).toBeNull();
    expect(earlierEval(tree, 0)).toBeNull();
  });
});

describe('run over the game', () => {
  it('turns minutes into a budget, 0 running until stopped', () => {
    expect(budgetSeconds(5)).toBe(300);
    expect(budgetSeconds(0)).toBeNull();
  });

  it('says why a run stopped its engine', () => {
    expect(runEndText('done', 5)).toBe('Game analysed');
    expect(runEndText('settled', 5)).toBe('Nothing to analyse in 5 min: the evals are settled');
  });
});

describe('linkNoteText', () => {
  const time = (t: number) => `t${t}`;
  const status = { file: 'https://example.org/a/1/analysis.json', fetchedAt: 100, dueAt: 260, givenUp: false };
  it('says when newer results are expected', () => {
    expect(linkNoteText({ ...status, nextAt: 200 }, 150, time)).toBe(
      'Preliminary results: newer ones are expected around t200.',
    );
    expect(linkNoteText({ ...status, nextAt: 200 }, 210, time)).toBe(
      'Preliminary results: newer ones should be out (expected around t200).',
    );
    expect(linkNoteText({ ...status, fetchedAt: 270, nextAt: 200 }, 280, time)).toBe(
      'Preliminary results: newer ones were expected around t200, but aren’t out yet.',
    );
  });
  it('without a time, or once given up', () => {
    expect(linkNoteText({ ...status, nextAt: null }, 150, time)).toBe(
      'Preliminary results, from t100: the analysis was still running.',
    );
    expect(linkNoteText({ ...status, nextAt: 200, givenUp: true }, 150, time)).toBe(
      'Preliminary results: the analysis never finished.',
    );
  });
});
