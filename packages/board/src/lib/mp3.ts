// Gapless MP3: an encoder adds silence before a sound (its delay, plus
// the decoder's own) and after it (padding to a whole frame), and writes
// how much in the file's LAME header. Chromium and Firefox take it off as
// they decode; WebKit (WebKitGTK at least) doesn't, which would start
// every sound 23 ms late. So the decoded buffer is checked against both
// lengths and trimmed when it still has them.

/** The decoder's delay, which LAME's header leaves out of its own. */
const DECODER_DELAY = 529;

export interface Mp3Gapless {
  sampleRate: number;
  /** Samples per frame, and frames of audio (the header frame not counted). */
  frameSamples: number;
  frames: number;
  /** Samples to drop at the start (the encoder's and decoder's delay). */
  skip: number;
  /** The sound's own length in samples. */
  length: number;
}

const RATES = [
  [11025, 12000, 8000], // MPEG 2.5
  null,
  [22050, 24000, 16000], // MPEG 2
  [44100, 48000, 32000], // MPEG 1
];

/** The gapless information in an MP3's first frame (its Xing or Info
 * header with a LAME tag), or null if it has none. */
export function mp3Gapless(bytes: Uint8Array): Mp3Gapless | null {
  let at = 0;
  // An ID3v2 tag first: its size is four 7-bit bytes.
  if (bytes[0] === 0x49 && bytes[1] === 0x44 && bytes[2] === 0x33) {
    at = 10 + ((bytes[6] << 21) | (bytes[7] << 14) | (bytes[8] << 7) | bytes[9]);
  }
  if (at + 4 > bytes.length || bytes[at] !== 0xff || (bytes[at + 1] & 0xe0) !== 0xe0) return null;
  const version = (bytes[at + 1] >> 3) & 3;
  const layer = (bytes[at + 1] >> 1) & 3;
  const rates = RATES[version];
  const rateIndex = (bytes[at + 2] >> 2) & 3;
  if (!rates || layer !== 1 || rateIndex === 3) return null; // layer III only
  const mono = bytes[at + 3] >> 6 === 3;
  const mpeg1 = version === 3;
  const sideInfo = mpeg1 ? (mono ? 17 : 32) : mono ? 9 : 17;
  let x = at + 4 + sideInfo;
  const tag = String.fromCharCode(...bytes.subarray(x, x + 4));
  if (tag !== 'Xing' && tag !== 'Info') return null;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const flags = view.getUint32(x + 4);
  x += 8;
  if (!(flags & 1)) return null;
  const frames = view.getUint32(x);
  x += 4;
  if (flags & 2) x += 4;
  if (flags & 4) x += 100;
  if (flags & 8) x += 4;
  // The LAME tag: a 9-byte encoder name, then the delay and padding as
  // two 12-bit numbers 21 bytes in.
  if (x + 24 > bytes.length) return null;
  const delay = (bytes[x + 21] << 4) | (bytes[x + 22] >> 4);
  const padding = ((bytes[x + 22] & 0xf) << 8) | bytes[x + 23];
  const frameSamples = mpeg1 ? 1152 : 576;
  const length = frames * frameSamples - delay - padding;
  if (length <= 0) return null;
  return { sampleRate: rates[rateIndex], frameSamples, frames, skip: delay + DECODER_DELAY, length };
}

/** Where the sound lies in a decoded buffer of `decoded` samples at
 * `rate`: `start` and `length` in its samples, or null when the decoder
 * already trimmed it (or did something else, which is left alone). */
export function untrimmed(g: Mp3Gapless, decoded: number, rate: number): { start: number; length: number } | null {
  const k = rate / g.sampleRate;
  const full = g.frames * g.frameSamples * k;
  // Resampling can be a sample or two off either way.
  const near = (n: number) => Math.abs(decoded - n) <= 2 + k;
  if (near(g.length * k) || !near(full)) return null;
  const start = Math.round(g.skip * k);
  return { start, length: Math.min(Math.round(g.length * k), decoded - start) };
}

/** `buffer` decoded from `bytes`, with the encoder's silence taken off if
 * the decoder left it on. */
export function trimGapless(context: BaseAudioContext, bytes: Uint8Array, buffer: AudioBuffer): AudioBuffer {
  const g = mp3Gapless(bytes);
  const cut = g && untrimmed(g, buffer.length, buffer.sampleRate);
  if (!cut) return buffer;
  const out = context.createBuffer(buffer.numberOfChannels, cut.length, buffer.sampleRate);
  for (let c = 0; c < buffer.numberOfChannels; c++) {
    out.copyToChannel(buffer.getChannelData(c).subarray(cut.start, cut.start + cut.length), c);
  }
  return out;
}
