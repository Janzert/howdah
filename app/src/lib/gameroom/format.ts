// Words for the arimaa.com lobby's lists.
import type { AnnouncementView } from '../bindings/AnnouncementView';
import type { GameResult } from '../bindings/GameResult';
import type { InvitationView } from '../bindings/InvitationView';
import type { LiveGameView } from '../bindings/LiveGameView';
import type { PastGameView } from '../bindings/PastGameView';
import type { RecentGameView } from '../bindings/RecentGameView';
import type { ServerBotView } from '../bindings/ServerBotView';
import type { WinReason } from '../bindings/WinReason';
import { arimaaTcPart, metaParts, type MetaPart } from '../meta';

const join = (parts: (string | null | undefined | false)[]) => parts.filter((s) => s).join(' · ');

const reasons: Record<WinReason, string> = {
  goal: 'goal',
  elimination: 'elimination',
  immobilization: 'immobilization',
  timeout: 'time',
  resignation: 'resignation',
  illegalMove: 'illegal move',
  score: 'score',
  forfeit: 'forfeit',
};

/** "goal", "time", "illegal move" */
export const reasonText = (r: WinReason) => reasons[r];

export function resultText(result: GameResult | null): string | null {
  return result ? `${result.winner === 'gold' ? 'Gold' : 'Silver'} won by ${reasons[result.reason]}` : null;
}

/** "12s", the move being played in a live game: after `plies` turns
 * from the start (setups included) when the game is followed, which is
 * newer; otherwise the later of the list's move and `seen`, the turns
 * last seen played while it was followed (the list can lag behind). */
export function liveMoveLabel(g: LiveGameView, plies?: number, seen?: number): string | null {
  const n = plies ?? Math.max(seen ?? -1, listPlies(g) ?? -1);
  if (n < 0) return null;
  return n % 2 === 0 ? `${n / 2 + 1}g` : `${(n + 1) / 2}s`;
}

/** The turns played before the move the list says is being played. */
export function listPlies(g: LiveGameView): number | null {
  if (g.moveNumber == null || !g.turn) return null;
  return g.turn === 'gold' ? 2 * (g.moveNumber - 1) : 2 * g.moveNumber - 1;
}

/** The turns played from the start (setups included) up to and
 * including the move labelled `label` ("19g Ed4n …" or "19g"): 37. */
export function pliesThrough(label: string): number | null {
  const m = /^(\d+)([gswb])\b/.exec(label);
  if (!m) return null;
  const n = Number(m[1]);
  return m[2] === 'g' || m[2] === 'w' ? 2 * n - 1 : 2 * n;
}

/** "2m/5m/100/0/30m · rated · postal" */
export function gameMeta(g: LiveGameView): MetaPart[] {
  return metaParts([arimaaTcPart(g.timeControl), g.rated && 'rated', g.postal && 'postal']);
}

/** "as Gold · 2m/5m/100/0/30m · unrated" */
export function invitationMeta(i: InvitationView): MetaPart[] {
  return metaParts([
    `as ${i.side === 'gold' ? 'Gold' : 'Silver'}`,
    arimaaTcPart(i.timeControl),
    i.rated ? 'rated' : 'unrated',
  ]);
}

/** "2 comments" */
export const commentCount = (n: number) => `${n} ${n === 1 ? 'comment' : 'comments'}`;

/** "Gold won by goal · 33 moves · Jan 4, 2014 10:38 am · 2m/2m · rated · 2 comments" */
export function pastMeta(g: PastGameView): MetaPart[] {
  return metaParts([
    resultText(g.result),
    g.moves != null && `${g.moves} moves`,
    g.finished,
    arimaaTcPart(g.timeControl),
    g.rated && 'rated',
    g.comments > 0 && commentCount(g.comments),
  ]);
}

/** "Gold won by goal · 33 moves · Oct 4, 10:23 · 2m/2m · rated" */
export function recentMeta(g: RecentGameView, clock: Intl.DateTimeFormatOptions = {}): MetaPart[] {
  const ended =
    g.endedMs != null &&
    new Date(g.endedMs).toLocaleString(undefined, {
      month: 'short',
      day: 'numeric',
      hour: 'numeric',
      minute: '2-digit',
      ...clock,
    });
  return metaParts([
    resultText(g.result),
    g.moves != null && `${g.moves} moves`,
    ended,
    arimaaTcPart(g.timeControl),
    g.rated && 'rated',
  ]);
}

/** "You: 6 games, won 1, lost 5 · not beaten yet" */
export function botRecord(b: ServerBotView): string {
  return join([
    b.games ? `You: ${b.games} ${b.games === 1 ? 'game' : 'games'}, won ${b.won ?? 0}, lost ${b.lost ?? 0}` : null,
    b.toBeWon === true && 'not beaten yet',
  ]);
}

export function announcementDate(a: AnnouncementView): string {
  return a.modified == null
    ? 'Undated'
    : new Date(a.modified * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' });
}
