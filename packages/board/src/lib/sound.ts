// Sound effects, one per game event. The board sounds (a step, a move's
// last step, captures and a capture undone) are made in the sound lab from
// CC0 samples (`sounds/board/ATTRIBUTION.md`), and a theme can replace any
// of them (`setThemeSounds`); each play varies their pitch a little so
// repeated steps don't sound mechanical. The rest are app-wide, from
// `sounds/app/` (made the same way, one file per event, named after it).
// Whether sound is on and its volume are settings (settings.svelte.ts); the
// app passes them in with `setMuted` and `setVolume`. Each board (a window
// or a docked panel, each its own page) can also mute itself or just its
// board sounds (`setBoardSounds`).
//
// Sounds are played through Web Audio from buffers decoded once each. The
// app's are MP3s (a tenth of their WAVs' size, which matters to the web
// sites using this package), decoded by the platform and trimmed of the
// encoder's silence where it leaves that on (`mp3.ts`); a theme's WAV is
// decoded by our own decoder (`wav.ts`). Each play is a cheap buffer
// source, so overlapping sounds (a step and a capture) mix instead of
// cutting each other off. HTML audio elements, which we used before, were
// unreliable in WebKitGTK: very short clips (45 ms) often didn't play, and
// overlapping ones were dropped.
import capture from '../sounds/board/capture.mp3?inline';
import lastStep from '../sounds/board/lastStep.mp3?inline';
import ownLoss from '../sounds/board/ownLoss.mp3?inline';
import restore from '../sounds/board/restore.mp3?inline';
import boardPreset from '../sounds/board/preset.json';
import step from '../sounds/board/step.mp3?inline';
import { trimGapless } from './mp3';
import { dataUrlBytes, decodeWav, isWav } from './wav';

/** The events that make a sound. */
export type SoundName =
  | 'step' // a step within a move
  | 'lastStep' // a move's last step, a committed move, a missed move watched
  | 'capture' // an opponent's piece trapped
  | 'ownLoss' // the mover's own piece trapped
  | 'restore' // a trapped piece back, as a step is undone
  | 'setupDone' // a setup committed
  | 'illegal' // a drop the rules refuse, or a move the server refused
  | 'yourTurn' // the opponent moved and the human player is to move
  | 'gameStart'
  | 'win' // a game ending, unless the lone human player lost
  | 'loss'
  | 'timeout' // a game ending on time, in place of `win` or `loss`
  | 'tick' // the low-time clock
  | 'join' // the opponent sits down at the table, or comes back
  | 'leave' // the opponent leaves the table
  | 'chat' // an opponent's chat line, or someone else's in the chat room
  | 'notification'; // a takeback request, an invitation, a postal move due

/** The sounds a theme can replace. */
export const BOARD_SOUNDS = ['step', 'lastStep', 'capture', 'ownLoss', 'restore'] as const;
export type BoardSoundName = (typeof BOARD_SOUNDS)[number];
const isBoardSound = (n: SoundName): n is BoardSoundName => (BOARD_SOUNDS as readonly string[]).includes(n);

/** How far a board sound's pitch varies from play to play, either way, by
 * default: the `jitter` the sound lab saved the default sounds with. */
const DEFAULT_VARIATION = boardPreset.settings.jitter;
let variation = DEFAULT_VARIATION;

const boardDefaults: Record<BoardSoundName, string> = { step, lastStep, capture, ownLoss, restore };

const appFiles = import.meta.glob<string>('../sounds/app/*.mp3', { eager: true, query: '?inline', import: 'default' });
const appSounds: Partial<Record<SoundName, string>> = Object.fromEntries(
  Object.entries(appFiles).map(([path, url]) => [path.slice(path.lastIndexOf('/') + 1, -'.mp3'.length), url]),
);

/** Each event's sound file, as a data URL: the app's, with the theme's board sounds. */
let sources: Partial<Record<SoundName, string>> = { ...appSounds, ...boardDefaults };

let muted = false;
let boardSounds = true;
let gain = 1;
let context: AudioContext | null = null;
/** Decoded sounds, by data URL: null if it couldn't be, a promise while
 * the platform decodes it. */
const buffers = new Map<string, AudioBuffer | null | Promise<AudioBuffer | null>>();
/** A sound asked for while it was still decoding plays when it's ready,
 * unless that's later than this after the event (the first sounds after
 * the page opens, decoded on the first click or key press). */
const LATE_MS = 250;
// Sources still playing. WebKit can garbage-collect a source node nothing
// refers to before it finishes, cutting the sound off part way.
const playing = new Set<AudioBufferSourceNode>();
// Every sound goes through one long-lived node, and a silent loop plays
// into it the whole time. Without the loop, WebKitGTK's GStreamer output
// goes idle between sounds and clips the next ones while it starts up
// again (tested: the shared node alone doesn't help).
let output: GainNode | null = null;
let keepAlive: AudioBufferSourceNode | null = null;

