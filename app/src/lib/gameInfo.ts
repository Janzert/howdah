// The line above the move list: what a game's record says about it.
import type { GameInfoView } from './bindings/GameInfoView';
import { metaParts, metaText, arimaaTcPart, tcPart, type MetaPart } from './meta';

/** `2014.01.04` as "Jan 4, 2014"; a date with unknown parts as written. */
export function recordDate(date: string): string {
  const m = /^(\d{4})\.(\d{2})\.(\d{2})$/.exec(date.trim());
  if (!m) return date;
  const d = new Date(Date.UTC(+m[1], +m[2] - 1, +m[3]));
  return d.toLocaleDateString(undefined, { dateStyle: 'medium', timeZone: 'UTC' });
}

/** "Gold 2m/2m · Silver 30s/5m", or one time control when both share it. */
export function timeControlsParts([gold, silver]: GameInfoView['timeControls'], arimaaCom = false): MetaPart[] {
  const part = arimaaCom ? arimaaTcPart : tcPart;
  if (gold === silver) return metaParts([part(gold)]);
  return metaParts([part(gold, 'Gold'), part(silver, 'Silver')]);
}

/** "Casual game · 2m/2m/100/0/30m · rated · Jan 4, 2014 · #671438", empty with nothing to say. */
export function gameInfoParts(info: GameInfoView): MetaPart[] {
  return metaParts([
    info.event,
    ...timeControlsParts(info.timeControls, info.arimaaCom),
    info.rated == null ? null : info.rated ? 'rated' : 'unrated',
    info.date && recordDate(info.date),
    info.gameId && `#${info.gameId}`,
  ]);
}

/** `gameInfoParts` as text, or null with nothing to say. */
export function gameInfoText(info: GameInfoView): string | null {
  const parts = gameInfoParts(info);
  return parts.length ? metaText(parts) : null;
}

/** The link to an arimaa.com game by its permanent id: the viewer page,
 * which opens from anywhere (comments.cgi needs the gameroom's Referer)
 * and which Howdah's chat links open on a board. */
export function gameLink(gameId: string): string {
  return `http://arimaa.com/arimaa/games/jsShowGame.cgi?gid=${gameId}`;
}
