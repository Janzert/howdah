// Typed event subscription. Event names follow `domain://event`.
import { listen, type UnlistenFn } from './ipc';
import { session } from './api';
import type { AnalysisView } from './bindings/AnalysisView';
import type { BaseProgress } from './bindings/BaseProgress';
import type { ChatArchiveChanged } from './bindings/ChatArchiveChanged';
import type { ChatRoomView } from './bindings/ChatRoomView';
import type { EngineOutput } from './bindings/EngineOutput';
import type { GameroomGames } from './bindings/GameroomGames';
import type { GameroomStatus } from './bindings/GameroomStatus';
import type { InvitationAnswer } from './bindings/InvitationAnswer';
import type { SessionUpdate } from './bindings/SessionUpdate';
import type { SessionsChanged } from './bindings/SessionsChanged';
import type { ShowBoard } from './bindings/ShowBoard';
import type { TourneyUpdate } from './bindings/TourneyUpdate';
import type { WatchView } from './bindings/WatchView';

export interface EventMap {
  'game://changed': SessionUpdate;
  'engine://output': EngineOutput;
  /** Analysis snapshots, at most every 100 ms while the engine reports. */
  'analysis://update': AnalysisView;
  /** The followed arimaa.com game's state, when it changes. */
  'gameroom://watch': WatchView;
  /** The lobby's lists, every 20 s while logged in to arimaa.com. */
  'gameroom://lobby': GameroomGames;
  /** The arimaa.com login ended: it expired and couldn't be renewed, or
   * the user logged out. */
  'gameroom://status': GameroomStatus;
  /** How an invitation the user sent was answered. */
  'gameroom://invitation': InvitationAnswer;
  /** The gameroom's chat room, when it changes. */
  'chatroom://changed': ChatRoomView;
  /** The local chat archive gained events in a stretch of time. */
  'chatarchive://changed': ChatArchiveChanged;
  /** The sessions open now (each a board, in a window or docked in the
   * lobby), when one opens, closes, docks or pops out. */
  'sessions://changed': SessionsChanged;
  /** A docked board to show in the lobby. */
  'sessions://show': ShowBoard;
  /** The engine test daemon: a test changed or finished a game, the
   * connection came or went, or its slots changed. */
  'tourney://changed': TourneyUpdate;
  /** How installing the base game database is going. */
  'library://base': BaseProgress;
}

/** Every event name, for the dev bridge and the docked boards' relay,
 * which pass events on by name. */
export const EVENT_NAMES: (keyof EventMap)[] = [
  'game://changed',
  'engine://output',
  'analysis://update',
  'gameroom://watch',
  'gameroom://lobby',
  'gameroom://status',
  'gameroom://invitation',
  'chatroom://changed',
  'chatarchive://changed',
  'sessions://changed',
  'sessions://show',
  'tourney://changed',
  'library://base',
];

/** Subscribes to an event. Events from a session carry a `session` field
 * (added by the backend); only this window's session's reach `handler`. */
export function on<K extends keyof EventMap>(name: K, handler: (payload: EventMap[K]) => void): Promise<UnlistenFn> {
  return listen<EventMap[K] & { session?: number }>(name, (e) => {
    if (e.payload.session === undefined || e.payload.session === session) handler(e.payload);
  });
}

/** Subscribes to an event from every session, with the session it came
 * from (null for app-wide events): for the lobby, which shows them all. */
export function onEvery<K extends keyof EventMap>(
  name: K,
  handler: (payload: EventMap[K], session: number | null) => void,
): Promise<UnlistenFn> {
  return listen<EventMap[K] & { session?: number }>(name, (e) => handler(e.payload, e.payload.session ?? null));
}
