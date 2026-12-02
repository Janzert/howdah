// Draws the Xiangqi board, made to go with the Xiangqi pieces: pale
// maple inked with a grid like a Xiangqi board's, a double line around
// it, and each trap crossed by the palace's diagonals. Writes
// `src/themes/animals/xiangqi-board.svg`; run it again after changing it:
//
//   node packages/board/scripts/xiangqi-board.mjs
//
// The grid is 800 square (100 a square) inside a frame of `M`; the
// manifest's `grid` must match.
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const M = 36;
const SIZE = 800 + 2 * M;
const INK = '#3a2312';
const TRAPS = [
  [2, 2],
  [5, 2],
  [2, 5],
  [5, 5],
];

const lines = [];
for (let i = 1; i < 8; i++) {
  const p = M + i * 100;
  lines.push(`M${M} ${p} H${M + 800}`, `M${p} ${M} V${M + 800}`);
}

const traps = TRAPS.map(([f, r]) => {
  const [x, y] = [M + f * 100, M + r * 100];
  // the square a shade darker, crossed corner to corner, with the
  // position marks of a Xiangqi board in its corners
  const mark = (cx, cy, dx, dy) => `M${cx + dx * 8} ${cy + dy * 22} V${cy + dy * 8} H${cx + dx * 22}`;
  return (
    `<rect x="${x}" y="${y}" width="100" height="100" fill="#8a5a2b" fill-opacity="0.16"/>` +
    `<path d="M${x} ${y} L${x + 100} ${y + 100} M${x + 100} ${y} L${x} ${y + 100}" stroke="${INK}" stroke-width="2.4" stroke-opacity="0.8"/>` +
    `<path d="${[
      mark(x, y, 1, 1),
      mark(x + 100, y, -1, 1),
      mark(x, y + 100, 1, -1),
      mark(x + 100, y + 100, -1, -1),
    ].join(' ')}" fill="none" stroke="${INK}" stroke-width="2.4" stroke-opacity="0.8"/>`
  );
}).join('');

const svg =
  `<svg xmlns="http://www.w3.org/2000/svg" width="${SIZE}" height="${SIZE}" viewBox="0 0 ${SIZE} ${SIZE}">` +
  `<defs>` +
  // the grain: noise stretched along the board, tinted and laid lightly
  // over the wood's colour
  `<filter id="grain" x="0" y="0" width="100%" height="100%">` +
  `<feTurbulence type="fractalNoise" baseFrequency="0.0035 0.09" numOctaves="3" seed="7"/>` +
  `<feColorMatrix values="0 0 0 0 0.45  0 0 0 0 0.27  0 0 0 0 0.1  0 0 0 0.9 -0.28"/>` +
  `<feComposite in2="SourceGraphic" operator="in"/></filter>` +
  `<linearGradient id="wood" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#f0d6a2"/>` +
  `<stop offset="1" stop-color="#ddb576"/></linearGradient>` +
  `<linearGradient id="frame" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#c08a4c"/>` +
  `<stop offset="1" stop-color="#9a6630"/></linearGradient>` +
  `</defs>` +
  `<rect width="${SIZE}" height="${SIZE}" fill="url(#frame)"/>` +
  `<rect width="${SIZE}" height="${SIZE}" fill="#000" filter="url(#grain)"/>` +
  `<rect x="${M - 14}" y="${M - 14}" width="${800 + 28}" height="${800 + 28}" fill="url(#wood)"/>` +
  `<rect x="${M - 14}" y="${M - 14}" width="${800 + 28}" height="${800 + 28}" fill="#000" filter="url(#grain)" opacity="0.7"/>` +
  `<rect x="1.5" y="1.5" width="${SIZE - 3}" height="${SIZE - 3}" fill="none" stroke="#5a3415" stroke-width="3"/>` +
  traps +
  `<path d="${lines.join(' ')}" stroke="${INK}" stroke-width="2.2" stroke-opacity="0.85"/>` +
  // the grid's thick edge and the thin line outside it
  `<rect x="${M}" y="${M}" width="800" height="800" fill="none" stroke="${INK}" stroke-width="5"/>` +
  `<rect x="${M - 9}" y="${M - 9}" width="818" height="818" fill="none" stroke="${INK}" stroke-width="1.6"/>` +
  `</svg>\n`;

const out = join(dirname(fileURLToPath(import.meta.url)), '../src/themes/animals/xiangqi-board.svg');
writeFileSync(out, svg);
console.log(`wrote ${out}`);
