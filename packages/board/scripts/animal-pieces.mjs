// Draws the Figurines and Wedges piece sets from the same six animal
// silhouettes: outlined figurines sized by strength, and shogi-style
// tiles pointing at the opponent; and the Xiangqi set, round disks
// carved with the animals' names (兎 猫 犬 馬 駱駝 象) from the outlines
// in `xiangqi-glyphs.json` (made by `glyph-outlines.py`). Writes one SVG
// per piece into `src/themes/animals/<set>/`; run it again after
// changing a drawing:
//
//   node packages/board/scripts/animal-pieces.mjs
//
// Each animal sits in a 100×100 box, standing on y = 88 and facing
// left; gold's figurines are mirrored to face right, as the classic
// pieces do, and every wedge's animal faces right from its tile's foot.
// `body` is the outline traced in one path, so legs grow out of the
// shoulders and hips; `extras` are filled with it as one silhouette,
// `lines` are strokes of their width (tails), `details` are drawn over
// it in the ink, as are `eye` and `nose`, and `tusk` is drawn in front.
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ANIMALS = {
  elephant: {
    body:
      // forehead, back and rump
      'M24 21 C34 17 44 20 50 25 C62 20 80 22 88 34 C92 42 92 52 89 60 ' +
      // near hind leg, far hind leg
      'L89 85 Q89 88 86 88 L80 88 Q77 88 77 85 L77 70 L74 70 L74 85 Q74 88 71 88 L66 88 Q63 88 63 85 L63 68 ' +
      // belly, far fore leg, near fore leg
      'C57 71 52 71 47 68 L47 85 Q47 88 44 88 L40 88 Q37 88 37 85 L37 70 L35 70 L35 85 Q35 88 32 88 L27 88 Q24 88 24 85 L24 63 ' +
      // chest, trunk and its curled tip, face
      'C24 59 22 57 20 56 C17 62 15 67 14.5 71 C14 75 11 78 7.5 77 C5 76 5.5 73 8.5 71.5 C10 66 10 60 10 55 C11 43 13 28 24 21 Z',
    lines: [{ d: 'M89 40 Q94 48 93 60', width: 2.5 }],
    // the ear
    details: ['M32 27 C44 25 48 40 45 53 C43 59 35 59 31 54'],
    tusk: 'M16 56 Q14 62 8 63.5',
    eye: [21, 38, 1.8],
  },
  camel: {
    body:
      // muzzle, forehead, ear, back of the head
      'M13 20 C15 17 20 15 26 15 L29 11 L31 15 C34 17 36 20 37 24 ' +
      // neck to the withers, the hump (round at the top, over the
      // middle of the body), sloping down into the rump
      'C37.2 33.2 39.8 39.2 44 40 C47 40 49 35 51 29 C53 23 56 18 60 18 C64.5 18 71 21.5 76 28.5 ' +
      'C78.5 32 84 38.5 88 44.5 C88.7 46 89 47.5 89 49 C90 54 88 59 86 62 ' +
      // near hind leg, with its hock
      'C85.5 67 85.5 71 85 75 L85.5 85.5 Q85.5 88 83 88 L80 88 Q79 88 79 86 L79 76 C79 71 78 67 75 65 ' +
      // far hind leg
      'L72.5 66 L70 76 L70.5 86 Q70.5 88 68.5 88 L66 88 Q65 88 65 86 L65 76 L65.5 67 ' +
      // the deep belly, far fore leg, near fore leg with its knee
      'C61 69 56 69 52 67 L52 75 L51.5 86 Q51.5 88 49.5 88 L47 88 Q46 88 46 86 L46 75 L46 67 ' +
      'L44 67 L43.5 75 L43 86 Q43 88 41 88 L38.5 88 Q37.5 88 37.5 86 L37.5 75 C37.5 70 37 64 36 60 ' +
      // the neck's underside, throat, jaw and drooping lip
      'C32.7 56.7 29.5 49.5 28.9 40.5 C28 34 25.5 31 22 29.5 C19 28 16 28 14 27 C12 26 11.5 24 12 22 C12 21 12.5 20.5 13 20 Z',
    lines: [{ d: 'M88 46 Q93 52 92 63', width: 2.6 }],
    eye: [22, 20, 1.5],
    nose: [14.4, 23, 0.9],
    // in a wedge, as big as the elephant looks in its larger tile
    wedgeMax: 0.625,
  },
  horse: {
    body:
      // nose, face, forehead, ear
      'M6 33 C8 28 12 24 17 18 C20 14 23 12 26 11 L26 4 L31 10 ' +
      // crest, back, rump
      'C40 14 48 24 52 35 C60 38 74 36 82 37 C88 38 92 44 91 50 C90 56 88 60 87 63 ' +
      // near hind leg with its hock, far hind leg
      'C86 67 85 71 84.5 75 L85 86 Q85 88 83 88 L81 88 L81 76 C81 71 80 67 77 64 ' +
      'L74 66 L72 74 L72 86 Q72 88 70 88 L68 88 L67 75 L68 64 ' +
      // belly, far fore leg, the near fore leg lifted, bent at the knee
      'C64 66 55 66 49 64 L49 76 L48 86 Q48 88 46 88 L44 88 L44 76 L44 64 ' +
      'L42 64 L35 73 L38 80 Q38.5 82.5 36 83 L33 83.5 Q31 83.5 31 81 L28.5 74 C27.5 71 28 69 30 67 L35 56 ' +
      // chest into the neck's underside, throat, jowl, chin
      'C34 50 32 45 29 40 C27 37 25 36 22 37 C18 38 14 40 10 40 C7 40 5 37 6 33 Z',
    extras: [
      // the tail
      '<path d="M89 44 C97 47 98 61 94 76 C92 68 90 59 87 52 Z"/>',
    ],
    // the mane
    details: ['M31 13 C38 16 44 23 48 31', 'M35 20 L39 18', 'M40 26 L44 24'],
    eye: [19, 22, 1.6],
    nose: [9, 35, 1.1],
  },
  dog: {
    // long and low on short legs, ears pricked, tail curled over its back
    body:
      // nose, muzzle, the stop into a rounded forehead, the pricked ear
      // set back on the skull, and the round back of the head behind it
      'M6 38.5 C6 37 7 36.3 8.5 36.3 L16 36 C18 35 19 33 21 31 C23 29 25.5 27.8 28.5 27.3 L32.5 16 L35.5 27.3 ' +
      'C37.5 27.8 39.5 30 40 32.5 ' +
      // neck to the withers, back, croup, thigh
      'C40.5 35 42 40 44 43 L76 44 C82 44 86 48 86 54 C86 59 85 63 84 66 ' +
      // near hind leg with its hock, far hind leg
      'C83.5 72 83 76 83 79 L83.5 86 Q83.5 88 81.5 88 L79.5 88 L79.5 80 C79.5 75 78 71 76 68 ' +
      'L73 69 L71 78 L71.5 86 Q71.5 88 69.5 88 L67.5 88 L67 78 L67.5 68 ' +
      // belly, far fore leg, near fore leg
      'C63 66 56 66 51 68 L50 78 L49.5 86 Q49.5 88 47.5 88 L45.5 88 L45.5 78 L46 69 ' +
      'L43 69 L42 78 L42 86 Q42 88 40 88 L38 88 L37.5 78 C37.5 72 37 66 36 61 ' +
      // chest into the neck's underside, throat, a deep jaw, the blunt nose
      'C35 56 32 52 29 50 C27 48.5 26 48 24 47.8 C21 47.5 18 47 16 46.5 L10 46 C7.5 46 6 44 6 41.5 Z',
    lines: [{ d: 'M84 48 C90 43 93 35 89 29 C86 25 81 27 82 32', width: 4 }],
    eye: [23, 34, 1.5],
    // inside the snout's front, so it doesn't notch the profile
    nose: [8.6, 38.6, 1.2],
  },
  cat: {
    // sitting, seen from the side
    body:
      // nose, forehead, near ear, far ear, back of the head
      'M24 34 C24 30 26 27 30 25 L31 12 L38 21 L42 20 L47 10 L49 23 C52 27 52 33 50 37 ' +
      // the back down into the haunch
      'C57 43 67 50 72 62 C77 74 75 86 66 88 ' +
      // along the ground, the fore paw
      'L42 88 L35 88 C32 88 31 85 34 84 L36 84 ' +
      // the fore leg's front, chest, throat, chin
      'L36 62 C35 55 33 49 33 45 C31 43 28 42 27 40 C25 38 24 36 24 34 Z',
    // the tail, raised behind it
    lines: [{ d: 'M70 82 C80 80 86 72 85 60 C84 50 86 42 92 38', width: 4.5 }],
    // the fore leg's back and the haunch
    details: ['M41 87 L41 63', 'M52 87 C51 76 55 66 64 62'],
    eye: [32, 32, 1.5],
    nose: [24.5, 33.5, 1],
  },
  rabbit: {
    // sitting, ears up
    body:
      // nose, forehead, back of the head, the hunched back, rump
      'M19 47 C20 42 25 37 31 36 C37 35 41 37 44 40 C56 32 76 37 82 55 C86 65 86 77 80 84 ' +
      // heel, the long hind foot, belly
      'C79 87 77 88 74 88 L52 88 C49 88 48 85 51 84 L54 84 C50 82 46 81 44 80 ' +
      // the fore paw, chest, chin
      'L42 80 L42 85 Q42 88 39 88 L34 88 Q31 88 31 85 C31 79 30 68 29 63 C27 61 25 59 23 56 C22 54 21.5 53 21 51 C20 50 19 49 19 47 Z',
    extras: [
      // long ears, laid a little back
      '<path d="M33 38 C33 24 40 9 49 2 C54 1 53 11 46 24 C43 30 40 35 38 39 Z"/>',
      '<path d="M29 38 C27 24 30 10 36 3 C40 4 39 20 35 38 Z"/>',
      // the tail
      '<circle cx="84" cy="66" r="5.5"/>',
    ],
    // the haunch
    details: ['M56 85 C55 72 66 64 76 70'],
    eye: [28, 45, 1.6],
    nose: [20, 47.5, 1],
  },
};

