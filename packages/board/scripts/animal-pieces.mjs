// Draws the Figurines and Wedges piece sets from the same six animal
// silhouettes: outlined figurines sized by strength, and shogi-style
// tiles pointing at the opponent. Writes one SVG per piece into
// `src/themes/animals/<set>/`; run it again after changing a drawing:
//
//   node packages/board/scripts/animal-pieces.mjs
//
// Each animal sits in a 100×100 box, standing on y = 88 and facing
// left; gold's are mirrored to face right, as the classic pieces do.
// `body` is the outline traced in one path, so legs grow out of the
// shoulders and hips; `extras` are filled with it as one silhouette,
// `lines` are strokes of their width (tails), `details` are drawn over
// it in the ink, as are `eye` and `nose`, and `tusk` is drawn in front.
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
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
      'M6 23 C8 20 13 18 19 18 L22 14 L24 18 C27 20 29 23 30 27 ' +
      // neck to the withers, hump, rump
      'C33 35 39 41 45 41 C49 38 52 26 61 21 C69 18 75 26 77 36 C81 38 86 41 87 48 C88 54 86 58 85 61 ' +
      // near hind leg, with its hock
      'C84 66 84 71 83.5 75 L84 86 Q84 88 82 88 L80 88 L80 76 C80 71 79 66 76 63 ' +
      // far hind leg
      'L72 64 L70 76 L71 86 Q71 88 69 88 L67 88 L67 76 L67 64 ' +
      // belly, far fore leg, near fore leg with its knee
      'C63 66 55 66 51 64 L51 74 L50 86 Q50 88 48 88 L46 88 L46 74 L46 64 ' +
      'L44 64 L44 72 L43 86 Q43 88 41 88 L39 88 L39 74 C39 70 38 64 37 60 ' +
      // the neck's underside, throat, jaw and drooping lip
      'C34 58 28 52 24 42 C22 36 19 33 15 32 C12 31 9 31 7 30 C5 29 4.5 27 5 25 C5 24 5.5 23.5 6 23 Z',
    lines: [{ d: 'M86 46 Q91 52 90 62', width: 2.2 }],
    eye: [15, 23, 1.5],
    nose: [7.2, 24.2, 0.9],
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
      // belly, far fore leg, near fore leg
      'C64 66 55 66 49 64 L49 76 L48 86 Q48 88 46 88 L44 88 L44 76 L44 64 ' +
      'L42 64 L41 76 L41 86 Q41 88 39 88 L36 88 L36 76 C36 68 35 60 35 56 ' +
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
    body:
      // nose, muzzle, stop, skull, back of the head
      'M7 33 C6 31 7 29 9 29 L17 28 C19 27 20 24 23 22 C27 20 32 21 34 24 ' +
      // neck to the withers, back, croup, thigh
      'C39 28 43 34 48 37 L78 37 C83 37 86 40 87 45 C88 51 87 56 86 60 ' +
      // near hind leg with its hock, far hind leg
      'C85 65 84 70 83 74 L83.5 86 Q83.5 88 81.5 88 L79.5 88 L79.5 75 C79 70 78 64 76 60 ' +
      'L72 62 L69 74 L69.5 86 Q69.5 88 67.5 88 L65.5 88 L65 74 L66 60 ' +
      // the tucked belly, far fore leg, near fore leg
      'C62 57 55 58 51 62 L50 76 L49 86 Q49 88 47 88 L45 88 L45 76 L46 63 ' +
      'L43 63 L42 76 L42 86 Q42 88 40 88 L38 88 L37 76 C37 68 36 60 36 54 ' +
      // chest into the neck's underside, throat, jaw
      'C34 48 30 43 26 41 C22 39 19 38 16 38 L11 38 C8 38 7 36 7 33 Z',
    lines: [{ d: 'M86 41 C91 38 94 32 95 26', width: 3.5 }],
    // the ear, hanging
    details: ['M27 23 C33 24 36 31 34 39 C32 42 29 40 29 36'],
    eye: [21, 27, 1.5],
    nose: [7.5, 31, 1.6],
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
    lines: [{ d: 'M64 87 C75 88 86 86 89 76 C90 72 88 68 86 67', width: 4.5 }],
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
      // ears, laid a little back
      '<path d="M33 38 C34 26 40 14 48 9 C52 9 51 17 45 27 C42 32 40 36 38 39 Z"/>',
      '<path d="M29 38 C28 26 31 14 37 9 C40 11 39 23 35 38 Z"/>',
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
 * box) on one line for every animal, by which way the tile points
 * (`BASELINE.up` near its wide foot, `BASELINE.down` toward its point,
 * where the tile narrows), so none sits higher than the others. */
