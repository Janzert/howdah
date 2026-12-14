// Meta lines ("Gold won by goal · 33 moves · 2m/2m · rated"): their parts,
// with time controls kept apart so `MetaLine` can explain each field.

/** A part of a meta line: plain text, or a time control (with a label
 * in front, such as "Gold"). */
export type MetaPart = string | { tc: string; label?: string };

/** The parts given, without the empty ones. */
export function metaParts(parts: (MetaPart | null | undefined | false)[]): MetaPart[] {
  return parts.filter((p): p is MetaPart => !!p && (typeof p === 'string' || !!p.tc));
}

/** A time control part, or nothing for none. */
export const tcPart = (tc: string | null | undefined, label?: string): MetaPart | null =>
  tc ? (label ? { tc, label } : { tc }) : null;

/** The line as plain text. */
export function metaText(parts: MetaPart[]): string {
  return parts.map((p) => (typeof p === 'string' ? p : p.label ? `${p.label} ${p.tc}` : p.tc)).join(' · ');
}
