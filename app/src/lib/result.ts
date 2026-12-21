// Describing a finished game, and deciding when to announce one.
import type { Color } from './bindings/Color';
import type { GameResult } from './bindings/GameResult';
import type { MoveNodeView } from './bindings/MoveNodeView';
import type { SessionView } from './bindings/SessionView';
import { parseTimeControl } from './timeControl';

function sideWord(c: Color): string {
  return c === 'gold' ? 'Gold' : 'Silver';
}

/** The limit that ends a game on score, from the sides' time controls
 * (the record's, `GameInfoView.timeControls`): a turn limit or a game time
 * limit, or null when they don't say or name different ones. */
export function scoreLimit(timeControls: readonly (string | null)[]): 'turns' | 'time' | null {
  const kinds = new Set<'turns' | 'time'>();
  for (const text of timeControls) {
    if (!text) continue;
    const parsed = parseTimeControl(text);
    if (!('tc' in parsed)) continue;
    if (parsed.tc.turnLimit) kinds.add('turns');
    else if (parsed.tc.gameMs) kinds.add('time');
  }
  return kinds.size === 1 ? [...kinds][0] : null;
}

/** The result in words, e.g. "Gold wins" and "A gold rabbit reached the
 * goal." `limit` is what a win on score came from (`scoreLimit`). */
export function describeResult(
  r: GameResult,
  limit: 'turns' | 'time' | null = null,
): { title: string; reason: string } {
  const ended = { turns: 'The turn limit was reached', time: 'The game time limit ran out' };
  const winner = sideWord(r.winner);
  const loser = sideWord(r.winner === 'gold' ? 'silver' : 'gold');
  const reason = {
    goal: `A ${r.winner} rabbit reached the goal.`,
    elimination: `All ${loser.toLowerCase()} rabbits were captured.`,
    immobilization: `${loser} has no legal move.`,
    timeout: `${loser} ran out of time.`,
    resignation: `${loser} resigned.`,
    illegalMove: `${loser} played an illegal move.`,
    score: `${limit ? ended[limit] : 'The game reached its limit'}; ${winner} wins on score.`,
    forfeit: `${loser} forfeited.`,
  }[r.reason];
  return { title: `${winner} wins`, reason };
}

/** The result in a few words, e.g. "Gold wins by goal". */
export function shortResult(r: GameResult): string {
  const how = r.reason === 'illegalMove' ? 'illegal move' : r.reason;
  return `${sideWord(r.winner)} wins by ${how}`;
}

/**
 * Whether `next` shows a game ending as it was played: `prev` was at the
 * live end of the same game, without a result, and `next` adds at most the
 * final move, or, in a match already under way, the moves that came with
 * the result (a server's reply can carry the last two when a bot answers
 * at once). Going to the end of a finished game or loading a record isn't
 * an ending to announce, nor is opening a server game that has just ended.
 */
export function justEnded(prev: SessionView | null, next: SessionView): boolean {
  if (!prev || prev.result || !next.result) return false;
  if (prev.ply !== prev.moves.length) return false;
  const added = next.moves.length - prev.moves.length;
  const inMatch = prev.livePly != null && next.livePly != null && prev.moves.length > 0;
  if (added < 0 || (added > 1 && !inMatch)) return false;
  return prev.moves.every((m, i) => m.notation === next.moves[i].notation);
}

/** How the shown line's game ended, for the lines under its final move:
 * the move with the result (plans may follow an outside result such as a
 * resignation, so it isn't always the line's last), and, when every move
 * up to it has a time, the game's length and each side's time, setups
 * included. Null when the line hasn't ended. */
export function lineEnd(tree: MoveNodeView[]): {
  node: MoveNodeView;
  result: GameResult;
  times: { game: number; gold: number; silver: number } | null;
} | null {
  const line = tree.filter((m) => m.onLine);
  const end = line.findIndex((m) => m.result != null);
  if (end < 0) return null;
  const node = line[end];
  const result = node.result!;
  const played = line.slice(0, end + 1);
  if (played.some((m) => m.elapsedMs == null)) return { node, result, times: null };
  let gold = 0;
  let silver = 0;
  for (const m of played) {
    // Labels end with the side: `12g`, `12s`.
    if (m.label.endsWith('s')) silver += m.elapsedMs!;
    else gold += m.elapsedMs!;
  }
  return { node, result, times: { game: gold + silver, gold, silver } };
}
