import type { PlayLogLine } from './PlayLog.tsx';

/** A running total closing a line ("Gained 1 life (52)"): repeats that only move it read as one line. */
const TOTAL = / \(-?\d+\)$/u;
/** A line's words, cards and seats, its closing total dropped. */
const same = (line: PlayLogLine) => JSON.stringify(line.parts.map((part, i) => typeof part === 'string'
  ? (i === line.parts.length - 1 ? part.replace(TOTAL, '') : part) : 'word' in part ? [part.seat, part.word] : part.key));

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
  const count = ` ×${group.length}`;
  const parts = typeof tail === 'string' ? [...first.parts.slice(0, -1), tail.replace(TOTAL, '') + count + total] : [...first.parts, count];
  const lit = (k: 'cards' | 'seats') => [...new Set(group.flatMap((line) => line.lights?.[k] ?? []))];
  return { ...first, parts, ...(group.some((line) => line.lights) ? { lights: { cards: lit('cards'), seats: lit('seats') } } : {}) };
}
