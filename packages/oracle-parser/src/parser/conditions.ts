// Structured condition expression entry points, shared comparison helpers, and ConditionGrammar.
// Children: condition-state.ts (present/spell state conditions), happened.ts (what happened earlier).
// CR 603.4, 702.33d–g, 601.2i, 400.7d, 508.1/508.4/509.1, 608.2i, 700.4, 119:
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

import type { Amount, Comparison, Condition, CounterSpec, ObjectFilter, ObjectRef, PlayerRef, ZoneRef } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { parseDiceCondition } from "./dice.ts";
import { parseControlledSubset } from "./selection-constraints.ts";
import { parseCharacteristicRelationCondition } from "./characteristic-relations.ts";
import { parseCurrentPhaseCondition } from "./temporal.ts";
import { parsePutActionOutcome } from "./action-outcomes.ts";
import { parseEventOutcome } from "./event-outcomes.ts";
import { parseDesignationCondition } from "./condition-designations.ts";
import { parseLinkedCondition } from "./condition-links.ts";
import { parsePlayerCondition } from "./condition-players.ts";
import { parseComparativeCondition } from "./comparatives.ts";
import { parsePairedCondition } from "./soulbond.ts";
import { parseMostCommonColorCondition } from "./color-majority.ts";
import { parseAttributeComparison } from "./attribute-comparisons.ts";
import { parseGraveyardPosition } from "./graveyard-position.ts";
import { parseAggregateCondition, parseControllerState, parseGroupState, parseCountWithCounters, parseDeclaredAttackers, parseHandCount, parseHasKeyword, parseKicked, parseManaSpent, parseOwnedInExile, parsePersonalZoneCount, parsePlayerCounters, parseQualifiedCount, parseSingleTargetCondition, parseZoneSize, parseZoneState } from "./condition-state.ts";
import { parseSearchHistory } from "./condition-history.ts";
import { parseHappenedCondition } from "./happened.ts";

export interface ConditionGrammar {
  /** In an unless clause, bare present-tense actions describe optional
   * payments now (CR 118.12a), not a historical condition. */
  purpose?: "unless";
  /** Set for conditions of resolving instructions only: a "this way" outcome
   * test looks back at an earlier instruction of the same sequence. */
  outcomes?: true;
  /** The immediately enclosing trigger's event is a player's whole
   * declaration of attackers, which names no attacked player. */
  declaredAttackers?: true;
  parseAmount(c: Cursor): Amount | null;
  parseComparison(c: Cursor): Comparison | null;
  parseCount(c: Cursor): Amount | null;
  parseCounterSpec(c: Cursor): CounterSpec | null;
  parseFilter(c: Cursor): ObjectFilter | null;
  parseObjectRef(c: Cursor): ObjectRef | null;
  parsePlayerRef(c: Cursor): PlayerRef | null;
  parsePossessivePlayer?(c: Cursor): PlayerRef | null;
  parsePossessiveObject?(c: Cursor): ObjectRef | null;
  parseZoneRef(c: Cursor): ZoneRef | null;
  /** Existing atomic condition productions; must not recurse to this entry. */
  parseAtomic(c: Cursor): Condition | null;
}

export const one: Amount = { amount: "fixed", value: 1 };
export const zero: Amount = { amount: "fixed", value: 0 };
export const negated = (condition: Condition, negate: boolean): Condition => negate ? { condition: "not", of: condition } : condition;

export function parseComparison(c: Cursor, g: ConditionGrammar): Comparison | null {
  return c.attempt(c => {
    if (c.word("no") !== null) return { op: "eq", value: zero };
    const bound = c.words("at", "least") ? "ge" : c.words("at", "most") ? "le" : null;
    if (bound) {
      const value = g.parseAmount(c);
      return value && { op: bound, value };
    }
    if (c.words("more", "than")) {
      const value = g.parseAmount(c);
      return value && { op: "gt", value };
    }
    if (c.words("fewer", "than")) {
      const value = g.parseAmount(c);
      return value && { op: "lt", value };
    }
    return g.parseComparison(c);
  });
}

