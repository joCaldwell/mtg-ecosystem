import type { PlayLogCard, PlayLogLine, PlayLogPart } from './PlayLog.tsx';

/** A running total closing a line ("Gained 1 life (52)"): repeats that only move it read as one line. */
const TOTAL = / \(-?\d+\)$/u;
/** A card's copies closing a line ("Created Treasure Token ×2"). */
const COPIES = /^ ×(\d+)$/u;
/** What a line came to counts something ("6 damage to Seat 2", "drew a card"): folded, that is one line's amount, not the run's. */
const COUNTS = /\d|\ban? /u;
export const isLogCard = (part: PlayLogPart | undefined): part is PlayLogCard => typeof part === 'object' && 'name' in part;
const said = (parts: readonly PlayLogPart[]): unknown[] => parts.map((part, i) => {
  if (typeof part === 'string') return i === parts.length - 1 ? part.replace(TOTAL, '') : part;
  return 'word' in part ? [part.seat, part.word] : 'more' in part ? said(part.more) : [part.key, part.name];
});
/** A line's words, cards and seats, what its amount lands on and what it came to, its closing total dropped. */
const same = (line: PlayLogLine) => JSON.stringify([line.on ?? null, line.digest ?? null, !line.details, said(line.parts)]);

/** One player's run with each stretch of one line, or of one pair of lines,
 * said once with a count, in order: "Verdant Sun's Avatar triggered ×20", then
 * "Gained 1 life ×20 (71)" and "Verdant Sun's Avatar resolved ×20". Any other
 * line between ends the stretch; the newest total stays. Lines that came to the same
 * fold with their details, each said once with its count. */
export function foldLines(lines: readonly PlayLogLine[]): readonly PlayLogLine[] {
  const keys = lines.map(same), out: PlayLogLine[] = [];
  for (let i = 0; i < lines.length;) {
    let size = 1, times = 1;
    for (const k of [1, 2]) {
      const again = (r: number) => i + (r + 1) * k <= lines.length && keys.slice(i + r * k, i + (r + 1) * k).every((key, j) => key === keys[i + j]);
      let r = 1;
      while (again(r)) r++;
      if (r > 1) { size = k; times = r; break; }
    }
    for (let j = 0; j < size; j++) {
      const group = Array.from({ length: times }, (_, r) => lines[i + r * size + j]!);
      out.push(times > 1 ? counted(group) : group[0]!);
    }
    i += size * times;
  }
  return out;
}

function counted(group: readonly PlayLogLine[]): PlayLogLine {
  const first = group[0]!, end = group.at(-1)!.parts.at(-1), tail = first.parts.at(-1);
  const total = typeof end === 'string' ? TOTAL.exec(end)?.[0] ?? '' : '';
  // One card's copies new to each line add up ("Created Treasure Token ×2" five times reads ×10). Otherwise,
  // where " ×N" would read as more copies, a bigger amount or more seats ("Bears ×2 got 1 +1/+1
  // counter each"), the line's own count is bracketed: "(×3)".
  const copies = typeof tail === 'string' ? COPIES.exec(tail) : null, n = group.length;
  const own = first.on || isLogCard(tail) || first.parts.some((p) => typeof p === 'string' && COPIES.test(p));
  const times = own ? ` (×${n})` : ` ×${n}`;
  const sole = first.parts.filter(isLogCard).length === 1;
  const parts = copies && first.adds && sole ? [...first.parts.slice(0, -1), ` ×${Number(copies[1]) * n}`]
    : typeof tail === 'string' ? [...first.parts.slice(0, -1), `${tail.replace(TOTAL, '')}${times}${total}`] : [...first.parts, times];
  const lit = (k: 'cards' | 'seats') => [...new Set(group.flatMap((line) => line.lights?.[k] ?? []))];
  return { ...first, parts, ...(first.digest && COUNTS.test(first.digest) ? { digest: `each time ${first.digest}` } : {}), ...(first.details ? { details: tallied(group.flatMap((line) => line.details ?? [])) } : {}), ...(group.some((line) => line.lights) ? { lights: { cards: lit('cards'), seats: lit('seats') } } : {}) };
}
/** Lines that say the same, wherever they stand, once with a count at the first's place. */
function tallied(lines: readonly PlayLogLine[]): PlayLogLine[] {
  const groups = new Map<string, PlayLogLine[]>();
  for (const line of lines) groups.set(same(line), [...groups.get(same(line)) ?? [], line]);
  return [...groups.values()].map((group) => (group.length > 1 ? counted(group) : group[0]!));
}
