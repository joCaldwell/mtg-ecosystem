// Structured condition expression entry points, shared comparison helpers, and ConditionGrammar.
// Children: condition-state.ts (present/spell state conditions), condition-history.ts (turn/game history conditions).
// CR 603.4, 702.33d–g, 601.2i, 400.7d, 508.1/508.4/509.1, 608.2i, 700.4, 119:
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

import type { Amount, Comparison, Condition, CounterSpec, ObjectFilter, ObjectRef, PlayerRef, ZoneRef } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import type { Token } from "../lexer.ts";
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
import { parseEventCondition } from "./condition-events.ts";
import { parsePairedCondition } from "./soulbond.ts";
import { parseMostCommonColorCondition } from "./color-majority.ts";
import { parseCastOrdinal } from "./cast-ordinals.ts";
import { parseFirstEvent } from "./event-firsts.ts";
import { parseAttributeComparison } from "./attribute-comparisons.ts";
import { parseGraveyardPosition } from "./graveyard-position.ts";
import { parseAggregateCondition, parseControllerState, parseCopularZoneCount, parseCountWithCounters, parseDeclaredAttackers, parseHandCount, parseHasKeyword, parseKicked, parseManaSpent, parseOwnedInExile, parsePersonalZoneCount, parsePlayerCounters, parseQualifiedCount, parseSingleTargetCondition, parseZoneSize, parseZoneState } from "./condition-state.ts";
import { parseCastHistory, parseCastObjectHistory, parseCastPair, parseCombatHistory, parseCoordinatedEntryHistory, parseDamageHistory, parseDescended, parseEnergyHistory, parseLifeHistory, parseNoAttackers, parseSearchHistory, parseZoneHistory } from "./condition-history.ts";

export { parseCandidateZoneHistory } from "./condition-history.ts";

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
  const own = parseDesignationCondition(c, g) ?? parseLinkedCondition(c, g) ?? parsePlayerCondition(c, g)
    ?? parseDescended(c) ?? parseNoAttackers(c) ?? parseEventCondition(c, g) ?? parseCastOrdinal(c, g) ?? parseFirstEvent(c, g);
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
    ?? parseCoordinatedEntryHistory(c, g) ?? parsePutActionOutcome(c, g) ?? parseEventOutcome(c, g) ?? parseAttributeComparison(c, g) ?? parseGraveyardPosition(c, g) ?? parseCharacteristicRelationCondition(c, g) ?? parseSearchHistory(c, g) ?? parseZoneState(c, g) ?? parseControllerState(c, g) ?? parseKicked(c, g) ?? parseHandCount(c, g) ?? parsePersonalZoneCount(c, g) ?? parseOwnedInExile(c, g) ?? parseZoneSize(c, g) ?? parseCopularZoneCount(c, g) ?? parseQualifiedCount(c, g)
    ?? parseHasKeyword(c, g) ?? parseManaSpent(c, g) ?? parseDamageHistory(c, g)
    ?? parseCombatHistory(c, g) ?? parseCastObjectHistory(c, g) ?? parseZoneHistory(c, g)
    ?? parseLifeHistory(c, g) ?? parseEnergyHistory(c, g) ?? parseCastPair(c, g) ?? parseCastHistory(c, g) ?? g.parseAtomic(c);
}

/** Repeated complete clauses can form an unambiguous boolean expression.
 * Object-filter alternatives remain inside parseFilter. Mixed AND/OR clauses
 * without an explicit grouping syntax fail instead of inventing precedence. */
/** "You've cast a spell from a graveyard or activated an ability of a card
 * in a graveyard this turn": two history predicates of one printed subject,
 * the subject stated before the first and the period after the last. Each
 * alternative is read as a complete clause with that subject and period. */
function parseSharedHistoryAlternatives(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const start = c.pos;
    const subject = c.tokens[start];
    if (subject?.kind !== "word" || subject.value !== "you've") return null;
    const isWord = (index: number, ...values: string[]) => {
      const token = c.tokens[index];
      return token?.kind === "word" && !token.possessive && values.includes(token.value);
    };
    let or = -1;
    for (let i = start + 1; i < c.tokens.length && !(c.tokens[i].kind === "punct"); i++)
      if (isWord(i, "or") && isWord(i + 1, "cast", "activated")) { or = i; break; }
    if (or < 0) return null;
    let period = -1;
    for (let i = or + 2; i + 1 < c.tokens.length && c.tokens[i].kind !== "punct"; i++)
      if (isWord(i, "this") && isWord(i + 1, "turn")) period = i;
    if (period < 0 || (c.tokens[period + 2] && c.tokens[period + 2].kind !== "punct")) return null;
    const clause = (tokens: Token[]): Condition | null => {
      const sub = new Cursor(tokens);
      const parsed = parseAtom(sub, g);
      return parsed && sub.done() ? parsed : null;
    };
    const periodTokens = c.tokens.slice(period, period + 2);
    const first = clause([...c.tokens.slice(start, or), ...periodTokens]);
    const second = first && clause([subject, ...c.tokens.slice(or + 1, period + 2)]);
    if (!first || !second || !("who" in first) || !("who" in second)) return null;
    // Each alternative proves only its own clause; the subject is the first
    // clause's occurrence and the shared period belongs to the disjunction.
    c.mark(first, start, or, "complete-production");
    c.mark(second, or + 1, period, "complete-production");
    (second as { who: PlayerRef }).who = c.alias(first.who as PlayerRef);
    c.pos = period + 2;
    const either: Condition = { condition: "any-of", conditions: [first, second] };
    return c.hull(either, start, c.pos);
  });
}

export function parseConditionExpression(c: Cursor, g: ConditionGrammar): Condition | null {
  const shared = parseSharedHistoryAlternatives(c, g);
  if (shared) return shared;
  return c.attempt(c => {
    const first = parseAtom(c, g);
    if (!first) return null;
    const conditions = [first];
    let operator: "and" | "or" | undefined;
    for (;;) {
      const next = c.attempt((c): { join: "and" | "or"; condition: Condition } | null => {
        const join = c.word("and", "or");
        if (join !== "and" && join !== "or") return null;
        c.word("if");
        const condition = parseAtom(c, g);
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
