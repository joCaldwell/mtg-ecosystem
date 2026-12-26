// Static subjects, multipliers, continuous modifier groups, and state-predicate/unless guards.

import type { Condition, ObjectRef, StaticModifier } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { parseAbilityRemoval, parseBasePt, parseCantAction, parseGainedAbilities, parsePtModifier } from "./effects.ts";
import { parseCombatEffect } from "./combat.ts";
import { parseAllCreatureTypes, parseLoseAllTypesAndAbilities } from "./type-grants.ts";
import { hasFreshProtectionChoice } from "./protection.ts";
import { parseCharacteristicModifiers, parseStaticBasePt } from "./characteristics.ts";
import { parseAbilityProhibition, parseCounterProhibition } from "./ability-grants.ts";
import { looksBackAtCombat } from "./happened.ts";
import { parseUnit } from "./units.ts";
import { parseCondition, parseDuration, parseCounted, parseObjectRef } from "./refs.ts";

export function parseStaticSubject(c: Cursor): ObjectRef | null {
  return c.attempt((c): ObjectRef | null => {
    const generic = c.isWord("a", "an");
    const what = parseObjectRef(c);
    // An indefinite subject states a rule for every matching object; it is
    // not a choice of one object (CR 611.3a). Explicit counts remain counts.
    if (generic && what?.ref === "filter" && what.count?.amount === "fixed" && what.count.value === 1)
      return { ref: "each", filter: what.filter };
    return what;
  });
}

type StaticModifierTerm =
  | { kind: "modifier"; modifier: StaticModifier; start: number }
  | { kind: "continue" }
  | { kind: "break" };

function parseSingleStaticModifier(c: Cursor, what: ObjectRef, allowFreshChoice: boolean, modifiers: StaticModifier[]): StaticModifierTerm | null {
  let start = c.pos;
  let modifier: StaticModifier;
  const characteristics = parseCharacteristicModifiers(c, what, parseGainedAbilities);
  const combat = c.attempt(c => {
    if (characteristics) return null;
    const effects = parseCombatEffect(c, what);
    const effect = effects?.[0];
    return effects?.length === 1 && effect?.effect === "combat-rule" && !effect.duration && JSON.stringify(effect.what) === JSON.stringify(what) ? effect : null;
  });
  if (characteristics) {
    if (!allowFreshChoice && characteristics.some(modifier => modifier.modifier === "abilities" && hasFreshProtectionChoice(modifier.abilities))) return null;
    modifiers.push(...characteristics.slice(0, -1));
    modifier = characteristics[characteristics.length - 1];
  } else if (combat) modifier = { modifier: "combat-rule", rule: combat.rule };
  else if (c.isWord("can't") && c.peek(1)?.kind === "word" && (c.peek(1) as { value: string }).value === "have") {
    const counter = parseCounterProhibition(c);
    const abilities = counter ? null : parseAbilityProhibition(c);
    if (!counter && !abilities) return null;
    modifier = counter ? { modifier: "cant-have-counters", counter } : { modifier: "cant-have-abilities", abilities: abilities! };
  } else if (c.words("is", "goaded") || c.words("are", "goaded")) modifier = { modifier: "goaded" };
  else if (c.word("can't") !== null) {
    const action = parseCantAction(c);
    if (!action) return null;
    modifier = { modifier: "cant", action };
  } else {
    // "also" only marks one more modification.
    c.word("also");
    const verb = c.word("get", "gets", "have", "has", "gain", "gains", "lose", "loses");
    if (!verb) return null;
    const allCreatureTypes = parseAllCreatureTypes(c, verb);
    const typesAndAbilities = allCreatureTypes ? null : parseLoseAllTypesAndAbilities(c, verb);
    if (typesAndAbilities) {
      // Both removals are one modifier pair; a trailing qualifier would
      // reach only the second, so none is accepted after it.
      modifiers.push({ modifier: "types", change: typesAndAbilities });
      modifiers.push({ modifier: "lose-abilities", removal: { removal: "all" } });
      const next = c.attempt((c) => {
        const comma = c.punct(",");
        const and = c.word("and") !== null;
        if (!comma && !and) return null;
        return c.isWord("is", "are", "get", "gets", "have", "has", "gain", "gains") ? true : null;
      });
      if (next) return { kind: "continue" };
      if (c.isWord("if", "for", "as", "until")) return null;
      return { kind: "break" };
    }
    if (verb.startsWith("get")) {
      // Modifiers are cumulative (CR 613.4c): "an additional +1/+1" is
      // another ordinary modification beside the earlier one.
      c.words("an", "additional");
      const pt = parsePtModifier(c);
      if (!pt) return null;
      modifier = { modifier: "pt", power: pt.power, toughness: pt.toughness };
    } else if (allCreatureTypes) {
      modifier = { modifier: "types", change: allCreatureTypes };
    } else if (verb === "lose" || verb === "loses") {
      const removal = parseAbilityRemoval(c);
      if (!removal) return null;
      modifier = { modifier: "lose-abilities", removal };
    } else {
      const pt = verb === "have" || verb === "has" ? parseStaticBasePt(c) ?? parseBasePt(c) ?? c.attempt(c => {
        // CR 613.4b: a single base stat setting leaves the other stat alone.
        if (c.word("base") === null) return null;
        const stat = c.word("power", "toughness");
        if (!stat) return null;
        const value = c.number();
        if (value === null) return null;
        const amount = c.mark({ amount: "fixed", value }, c.pos - 1);
        return stat === "power" ? { power: amount } : { toughness: amount };
      }) : null;
      if (pt) {
        modifier = { modifier: "base-pt", ...pt,
          ...(pt.power && pt.power.amount !== "fixed" || pt.toughness && pt.toughness.amount !== "fixed" ? { valueScope: "each-affected-object" as const } : {}) };
        // "has base power and toughness 5/5 and vigilance": the one verb
        // also grants the listed abilities (CR 613.1f, 613.4b).
        const statsEnd = c.pos;
        const alsoGranted = c.attempt(c => {
          const comma = c.punct(",");
          if (c.word("and") === null && !comma) return null;
          const abilities = parseGainedAbilities(c);
          return abilities && (allowFreshChoice || !hasFreshProtectionChoice(abilities)) ? abilities : null;
        });
        if (alsoGranted) {
          modifiers.push(c.mark(modifier, start, statsEnd));
          start = statsEnd;
          modifier = { modifier: "abilities", abilities: alsoGranted };
        }
      } else {
        const abilities = parseGainedAbilities(c);
        if (!abilities || !allowFreshChoice && hasFreshProtectionChoice(abilities)) return null;
        modifier = { modifier: "abilities", abilities };
      }
    }
  }
  return { kind: "modifier", modifier, start };
}