export function isMuted() {
  return muted;
}

export function setMuted(m: boolean) {
  muted = m;
}

/** Turns the board sounds (`BOARD_SOUNDS`: steps, moves and captures) on
 * or off; the rest still play. */
export function setBoardSounds(on: boolean) {
  boardSounds = on;
}

/** Sets the volume from a 0-100 setting, squared so the slider feels even. */
export function setVolume(percent: number) {
  gain = (Math.min(100, Math.max(0, percent)) / 100) ** 2;
  if (output) output.gain.value = gain;
}

/** Creates the audio context and decodes every sound. Safe to call repeatedly. */
function init(): AudioContext | null {
  if (context) return context;
  if (typeof AudioContext === 'undefined') return null;
  context = new AudioContext();
  output = context.createGain();
  output.gain.value = gain;
  output.connect(context.destination);
  keepAlive = context.createBufferSource();
  keepAlive.buffer = context.createBuffer(1, context.sampleRate, context.sampleRate);
  keepAlive.loop = true;
  keepAlive.connect(output);
  keepAlive.start();
  decodeAll();
  return context;
}

/** Decodes every current sound not decoded yet. */
function decodeAll() {
  for (const [name, url] of Object.entries(sources) as [SoundName, string][]) bufferFor(name, url);
}

function bufferFor(name: SoundName, url: string): AudioBuffer | null | Promise<AudioBuffer | null> {
  const ctx = context;
  if (!ctx) return null;
  if (buffers.has(url)) return buffers.get(url)!;
  const failed = (e: unknown) => {
    console.warn(`couldn't decode sound ${name}:`, e);
    return null;
  };
  let bytes: Uint8Array;
  try {
    bytes = dataUrlBytes(url);
  } catch (e) {
    buffers.set(url, failed(e));
    return null;
  }
  if (isWav(bytes)) {
    let buffer: AudioBuffer | null = null;
    try {
      const wav = decodeWav(bytes);
      buffer = ctx.createBuffer(wav.channels.length, wav.channels[0].length, wav.sampleRate);
      wav.channels.forEach((samples, i) => buffer!.copyToChannel(samples, i));
    } catch (e) {
      failed(e);
    }
    buffers.set(url, buffer);
    return buffer;
  }
  // The platform decodes the rest (the MP3s); it takes the bytes, so it
  // gets a copy, and the header is read from these.
  const decoding = ctx
    .decodeAudioData(bytes.slice().buffer)
    .then((buffer) => trimGapless(ctx, bytes, buffer), failed)
    .then((buffer) => {
      buffers.set(url, buffer);
      return buffer;
    });
  buffers.set(url, decoding);
  return decoding;
}

/** Uses a theme's board sounds (data URLs) in place of the defaults; any
 * it leaves out keep the default. `pitchVariation` is the theme's own
 * (from its sounds' preset), else the default's. */
export function setThemeSounds(theme: Partial<Record<BoardSoundName, string>>, pitchVariation?: number) {
  sources = { ...appSounds, ...boardDefaults, ...theme };
  variation = pitchVariation ?? DEFAULT_VARIATION;
  decodeAll();
}

/**
 * A context may start suspended until the user interacts (browser autoplay
 * rules). Resume it on the first click or key press.
 */
export function unlockOnInteraction() {
  const unlock = () => {
    init()
      ?.resume()
      .catch(() => {});
    window.removeEventListener('pointerdown', unlock, true);
    window.removeEventListener('keydown', unlock, true);
  };
  window.addEventListener('pointerdown', unlock, true);
  window.addEventListener('keydown', unlock, true);
}

export function play(name: SoundName) {
  // Shows which event played, also for those without a sound yet.
  if (import.meta.env.DEV) console.debug(`sound: ${name}`);
  if (muted || (!boardSounds && isBoardSound(name))) return;
  init();
  const url = sources[name];
  const buffer = url ? bufferFor(name, url) : null;
  if (buffer instanceof Promise) {
    const asked = performance.now();
    buffer.then((b) => {
      if (b && performance.now() - asked <= LATE_MS) start(name, b);
    });
  } else if (buffer) start(name, buffer);
}

function start(name: SoundName, buffer: AudioBuffer) {
  const ctx = context;
  if (!ctx || !output || muted || (!boardSounds && isBoardSound(name))) return;
  if (ctx.state === 'suspended') ctx.resume().catch(() => {});
  const source = ctx.createBufferSource();
  source.buffer = buffer;
  if (isBoardSound(name)) source.playbackRate.value = 1 + (Math.random() * 2 - 1) * variation;
  source.connect(output);
  playing.add(source);
  source.onended = () => {
    playing.delete(source);
    source.disconnect();
  };
  source.start();
}

/** Context state, for debugging (e.g. from the devtools console). */
export function audioState(): string {
  return context ? `${context.state}, ${buffers.size} sounds` : 'not started';
}