const GROUND = 88;
const BASELINE = {
  up: 84,
  down: 74,
};
/** The largest scale (up to `MAX_K`) at which the animal, standing on
 * the baseline and centred across, stays `MARGIN` inside the border
 * both ways round, so a piece is the same size on a turned board.
 * The cap keeps the tall animals (cat, rabbit), which fit easily, in
 * proportion with the wide ones, which the border holds to about 0.55. */
const MAX_K = 0.6;
const MARGIN = 3.5;
function fitInTile(a, up) {
  const b = bounds(a);
  const border = (pointsUp) => (pointsUp ? TILE_INNER : TILE_INNER.map(([x, y]) => [100 - x, 100 - y]));
  const fits = (pointsUp, k) => {
    const base = pointsUp ? BASELINE.up : BASELINE.down;
    const [top, bottom] = [base - k * (GROUND - b.y0), base + k * (b.y1 - GROUND)];
    const half = (k * (b.x1 - b.x0)) / 2;
    return [top, bottom].every((y) => [50 - half, 50 + half].every((x) => insideBy(border(pointsUp), [x, y], MARGIN)));
  };
  let k = MAX_K;
  while (k > 0.3 && !(fits(true, k) && fits(false, k))) k -= 0.005;
  return { k: +k.toFixed(3), cy: up ? BASELINE.up : BASELINE.down, bx: (b.x0 + b.x1) / 2, by: GROUND };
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
   * gold light boxwood inked dark, silver dark slate inked light. Each
   * animal is fitted inside the tile's inner border (`fitInTile`). */
  wedges(kind, gold, up) {
    const [a, b, edge, ink, detail] = gold
      ? ['#f4dca4', '#d6a85a', '#7a5520', '#3a2306', '#f0d49a']
      : ['#5b6779', '#343d4b', '#161b23', '#eef1f5', '#4a5566'];
    const s = 0.8 + 0.2 * ((STRENGTH[kind] - 0.72) / 0.28);
    const turn = up ? '' : ' transform="rotate(180 50 50)"';
    const fit = fitInTile(ANIMALS[kind], up);
    // mirrored by the transform rather than by `silhouette`, so the fit's
    // box stays centred
    const place = `translate(50 ${fit.cy}) scale(${gold ? -fit.k : fit.k} ${fit.k}) translate(${-fit.bx} ${-fit.by})`;
    const animal = silhouette(ANIMALS[kind], { fill: ink, ink: detail, tusk: detail });
    return svg(
      `<defs><linearGradient id="wood" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/>` +
        `<stop offset="1" stop-color="${b}"/></linearGradient></defs>` +
        scaled(
          s,
          50,
          50,
          // the shadow falls down and right whichever way the tile points
          `<g transform="translate(1.5 2.5)"><path d="${TILE}"${turn} fill="#000" fill-opacity="0.28"/></g>` +
            `<g${turn}><path d="${TILE}" fill="url(#wood)" stroke="${edge}" stroke-width="2.5" stroke-linejoin="round"/>` +
            `<path d="${pathOf(TILE_INNER)}" fill="none" stroke="${edge}" stroke-opacity="0.35" stroke-width="1.2" stroke-linejoin="round"/></g>` +
            `<g transform="${place}">${animal}</g>`,
        ),
    );
  },
};

/** Sets whose pieces turn with the board, drawn twice. */
const TURNS = { wedges: true };

const root = join(dirname(fileURLToPath(import.meta.url)), '../src/themes/animals');
for (const [set, draw] of Object.entries(SETS)) {
  const dir = join(root, set);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  for (const kind of Object.keys(ANIMALS)) {
    for (const gold of [true, false]) {
      const name = `${gold ? 'Gold' : 'Silver'}${FILE_NAMES[kind]}`;
      // as seen with gold at the bottom: gold's point up, silver's down
      writeFileSync(join(dir, `${name}.svg`), draw(kind, gold, gold));
      if (TURNS[set]) writeFileSync(join(dir, `${name}Turned.svg`), draw(kind, gold, !gold));
    }
  }
}
console.log(`wrote ${Object.keys(SETS).join(', ')} to ${root}`);