/** "during your turn", "during turns other than yours": a state the rules
 * check continuously, like "as long as it's [not] your turn" (CR 611.3a). */
export function parseTurnState(c: Cursor): Condition | null {
  if (c.words("during", "your", "turn")) return { condition: "turn", who: { player: "you" } };
  return c.words("during", "turns", "other", "than", "yours") ? { condition: "not", of: { condition: "turn", who: { player: "you" } } } : null;
}

function parseStaticModifierQualifiers(c: Cursor, what: ObjectRef, modifier: StaticModifier): number | null {
  let beforeCondition = c.pos;
  for (;;) {
    if (!modifier.forEach && !modifier.multiplier && c.words("for", "each")) {
      const multiplier = modifier.modifier === "pt" ? parseUnit(c) : null;
      if (multiplier) {
        modifier.multiplier = multiplier;
        modifier.valueScope = "each-affected-object";
        continue;
      }
      const forEach = parseCounted(c);
      if (!forEach || looksBackAtCombat(forEach)) return null;
      // "Each creature gets +1/+1 for each other creature that shares a
      // creature type with it": "it" is each affected object in turn, so
      // the count is taken per affected object (CR 611.3a).
      if ((what.ref === "each" || what.ref === "all") && rebindItToAffected(forEach))
        modifier.valueScope = "each-affected-object";
      modifier.forEach = forEach;
      continue;
    }
    if (!modifier.condition) {
      beforeCondition = c.pos;
      if (c.word("if") !== null) {
        const condition = parseCondition(c);
        if (!condition) return null;
        modifier.condition = condition;
        modifier.conditionScope = "each-affected-object";
        continue;
      }
      const turn = c.attempt(parseTurnState);
      if (turn) {
        modifier.condition = turn;
        continue;
      }
      const duration = parseDuration(c);
      if (duration) {
        if (duration.duration !== "as-long-as") return null;
        modifier.condition = duration.condition;
        // "Each creature you control gets +0/+2 as long as it's not
        // attacking": "it" is each affected object in turn (CR 611.3a).
        if ((what.ref === "each" || what.ref === "all") && JSON.stringify(duration.condition).includes('{"ref":"it"}'))
          modifier.conditionScope = "each-affected-object";
        continue;
      }
      // "~ has hexproof unless it's attacking": the modification applies
      // exactly as long as the condition is false (CR 611.3a). A payment
      // is not a continuously checked state, so it is not accepted here.
      const unless = c.attempt((c): Condition | null => {
        if (c.word("unless") === null) return null;
        const condition = parseCondition(c, { purpose: "unless" });
        // Only a continuously checkable game state, never a payment,
        // an action outcome, a roll or any event history.
        if (!condition || !isStatePredicate(condition) || !isAllowlistedUnlessState(condition)) return null;
        // "it" must provably name the one subject: "this creature …
        // unless it's attacking". After a group subject ("Creatures you
        // control …", "Each creature …") it could be each member or the
        // source, so it is rejected.
        if (JSON.stringify(condition).includes('"ref":"it"') && what.ref !== "self" && what.ref !== "this") return null;
        return condition;
      });
      if (unless) {
        modifier.condition = { condition: "not", of: unless };
        continue;
      }
    }
    break;
  }
  return beforeCondition;
}

