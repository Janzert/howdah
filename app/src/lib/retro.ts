// What the panel for learning from mistakes says about where things stand.
import type { Color } from './bindings/Color';
import type { RetroMove } from './bindings/RetroMove';
import type { RetroView } from './bindings/RetroView';

const NAMES: Record<Color, string> = { gold: 'Gold', silver: 'Silver' };
const OTHER: Record<Color, Color> = { gold: 'silver', silver: 'gold' };

const move = (m: RetroMove | null) => (m ? `${m.label} ${m.notation}` : 'The move');

/** Which mistake this is, of how many (`2 / 5`); empty with none. */
export function retroCount(r: RetroView): string {
  if (!r.total) return '';
  return `${Math.min(r.done + (r.solving ? 1 : 0), r.total)} / ${r.total}`;
}

/** The user has gone elsewhere while there's a move to find. */
export function retroAway(r: RetroView): boolean {
  return r.solving && r.status !== 'checking' && !r.atPosition;
}

/** Where things stand, and what to do about it. */
export function retroText(r: RetroView): { head: string; body: string } {
  const side = NAMES[r.side];
  if (retroAway(r)) return { head: 'You browsed away', body: '' };
  switch (r.status) {
    case 'find':
      return { head: `${move(r.played)} was played`, body: `Find a better move for ${side}.` };
    case 'checking':
      return { head: 'Checking your move…', body: '' };
    case 'wrong': {
      const again = `Try another move for ${side}.`;
      if (!r.unchecked) return { head: 'You can do better', body: `Not ${move(r.lastTry)}. ${again}` };
      const why = r.engine ? `${r.engine} gave no eval for it` : 'there’s no engine to check it with';
      return { head: 'Not the engine’s choice', body: `${move(r.lastTry)} may be good, but ${why}. ${again}` };
    }
    case 'right':
      return { head: 'Good move!', body: r.choice ? `The engine’s choice: ${r.choice.notation}` : '' };
    case 'shown':
      return { head: 'The engine’s choice', body: r.choice?.notation ?? '' };
    case 'fine':
      return { head: 'Not a mistake after all', body: `On a closer look, ${move(r.played)} holds up.` };
    case 'done':
      if (r.done < r.total) return { head: 'More mistakes found', body: '' };
      if (r.running) return { head: 'Waiting for the analysis', body: 'It may still find more.' };
      if (!r.total) return { head: `No mistakes found for ${side}`, body: '' };
      return { head: `Done with ${side}’s mistakes`, body: '' };
  }
}

/** The button for the other side's mistakes. */
export function otherSideText(r: RetroView): string {
  return `Review ${NAMES[OTHER[r.side]]}’s mistakes`;
}
