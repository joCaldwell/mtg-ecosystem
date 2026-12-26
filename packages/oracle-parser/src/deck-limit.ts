// CR 100.2a, 113.6n. https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { StaticEffect } from "./ast.ts";
import { lex, LexError } from "./lexer.ts";
import { Cursor } from "./parser/cursor.ts";
import { wordNumber } from "./vocab.ts";

type Limit = Extract<StaticEffect, { static: "deck-copy-limit" }>;

/** CR 100.2a / 113.6n: a named exception to the four-copy limit. */
export function parseDeckCopyLimit(c: Cursor): Limit | null {
  return c.attempt((c): Limit | null => {
    if (!c.words("a", "deck", "can", "have")) return null;
    let maximum: number | undefined;
    if (!c.words("any", "number", "of")) {
      if (!c.words("up", "to")) return null;
      const token = c.next();
      const value = token?.kind === "number" ? token.value : token?.kind === "word" && !token.possessive ? wordNumber(token.value) : undefined;
      if (value === undefined || !Number.isSafeInteger(value) || value < 1 || value > 0xffff_ffff) return null;
      maximum = value;
    }
    if (!c.words("cards", "named")) return null;
    const name = c.next();
    if (name?.kind !== "card-name") return null;
    c.punct(".");
    if (!c.done()) return null;
    return { static: "deck-copy-limit", name: { name: "literal", value: name.value }, ...(maximum === undefined ? {} : { maximum }), during: "deck-construction" };
  });
}

/** Protect the exact English name in the final name slot, as normalization does in the archive. */
export function printedCopyLimit(name: string, text: string): number | undefined {
  let found: number | undefined;
  for (const line of text.split("\n")) {
    const sentence = line.endsWith(".") ? line.slice(0, -1) : line;
    if (!sentence.endsWith(` named ${name}`)) continue;
    try {
      const tokens = lex(sentence.slice(0, -name.length) + JSON.stringify(name));
      const rule = parseDeckCopyLimit(new Cursor(tokens));
      if (!rule || rule.name.value !== name) continue;
      if (found !== undefined) return undefined;
      found = rule.maximum ?? Infinity;
    } catch (error) {
      if (!(error instanceof LexError)) throw error;
    }
  }
  return found;
}
