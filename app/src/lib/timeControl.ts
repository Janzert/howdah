// Time controls in words: each field of `M/R/P/L/G/T` for its tooltip,
// and the whole for the description under a time control's field.
// Reads the text as `howdah_arimaa::timecontrol` does (a test checks the
// same cases); this only describes, the backend still decides.

const UNITS = ['d', 'h', 'm', 's'] as const;
type Unit = (typeof UNITS)[number];
const UNIT_MS: Record<Unit, number> = { d: 86_400_000, h: 3_600_000, m: 60_000, s: 1_000 };
const UNIT_WORDS: Record<Unit, [string, string]> = {
  d: ['day', 'days'],
  h: ['hour', 'hours'],
  m: ['minute', 'minutes'],
  s: ['second', 'seconds'],
};

/** One time field in milliseconds, or null if it isn't one. Bare and
 * `:`-separated numbers start at `start` and step down a unit per
 * colon; after a unit, a bare number takes the next smaller one (`2m30`
 * is 2m30s). Numbers may have a decimal fraction. */
export function parseTime(field: string, start: Unit = 'm'): number | null {
  let implicit = UNITS.indexOf(start);
  let rest = field.startsWith(':') ? `0${field}` : field;
  let total = 0;
  while (rest) {
    const m = /^(\d+(?:\.\d+)?)(.?)/.exec(rest);
    if (!m) return null;
    const [whole, number, next] = m;
    let unit: Unit;
    if (next === '' || next === ':') {
      if (implicit >= UNITS.length) return null;
      unit = UNITS[implicit++];
    } else {
      if (!(UNITS as readonly string[]).includes(next)) return null;
      unit = next as Unit;
      implicit = UNITS.indexOf(unit) + 1;
    }
    const ms = Number(number) * UNIT_MS[unit];
    if (Math.abs(ms - Math.round(ms)) > 1e-6) return null; // times go to the millisecond
    total += Math.round(ms);
    rest = rest.slice(whole.length);
  }
  return total;
}

/** A time control's values, all times in milliseconds; 0 means none for
 * the reserve limit, game time limit, turn limit and turn time. */
export interface TimeControlParts {
  moveMs: number;
  reserveMs: number;
  percent: number;
  maxReserveMs: number;
  gameMs: number;
  turnLimit: number;
  maxTurnMs: number;
}

/** Reads `M/R/P/L/G/T`, or says what's wrong with it. `arimaaCom` for the
 * time control of an arimaa.com game, whose server adds nothing to the
 * reserve when there are only two fields; elsewhere a missing percent is
 * 100, as the match rules say. */
export function parseTimeControl(text: string, arimaaCom = false): { tc: TimeControlParts } | { error: string } {
  const fields = text.trim().split('/');
  if (fields.length < 2 || fields.length > 6) return { error: 'A time control has 2 to 6 fields' };
  const field = (i: number) => fields[i] || null;
  const time = (i: number, start: Unit = 'm') => {
    const f = field(i);
    return f == null ? 0 : parseTime(f, start);
  };
  const named = (i: number, name: string, ms: number | null) =>
    ms == null ? { error: `${name} "${fields[i]}" isn't a time` } : null;

  const moveMs = time(0);
  if (!field(1)) return { error: 'A time control needs a starting reserve' };
  const reserveMs = time(1);
  let percent = 100;
  if (field(2) == null) {
    if (arimaaCom && fields.length === 2) percent = 0;
  } else if (/^\d+$/.test(field(2)!)) {
    percent = Number(field(2));
  } else {
    return { error: `Percent "${fields[2]}" isn't a whole number` };
  }
  const maxReserveMs = time(3);
  let gameMs: number | null = 0;
  let turnLimit = 0;
  const g = field(4);
  if (g?.endsWith('t')) {
    if (!/^\d+t$/.test(g)) return { error: `Turn limit "${g}" isn't a number of turns` };
    turnLimit = Number(g.slice(0, -1));
  } else {
    gameMs = time(4, 'h');
  }
  const maxTurnMs = time(5);
  const problem =
    named(0, 'Move time', moveMs) ??
    named(1, 'Reserve', reserveMs) ??
    named(3, 'Reserve limit', maxReserveMs) ??
    named(4, 'Game limit', gameMs) ??
    named(5, 'Turn time', maxTurnMs);
  if (problem) return problem;
  return {
    tc: {
      moveMs: moveMs!,
      reserveMs: reserveMs!,
      percent,
      maxReserveMs: maxReserveMs!,
      gameMs: gameMs!,
      turnLimit,
      maxTurnMs: maxTurnMs!,
    },
  };
}

