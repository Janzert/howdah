// Display preferences, per viewer. Kept in localStorage as one JSON object;
// a missing or unreadable store just means the defaults. Settings that
// matter to the backend (engines) live in the app config dir instead.
import { STEP_MS } from '@howdah/board/board/boardModel.svelte';
import { findBoardTheme, findPieceSet, splitThemeId } from '@howdah/board/theme';
import type { Coordinates, HoverInput } from '@howdah/board/types';
import type { AnalysisMode } from './bindings/AnalysisMode';
import type { ChatPresence } from './chatroom';
import { isSetupKey } from './setupPresets';

export type { Coordinates, HoverInput };
/** Times in the move list: none, each move's time, or the time from the
 * start of the game to each move. */
export type MoveTimes = 'off' | 'move' | 'game';
/** Light or dark colors, or whichever the system prefers. */
export type Appearance = 'system' | 'light' | 'dark';
/** Times of day on a 12- or a 24-hour clock, or as the system has it. */
export type TimeFormat = 'system' | '12' | '24';

/** The slowest step animation the setting allows, in ms. */
export const MAX_STEP_MS = 600;

/** The sizes the chat text can be, in px. */
export const MIN_CHAT_FONT = 11;
export const MAX_CHAT_FONT = 24;

export interface SettingsData {
  appearance: Appearance;
  /** The board theme's id. */
  board: string;
  /** The piece set's id. */
  pieces: string;
  /** Board labels: none, the four trap squares, or files and ranks along the edges. */
  coordinates: Coordinates;
  /** Draw the last move played as arrows on the board. */
  lastMoveArrows: boolean;
  /** Draw the first turn of the analysing engine's line as arrows. */
  engineLineArrows: boolean;
  sound: boolean;
  /** Sound volume, 0 to 100. */
  volume: number;
  /** Play the low-time ticks for both clocks when watching a game. */
  spectatorTicks: boolean;
  /** Play the chat sound for others' messages in the gameroom's chat room. */
  chatRoomSound: boolean;
  /** How the chat room and its archive show people coming and going. */
  chatPresence: ChatPresence;
  /** How long a piece takes to slide one step, in ms; 0 shows moves at once. */
  stepMs: number;
  hoverInput: HoverInput;
  /** After a turn's fourth step, keep entering steps for the other side
   * (the turn is finished, as a plan when it's your move in a match). */
  continueTurns: boolean;
  /** The setup a setup being entered starts from (a key,
   * `lib/setupPresets.ts`); null for arimaa.com's default. */
  defaultSetup: string | null;
  /** Turn the board so a lone human player is at the bottom when a game starts. */
  humanAtBottom: boolean;
  /** Open new boards in windows of their own rather than as panels in
   * the main window. */
  boardsInWindows: boolean;
  /** The engine analysis last used (an engine id). */
  analysisEngine: string | null;
  /** The analysis source last shown: an engine's author (`id name` and
   * `id version`), whose lines a game shows without a running engine. */
  analysisSource: string | null;
  /** What analysis searches while an engine runs: a run over the game
   * (the default) or the shown position. */
  analysisMode: AnalysisMode;
  /** A run over the game's time in all, in minutes; 0 runs until stopped. */
  analysisMinutes: number;
  moveTimes: MoveTimes;
  /** Leave the gameroom's chat room when playing a rated game against a
   * person that isn't postal, or an event game. */
  leaveChatForGames: boolean;
  /** The size of the chat room's and its archive's text, in px; a game's
   * chat is a pixel smaller. */
  chatFontSize: number;
  /** How times of day are written (chat, when games ended). */
  timeFormat: TimeFormat;
  /** Ask GitHub whether a newer release of Howdah is out. */
  checkForUpdates: boolean;
  /** Add new games from arimaa.com's archive by themselves, once the
   * archive is in (`baseUpdate.svelte.ts`). */
  autoUpdateGames: boolean;
}

const KEY = 'settings';

export const DEFAULTS: SettingsData = {
  appearance: 'system',
  board: findBoardTheme(null).id,
  pieces: findPieceSet(null).id,
  coordinates: 'traps',
  lastMoveArrows: true,
  engineLineArrows: true,
  sound: true,
  volume: 100,
  spectatorTicks: false,
  chatRoomSound: true,
  chatPresence: 'summary',
  stepMs: STEP_MS,
  hoverInput: 'off',
  continueTurns: true,
  defaultSetup: null,
  humanAtBottom: true,
  boardsInWindows: false,
  analysisEngine: null,
  analysisSource: null,
  analysisMode: 'game',
  analysisMinutes: 5,
  moveTimes: 'off',
  leaveChatForGames: true,
  chatFontSize: 14,
  timeFormat: 'system',
  checkForUpdates: true,
  autoUpdateGames: true,
};

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** Stored values over the defaults, ignoring anything malformed. Reads the
 * separate `theme` and `muted` keys older versions used, and the single
 * `theme` from before boards and pieces were chosen apart. */
