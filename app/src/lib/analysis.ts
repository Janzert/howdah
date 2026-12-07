// Reading analysis results for display: evals as text and as an eval-bar
// share, and the moves a PV click or hover sends.
import type { AnalysisLine } from './bindings/AnalysisLine';
import type { AnalysisLinkStatus } from './bindings/AnalysisLinkStatus';
import type { AnalysisSourceView } from './bindings/AnalysisSourceView';
import type { EngineSpec } from './bindings/EngineSpec';
import type { Eval } from './bindings/Eval';
import type { GameResult } from './bindings/GameResult';
import type { MoveMark } from './bindings/MoveMark';
import type { RunEnd } from './bindings/RunEnd';
import type { MoveNodeView } from './bindings/MoveNodeView';
import type { NodeId } from './bindings/NodeId';
import type { SweepView } from './bindings/SweepView';

/** Centi-rabbits giving gold about 73% of the eval bar (a logistic: a
 * rabbit up in the opening, about +100, is about 58%). An engine's win
 * chance goes on the bar as it is (`EVAL_BAR_SCALE` in `dto.rs`). */
export const EVAL_BAR_SCALE = 300;

/** Gold's share of the eval bar, 0..1: its chance of winning when the
 * engine gave one. */
export function goldShare(e: Eval | null): number {
  if (!e) return 0.5;
  if (e.kind === 'decided') return e.winner === 'gold' ? 1 : 0;
  if (e.chance != null) return e.chance / 1000;
  return 1 / (1 + Math.exp(-e.value / EVAL_BAR_SCALE));
}

/** The eval of the nearest move before `node` on its line that analysis
 * looked at, or null: where the eval bar fills from when the shown
 * position's first eval arrives. */
export function earlierEval(tree: MoveNodeView[], node: NodeId): Eval | null {
  const byId = new Map(tree.map((n) => [n.id, n]));
  let at = byId.get(node);
  while (at) {
    at = byId.get(at.parent);
    if (at?.eval) return at.eval;
  }
  return null;
}

/** The eval the bar shows at a node: a win for the winner when the
 * position itself ends the game (goal, elimination, immobilization),
 * since engines don't search a finished position; otherwise the search's
 * eval. A result decided off the board (timeout, resignation, ...) keeps
 * the search's eval of the position. */
export function barEval(result: GameResult | null, searched: Eval | null): Eval | null {
  if (result && (result.reason === 'goal' || result.reason === 'elimination' || result.reason === 'immobilization')) {
    return { kind: 'decided', winner: result.winner, turns: null };
  }
  return searched;
}

/** An eval from gold's side: its chance of winning when the engine gave
 * one (`Gold 63%`), otherwise rabbits (`+0.35`), or who has a proven win
 * and in how many of its turns (`Gold wins in 2`). */
export function formatEval(e: Eval | null): string {
  if (!e) return '';
  if (e.kind === 'decided') return `${e.winner === 'gold' ? 'Gold' : 'Silver'} wins${inTurns(e.turns)}`;
  if (e.chance != null) return `Gold ${formatChance(e.chance)}`;
  return formatRabbits(e.value);
}

/** An eval short enough for a move list row: gold's chance (`63%`), its
 * rabbits, or `W`/`L` for a win or loss for gold, as on the eval bar,
 * with the winner's turns to it when known (`W2`). */
export function shortEval(e: Eval): string {
  if (e.kind === 'decided') return `${e.winner === 'gold' ? 'W' : 'L'}${e.turns ?? ''}`;
  if (e.chance != null) return formatChance(e.chance);
  return formatRabbits(e.value);
}

/** An eval in full, for a tooltip. */
export function evalTitle(e: Eval): string {
  if (e.kind === 'decided') {
    const turns = e.turns == null ? '' : ` (in ${e.turns} of ${e.winner}'s turns)`;
    return `${e.winner === 'gold' ? 'Gold' : 'Silver'} wins${turns}, proven by the engine`;
  }
  if (e.chance != null)
    return `Gold's chance of winning ${formatChance(e.chance)}; ${formatRabbits(e.value)} in rabbits`;
  return `${formatRabbits(e.value)} rabbits, from gold's side`;
}

/** ` in 2` for a proven result's turns, or nothing when not known. */
export function inTurns(turns: number | null): string {
  return turns == null ? '' : ` in ${turns}`;
}

/** A chance in tenths of a percent: whole percents, with a tenth near the
 * ends (`63%`, `99.6%`, `0.4%`), where whole ones would round to certainty
 * (`format_chance` in `session.rs`). */
export function formatChance(tenths: number): string {
  if (tenths >= 10 && tenths <= 990) return `${Math.round(tenths / 10)}%`;
  return `${(tenths / 10).toFixed(1)}%`;
}

const MARK_NAMES: Record<string, string> = {
  '??': 'Blunder',
  '?': 'Mistake',
  '?!': 'Dubious',
  '!!': 'Brilliant',
  '!': 'Good move',
  '!?': 'Interesting',
};

/** Whether a mark praises the move (better than the engine's own choice). */
export function isGainMark(mark: MoveMark): boolean {
  return mark.glyph.startsWith('!');
}

/** What a mark's glyph says, with the engine's choice if there is one. */
export function markTitle(mark: MoveMark): string {
  const name = MARK_NAMES[mark.glyph] ?? mark.glyph;
  const best = !mark.best
    ? ''
    : isGainMark(mark)
      ? `. Better than its choice, ${mark.best}`
      : `. Best was ${mark.best}`;
  const text = `${name}, by the engine${best}`;
  return mark.provisional ? `${text} (provisional: more search may change it)` : text;
}