function parseAtom(c: Cursor, g: ConditionGrammar): Condition | null {
  const currentPhase = parseCurrentPhaseCondition(c);
  if (currentPhase) return currentPhase;
  // Fixed reference players reuse the ordinary count/life/hand conditions with
  // the other player's measurement as the compared value; quantified reference
  // players ("than each other player") need player-comparison below.
  const comparative = parseComparativeCondition(c, g);
  if (comparative) return comparative;
  const own = parseDesignationCondition(c, g) ?? parseLinkedCondition(c, g) ?? parsePlayerCondition(c, g);
  if (own) return own;
  const paired = parsePairedCondition(c, g) ?? parseMostCommonColorCondition(c, g);
  if (paired) return paired;
  const subset = parseControlledSubset(c, g);
  if (subset) return subset;
  const dice = parseDiceCondition(c, g);
  if (dice) return dice;
  const aggregate = parseAggregateCondition(c, g) ?? parsePlayerCounters(c, g);
  if (aggregate) return aggregate;
  return parseCountWithCounters(c, g) ?? (g.declaredAttackers ? parseDeclaredAttackers(c, g) : null) ?? parseSingleTargetCondition(c)
    ?? parsePutActionOutcome(c, g) ?? parseEventOutcome(c, g) ?? parseAttributeComparison(c, g) ?? parseGraveyardPosition(c, g) ?? parseCharacteristicRelationCondition(c, g) ?? parseSearchHistory(c, g) ?? parseZoneState(c, g) ?? parseControllerState(c, g) ?? parseKicked(c, g) ?? parseHandCount(c, g) ?? parsePersonalZoneCount(c, g) ?? parseOwnedInExile(c, g) ?? parseZoneSize(c, g) ?? parseGroupState(c, g) ?? parseQualifiedCount(c, g)
    ?? parseHasKeyword(c, g) ?? parseManaSpent(c, g) ?? parseHappenedCondition(c, g) ?? g.parseAtomic(c);
}

/** "You control no permanents and have no cards in hand": one player the text
 * identifies is the subject of both. "An opponent" would leave open whether
 * the same one is meant. */
function parseSharedSubject(c: Cursor, g: ConditionGrammar, start: number): Condition | null {
  if (!c.isWord("control", "controls", "have", "has")) return null;
  const subject = new Cursor(c.tokens.slice(start, c.pos));
  const who = g.parsePlayerRef(subject);
  if (!who || !["you", "that-player", "defending-player"].includes(who.player)) return null;
  const clause = new Cursor([...c.tokens.slice(start, start + subject.pos), ...c.tokens.slice(c.pos)]);
  const condition = parseAtom(clause, g);
  if (!condition) return null;
  c.pos += clause.pos - subject.pos;
  return condition;
}

/** Repeated complete clauses can form an unambiguous boolean expression.
 * Object-filter alternatives remain inside parseFilter. Mixed AND/OR clauses
 * without an explicit grouping syntax fail instead of inventing precedence. */
export function parseConditionExpression(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const start = c.pos;
    const first = parseAtom(c, g);
    if (!first) return null;
    const conditions = [first];
    let operator: "and" | "or" | undefined;
    for (;;) {
      const next = c.attempt((c): { join: "and" | "or"; condition: Condition } | null => {
        const join = c.word("and", "or");
        if (join !== "and" && join !== "or") return null;
        c.word("if");
        const condition = parseAtom(c, g) ?? parseSharedSubject(c, g, start);
        return condition && { join, condition };
      });
      if (!next) break;
      if (operator && operator !== next.join) return c.fail("unambiguous condition grouping");
      operator = next.join;
      conditions.push(next.condition);
    }
    return conditions.length === 1 ? first : { condition: operator === "and" ? "all-of" : "any-of", conditions };
  });
}