export function parse(stored: string | null, legacy: { theme: string | null; muted: string | null }): SettingsData {
  const s: SettingsData = { ...DEFAULTS };
  const takeTheme = (id: unknown) => {
    const split = typeof id === 'string' ? splitThemeId(id) : null;
    if (split) Object.assign(s, split);
  };
  takeTheme(legacy.theme);
  if (legacy.muted != null) s.sound = legacy.muted !== '1';
  let raw: Partial<Record<keyof SettingsData | 'hoverArrows' | 'theme', unknown>> = {};
  try {
    raw = stored ? JSON.parse(stored) : {};
  } catch {
    /* defaults */
  }
  if (raw.appearance === 'system' || raw.appearance === 'light' || raw.appearance === 'dark') {
    s.appearance = raw.appearance;
  }
  takeTheme(raw.theme);
  if (typeof raw.board === 'string') s.board = raw.board;
  if (typeof raw.pieces === 'string') s.pieces = raw.pieces;
  if (raw.coordinates === 'none' || raw.coordinates === 'traps' || raw.coordinates === 'all') {
    s.coordinates = raw.coordinates;
  }
  if (typeof raw.lastMoveArrows === 'boolean') s.lastMoveArrows = raw.lastMoveArrows;
  if (typeof raw.engineLineArrows === 'boolean') s.engineLineArrows = raw.engineLineArrows;
  if (typeof raw.sound === 'boolean') s.sound = raw.sound;
  if (typeof raw.volume === 'number' && Number.isFinite(raw.volume)) {
    s.volume = Math.round(Math.min(100, Math.max(0, raw.volume)));
  }
  if (typeof raw.spectatorTicks === 'boolean') s.spectatorTicks = raw.spectatorTicks;
  if (typeof raw.chatRoomSound === 'boolean') s.chatRoomSound = raw.chatRoomSound;
  if (raw.chatPresence === 'all' || raw.chatPresence === 'summary' || raw.chatPresence === 'hidden') {
    s.chatPresence = raw.chatPresence;
  }
  if (typeof raw.stepMs === 'number' && Number.isFinite(raw.stepMs)) {
    s.stepMs = Math.round(Math.min(MAX_STEP_MS, Math.max(0, raw.stepMs)));
  }
  if (typeof raw.continueTurns === 'boolean') s.continueTurns = raw.continueTurns;
  if (typeof raw.defaultSetup === 'string' && isSetupKey(raw.defaultSetup)) s.defaultSetup = raw.defaultSetup;
  if (typeof raw.humanAtBottom === 'boolean') s.humanAtBottom = raw.humanAtBottom;
  if (typeof raw.boardsInWindows === 'boolean') s.boardsInWindows = raw.boardsInWindows;
  if (typeof raw.analysisEngine === 'string') s.analysisEngine = raw.analysisEngine;
  if (typeof raw.analysisSource === 'string') s.analysisSource = raw.analysisSource;
  if (raw.analysisMode === 'game' || raw.analysisMode === 'position') s.analysisMode = raw.analysisMode;
  if (typeof raw.analysisMinutes === 'number' && Number.isFinite(raw.analysisMinutes) && raw.analysisMinutes >= 0) {
    s.analysisMinutes = Math.round(raw.analysisMinutes);
  }
  if (raw.moveTimes === 'off' || raw.moveTimes === 'move' || raw.moveTimes === 'game') s.moveTimes = raw.moveTimes;
  if (typeof raw.leaveChatForGames === 'boolean') s.leaveChatForGames = raw.leaveChatForGames;
  if (typeof raw.chatFontSize === 'number' && Number.isFinite(raw.chatFontSize)) {
    s.chatFontSize = Math.round(Math.min(MAX_CHAT_FONT, Math.max(MIN_CHAT_FONT, raw.chatFontSize)));
  }
  if (raw.timeFormat === 'system' || raw.timeFormat === '12' || raw.timeFormat === '24') {
    s.timeFormat = raw.timeFormat;
  }
  if (typeof raw.checkForUpdates === 'boolean') s.checkForUpdates = raw.checkForUpdates;
  if (typeof raw.autoUpdateGames === 'boolean') s.autoUpdateGames = raw.autoUpdateGames;
  if (raw.hoverArrows === true) s.hoverInput = 'arrows'; // before step mode existed
  if (raw.hoverInput === 'off' || raw.hoverInput === 'arrows' || raw.hoverInput === 'step') {
    s.hoverInput = raw.hoverInput;
  }
  s.board = findBoardTheme(s.board).id;
  s.pieces = findPieceSet(s.pieces).id;
  return s;
}

class Settings {
  #data = $state<SettingsData>(parse(read(KEY), { theme: read('theme'), muted: read('muted') }));