/** Size by strength, elephant down to rabbit. */
const STRENGTH = { elephant: 1, camel: 0.94, horse: 0.88, dog: 0.82, cat: 0.77, rabbit: 0.72 };
const FILE_NAMES = { elephant: 'Elephant', camel: 'Camel', horse: 'Horse', dog: 'Dog', cat: 'Cat', rabbit: 'Rabbit' };

const attr = (el, extra) => el.replace(/\/>$/, ` ${extra}/>`);

/** An animal as one silhouette: with `outline`, everything stroked `ow`
 * wide first and filled over, so the parts join without seams. */
function silhouette(a, { fill, outline, ow = 0, ink, tusk, mirror }) {
  const shapes = [`<path d="${a.body}"/>`, ...(a.extras ?? [])];
  const pass = (color, grow) =>
    shapes
      .map((s) => (grow ? attr(s, `stroke="${color}" stroke-width="${grow}" stroke-linejoin="round"`) : s))
      .join('') +
    (a.lines ?? [])
      .map(
        (l) =>
          `<path d="${l.d}" fill="none" stroke="${color}" stroke-width="${l.width + grow}" stroke-linecap="round"/>`,
      )
      .join('');
  let out = '';
  if (outline) out += `<g fill="${outline}">${pass(outline, ow * 2)}</g>`;
  out += `<g fill="${fill}">${pass(fill, 0)}</g>`;
  if (ink) {
    const lines = (a.details ?? []).map((d) => `<path d="${d}"/>`).join('');
    out += `<g fill="none" stroke="${ink}" stroke-width="2" stroke-linecap="round">${lines}</g>`;
    out += [a.eye, a.nose]
      .filter(Boolean)
      .map(([cx, cy, r]) => `<circle cx="${cx}" cy="${cy}" r="${r}" fill="${ink}"/>`)
      .join('');
    if (a.tusk) {
      if (outline)
        out += `<path d="${a.tusk}" fill="none" stroke="${outline}" stroke-width="${3 + ow * 2}" stroke-linecap="round"/>`;
      out += `<path d="${a.tusk}" fill="none" stroke="${tusk ?? ink}" stroke-width="3" stroke-linecap="round"/>`;
    }
  }
  return mirror ? `<g transform="matrix(-1 0 0 1 100 0)">${out}</g>` : out;
}

