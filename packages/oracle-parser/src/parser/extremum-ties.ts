// The printed tie rule after a definite extremum: "If two or more creatures
// are tied for least power, you choose one of them." The earlier "the
// creature with the least power" (or "the player with the lowest life
// total") names one object; with several tied, the named player picks one
// of them (CR 107.2, 608.2d). The sentence completes that description and
// is no separate instruction, so it folds into it.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Effect, ObjectFilter, PlayerRef, Sentence } from "../ast.ts";
import type { Cursor } from "./cursor.ts";

export interface TieRuleGrammar {
  parseFilter(c: Cursor): ObjectFilter | null;
  parsePlayerRef(c: Cursor): PlayerRef | null;
  /** The restated instruction after ", and that player …". */
  parseSteps(c: Cursor): Effect[] | null;
}

type Definite = { ref: "extremum"; filter: ObjectFilter; tieChooser?: PlayerRef }
  | { player: "definite"; filter: { lifeTotal?: { value: unknown } }; tieChooser?: PlayerRef };

/** Every definite extremum without a tie rule, players or objects. */
function openDescriptions(node: unknown, players: boolean, found: Definite[] = []): Definite[] {
  if (Array.isArray(node)) for (const item of node) openDescriptions(item, players, found);
  else if (node && typeof node === "object") {
    const record = node as Record<string, unknown>;
    if (!record.tieChooser && (players ? record.player === "definite" : record.ref === "extremum")) found.push(node as Definite);
    for (const value of Object.values(record)) openDescriptions(value, players, found);
  }
  return found;
}

function extremumOf(node: unknown): string | null {
  const text = JSON.stringify(node);
  const match = /"extremum":"(maximum|minimum)"/.exec(text);
  return match && match[1];
}

/** Fold "If two or more <objects|players> are tied for <extremum …>,
 * <player> choose(s) one [of them][, and that player <restated step>]."
 * into the one open definite extremum of the same direction. Returns false
 * when the sentence is not a tie rule; null when it is one without a single
 * matching description. */
export function foldExtremumTieRule(c: Cursor, sentences: Sentence[], g: TieRuleGrammar): boolean | null {
  const parsed = c.attempt(c => {
    if (!c.words("if", "two", "or", "more")) return null;
    const players = c.word("players") !== null;
    if (!players && !g.parseFilter(c)) return null;
    if (!c.words("are", "tied", "for")) return null;
    c.word("the");
    const adjective = c.word("greatest", "least", "highest", "lowest", "most");
    if (!adjective) return null;
    c.words("mana", "value") || c.words("life", "total") || c.word("power", "toughness", "life");
    if (!c.punct(",")) return null;
    const chooser = g.parsePlayerRef(c);
    if (!chooser || c.word("choose", "chooses") === null || c.word("one") === null) return null;
    c.words("of", "them");
    const restated = c.attempt(c => c.punct(",") && c.words("and") ? g.parseSteps(c) : null);
    if (!c.punct(".") && !c.done()) return null;
    return { players, chooser, restated, extremum: adjective === "greatest" || adjective === "highest" || adjective === "most" ? "maximum" : "minimum" };
  });
  if (!parsed) return false;
  const open = openDescriptions(sentences, parsed.players).filter(found => extremumOf(found.filter) === parsed.extremum);
  if (open.length !== 1) return c.fail("one definite extremum before its tie rule");
  const [description] = open;
  // ", and that player gains control of this creature" restates the
  // instruction about the chosen player; it must be that same instruction.
  if (parsed.restated) {
    const step = sentences.flatMap(sentence => sentence.steps).find(step => openDescriptions(step, true).includes(description));
    const expected = JSON.stringify(step, (_, value) => value === description ? { player: "that-player" } : value);
    if (!step || parsed.restated.length !== 1 || JSON.stringify(parsed.restated[0]) !== expected)
      return c.fail("tie rule restating the instruction about the chosen player");
  }
  description.tieChooser = parsed.chooser;
  return true;
}
