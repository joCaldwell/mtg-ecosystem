// A token created with a printed name ('create "Smaug", a legendary …') may
// refer to itself by that name inside the abilities it is created with. CR
// 201.5: text that refers to the object it's on by name means just that
// object, which is what "this token" says; the creating card's own name (~)
// keeps its separate meaning (201.5a).
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import { lex, type Token } from "../lexer.ts";
import { CARD_TYPES, canonicalSubtypeName, singularize } from "../vocab.ts";
import type { Cursor } from "./cursor.ts";

const capital = (token: Token | undefined): boolean => token?.kind === "word" && /^\p{Lu}/u.test(token.raw);

const joins = (token: Token | undefined): boolean => token?.kind === "word" && !token.possessive && ["of", "the", "to"].includes(token.raw);

/** A name in a place where only a name can stand: the one a created token gets
 * (CR 111.4), or a further card after 'named "Mine Worker" and'. It is its
 * capitalized words with "of", "the" and "to" between them, as printed. One
 * that could as well be a card type or subtype is not known to be a name (CR
 * 201.5, 205.3m) unless a `token` is being named. */
export function parsePrintedName(c: Cursor, token = false): string | null {
  return c.attempt(c => {
    const literal = c.peek();
    if (literal?.kind === "card-name") { c.pos++; return literal.value; }
    const words: string[] = [];
    let kinds = true;
    for (;;) {
      let next = 0;
      while (words.length && joins(c.peek(next))) next++;
      if (!capital(c.peek(next))) break;
      for (; next >= 0; next--) {
        const word = c.next();
        if (word?.kind !== "word") return null;
        words.push(word.raw + (word.possessiveSuffix ?? ""));
        if (!canonicalSubtypeName(word.raw) && !CARD_TYPES.has(singularize(word.value))) kinds = false;
      }
    }
    return words.length && (token || !kinds) ? words.join(" ") : null;
  });
}

/** Every occurrence of the name (exact printed words; the last may be
 * possessive) becomes the words "this token". Names that are not plain words
 * are left alone, so their use keeps failing. */
export function ownNameAsThisToken(tokens: Token[], name: string): Token[] {
  let words: Token[];
  try { words = lex(name); } catch { return tokens; }
  if (!words.length || words.some(t => t.kind !== "word" || t.possessive)) return tokens;
  const out: Token[] = [];
  for (let i = 0; i < tokens.length;) {
    const match = words.every((w, k) => {
      const t = tokens[i + k];
      return t?.kind === "word" && w.kind === "word" && t.raw === w.raw && (k === words.length - 1 || !t.possessive);
    });
    if (!match) { out.push(tokens[i++]); continue; }
    const first = tokens[i], last = tokens[i + words.length - 1];
    const possessive = last.kind === "word" && last.possessive;
    out.push({ ...(first.provenance ? { provenance: first.provenance } : {}), kind: "word", value: "this", raw: "this", possessive: false });
    out.push({ ...(last.provenance ? { provenance: last.provenance } : {}), kind: "word", value: "token", raw: "token", possessive,
      ...(possessive && last.kind === "word" && last.possessiveSuffix ? { possessiveSuffix: last.possessiveSuffix } : {}) });
    i += words.length;
  }
  return out;
}
