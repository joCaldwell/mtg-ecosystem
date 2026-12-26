// Predicates about how many colors an object is, after "that's" / "is".
// CR 105.1–105.2: an object is zero or more of the five colors; one that is
// none of them is colorless.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Color, ObjectFilter } from "../ast.ts";
import { wordNumber } from "../vocab.ts";
import type { Cursor } from "./cursor.ts";

/** "one or more colors" is every object that isn't colorless; "all colors"
 * is every object that is each of the five colors. */
export function parseColorSetPredicate(c: Cursor): ObjectFilter | null {
  if (c.words("one", "or", "more", "colors")) return { colorless: false };
  if (c.words("all", "colors")) return { colors: ["white", "blue", "black", "red", "green"] };
  return c.attempt((c): ObjectFilter | null => {
    if (c.word("exactly") === null) return null;
    const count = c.number() ?? wordNumber(c.anyWord()?.value ?? "");
    return count && count > 0 && count < 5 && c.word("color", "colors") !== null ? { anyOf: ofExactly(count) } : null;
  });
}

const ALL: Color[] = ["white", "blue", "black", "red", "green"];
/** CR 105.2: every way to be that many colors and none of the others. */
const ofExactly = (count: number): ObjectFilter[] => Array.from({ length: 32 }, (_, set) => ALL.filter((_, color) => set >> color & 1))
  .filter(colors => colors.length === count).map(colors => ({ colors, nonColors: ALL.filter(color => !colors.includes(color)) }));
