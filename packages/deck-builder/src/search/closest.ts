import { typedNames } from "../card-names.ts";

/** The most names one misspelt search offers. */
const MOST = 20;
/** Words people add or leave out without noticing. */
const SMALL = new Set(["a", "an", "and", "of", "the", "to"]);

/** Slips allowed in a word of this length. */
const slips = (length: number) => length < 3 ? 0 : length < 6 ? 1 : length < 9 ? 2 : 3;

/** Slips (a letter missed, added, changed, or two swapped) between what was
 * typed and a word, or its beginning when that is closer; Infinity past `most`. */
function distance(typed: string, word: string, most: number): number {
  if (typed.length - word.length > most) return Infinity;
  // Each slip accounts for one missing letter at most, which rules out most words cheaply.
  let missing = 0;
  for (let i = 0; i < typed.length; i++) if (!word.includes(typed[i]!) && ++missing > most) return Infinity;
  let before: number[] = [], last = Array.from({ length: word.length + 1 }, (_, i) => i);
  for (let i = 1; i <= typed.length; i++) {
    const row = [i];
    let least = i;
    for (let j = 1; j <= word.length; j++) {
      const same = typed[i - 1] === word[j - 1];
      row[j] = Math.min(last[j]! + 1, row[j - 1]! + 1, last[j - 1]! + (same ? 0 : 1));
      if (i > 1 && j > 1 && typed[i - 1] === word[j - 2] && typed[i - 2] === word[j - 1]) row[j] = Math.min(row[j]!, before[j - 2]! + 1);
      least = Math.min(least, row[j]!);
    }
    if (least > most) return Infinity;
    before = last;
    last = row;
  }
  // An unfinished word is a slightly worse fit, and so is a wrong first letter.
  const whole = last[word.length]!, start = typed.length < 4 ? Infinity : Math.min(...last) + 0.25;
  const best = Math.min(whole, start);
  return best > most + 0.25 ? Infinity : best + (best >= 1 && typed[0] !== word[0] ? 0.5 : 0);
}

/** The oracle ids of the names closest to `text`, best first, among `rows` of
 * `oracle_id, search_name, legal`. Every word typed must be near a word of the
 * name in any order, or the whole text near the whole name without its spaces
 * ("counter spel"). Empty when nothing is near. */
export function closestNames(text: string, rows: Iterable<{ oracle_id: string; search_name: string; legal: number }>): string[] {
  const typed = typedNames(text)[0] ?? "", words = typed.split(" ").filter(Boolean), joined = typed.replaceAll(" ", "");
  if (joined.length < 3 || words.length > 12) return [];
  const known = words.map(() => new Map<string, number>());
  const near = (at: number, word: string) => {
    let found = known[at]!.get(word);
    if (found === undefined) known[at]!.set(word, found = distance(words[at]!, word, slips(words[at]!.length)));
    return found;
  };
  const found: Array<{ id: string; cost: number; legal: number; length: number; name: string }> = [];
  for (const { oracle_id, search_name, legal } of rows) {
    let cost = Infinity;
    for (const name of search_name.split("|")) {
      if (!name) continue;
      const own = name.split(" ");
      let sum = 0;
      for (let at = 0; at < words.length && sum < Infinity; at++) {
        let best = SMALL.has(words[at]!) ? 0.5 : Infinity;
        for (const word of own) best = Math.min(best, near(at, word));
        // Among equal fits, a name that begins with the first word typed leads.
        sum += at || near(0, own[0]!) === best ? best : best + 0.1;
      }
      if (sum === Infinity && joined.length > 5 && (words.length > 1 || own.length > 1)) sum = distance(joined, name.replaceAll(" ", ""), slips(joined.length)) + 0.25;
      cost = Math.min(cost, sum);
    }
    if (cost < Infinity) found.push({ id: oracle_id, cost, legal, length: search_name.length, name: search_name });
  }
  found.sort((a, b) => a.cost - b.cost || b.legal - a.legal || a.length - b.length || a.name.localeCompare(b.name));
  return found.filter(({ cost }) => cost <= found[0]!.cost + 1).slice(0, MOST).map(({ id }) => id);
}
