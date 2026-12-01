// CR 207.2c–d: ability words and flavor words are italic labels in front of
// an ability, separated from it by a long dash. They "have no special rules
// meaning"; flavor words in particular are free text tailored to one ability
// ("Avalanche!", "Nitro-9", "In You, All Things Are Possible"), so the label
// is kept verbatim and never interpreted.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
import type { Sentence } from "../ast.ts";
import { markedLineSpan, type Token } from "../lexer.ts";
import { Cursor } from "./cursor.ts";
import { isKeywordName } from "./keywords.ts";

/** Labels that define an ability's rules (see tryAbilityWord), never cosmetic. */
const MECHANICAL_LABELS = new Set(["visit", "max speed", "boast", "exhaust", "power-up", "forecast"]);
/** A label is short; a longer run before a dash is rules text. */
const MAX_LABEL_TOKENS = 8;

export interface FlavorLabel { label: string; rest: Token[] }

export function isFlavorMark(token: Token | undefined): token is Token & { kind: "punct"; value: "!" | "?" } {
  return token?.kind === "punct" && (token.value === "!" || token.value === "?");
}

/** The literal suffix is one mark or three adjacent dots followed by a mark.
 * A separated dot belongs to a sentence and cannot become label punctuation. */
export function flavorMarkStart(tokens: readonly Token[]): number | null {
  const end = tokens.length - 1;
  const mark = tokens[end];
  if (!isFlavorMark(mark)) return null;
  const span = markedLineSpan(mark);
  if (mark.value === "?" && !span) return null;
  let start = end;
  while (start > 0) {
    const previous = tokens[start - 1];
    if (previous.kind !== "punct" || previous.value !== ".") break;
    start--;
  }
  if (start === 0 || tokens[start - 1].kind === "punct" || tokens.slice(0, start).some(isFlavorMark)) return null;
  if (start === end) return start;
  if (!span || end - start !== 3) return null;
  for (let index = start; index <= end; index++) {
    const before = markedLineSpan(tokens[index - 1]);
    const current = markedLineSpan(tokens[index]);
    if (!before || !current || before.line !== span.line || current.line !== span.line || before.end !== current.start)
      return null;
  }
  return start;
}

export function checkedFlavorLabel(tokens: Token[], label: string, markStart: number | null,
  parseBody: (c: Cursor) => Sentence[] | null): string | null {
  const name = label.toLowerCase();
  if (MECHANICAL_LABELS.has(name) || isKeywordName(name)) return null;
  // CR 701.55a: "[A player] faces a villainous choice — …" is an instruction.
  if (name.endsWith("faces a villainous choice") || name.endsWith("face a villainous choice")) return null;
  if (markStart === null) return label;

  // Try the unmarked prefix in isolation. Copies keep speculative effects
  // parsing out of the printed capture for the actual ability.
  const prefix = new Cursor(tokens.slice(0, markStart).map(token => ({ ...token })));
  if (parseBody(prefix)?.length && prefix.done()) return null;

  const first = markedLineSpan(tokens[0]);
  const lastToken = tokens.at(-1);
  const last = lastToken && markedLineSpan(lastToken);
  if (first && last && first.line === last.line) return first.line.slice(first.start, last.end);
  return lastToken && isFlavorMark(lastToken) && lastToken.value === "!" ? `${label}!` : null;
}

/** Splits "<label> — <ability>". The label is words, numbers and the
 * punctuation printed inside flavor words (an exclamation mark, commas, a
 * hyphen); it holds at least one word, so a dice-table range ("1—9 | …") is
 * never one, and it does not end in a word's numeric parameter. Sentence
 * punctuation, symbols, quotes and self-references end the search: those are
 * rules text, not a label. */
export function splitFlavorLabel(tokens: Token[], parseBody: (c: Cursor) => Sentence[] | null): FlavorLabel | null {
  const dash = tokens.findIndex(token => token.kind === "punct" && token.value === "—");
  if (dash < 1 || dash > MAX_LABEL_TOKENS || dash === tokens.length - 1) return null;
  const prefix = tokens.slice(0, dash);
  const marked = isFlavorMark(prefix.at(-1));
  const markStart = flavorMarkStart(prefix);
  if (marked && markStart === null) return null;
  let label = "";
  let words = 0;
  let periods = 0;
  // "<words> N —" is the shape of a parameterized rule ("Descend 5", "Stage
  // 2"), not of a label; a number inside a label is followed by more words.
  let trailingParameter = false;
  const end = markStart ?? dash;
  for (let i = 0; i < end; i++) {
    const token = prefix[i];
    const previous = prefix[i - 1];
    if (token.kind === "word") {
      const text = token.possessive ? `${token.raw}${token.possessiveSuffix ?? "'s"}` : token.raw;
      label += previous && !(previous.kind === "punct" && previous.value === "-") ? ` ${text}` : text;
      words++;
      trailingParameter = false;
    } else if (token.kind === "number") {
      // "10,000 Needles", "Nitro-9": digits printed against the punctuation.
      const joined = previous?.kind === "punct" && (previous.value === "-" || (previous.value === "," && prefix[i - 2]?.kind === "number"));
      label += previous && !joined ? ` ${token.raw}` : token.raw;
      if (previous?.kind === "word") trailingParameter = true;
    } else if (token.kind === "punct" && token.value === ".") {
      // CR 207.2d: keep dotted emphatic labels such as INITIAL. WORD. WORD!.
      // Never cross a period after a multiword sentence or a mixed-case word.
      const next = prefix[i + 1];
      const earlier = prefix[i - 2];
      if (previous?.kind !== "word" || previous.possessive || !/^[A-Z]+$/.test(previous.raw)
        || next?.kind !== "word" || next.possessive || !/^[A-Z]+$/.test(next.raw)
        || i > 1 && (earlier?.kind !== "punct" || earlier.value !== ".")) return null;
      periods++;
      label += ".";
    } else if (token.kind === "punct" && (token.value === "!" || token.value === "," || token.value === "-")) {
      if (!previous || previous.kind === "punct") return null;
      label += token.value;
    } else return null;
  }
  const mark = prefix.at(-1);
  if (!words || trailingParameter) return null;
  if (periods && (periods < 2 || prefix[0].kind !== "word" || !/^[A-Z]$/.test(prefix[0].raw)
    || !isFlavorMark(mark) || mark.value !== "!")) return null;
  const checked = checkedFlavorLabel(prefix, label, markStart, parseBody);
  return checked === null ? null : { label: checked, rest: tokens.slice(dash + 1) };
}