/** Continuous modifiers retain separate multipliers and conditions. Unlike a
 * resolving pump, their values are recalculated as the game state changes.
 * CR 611.3: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parseStaticModifiers(c: Cursor, what: ObjectRef, allowFreshChoice = false): {
  modifiers: StaticModifier[]; condition?: Condition; conditionScope?: "each-affected-object";
} | null {
  return c.attempt((c) => {
    const modifiers: StaticModifier[] = [];
    const claims: { modifier: StaticModifier; start: number; end: number; beforeCondition: number }[] = [];
    for (;;) {
      const term = parseSingleStaticModifier(c, what, allowFreshChoice, modifiers);
      if (!term) return null;
      if (term.kind === "continue") continue;
      if (term.kind === "break") break;
      const { modifier, start } = term;
      const beforeCondition = parseStaticModifierQualifiers(c, what, modifier);
      if (beforeCondition === null) return null;
      modifiers.push(modifier);
      claims.push({ modifier, start, end: c.pos, beforeCondition });
      // "+1/+1 for each creature you control and +1/+1 for each Aura you
      // control": the shared verb gives cumulative scaled modifiers (CR 613.4c).
      for (let scaled = modifier; scaled.modifier === "pt" && scaled.forEach && !scaled.condition;) {
        const and = c.pos;
        const more = c.attempt((c): StaticModifier | null => {
          if (c.word("and") === null) return null;
          const pt = parsePtModifier(c);
          if (!pt || !c.words("for", "each")) return null;
          const forEach = parseCounted(c);
          return forEach && !looksBackAtCombat(forEach) ? { modifier: "pt", power: pt.power, toughness: pt.toughness, forEach } : null;
        });
        if (!more) break;
        modifiers.push(more);
        claims.push({ modifier: more, start: and + 1, end: c.pos, beforeCondition: c.pos });
        scaled = more;
      }
      const next = c.attempt((c) => {
        const comma = c.punct(",");
        const and = c.word("and") !== null;
        if (!comma && !and) return null;
        // "is a Treasure artifact with "…," and it loses all other abilities".
        if (and && c.peek(1)?.kind === "word" && (c.peek(1) as { value: string }).value === "loses") c.word("it");
        return c.isWord("is", "are", "isn't", "aren't", "get", "gets", "have", "has", "gain", "gains", "lose", "loses", "can't", "can", "must", "attacks", "attack", "blocks", "block", "assigns", "assign") ? true : null;
      });
      if (next) continue;
      // "has vigilance if it's white, hexproof if it's blue, and trample if
      // it's green": each item has the verb of the first and its own test.
      const listed = c.attempt((c): StaticModifier[] | null => {
        const items: StaticModifier[] = [];
        for (let last = modifier; last.modifier === "abilities" && last.conditionScope;) {
          const item = c.attempt((c): StaticModifier | null => {
            const comma = c.punct(",");
            if (c.word("and") === null && !comma) return null;
            const start = c.pos;
            const abilities = parseGainedAbilities(c);
            if (!abilities || abilities.length !== 1 || hasFreshProtectionChoice(abilities) || !c.isWord("if")) return null;
            const item: StaticModifier = { modifier: "abilities", abilities };
            if (parseStaticModifierQualifiers(c, what, item) === null) return null;
            claims.push({ modifier: item, start, end: c.pos, beforeCondition: c.pos });
            return item;
          });
          if (!item) break;
          items.push(item);
          last = item;
        }
        return items.length ? items : null;
      });
      if (listed) modifiers.push(...listed);
      break;
    }
    // "All other abilities" needs the abilities this same effect grants.
    if (modifiers.some(modifier => modifier.modifier === "lose-abilities" && modifier.removal.removal === "all-other") &&
        !modifiers.some(modifier => modifier.modifier === "abilities")) return c.fail("abilities granted by the same effect");
    const last = modifiers[modifiers.length - 1];
    // A single trailing condition qualifies the coordinated modifier group;
    // individually conditioned clauses, as on Tek, retain their own guards.
    if (last.condition && modifiers.slice(0, -1).every(modifier => !modifier.condition)) {
      const condition = last.condition;
      const conditionScope = last.conditionScope;
      delete last.condition;
      delete last.conditionScope;
      for (const claim of claims)
        c.mark(claim.modifier, claim.start, claim.modifier === last ? claim.beforeCondition : claim.end);
      return { modifiers, condition, ...(conditionScope ? { conditionScope } : {}) };
    }
    for (const claim of claims) c.mark(claim.modifier, claim.start, claim.end);
    return { modifiers };
  });
}

/** Rebinds "it" in a per-object count of an "each"/"all" static to the
 * affected object (CR 611.3a), in place so printed spans stay attached.
 * Quoted abilities keep their own "it". Returns whether any ref changed. */
