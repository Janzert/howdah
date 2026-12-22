// Words and dates for the lobby's Game database panel (the game database's list).
import type { LibraryFilter } from './bindings/LibraryFilter';
import type { SquareChoice } from './bindings/SquareChoice';
import type { LibraryGameView } from './bindings/LibraryGameView';
import type { LibraryImportView } from './bindings/LibraryImportView';
import type { LibrarySourceView } from './bindings/LibrarySourceView';
import type { Color } from './bindings/Color';
import type { PieceKind } from './bindings/PieceKind';
import { arimaaTcPart, metaParts, tcPart, type MetaPart } from './meta';

/** The endings by arimaa.com's letters (`docs/RESULT-CODES.md`), in the
 * order the filter offers them. */
export const ENDINGS: [string, string][] = [
  ['g', 'goal'],
  ['e', 'elimination'],
  ['m', 'immobilization'],
  ['t', 'time'],
  ['r', 'resignation'],
  ['i', 'illegal move'],
  ['s', 'score'],
  ['f', 'forfeit'],
  ['a', 'abandoned'],
  ['p', 'repetition'],
  ['n', 'no rabbits left'],
];

const endingWord = (t: string | null) => ENDINGS.find(([l]) => l === t)?.[1] ?? null;

/** "Gold won by goal", "Draw (no rabbits left)", "No result" */
export function resultWords(g: Pick<LibraryGameView, 'winner' | 'termination'>): string {
  const how = endingWord(g.termination);
  switch (g.winner) {
    case 'g':
    case 's':
      return `${g.winner === 'g' ? 'Gold' : 'Silver'} won${how ? ` by ${how}` : ''}`;
    case 'd':
      return how ? `Draw (${how})` : 'Draw';
    case 'u':
      return how ? `Unknown result (${how})` : 'Unknown result';
    default:
      return 'No result';
  }
}

/** "Gold won by goal · 33 moves · 2014.01.04 · 2m/2m · rated · #93252" */
export function libraryMeta(g: LibraryGameView): MetaPart[] {
  const moves = g.headerOnly
    ? 'not fetched yet'
    : g.setPosition
      ? `${g.plies} ${g.plies === 1 ? 'move' : 'moves'} from a position`
      : g.plies > 0 && `${Math.ceil(g.plies / 2)} moves`;
  return metaParts([
    g.winner || g.termination ? resultWords(g) : null,
    moves,
    g.date,
    (g.arimaaId ? arimaaTcPart : tcPart)(g.timeControl),
    g.rated && 'rated',
    g.postal && 'postal',
    g.variations && 'with variations',
    g.arimaaId && `#${g.arimaaId}`,
  ]);
}

/** Unix seconds at the start of a `YYYY-MM-DD` day (UTC, as the
 * archive's dates are), the day after with `next`; null for no date. */
export function dayStart(date: string, next = false): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date.trim());
  if (!m) return null;
  const ms = Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]) + (next ? 1 : 0));
  return Math.floor(ms / 1000);
}

/** The filter's form, as the panel keeps it. */
export interface FilterForm {
  player: string;
  opponent: string;
  side: '' | 'gold' | 'silver';
  outcome: '' | 'won' | 'lost';
  ending: string;
  from: string;
  to: string;
  origin: '' | 'arimaa' | 'local';
  rated: '' | 'rated' | 'unrated';
  /** Setups from the setup explorer (`setupPieces`' keys) or the setup
   * search (patterns): gold's, and silver's reply to it (or with no gold
   * setup, silver's alone). */
  goldSetup: string;
  silverSetup: string;
  /** Match the setups only as placed, not their mirror images too. */
  setupsAsPlaced: boolean;
  /** With `goldSetup` alone, the games where either side played it. */
  setupsEitherColor: boolean;
  /** Only games reaching a position: its short format (`[` + 64 squares
   * + `]`, '' for none) and side to move; `pieces` matches its pieces on
   * their squares with anything else anywhere, either side to move. */
  position: string;
  positionSide: Color;
  positionMatch: 'exact' | 'pieces' | 'mirrored';
  /** With `pieces`, squares allowing any of a few pieces (what
   * `position` has there is the first of them). */
  positionChoices: SquareChoice[];
  /** Only what came from one source (`LibrarySourceView.id`, '' for
   * any). */
  fromDb: string;
}

export const EMPTY_FORM: FilterForm = {
  player: '',
  opponent: '',
  side: '',
  outcome: '',
  ending: '',
  from: '',
  to: '',
  origin: '',
  rated: '',
  goldSetup: '',
  silverSetup: '',
  setupsAsPlaced: false,
  setupsEitherColor: false,
  position: '',
  positionSide: 'gold',
  positionMatch: 'exact',
  positionChoices: [],
  fromDb: '',
};

/** The backend's filter from the form. The side and outcome only count
 * with a player. */
export function toFilter(f: FilterForm): LibraryFilter {
  const text = (s: string) => s.trim() || null;
  const player = text(f.player);
  return {
    player,
    opponent: text(f.opponent),
    side: player && f.side ? f.side : null,
    outcome: player && f.outcome ? f.outcome : null,
    termination: f.ending || null,
    from: dayStart(f.from),
    to: dayStart(f.to, true),
    origin: f.origin || null,
    rated: f.rated === '' ? null : f.rated === 'rated',
    goldSetup: text(f.goldSetup ?? ''),
    silverSetup: text(f.silverSetup ?? ''),
    setupsAsPlaced: f.setupsAsPlaced ? true : null,
    setupsEitherColor: f.setupsEitherColor && f.goldSetup && !f.silverSetup ? true : null,
    position: f.position ? { short: f.position, sideToMove: f.positionSide ?? 'gold', moveNumber: 2 } : null,
    positionMatch: f.position ? (f.positionMatch ?? 'exact') : null,
    positionChoices: f.position && f.positionMatch === 'pieces' && f.positionChoices?.length ? f.positionChoices : null,
    exclude: null,
    fromDb: f.fromDb ? Number(f.fromDb) : null,
  };
}