const scaled = (s, cx, cy, inner) =>
  `<g transform="translate(${cx} ${cy}) scale(${s}) translate(${-cx} ${-cy})">${inner}</g>`;

const svg = (body) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">${body}</svg>\n`;

/** The wedge, pointing up, and the border drawn inside it. */
const TILE = 'M50 3 L18 15 L8 96 L92 96 L82 15 Z';
const TILE_INNER = [
  [50, 8],
  [22, 18.5],
  [13.5, 91],
  [86.5, 91],
  [78, 18.5],
];
const pathOf = (pts) => `M${pts.map((p) => p.join(' ')).join(' L')} Z`;

/** A small seeded random generator (mulberry32), so each tile's texture
 * is its own but the same every run. */
function random(seedText) {
  let a = [...seedText].reduce((h, c) => Math.imul(h ^ c.charCodeAt(0), 0x9e3779b1) >>> 0, 0x2545f491);
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const r1 = (n) => +n.toFixed(1);

/** A smooth path through points: quadratic curves between midpoints. */
function smooth(pts) {
  let d = `M${r1(pts[0][0])} ${r1(pts[0][1])}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const [x, y] = pts[i];
    const [nx, ny] = pts[i + 1];
    d += ` Q${r1(x)} ${r1(y)} ${r1((x + nx) / 2)} ${r1((y + ny) / 2)}`;
  }
  const last = pts[pts.length - 1];
  return `${d} L${r1(last[0])} ${r1(last[1])}`;
}

/** Straight (quarter-sawn) grain running along the tile toward its
 * point, as on good shogi pieces: thin dark lines that drift together,
 * each wavering a little on its own, with a few light ones between. */
function woodGrain(rand) {
  const flow = rand() * 6.3;
  const lines = [];
  const n = 13;
  for (let i = 0; i < n; i++) {
    const x0 = 4 + (92 * (i + 0.2 + rand() * 0.6)) / n;
    const [p1, p2, a1] = [rand() * 6.3, rand() * 6.3, 0.6 + rand() * 1.2];
    const pts = [];
    for (let y = -4; y <= 104; y += 9) {
      pts.push([
        x0 + 1.6 * Math.sin(y * 0.03 + flow) + a1 * Math.sin(y * 0.06 + p1) + 0.5 * Math.sin(y * 0.17 + p2),
        y,
      ]);
    }
    const light = rand() < 0.3;
    lines.push(
      `<path d="${smooth(pts)}" stroke="${light ? '#fff6dc' : '#8a5418'}" ` +
        `stroke-width="${r1(light ? 1.4 + rand() : 0.5 + rand() * 0.9)}" ` +
        `stroke-opacity="${(light ? 0.18 + rand() * 0.12 : 0.1 + rand() * 0.14).toFixed(2)}"/>`,
    );
  }
  return `<g fill="none" stroke-linecap="round">${lines.join('')}</g>`;
}

/** Slate: soft mottling stretched across the tile (the stone splits in
 * layers), light and dark from two noises, and a cleavage line or two. */
function slate(rand) {
  const noise = (id, seed, freq, octaves, matrix) =>
    `<filter id="${id}" filterUnits="userSpaceOnUse" x="0" y="0" width="100" height="100">` +
    `<feTurbulence type="fractalNoise" baseFrequency="${freq}" numOctaves="${octaves}" seed="${seed}"/>` +
    `<feColorMatrix type="matrix" values="${matrix}"/></filter>`;
  const defs =
    // broad layers, much longer than they are tall
    noise(
      'slateLight',
      Math.floor(rand() * 1000),
      '0.012 0.16',
      3,
      '0 0 0 0 0.8 0 0 0 0 0.85 0 0 0 0 0.93 2 0 0 0 -1',
    ) +
    noise(
      'slateDark',
      Math.floor(rand() * 1000),
      '0.012 0.16',
      3,
      '0 0 0 0 0.04 0 0 0 0 0.06 0 0 0 0 0.09 -2 0 0 0 1',
    ) +
    // the stone's fine, matte grain
    noise(
      'slateGrain',
      Math.floor(rand() * 1000),
      '0.5 0.9',
      2,
      '0 0 0 0 0.75 0 0 0 0 0.8 0 0 0 0 0.88 1.2 0 0 0 -0.45',
    );
  const cracks = [];
  const count = 1 + Math.floor(rand() * 2);
  for (let i = 0; i < count; i++) {
    const y = 25 + rand() * 60;
    const tilt = (rand() - 0.5) * 10;
    const pts = [];
    for (let x = 0; x <= 100; x += 12.5) pts.push([x, y + (tilt * (x - 50)) / 50 + (rand() - 0.5) * 1.6]);
    cracks.push(`<path d="${smooth(pts)}"/>`);
  }
  const body =
    `<rect width="100" height="100" filter="url(#slateLight)" opacity="0.16"/>` +
    `<rect width="100" height="100" filter="url(#slateDark)" opacity="0.3"/>` +
    `<rect width="100" height="100" filter="url(#slateGrain)" opacity="0.12"/>` +
    `<g fill="none" stroke="#c9d2de" stroke-opacity="0.14" stroke-width="0.6">${cracks.join('')}</g>`;
  return { defs, body };
}

/** An animal's bounding box from its points (control points included,
 * so it errs on the large side), tails' widths and circles' radii. */
function bounds(a) {
  const xs = [];
  const ys = [];
  const add = (x, y, pad = 0) => {
    xs.push(x - pad, x + pad);
    ys.push(y - pad, y + pad);
  };
  const addPath = (d, pad = 0) => {
    const n = d.match(/-?[\d.]+/g).map(Number);
    for (let i = 0; i + 1 < n.length; i += 2) add(n[i], n[i + 1], pad);
  };
  addPath(a.body);
  for (const e of a.extras ?? []) {
    const c = e.match(/<circle cx="([\d.]+)" cy="([\d.]+)" r="([\d.]+)"/);
    if (c) add(+c[1], +c[2], +c[3]);
    else addPath(e.match(/ d="([^"]+)"/)[1]);
  }
  for (const l of a.lines ?? []) addPath(l.d, l.width / 2);
  if (a.tusk) addPath(a.tusk, 1.5);
  return { x0: Math.min(...xs), x1: Math.max(...xs), y0: Math.min(...ys), y1: Math.max(...ys) };
}

/** Whether a point is at least `m` inside a convex polygon. */
function insideBy(pts, [x, y], m) {
  const area = pts.reduce((s, [x0, y0], i) => {
    const [x1, y1] = pts[(i + 1) % pts.length];
    return s + x0 * y1 - x1 * y0;
  }, 0);
  return pts.every(([x0, y0], i) => {
    const [x1, y1] = pts[(i + 1) % pts.length];
    const d = ((x1 - x0) * (y - y0) - (y1 - y0) * (x - x0)) / Math.hypot(x1 - x0, y1 - y0);
    return Math.sign(area) * d >= m;
  });
}

/** Where the animals stand in a wedge: their ground (y = 88 in their
 * box) on one line near the tile's wide foot, the same for every
 * animal, so none sits higher than the others. The animal turns with
 * the tile, feet toward its foot. */
const GROUND = 88;
const BASELINE = 84;
/** The largest scale (up to `MAX_K`) at which the animal, standing on
 * the baseline and centred across, stays `MARGIN` inside the border.
 * The cap keeps the tall animals (cat, rabbit), which fit easily, in
 * proportion with the wide ones, which the border holds smaller; an
 * animal's `wedgeMax` replaces it. */
const MAX_K = 0.6;
const MARGIN = 3.5;
function fitInTile(a) {
  const b = bounds(a);
  const fits = (k) => {
    const [top, bottom] = [BASELINE - k * (GROUND - b.y0), BASELINE + k * (b.y1 - GROUND)];
    const half = (k * (b.x1 - b.x0)) / 2;
    return [top, bottom].every((y) => [50 - half, 50 + half].every((x) => insideBy(TILE_INNER, [x, y], MARGIN)));
  };
  let k = a.wedgeMax ?? MAX_K;
  while (k > 0.3 && !fits(k)) k -= 0.005;
  return { k: +k.toFixed(3), bx: (b.x0 + b.x1) / 2, by: GROUND };
}

/** The characters, as outlines in a 1000-unit em (`glyph-outlines.py`). */
const GLYPHS = JSON.parse(
  readFileSync(join(dirname(fileURLToPath(import.meta.url)), 'xiangqi-glyphs.json'), 'utf8'),
).glyphs;
const NAMES = { elephant: '象', camel: '駱駝', horse: '馬', dog: '犬', cat: '猫', rabbit: '兎' };

/** A character's outline fitted into the box `[x, y, w, h]`, centred,
 * keeping its shape unless `squash` lets it be flattened to fill the
 * box's height; `turned` then turns it about the piece's centre. The
 * turn is in the path's own transform, since a clip path (where the
 * names go) can't hold a group. */
function glyphIn(ch, [x, y, w, h], squash = false, turned = false) {
  const g = GLYPHS[ch];
  const [x0, y0, x1, y1] = g.box;
  const sx = w / (x1 - x0);
  const sy = h / (y1 - y0);
  const k = Math.min(sx, sy);
  const [kx, ky] = squash ? [k, sy] : [k, k];
  const tx = x + w / 2 - (kx * (x0 + x1)) / 2;
  const ty = y + h / 2 - (ky * (y0 + y1)) / 2;
  const [a, d, e, f] = turned ? [-kx, -ky, 100 - tx, 100 - ty] : [kx, ky, tx, ty];
  return `<path transform="matrix(${+a.toFixed(5)} 0 0 ${+d.toFixed(5)} ${+e.toFixed(3)} ${+f.toFixed(3)})" d="${g.d}"/>`;
}

/** A name in the disk's face: one character in a square, or two stacked
 * and flattened, as on a Xiangqi piece; `turned`, upside down. */
function nameIn(kind, turned = false) {
  const chars = [...NAMES[kind]];
  if (chars.length === 1) return glyphIn(chars[0], [27, 27, 46, 46], false, turned);
  return glyphIn(chars[0], [29, 25.5, 42, 23.5], true, turned) + glyphIn(chars[1], [29, 51, 42, 23.5], true, turned);
}

/** Each set draws a piece for its side, `up` when its tile should point
 * up the board (a set that doesn't turn ignores it). */
const SETS = {
  /** Outlined figurines with a soft shadow, sized by strength. */
  figurines(kind, gold) {
    const [top, bottom, line, tusk] = gold
      ? ['#f7c75a', '#d9901f', '#3f2705', '#fff3d6']
      : ['#f4f6f9', '#b9c2ce', '#1f2632', '#ffffff'];
    const a = ANIMALS[kind];
    const mirror = gold;
    const shadow = `<g transform="translate(1.5 2.5)" opacity="0.28">${silhouette(a, { fill: '#000', outline: '#000', ow: 3.4, mirror })}</g>`;
    const body = silhouette(a, { fill: 'url(#fill)', outline: line, ow: 3.4, ink: line, tusk, mirror });
    return svg(
      `<defs><linearGradient id="fill" x1="0" y1="0" x2="0" y2="1"><stop offset="0.15" stop-color="${top}"/>` +
        `<stop offset="1" stop-color="${bottom}"/></linearGradient></defs>` +
        scaled(STRENGTH[kind] * 1.02, 50, 50, shadow + body),
    );
  },
  /** Shogi-style tiles pointing at the opponent, sized by strength:
   * gold light boxwood inked dark, its grain running to the point
   * (`woodGrain`), silver dark slate inked light (`slate`). Each
   * animal is fitted inside the tile's inner border (`fitInTile`) and
   * turns with the tile: feet toward its foot, facing right as seen
   * from there, so a tile pointing down shows it upside down. */
  wedges(kind, gold, up) {
    const [a, b, edge, ink, detail] = gold
      ? ['#f4dca4', '#d6a85a', '#7a5520', '#3a2306', '#f0d49a']
      : ['#5b6779', '#343d4b', '#161b23', '#eef1f5', '#4a5566'];
    const s = 0.8 + 0.2 * ((STRENGTH[kind] - 0.72) / 0.28);
    const turn = up ? '' : ' transform="rotate(180 50 50)"';
    const fit = fitInTile(ANIMALS[kind]);
    // mirrored to face right by the transform rather than by
    // `silhouette`, so the fit's box stays centred
    const place = `translate(50 ${BASELINE}) scale(${-fit.k} ${fit.k}) translate(${-fit.bx} ${-fit.by})`;
    const animal = silhouette(ANIMALS[kind], { fill: ink, ink: detail, tusk: detail });
    // the texture is the tile's own, the same on its turned drawing
    const rand = random(`${kind}${gold}`);
    const texture = gold ? { defs: '', body: woodGrain(rand) } : slate(rand);
    return svg(
      `<defs><linearGradient id="wood" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/>` +
        `<stop offset="1" stop-color="${b}"/></linearGradient>` +
        `<clipPath id="tile"><path d="${TILE}"/></clipPath>${texture.defs}</defs>` +
        scaled(
          s,
          50,
          50,
          // the shadow falls down and right whichever way the tile points
          `<g transform="translate(1.5 2.5)"><path d="${TILE}"${turn} fill="#000" fill-opacity="0.28"/></g>` +
            `<g${turn}><path d="${TILE}" fill="url(#wood)"/>` +
            `<g clip-path="url(#tile)">${texture.body}</g>` +
            `<path d="${TILE}" fill="none" stroke="${edge}" stroke-width="2.5" stroke-linejoin="round"/>` +
            `<path d="${pathOf(TILE_INNER)}" fill="none" stroke="${edge}" stroke-opacity="0.35" stroke-width="1.2" stroke-linejoin="round"/>` +
            `<g transform="${place}">${animal}</g></g>`,
        ),
    );
  },
  /** Round Xiangqi-style disks of one wood, a little bigger the
   * stronger the piece (rabbit 0.8 of a square, elephant 0.92), the
   * name carved in and inked: gold's in gold, silver's in silver. The
   * name faces its owner, so a piece the far side owns reads upside
   * down; only the name turns, and the light stays where it is: the
   * carving shows as a dark line along each stroke's upper left, and
   * the ink is lit from the top, both laid through the name as a clip. */
  xiangqi(kind, gold, up) {
    const [ink0, ink1] = gold ? ['#ffe9a8', '#c8901f'] : ['#ffffff', '#a9b3c1'];
    const name = nameIn(kind, !up);
    const size = 0.8 + 0.12 * ((STRENGTH[kind] - 0.72) / 0.28);
    return svg(
      `<defs><radialGradient id="wood" cx="0.4" cy="0.35" r="0.75"><stop offset="0" stop-color="#7a4a2a"/>` +
        `<stop offset="1" stop-color="#4a2a16"/></radialGradient>` +
        `<linearGradient id="ink" x1="0" y1="0" x2="0.4" y2="1"><stop offset="0" stop-color="${ink0}"/>` +
        `<stop offset="1" stop-color="${ink1}"/></linearGradient>` +
        `<clipPath id="name">${name}</clipPath></defs>` +
        scaled(
          size,
          50,
          50,
          `<circle cx="51.5" cy="52.5" r="45" fill="#000" fill-opacity="0.28"/>` +
            `<circle cx="50" cy="50" r="45" fill="#2e1a0d"/>` +
            `<circle cx="50" cy="50" r="43" fill="url(#wood)"/>` +
            // the carved ring
            `<circle cx="49.6" cy="49.6" r="37" fill="none" stroke="#1c0f06" stroke-width="2.6"/>` +
            `<circle cx="50" cy="50" r="37" fill="none" stroke="url(#ink)" stroke-width="2"/>` +
            `<g transform="translate(-0.7 -0.7)"><rect x="20" y="20" width="60" height="60" fill="#1c0f06" clip-path="url(#name)"/></g>` +
            `<rect x="20" y="20" width="60" height="60" fill="url(#ink)" clip-path="url(#name)"/>`,
        ),
    );
  },
};

/** Sets whose pieces turn with the board, drawn twice. */
const TURNS = { wedges: true, xiangqi: true };

const root = join(dirname(fileURLToPath(import.meta.url)), '../src/themes/animals');
for (const [set, draw] of Object.entries(SETS)) {
  const dir = join(root, set);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  for (const kind of Object.keys(ANIMALS)) {
    for (const gold of [true, false]) {
      const name = `${gold ? 'Gold' : 'Silver'}${FILE_NAMES[kind]}`;
      // as seen with gold at the bottom: gold's point (or face) up,
      // silver's down
      writeFileSync(join(dir, `${name}.svg`), draw(kind, gold, gold));
      if (TURNS[set]) writeFileSync(join(dir, `${name}Turned.svg`), draw(kind, gold, !gold));
    }
  }
}
console.log(`wrote ${Object.keys(SETS).join(', ')} to ${root}`);
