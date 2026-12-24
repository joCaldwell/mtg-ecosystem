/** The ways a card name is typed: without accents or apostrophes, other marks
 * as spaces, and hyphenated words also as one ("spider man", "spiderman"). */
export function typedNames(name: string): string[] {
  const plain = name.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase()
    .replace(/æ/g, "ae").replace(/['’‘`.]/g, "").replace(/&/g, " and ");
  const words = (text: string) => text.replace(/[^\p{L}\p{N}]+/gu, " ").trim();
  return [...new Set([words(plain), words(plain.replace(/[-‐‑]/g, ""))])].filter(Boolean);
}

/** Whether a name holds the typed text, however its punctuation is typed. */
export function nameIncludes(name: string, text: string): boolean {
  const typed = typedNames(text);
  if (!typed.length) return name.toLowerCase().includes(text.trim().toLowerCase());
  const names = typedNames(name);
  return typed.some(part => names.some(own => own.includes(part)));
}

/** A name's spellings as `cards.search_name` keeps them: `|spider man|spiderman|`. */
export const searchName = (name: string) => `|${typedNames(name).join("|")}|`;