/** An arimaa.com game's time control with the percent its server took it
 * to have written in (`2m/5m` as `2m/5m/0`), so a new game with it plays
 * the same. */
export function arimaaComExplicit(text: string): string {
  const t = text.trim();
  return t.split('/').length === 2 ? `${t}/0` : t;
}

/** 150 000 as "2 minutes 30 seconds", 1 500 as "1.5 seconds". */
export function durationWords(ms: number): string {
  const parts: string[] = [];
  let rest = ms;
  for (const unit of UNITS) {
    const n = unit === 's' ? rest / 1000 : Math.floor(rest / UNIT_MS[unit]);
    if (n > 0) {
      const shown = unit === 's' ? String(Math.round(n * 1000) / 1000) : String(n);
      parts.push(`${shown} ${UNIT_WORDS[unit][n === 1 ? 0 : 1]}`);
    }
    if (unit !== 's') rest -= n * UNIT_MS[unit];
  }
  return parts.length ? parts.join(' ') : '0 seconds';
}

/** Each field's meaning, in order (`M`, `R`, `P`, `L`, `G`, `T`). */
export function fieldWords(tc: TimeControlParts): string[] {
  const d = durationWords;
  return [
    tc.moveMs ? `${d(tc.moveMs)} given for each move` : 'No time given for each move',
    tc.reserveMs ? `${d(tc.reserveMs)} of starting reserve` : 'No starting reserve',
    tc.percent === 100
      ? "All of a move's unused time is added to the reserve"
      : tc.percent === 0
        ? "A move's unused time isn't added to the reserve"
        : `${tc.percent}% of a move's unused time is added to the reserve`,
    tc.maxReserveMs ? `Unused time builds the reserve up to ${d(tc.maxReserveMs)} at most` : 'No limit on the reserve',
    tc.turnLimit
      ? `The game ends after ${tc.turnLimit} ${tc.turnLimit === 1 ? 'turn' : 'turns'} each`
      : tc.gameMs
        ? `The game ends after ${d(tc.gameMs)}`
        : 'No limit on the length of the game',
    tc.maxTurnMs ? `At most ${d(tc.maxTurnMs)} for any one turn` : 'No limit on the time for one turn',
  ];
}

/** The time control's text as it's written, a piece per field with its
 * meaning (`tip`), the slashes as pieces without one; null if it can't
 * be read. `arimaaCom` as for `parseTimeControl`. */
export function timeControlPieces(text: string, arimaaCom = false): { text: string; tip?: string }[] | null {
  const parsed = parseTimeControl(text, arimaaCom);
  if ('error' in parsed) return null;
  const words = fieldWords(parsed.tc);
  const pieces: { text: string; tip?: string }[] = [];
  text
    .trim()
    .split('/')
    .forEach((f, i) => {
      if (i > 0) pieces.push({ text: '/' });
      pieces.push({ text: f, tip: words[i] });
    });
  return pieces;
}

/** The whole time control in words, one line per field, for under its
 * field; an error says what's wrong. `0/0/0/0/0` is arimaa.com's postal
 * "No time limit". */
export function describeTimeControl(text: string): { lines: string[] } | { error: string } {
  const parsed = parseTimeControl(text);
  if ('error' in parsed) return parsed;
  const tc = parsed.tc;
  if (!tc.moveMs && !tc.reserveMs && !tc.gameMs && !tc.turnLimit && !tc.maxTurnMs) {
    return { lines: ['No time limit'] };
  }
  return { lines: fieldWords(tc) };
}