function rebindItToAffected(node: unknown): boolean {
  if (Array.isArray(node)) return node.map(rebindItToAffected).some(Boolean);
  if (!node || typeof node !== "object") return false;
  const record = node as Record<string, unknown>;
  if (record.ref === "it" && Object.keys(record).length === 1) { record.ref = "affected-object"; return true; }
  return Object.entries(record).filter(([key]) => key !== "abilities" && key !== "ability")
    .map(([, value]) => rebindItToAffected(value)).some(Boolean);
}

/** Current-state predicates a static ability can check continuously (CR
 * 611.3a). Anything scoped to an event, a roll, a choice or a history is a
 * resolution outcome, not a state. */
const STATE_CONDITIONS = new Set(["control", "count", "status", "compare", "is-filter", "has-keyword",
  "not", "any-of", "all-of", "designation", "most-common-color", "life-total", "completed-dungeon",
  "player-counters", "turn", "day-night", "paired", "current-phase"]);
/** Quantities of the current game state, never of an event, payment, choice
 * or history (e.g. "the amount of mana spent to cast it"). */
const STATE_AMOUNTS = new Set(["fixed", "count", "attribute", "attribute-extremum", "attribute-sum", "counter-count", "devotion",
  "distinct-count", "life-total", "life-total-extremum", "opponent-count", "party-size", "player-count", "speed",
  "starting-life-total", "plus", "minus", "half", "twice", "product", "per-player-extremum", "commander-color-identity-count"]);

function isStatePredicate(condition: Condition): boolean {
  let state = true;
  const visit = (value: unknown): void => {
    if (!state || !value || typeof value !== "object") return;
    if (Array.isArray(value)) { value.forEach(visit); return; }
    const node = value as Record<string, unknown>;
    if (typeof node.condition === "string" && !STATE_CONDITIONS.has(node.condition)) state = false;
    if (typeof node.amount === "string" && !STATE_AMOUNTS.has(node.amount)) state = false;
    if ("scope" in node || "roll" in node || "window" in node || "during" in node) state = false;
    Object.values(node).forEach(visit);
  };
  visit(condition);
  return state;
}

/** The exact states a static "unless" accepts: the object's own combat or
 * tap status ("unless it's attacking [or blocking]", Tadeas, Juniper
 * Ascendant) and the turn or phase ("unless it's your main phase"). */
function isAllowlistedUnlessState(condition: Condition): boolean {
  if (condition.condition === "any-of") return condition.conditions.every(isAllowlistedUnlessState);
  if (condition.condition === "status") {
    const ref = (condition.what as { ref?: unknown }).ref;
    return Object.keys(condition).length === 3 && (ref === "it" || ref === "self" || ref === "this") &&
      ["attacking", "blocking", "tapped", "untapped"].includes(condition.status as string);
  }
  const of = condition.condition === "not" ? condition.of : condition;
  return of.condition === "turn" && of.who.player === "you" || condition.condition === "current-phase";
}