  get appearance() {
    return this.#data.appearance;
  }
  set appearance(v: Appearance) {
    this.update({ appearance: v });
  }
  get board() {
    return this.#data.board;
  }
  set board(v: string) {
    this.update({ board: v });
  }
  get pieces() {
    return this.#data.pieces;
  }
  set pieces(v: string) {
    this.update({ pieces: v });
  }
  get coordinates() {
    return this.#data.coordinates;
  }
  set coordinates(v: Coordinates) {
    this.update({ coordinates: v });
  }
  get lastMoveArrows() {
    return this.#data.lastMoveArrows;
  }
  set lastMoveArrows(v: boolean) {
    this.update({ lastMoveArrows: v });
  }
  get engineLineArrows() {
    return this.#data.engineLineArrows;
  }
  set engineLineArrows(v: boolean) {
    this.update({ engineLineArrows: v });
  }
  get sound() {
    return this.#data.sound;
  }
  set sound(v: boolean) {
    this.update({ sound: v });
  }
  get volume() {
    return this.#data.volume;
  }
  set volume(v: number) {
    this.update({ volume: v });
  }
  get spectatorTicks() {
    return this.#data.spectatorTicks;
  }
  set spectatorTicks(v: boolean) {
    this.update({ spectatorTicks: v });
  }
  get chatRoomSound() {
    return this.#data.chatRoomSound;
  }
  set chatRoomSound(v: boolean) {
    this.update({ chatRoomSound: v });
  }
  get stepMs() {
    return this.#data.stepMs;
  }
  set stepMs(v: number) {
    this.update({ stepMs: v });
  }

  get hoverInput() {
    return this.#data.hoverInput;
  }
  set hoverInput(v: HoverInput) {
    this.update({ hoverInput: v });
  }

  get continueTurns() {
    return this.#data.continueTurns;
  }
  set continueTurns(v: boolean) {
    this.update({ continueTurns: v });
  }

  get defaultSetup() {
    return this.#data.defaultSetup;
  }
  set defaultSetup(v: string | null) {
    this.update({ defaultSetup: v });
  }

  get humanAtBottom() {
    return this.#data.humanAtBottom;
  }
  set humanAtBottom(v: boolean) {
    this.update({ humanAtBottom: v });
  }

  get boardsInWindows() {
    return this.#data.boardsInWindows;
  }
  set boardsInWindows(v: boolean) {
    this.update({ boardsInWindows: v });
  }

  get chatPresence() {
    return this.#data.chatPresence;
  }
  set chatPresence(v: ChatPresence) {
    this.update({ chatPresence: v });
  }
  get leaveChatForGames() {
    return this.#data.leaveChatForGames;
  }
  set leaveChatForGames(v: boolean) {
    this.update({ leaveChatForGames: v });
  }

  get chatFontSize() {
    return this.#data.chatFontSize;
  }
  set chatFontSize(v: number) {
    this.update({ chatFontSize: v });
  }

  get timeFormat() {
    return this.#data.timeFormat;
  }
  set timeFormat(v: TimeFormat) {
    this.update({ timeFormat: v });
  }

  get checkForUpdates() {
    return this.#data.checkForUpdates;
  }
  set checkForUpdates(v: boolean) {
    this.update({ checkForUpdates: v });
  }

  get autoUpdateGames() {
    return this.#data.autoUpdateGames;
  }
  set autoUpdateGames(v: boolean) {
    this.update({ autoUpdateGames: v });
  }

  get analysisEngine() {
    return this.#data.analysisEngine;
  }
  set analysisEngine(v: string | null) {
    this.update({ analysisEngine: v });
  }

  get analysisSource() {
    return this.#data.analysisSource;
  }
  set analysisSource(v: string | null) {
    this.update({ analysisSource: v });
  }

  get analysisMode() {
    return this.#data.analysisMode;
  }
  set analysisMode(v: AnalysisMode) {
    this.update({ analysisMode: v });
  }

  get analysisMinutes() {
    return this.#data.analysisMinutes;
  }
  set analysisMinutes(v: number) {
    this.update({ analysisMinutes: v });
  }

  get moveTimes() {
    return this.#data.moveTimes;
  }
  set moveTimes(v: MoveTimes) {
    this.update({ moveTimes: v });
  }

  constructor() {
    // Another window saved its settings: take them, so a change applies in
    // every window (the appearance and sound follow through App's effects).
    // `storage` fires only in the windows that didn't make the change.
    globalThis.addEventListener?.('storage', (e) => {
      if (e.key === KEY || e.key === null) this.reload();
    });
  }

  /** Reads the settings saved in localStorage again. */
  reload() {
    this.#data = parse(read(KEY), { theme: read('theme'), muted: read('muted') });
  }

  update(patch: Partial<SettingsData>) {
    this.#data = { ...this.#data, ...patch };
    try {
      localStorage.setItem(KEY, JSON.stringify(this.#data));
    } catch {
      /* settings just won't persist */
    }
  }
}

export const settings = new Settings();