/** A position search's choices in words: `d4 E/M/h`, `c3 empty/R`,
 * `e5 any piece`. */
export function choiceWords(choices: SquareChoice[]): string {
  const word = (l: string) => (l === '.' ? 'empty' : l === '?' ? 'any piece' : l);
  return choices
    .map((c) => `${'abcdefgh'[c.square % 8]}${Math.floor(c.square / 8) + 1} ${[...c.pieces].map(word).join('/')}`)
    .join(', ');
}

/** A source as the panel names it. */
export function sourceName(s: Pick<LibrarySourceView, 'own' | 'name'>): string {
  if (s.own) return 'This computer';
  if (s.name === 'base') return "arimaa.com's archive";
  return s.name.trim() || 'An imported file';
}

const count = (x: number, one: string, many: string) => `${x.toLocaleString()} ${x === 1 ? one : many}`;

/** An import's outcome in a sentence: "games.txt: 3 games added, 2 already
 * here (1 move and 2 comments added to them)." */
export function importWords(r: LibraryImportView): string {
  const parts: string[] = [];
  if (r.gamesAdded > 0) parts.push(`${count(r.gamesAdded, 'game', 'games')} added`);
  if (r.gamesFilled > 0) parts.push(`${count(r.gamesFilled, 'game', 'games')} filled in`);
  if (r.gamesKept > 0) {
    const joined = [
      r.movesAdded > 0 && count(r.movesAdded, 'move', 'moves'),
      r.annotationsAdded > 0 && count(r.annotationsAdded, 'comment', 'comments'),
    ].filter((x) => x);
    parts.push(
      `${count(r.gamesKept, 'game', 'games')} already here` +
        (joined.length ? ` (${joined.join(' and ')} added to them)` : ''),
    );
  }
  if (r.annotationConflicts > 0)
    parts.push(
      `${count(r.annotationConflicts, 'comment', 'comments')} you'd both changed kept beside yours, under the file's name`,
    );
  if (r.linesRemoved > 0) parts.push(`${count(r.linesRemoved, 'move', 'moves')} of earlier lines replaced`);
  if (r.evalsAdded > 0) parts.push(`${count(r.evalsAdded, 'eval', 'evals')} added`);
  if (r.evalsReplaced > 0) parts.push(`${count(r.evalsReplaced, 'eval', 'evals')} replaced by ones from more search`);
  return `${r.name}: ${parts.length ? parts.join(', ') : 'nothing new'}.`;
}

const KINDS: Record<string, PieceKind> = {
  R: 'rabbit',
  C: 'cat',
  D: 'dog',
  H: 'horse',
  M: 'camel',
  E: 'elephant',
};
const FILES = 'abcdefgh';

/** A setup key's or pattern's 16 squares, a1 … h1 then a2 … h2: a
 * letter (`RCDHME`), `.` (empty), `?` (any piece) or a set such as
 * `[CD]`. */
export function setupSquares(key: string): string[] {
  return key.match(/\[[^\]]*\]|./g)?.slice(0, 16) ?? [];
}

/** Whether a key is a pattern, with squares left open (`?` or a set). */
export const isSetupPattern = (key: string) => /[?[]/.test(key);

/** A setup key's pieces: 16 letters (`RCDHME`, `.` empty), a1 … h1 then
 * a2 … h2, seen from gold's side. `rank` is the square's rank for
 * `color` (silver's 1 and 2 are its 8 and 7), `back` whether it's the
 * home row. A pattern's open squares (`?`, a set) are left out:
 * `setupOpen` gives them. */
export function setupPieces(
  key: string,
  color: Color,
): { file: number; back: boolean; rank: number; kind: PieceKind }[] {
  const out = [];
  const squares = setupSquares(key);
  for (let i = 0; i < squares.length; i++) {
    const kind = KINDS[squares[i]];
    if (!kind) continue;
    const back = i < 8;
    const rank = color === 'gold' ? (back ? 1 : 2) : back ? 8 : 7;
    out.push({ file: i % 8, back, rank, kind });
  }
  return out;
}

/** A pattern's open squares (`?` or a set): any of several pieces. */
export function setupOpen(key: string): { file: number; back: boolean }[] {
  return setupSquares(key).flatMap((t, i) => (t === '?' || t.startsWith('[') ? [{ file: i % 8, back: i < 8 }] : []));
}

/** "elephant e2, camel d2, horses b2 g2, dogs c2 f2, cats d1 e1": the
 * pieces other than rabbits, strongest first. A pattern names its
 * rabbits too, and says when other squares are open. */
export function setupWords(key: string, color: Color): string {
  const pattern = isSetupPattern(key);
  const order: PieceKind[] = ['elephant', 'camel', 'horse', 'dog', 'cat', ...(pattern ? ['rabbit' as const] : [])];
  const pieces = setupPieces(key, color);
  const words = order
    .map((kind) => {
      const squares = pieces
        .filter((p) => p.kind === kind)
        .map((p) => `${FILES[p.file]}${p.rank}`)
        .sort();
      if (squares.length === 0) return null;
      return `${squares.length > 1 ? `${kind}s` : kind} ${squares.join(' ')}`;
    })
    .filter((s) => s);
  if (pattern && setupOpen(key).length > 0) words.push('other pieces anywhere else');
  return words.join(', ');
}

/** "55%", or "–" with no games. */
export function percent(n: number, of: number): string {
  return of > 0 ? `${Math.round((100 * n) / of)}%` : '–';
}