/** Minutes and seconds, `3:05`. */
function minutes(ms: number): string {
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

/** A run over the game's progress, in words: time left, or in a run
 * until stopped the time so far; during a game in progress, the time so
 * far and the time the run gets once the game ends. */
export function sweepText(v: SweepView): string {
  const time =
    v.remainingMs !== null
      ? `${minutes(v.remainingMs)} left`
      : v.afterGameMs !== null
        ? `${minutes(v.spentMs)} so far, ${minutes(v.afterGameMs)} after the game`
        : `${minutes(v.spentMs)} so far`;
  switch (v.phase) {
    case 'quick':
      return `Quick pass ${v.done}/${v.total}`;
    case 'refining':
      return v.settled && v.remainingMs === null ? `Settled, deepening, ${time}` : `Refining, ${time}`;
    case 'following':
      return `Following the game, ${time}`;
  }
}

/** Times in all to choose from for a run over the game, in minutes; 0
 * runs until stopped. */
export const RUN_MINUTES = [1, 2, 5, 10, 30, 0];

/** A run over the game's budget for the backend, in seconds (null: until
 * stopped). */
export function budgetSeconds(minutes: number): number | null {
  return minutes > 0 ? minutes * 60 : null;
}

/** A run's time for the mode menu: "5 min", or "no limit". */
export function runMinutesText(minutes: number): string {
  return minutes > 0 ? `${minutes} min` : 'no limit';
}

/** Why a run over the game stopped its engine, for the panel's status. */
export function runEndText(end: RunEnd, minutes: number): string {
  return end === 'done' ? 'Game analysed' : `Nothing to analyse in ${runMinutesText(minutes)}: the evals are settled`;
}

/** One move on the eval graph. */
export interface GraphPoint {
  id: NodeId;
  label: string;
  eval: Eval;
  /** Across the graph, 0..1. */
  at: number;
  /** Gold's share of the eval bar. */
  share: number;
}

/** The main line's moves with evals, spaced by ply over the moves that
 * have one. */
export function evalGraph(tree: MoveNodeView[]): GraphPoint[] {
  const known = tree.filter((m) => m.depth === 0 && m.eval != null);
  if (known.length === 0) return [];
  const first = known[0].ply;
  const span = Math.max(known[known.length - 1].ply - first, 1);
  return known.map((m) => ({
    id: m.id,
    label: m.label,
    eval: m.eval!,
    at: (m.ply - first) / span,
    share: goldShare(m.eval),
  }));
}

/** Centi-rabbits as signed rabbits (`+0.35`, `−1.20`). */
export function formatRabbits(centiRabbits: number): string {
  const rabbits = centiRabbits / 100;
  return `${rabbits > 0 ? '+' : rabbits < 0 ? '−' : ''}${Math.abs(rabbits).toFixed(2)}`;
}

/** The PV's moves in notation, up to and including turn `index`. */
export function pvMoves(line: AnalysisLine, index: number): string[] {
  return line.pv.slice(0, index + 1).map((t) => t.notation);
}

/** Nodes per second, shortened (`850k`, `1.2M`), if the engine reported both. */
export function nodesPerSecond(line: AnalysisLine): string | null {
  if (line.nodes == null || !line.timeMs) return null;
  const nps = (line.nodes * 1000) / line.timeMs;
  if (nps >= 1e6) return `${(nps / 1e6).toFixed(1)}M`;
  if (nps >= 1e3) return `${Math.round(nps / 1e3)}k`;
  return `${Math.round(nps)}`;
}

/** The engine to analyse with: the one used last, if it's still there,
 * otherwise the first. */
export function analysisEngine(engines: EngineSpec[], last: string | null): EngineSpec | null {
  return engines.find((e) => e.id === last) ?? engines[0] ?? null;
}

/** The installed engine to run for the source shown: the one used last if
 * it writes as that source, else another that does. A source the game has
 * no lines from (or none shown) runs the engine used last, or the first.
 * Null when the shown source's engine isn't installed. */
export function engineForSource(
  engines: EngineSpec[],
  sources: AnalysisSourceView[],
  shown: string | null,
  last: string | null,
): EngineSpec | null {
  const source = sources.find((s) => s.source === shown);
  if (!source) return analysisEngine(engines, last);
  const installed = engines.filter((e) => source.engines.includes(e.id));
  return installed.find((e) => e.id === last) ?? installed[0] ?? null;
}

/** A source as the picker names it: the installed engines that write as
 * it, by their names in the engine list (an engine's own name and version
 * may tell builds apart only by a hash), else the source itself. */
export function sourceLabel(engines: EngineSpec[], source: AnalysisSourceView): string {
  const names = engines.filter((e) => source.engines.includes(e.id)).map((e) => e.name);
  return names.length ? names.join(', ') : source.source;
}

/** The installed engines without lines in the game, which the analysis
 * panel's picker lists after the sources. */
export function enginesWithoutLines(engines: EngineSpec[], sources: AnalysisSourceView[]): EngineSpec[] {
  return engines.filter((e) => !sources.some((s) => s.engines.includes(e.id)));
}

/** The note under analysis from a chat link whose run went on (botdesk's
 * first stage, before its final results): that it's preliminary, and
 * when newer results are expected. `time` writes a unix time as a clock
 * time. */
export function linkNoteText(s: AnalysisLinkStatus, now: number, time: (unix: number) => string): string {
  if (s.givenUp) return 'Preliminary results: the analysis never finished.';
  const next = s.nextAt;
  if (next == null) return `Preliminary results, from ${time(s.fetchedAt)}: the analysis was still running.`;
  if (next > now) return `Preliminary results: newer ones are expected around ${time(next)}.`;
  if (s.fetchedAt >= next)
    return `Preliminary results: newer ones were expected around ${time(next)}, but aren’t out yet.`;
  return `Preliminary results: newer ones should be out (expected around ${time(next)}).`;
}
