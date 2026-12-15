import type { PlayLogLine } from './PlayLog.tsx';

/** A running total closing a line ("Gained 1 life (52)"): repeats that only move it read as one line. */
const TOTAL = / \(-?\d+\)$/u;
/** A card's copies closing a line ("Created Treasure Token ×2"). */
const COPIES = /^ ×(\d+)$/u;
/** A line's words, cards and seats, its closing total dropped; a card by its
 * printing and the face its preview shows (a token's power/toughness). */
const same = (line: PlayLogLine) => JSON.stringify(line.parts.map((part, i) => {
  if (typeof part === 'string') return i === line.parts.length - 1 ? part.replace(TOTAL, '') : part;
  if ('word' in part) return [part.seat, part.word];
  const face = part.preview?.()?.face;
  return [part.key, part.name, face?.stats ?? null, face?.typeLine ?? null];
}));

/** One player's run with each stretch of one line, or of one pair of lines,
 * said once with a count, in order: "Verdant Sun's Avatar triggered ×20", then
 * "Gained 1 life ×20 (71)" and "Verdant Sun's Avatar resolved ×20". Any other
 * line between ends the stretch; the newest total stays. */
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
  // After a card or its copies, " ×N" would read as its copies ("Bears ×2"), so the line's count is
  // bracketed; copies new to each line add up ("Created Treasure Token ×2" five times reads ×10).
  const copies = typeof tail === 'string' ? COPIES.exec(tail) : null;
  const parts = copies ? [...first.parts.slice(0, -1), first.adds ? ` ×${Number(copies[1]) * group.length}` : `${tail as string} (×${group.length})`]
    : typeof tail === 'string' ? [...first.parts.slice(0, -1), `${tail.replace(TOTAL, '')} ×${group.length}${total}`]
    : [...first.parts, typeof tail === 'object' && !('word' in tail) ? ` (×${group.length})` : ` ×${group.length}`];
  const lit = (k: 'cards' | 'seats') => [...new Set(group.flatMap((line) => line.lights?.[k] ?? []))];
  return { ...first, parts, ...(group.some((line) => line.lights) ? { lights: { cards: lit('cards'), seats: lit('seats') } } : {}) };
}
