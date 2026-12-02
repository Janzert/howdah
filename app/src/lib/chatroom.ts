// The gameroom chat room's look: message colors, spoilers and times.
import type { ChatEventView } from './bindings/ChatEventView';
import type { ChatRoomView } from './bindings/ChatRoomView';
import type { Color } from './bindings/Color';
import type { PieceKind } from './bindings/PieceKind';

/** The room's palette (`chat.js`): black and 18 colors (one twice). */
export const CHAT_PALETTE = [
  '000000',
  '800000',
  'c00000',
  'ff8000',
  '808000',
  '80c000',
  '00c000',
  '008000',
  '00c080',
  '00c0c0',
  '0080ff',
  '0040c0',
  '0000c0',
  '000080',
  '400080',
  '8000ff',
  '800080',
  '800040',
];

/** A color typed as hex (`#` optional; `rgb` is `rrggbb`) as `rrggbb`, or
 * null if it isn't one. */
export function parseHex(s: string): string | null {
  let hex = s.trim().replace(/^#/, '').toLowerCase();
  if (/^[0-9a-f]{3}$/.test(hex)) hex = [...hex].map((c) => c + c).join('');
  return /^[0-9a-f]{6}$/.test(hex) ? hex : null;
}

/** The color that marks a spoiler: the room's log is white, so white
 * text shows only when selected, and people use it as a spoiler tag. */
export const SPOILER_COLOR = 'ffffff';

/** The panel's background in each appearance (`--panel` in `app.css`). */
const LIGHT_PANEL = 'fbfaf6';
const DARK_PANEL = '262522';

/** The least contrast a message's color keeps with the panel (the room's
 * white log shows pale colors barely, or not at all). */
const MIN_CONTRAST = { light: 2.5, dark: 3.5 };

function channels(hex: string): [number, number, number] {
  return [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16)) as [number, number, number];
}

