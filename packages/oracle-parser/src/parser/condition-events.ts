// Conditions about one particular earlier event of an identified object:
// how it entered the battlefield, what an instruction did "this way".
// CR 400.7, 603.4, 603.6a, 608.2c/h:
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Comparison, Condition, ObjectRef, PlayerHistoryAction, PlayerRef } from "../ast.ts";
import type { ConditionGrammar } from "./conditions.ts";
import { Cursor } from "./cursor.ts";

/** An already identified single object; a fresh "a creature" would be a
 * count of entries over some period instead. */
function parseIdentifiedObject(c: Cursor, g: ConditionGrammar): ObjectRef | null {
  return c.attempt(c => {
    const what = g.parseObjectRef(c);
    if (!what || !["self", "this", "it", "that"].includes(what.ref)) return null;
    return what.ref === "that" && what.plural ? null : what;
  });
}

/** "It entered from your graveyard": no period is printed because the
 * question is about the entry that made the object what it is. */
function parseEnteredFrom(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const what = parseIdentifiedObject(c, g);
    if (!what || !c.words("entered", "from")) return null;
    const from = g.parseZoneRef(c);
    if (!from || from.position || from.zone === "battlefield" ||
        (["hand", "library", "graveyard"].includes(from.zone) && from.owner === undefined)) return null;
    // "Entered from X this turn" is a dated history, a different question.
    if (c.isWord("this", "last", "under", "since", "during")) return null;
    return { condition: "entered-from", what, from };
  });
}

type CountersPut = Extract<PlayerHistoryAction, { action: "put-counters" }>;

/** "A [kind] counter" / "one or more [kind] counters". Only that much is
 * read: a larger number would not say whether it is counted on one recipient
 * or across all of them. */
function parseCountersPutQuantity(c: Cursor, g: ConditionGrammar): { counter: CountersPut["counter"]; comparison: Comparison } | null {
  if (c.word("a", "an") === null && !c.words("one", "or", "more")) return null;
  const comparison: Comparison = { op: "ge", value: { amount: "fixed", value: 1 } };
  const counter = c.isWord("counter", "counters") ? "any" as const : g.parseCounterSpec(c);
  return counter && c.word("counter", "counters") !== null ? { counter, comparison } : null;
}

/** "on a creature this turn", "on ~ last turn". */
function parseCountersPutRecipient(c: Cursor, g: ConditionGrammar): { on: CountersPut["on"]; during: "this-turn" | "last-turn" } | null {
  if (c.word("on") === null) return null;
  let on: CountersPut["on"];
  const what = g.parseObjectRef(c);
  if (!what) return null;
  if (what.ref === "self" || what.ref === "this" || what.ref === "it" || (what.ref === "that" && !what.plural)) on = { match: "object", what };
  else if (what.ref === "filter" && what.count.amount === "fixed" && what.count.value === 1 && !what.upTo && !what.random && !what.groupConstraints)
    on = { match: "filter", filter: what.filter };
  else return null;
  const during = c.words("this", "turn") ? "this-turn" as const : c.words("last", "turn") ? "last-turn" as const : null;
  return during && { on, during };
}

/** "You put a counter on a creature this turn" (CR 122.6). */
function parseCountersPut(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    let who: PlayerRef | null;
    let negate = false;
    if (c.word("you've") !== null) who = { player: "you" };
    else {
      who = g.parsePlayerRef(c);
      if (!who) return null;
      if (c.word("haven't", "hasn't", "didn't") !== null) negate = true;
      else c.word("have", "has");
    }
    if (c.word("put") === null) return null;
    const put = parseCountersPutQuantity(c, g);
    const at = put && parseCountersPutRecipient(c, g);
    if (!put || !at) return null;
    const history: Condition = { condition: "player-action-history", who, action: { action: "put-counters", counter: put.counter, on: at.on }, comparison: put.comparison, during: at.during };
    return negate ? { condition: "not", of: history } : history;
  });
}

/** "A counter was put on ~ this turn" (CR 122.6): the passive names no
 * player, so whoever put it. */
function parseCountersWerePut(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const put = parseCountersPutQuantity(c, g);
    const verb = c.pos;
    if (!put || c.word("was", "were") === null || c.word("put") === null) return null;
    const who = c.mark({ player: "a-player" as const }, verb);
    const at = parseCountersPutRecipient(c, g);
    return at && { condition: "player-action-history", who, action: { action: "put-counters", counter: put.counter, on: at.on }, comparison: put.comparison, during: at.during };
  });
}

export function parseEventCondition(c: Cursor, g: ConditionGrammar): Condition | null {
  return parseEnteredFrom(c, g) ?? parseCountersPut(c, g) ?? parseCountersWerePut(c, g);
}
