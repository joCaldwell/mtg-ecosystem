// Conditions about players: one quantity compared between two players, what
// a player did earlier in a period, and the collective "your opponents".
// CR 608.2i (looking back), 700.13 (crimes), 305 (land plays), 121 (draws):
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Comparison, Condition, ObjectFilter, PlayerQuantity, PlayerRef } from "../ast.ts";
import type { ConditionGrammar } from "./conditions.ts";
import { Cursor } from "./cursor.ts";


/** The compared players supply the controller, and history asks about the
 * object as the action happened; neither may carry its own scope. */
function hasScope(filter: ObjectFilter): boolean {
  return !!(filter.zone || filter.control || filter.controlledBy || filter.own || filter.fromAmong || filter.relation)
    || !!filter.allOf?.some(hasScope) || !!filter.anyOf?.some(hasScope);
}

/** "more lands than": the counted kind ends at the comparison word. */
function parseBoundedFilter(c: Cursor, g: ConditionGrammar, end: string): ObjectFilter | null {
  return c.attempt(c => {
    let offset = 0;
    for (;; offset++) {
      const token = c.peek(offset);
      if (!token || token.kind === "punct") return null;
      if (token.kind === "word" && !token.possessive && token.value === end) break;
    }
    if (offset === 0) return null;
    const bounded = new Cursor(c.tokens.slice(c.pos, c.pos + offset));
    const filter = g.parseFilter(bounded);
    if (!filter || !bounded.done() || hasScope(filter)) return null;
    c.pos += offset + 1;
    return filter;
  });
}

/** Both operands stay explicit with their own quantifiers. "Each other
 * player" excludes the particular player being tested as the subject. */
function parsePlayerComparison(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const who = g.parsePlayerRef(c);
    if (!who) return null;
    let quantity: PlayerQuantity;
    let op: "gt" | "lt";
    if (c.word("control", "controls") !== null) {
      const word = c.word("more", "fewer");
      if (!word) return null;
      op = word === "more" ? "gt" : "lt";
      const of = parseBoundedFilter(c, g, "than");
      if (!of) return null;
      quantity = { quantity: "controlled-count", of };
    } else if (c.word("have", "has") !== null) {
      const word = c.word("more", "fewer", "less");
      if (!word) return null;
      op = word === "more" ? "gt" : "lt";
      if (word !== "less" && c.words("cards", "in", "hand")) quantity = { quantity: "cards-in-hand" };
      else if (word !== "fewer" && c.word("life") !== null) quantity = { quantity: "life-total" };
      else return null;
      if (c.word("than") === null) return null;
    } else return null;
    const than: PlayerRef | { player: "each-other-player" } | null = c.words("each", "other", "player")
      ? { player: "each-other-player" } : g.parsePlayerRef(c);
    return than && { condition: "player-comparison", who, quantity, op, than };
  });
}

/** "Your opponents control" counts their permanents together, exactly like
 * "permanents your opponents control"; it is not a test of each opponent. */
function parseOpponentsControl(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    if (!c.words("your", "opponents", "control")) return null;
    const explicit = c.isWord("no", "exactly");
    const comparison: Comparison | null = c.word("no") !== null
      ? { op: "eq", value: { amount: "fixed", value: 0 } } : g.parseComparison(c);
    if (!comparison || (comparison.op === "eq" && !explicit)) return null;
    const of = g.parseFilter(c);
    if (!of || hasScope(of)) return null;
    return { condition: "count", of: { ...of, control: "opponent" }, comparison };
  });
}

/** "You have two or more opponents" (CR 102.2–102.3) counts players. A bare
 * number does not say whether more opponents qualify. */
function parseOpponentCount(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const who = g.parsePlayerRef(c);
    if (!who || c.word("have", "has") === null) return null;
    const explicit = c.isWord("exactly");
    const comparison = g.parseComparison(c);
    if (!comparison || (comparison.op === "eq" && !explicit) || c.word("opponent", "opponents") === null) return null;
    return { condition: "compare", value: { amount: "opponent-count", who }, comparison };
  });
}

/** "If each opponent chose silence": what the preceding choice got. */
function parseChoseOption(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const who = g.parsePlayerRef(c);
    if (!who || !c.word("chose")) return null;
    const token = c.peek();
    if (token?.kind !== "word" || token.possessive || !/^[a-z]+$/.test(token.raw)) return null;
    c.pos++;
    return c.isPunct(",") ? { condition: "chose-option", who, option: token.value } : null;
  });
}

export function parsePlayerCondition(c: Cursor, g: ConditionGrammar): Condition | null {
  return parseChoseOption(c, g) ?? parsePlayerComparison(c, g) ?? parseOpponentsControl(c, g) ?? parseOpponentCount(c, g);
}