/** WCAG relative luminance of an `rrggbb` color. */
export function luminance(hex: string): number {
  const [r, g, b] = channels(hex).map((c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

function mix(hex: string, toward: number, t: number): string {
  return channels(hex)
    .map((c) =>
      Math.round(c + (toward - c) * t)
        .toString(16)
        .padStart(2, '0'),
    )
    .join('');
}

/** How to show a message in `hex` (`rrggbb`, or null for the default):
 * `color` as a CSS color (null for the page's text color) and whether it's
 * a spoiler. White is the room's spoiler tag (see `SPOILER_COLOR`); here
 * those lines are hidden until revealed. Other colors are kept, darkened
 * or lightened only as far as needed to be readable on the panel. */
export function messageColor(hex: string | null, dark: boolean): { color: string | null; spoiler: boolean } {
  if (!hex || !/^[0-9a-f]{6}$/i.test(hex)) return { color: null, spoiler: false };
  hex = hex.toLowerCase();
  if (hex === SPOILER_COLOR) return { color: null, spoiler: true };
  if (hex === '000000') return { color: null, spoiler: false };
  const [panel, toward, min] = dark ? [DARK_PANEL, 255, MIN_CONTRAST.dark] : [LIGHT_PANEL, 0, MIN_CONTRAST.light];
  let shown = hex;
  for (let t = 0.1; contrast(shown, panel) < min && t <= 1; t += 0.1) shown = mix(hex, toward, t);
  return { color: `#${shown}`, spoiler: false };
}

/** A message's time: the clock time today, else the date too. With
 * seconds, since the room refers back to a message by its `mm:ss`.
 * `clock` picks the 12- or 24-hour clock (`clock.options`). */
export function chatTime(unix: number, clock: Intl.DateTimeFormatOptions = {}, now = new Date()): string {
  const d = new Date(unix * 1000);
  const time = d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit', second: '2-digit', ...clock });
  if (d.toDateString() === now.toDateString()) return time;
  return `${d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })} ${time}`;
}

/** The room's faces: the symbol typed, the room's image name and the
 * emoji shown for it (its own images aren't ours to ship). In the order
 * of `FACES` in howdah-gameroom's `chat.rs`, which does the replacing. */
export const FACES: { symbol: string; name: string; emoji: string }[] = [
  { symbol: ':)', name: 'smiley', emoji: '🙂' },
  { symbol: '=)', name: 'happy', emoji: '😊' },
  { symbol: '^^', name: 'nice', emoji: '😄' },
  { symbol: 'XD', name: 'laugh', emoji: '😆' },
  { symbol: ';)', name: 'wink', emoji: '😉' },
  { symbol: ':P', name: 'tongue', emoji: '😛' },
  { symbol: ':D', name: 'biggrin', emoji: '😁' },
  { symbol: ':|', name: 'blank', emoji: '😐' },
  { symbol: ':shocked:', name: 'shocked', emoji: '😲' },
  { symbol: ':(', name: 'sad', emoji: '🙁' },
  { symbol: ':frown:', name: 'frown', emoji: '☹️' },
  { symbol: ':angry:', name: 'angry', emoji: '😠' },
  { symbol: ':cry:', name: 'cry', emoji: '😢' },
];

/** Each face's emoji by its image name. */
export const FACE_EMOJI: Record<string, string> = Object.fromEntries(FACES.map((f) => [f.name, f.emoji]));

const KINDS: PieceKind[] = ['elephant', 'camel', 'horse', 'dog', 'cat', 'rabbit'];

/** The room's piece symbols (`:ge`, gold elephant; camels are `m`),
 * gold's then silver's, strongest first. */
export const PIECE_SYMBOLS: { symbol: string; color: Color; piece: PieceKind }[] = (
  ['gold', 'silver'] as const
).flatMap((color) =>
  KINDS.map((piece) => ({ symbol: `:${color[0]}${piece === 'camel' ? 'm' : piece[0]}`, color, piece })),
);

/** Whether a link can open in a browser. arimaa.com answers pages under
 * its gameroom only to a visitor coming from the gameroom. */
export function browserCanOpen(url: string): boolean {
  return !/^https?:\/\/(www\.)?arimaa\.com\/arimaa\/gameroom\//i.test(url);
}

/** How many messages from others `next` adds to `prev`, while the user
 * stays in the room. Entering brings the room's recent past, which isn't
 * news, and the user's own messages make no sound. */
export function newRoomMessages(prev: ChatRoomView | null, next: ChatRoomView): number {
  if (prev?.state !== 'in' || next.state !== 'in') return 0;
  const last = prev.events.at(-1)?.id ?? -1;
  return next.events.filter((e) => e.id > last && e.kind === 'message' && e.user !== next.user).length;
}

/** How the chat shows people coming and going: every event, summed up
 * (`foldPresence`), or not at all (the room's list still shows who's in). */
export type ChatPresence = 'all' | 'summary' | 'hidden';

/** A timeout or leaving followed this soon by the same user coming back
 * in (seconds) wasn't really leaving. The room times out a client that
 * asks too slowly and lets it in on its next request, often in the same
 * second, which fills the log with pairs of lines. */
export const PRESENCE_GAP = 300;

/** The ids of the events that are someone leaving or timing out and
 * coming back within `gap`, both halves, however much is said between.
 * Live, a timeout shows until its return arrives and then goes. */
export function flapIds(events: readonly ChatEventView[], gap = PRESENCE_GAP): Set<number> {
  const ids = new Set<number>();
  const away = new Map<string, ChatEventView>();
  for (const e of events) {
    if (e.kind === 'out' || e.kind === 'timeout') away.set(e.user, e);
    else if (e.kind === 'in') {
      const left = away.get(e.user);
      away.delete(e.user);
      if (left && e.time - left.time <= gap) ids.add(left.id).add(e.id);
    }
  }
  return ids;
}

/** A line of the chat: an event, or the comings and goings between two
 * messages summed up. */
export type ChatItem =
  | { type: 'event'; event: ChatEventView }
  | {
      type: 'presence';
      /** The first event's id. */
      key: number;
      /** The events summed up, oldest first. */
      events: ChatEventView[];
      /** Who wasn't in before and is after, who was and isn't, who came
       * and went, and who went and came back, in order of first event. */
      came: string[];
      left: string[];
      visited: string[];
      returned: string[];
    };

/** `events` as lines in the `mode` asked for. Summed up, the events
 * `drop` names (from `flapIds`, which may be given more of the log than
 * these) are left out, and the rest of the comings and goings between
 * two messages make one line, unless there's only one. */
export function foldPresence(
  events: readonly ChatEventView[],
  mode: ChatPresence,
  drop: ReadonlySet<number> = flapIds(events),
): ChatItem[] {
  if (mode === 'all') return events.map((event) => ({ type: 'event', event }));
  if (mode === 'hidden') return events.filter((e) => e.kind === 'message').map((event) => ({ type: 'event', event }));
  const items: ChatItem[] = [];
  let run: ChatEventView[] = [];
  const flush = () => {
    if (run.length === 1) items.push({ type: 'event', event: run[0] });
    else if (run.length > 1) items.push(sumUp(run));
    run = [];
  };
  for (const e of events) {
    if (e.kind === 'message') {
      flush();
      items.push({ type: 'event', event: e });
    } else if (!drop.has(e.id)) run.push(e);
  }
  flush();
  return items;
}

function sumUp(events: ChatEventView[]): ChatItem {
  const seen = new Map<string, { first: ChatEventView; last: ChatEventView }>();
  for (const e of events) {
    const s = seen.get(e.user);
    if (s) s.last = e;
    else seen.set(e.user, { first: e, last: e });
  }
  const item = {
    type: 'presence' as const,
    key: events[0].id,
    events,
    came: [] as string[],
    left: [] as string[],
    visited: [] as string[],
    returned: [] as string[],
  };
  for (const [user, { first, last }] of seen) {
    const before = first.kind !== 'in';
    const after = last.kind === 'in';
    (before ? (after ? item.returned : item.left) : after ? item.came : item.visited).push(user);
  }
  return item;
}

/** A summed-up line's words: "a and b came in · c left". */
export function presenceText(item: Extract<ChatItem, { type: 'presence' }>): string {
  const names = (users: string[]) =>
    users.length === 1 ? users[0] : `${users.slice(0, -1).join(', ')} and ${users.at(-1)}`;
  return [
    [item.came, 'came in'],
    [item.left, 'left'],
    [item.visited, 'came and went'],
    [item.returned, 'left and came back'],
  ]
    .filter(([users]) => users.length > 0)
    .map(([users, what]) => `${names(users as string[])} ${what}`)
    .join(' · ');
}

/** A chat line's key in a keyed `each`. */
export function itemKey(item: ChatItem): string {
  return item.type === 'event' ? `e${item.event.id}` : `p${item.key}`;
}
