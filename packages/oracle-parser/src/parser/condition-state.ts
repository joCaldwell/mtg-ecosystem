// Present-state and spell-state conditions: zones, counters, keywords, mana spent, kicked, and aggregates.

import type { CombatDefender, Comparison, Condition, Cost, ObjectFilter, ObjectRef, ZoneRef } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { isManaSymbol } from "../symbols.ts";
import { STATUS_WORDS } from "../vocab.ts";
import { parseColorSetPredicate } from "./color-predicates.ts";
import { parseObjectRelationPredicate } from "./ref-filter-heads.ts";
import { parseFilterExpression } from "./ref-filters.ts";
import { parseKeywordName } from "./keywords.ts";
import { parseUnit } from "./units.ts";
import { handOf } from "./comparatives.ts";
import { type ConditionGrammar, negated, one, parseComparison, zero } from "./conditions.ts";
import { parseHistoricalObject } from "./happened.ts";

export function parseKicked(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const what = g.parseObjectRef(c);
    if (!what) return null;
    let negate = false;
    if (c.word("wasn't", "isn't") !== null) negate = true;
    else if (c.word("was", "is") !== null) negate = c.word("not") !== null;
    else return null;
    if (c.word("kicked") === null) return null;
    let comparison: Comparison = { op: "ge", value: one };
    if (c.word("twice") !== null) comparison = { op: "eq", value: { amount: "fixed", value: 2 } };
    else if (c.word("once") !== null) comparison = { op: "eq", value: one };
    else {
      const times = c.attempt(c => {
        const amount = parseComparison(c, g);
        return amount && c.word("time", "times") !== null ? amount : null;
      });
      if (times) comparison = times;
    }
    let kickerCost: Cost[] | undefined;
    if (c.word("with") !== null) {
      if (c.word("its") === null) return null;
      const symbols: string[] = [];
      while (c.peek()?.kind === "symbol") {
        const symbol = c.symbol();
        if (!symbol || !isManaSymbol(symbol)) return null;
        symbols.push(symbol);
      }
      if (symbols.length === 0 || c.word("kicker") === null) return null;
      kickerCost = [{ cost: "mana", symbols }];
    }
    return negated({ condition: "kicked", what, comparison, ...(kickerCost ? { kickerCost } : {}) }, negate);
  });
}

export function parseHandCount(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const who = g.parsePlayerRef(c);
    if (!who || c.word("have", "has") === null) return null;
    const article = c.word("a", "an") !== null;
    const comparison = article ? { op: "ge" as const, value: one } : parseComparison(c, g);
    if (!comparison || c.word("card", "cards") === null || c.word("in") === null) return null;
    if (c.word("your") !== null && who.player !== "you") return null;
    if (c.word("hand") === null) return null;
    return { condition: "compare", value: handOf(who), comparison };
  });
}

/** "if it's controlled by the chosen player": the object's current
 * controller is that player (CR 108.4). */
export function parseControllerState(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    if (c.word("it's") === null || !c.words("controlled", "by")) return null;
    const filter: ObjectFilter | null = c.words("you") ? { control: "you" }
      : c.words("an", "opponent") || c.words("your", "opponents") ? { control: "opponent" }
      : (who => who && { controlledBy: who })(g.parsePlayerRef(c));
    if (!filter) return null;
    return { condition: "is-filter", what: { ref: "it" }, filter };
  });
}

/** A current location predicate, not a zone-change event or a promise that
 * an object stays there. CR 400.1 defines the zones; CR 602.1b/c makes this
 * predicate part of activation legality when used in an activation limit. */
export function parseZoneState(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    let what: ObjectRef | null;
    let negate = false;
    if (c.word("it's") !== null) what = { ref: "it" };
    else {
      const offset = c.tokens.slice(c.pos).findIndex(t => t.kind === "word" && !t.possessive &&
        ["is", "are", "isn't", "aren't"].includes(t.value));
      if (offset <= 0) return null;
      const subject = new Cursor(c.tokens.slice(c.pos, c.pos + offset));
      what = g.parseObjectRef(subject);
      if (!what || !subject.done()) return null;
      // A fresh quantified population needs a count predicate, not a location
      // test of a previously identified object or object group.
      if (what.ref === "filter" || what.ref === "each") return null;
      c.pos += offset;
      const verb = c.word("is", "are", "isn't", "aren't");
      negate = verb === "isn't" || verb === "aren't";
      if (!negate) negate = c.word("not") !== null;
    }
    if (c.word("in", "on") === null) return null;
    const zone = g.parseZoneRef(c);
    if (!zone || zone.position || (["hand", "library", "graveyard"].includes(zone.zone) && zone.owner === undefined)) return null;
    // "in the command zone or on the battlefield": membership of either zone.
    // Only a repeated preposition marks a second zone (Eminence).
    const second = c.attempt((c): ZoneRef | null => {
      if (c.word("or") === null || c.word("in", "on") === null) return null;
      const other = g.parseZoneRef(c);
      return other && !other.position && !(["hand", "library", "graveyard"].includes(other.zone) && other.owner === undefined) ? other : null;
    });
    return negated({ condition: "is-filter", what, filter: second ? { anyOf: [{ zone }, { zone: second }] } : { zone } }, negate);
  });
}

/** Current cards in a personal zone (CR 400, 401, 402, 404), not a count of
 * cards drawn/discarded earlier. Keep the stated player as the zone owner. */
export function parsePersonalZoneCount(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const who = g.parsePlayerRef(c);
    if (!who || !["you", "that-player", "they", "controller", "owner", "target-player", "target-opponent", "an-opponent", "defending-player"].includes(who.player) ||
        c.word("have", "has") === null) return null;
    const comparison = c.word("a", "an") !== null ? { op: "ge" as const, value: one } : parseComparison(c, g);
    const of = comparison && g.parseFilter(c);
    if (!of || !comparison || of.cls !== "card" || !of.zone ||
        !["library", "hand", "graveyard"].includes(of.zone.zone) || of.zone.position) return null;
    const owner = of.zone.owner;
    if (owner === "your" ? who.player !== "you" : owner === "their" ? who.player === "you" : owner !== undefined) return null;
    return { condition: "count", of: { ...of, zone: { ...of.zone, owner: who } }, comparison };
  });
}

/** "You own a card in exile": exile is a shared zone (CR 406.1), so the
 * cards counted are those in it that the player owns (108.3). */
export function parseOwnedInExile(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    if (!c.words("you", "own")) return null;
    const comparison = c.word("a", "an") !== null ? { op: "ge" as const, value: one } : parseComparison(c, g);
    const of = comparison && g.parseFilter(c);
    if (!of || !comparison || of.cls !== "card" || of.zone?.zone !== "exile" || of.zone.owner || of.zone.position || of.own || of.ownedBy) return null;
    return { condition: "count", of: { ...of, own: "you" }, comparison };
  });
}

/** "A graveyard has twenty or more cards in it": one player's zone holds
 * that many cards; the cards of different players are never pooled. */
export function parseZoneSize(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    if (c.word("a") === null) return null;
    const zone = c.word("graveyard", "library", "hand") as "graveyard" | "library" | "hand" | null;
    if (!zone || c.word("has") === null) return null;
    const comparison = parseComparison(c, g);
    if (!comparison || c.word("card", "cards") === null || !c.words("in", "it")) return null;
    return { condition: "count", of: { cls: "card", zone: { zone, owner: "any-single" } }, comparison };
  });
}

function hasZone(filter: ObjectFilter): boolean {
  return !!filter.zone || !!filter.allOf?.some(hasZone) || !!filter.anyOf?.some(hasZone);
}

/** What "is" says of a thing: where it is, its status, what it is attached to
 * or fighting, its exact power and toughness, or an adjective or kind. */
export function parseStatePredicate(c: Cursor, g: Pick<ConditionGrammar, "parseZoneRef">): ObjectFilter | null {
  return parseLocation(c, g) ?? parseObjectRelationPredicate(c) ?? parseExactStats(c)
    ?? c.attempt((c): ObjectFilter | null => {
      const word = c.words("face", "down") ? "face-down" : c.words("face", "up") ? "face-up" : c.anyWord()?.value;
      return word && STATUS_WORDS.has(word) ? { status: [word] } : null;
    })
    ?? c.attempt((c): ObjectFilter | null => {
      c.word("a", "an");
      return parseColorSetPredicate(c) ?? parseFilterExpression(c, { predicate: true });
    });
}

function parseLocation(c: Cursor, g: Pick<ConditionGrammar, "parseZoneRef">): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    if (c.word("exiled") !== null) return c.isWord("with", "by", "this") ? null : { zone: { zone: "exile" } };
    if (c.word("in", "on") === null) return null;
    const zone = g.parseZoneRef(c);
    return zone && !zone.position && !(["hand", "library", "graveyard"].includes(zone.zone) && zone.owner === undefined) ? { zone } : null;
  });
}

/** CR 208.1: "1/1" is exactly that power and toughness. */
export function parseExactStats(c: Cursor): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    const power = c.number();
    if (power === null || !c.punct("/")) return null;
    const toughness = c.number();
    const exactly = (value: number): Comparison => ({ op: "eq", value: { amount: "fixed", value } });
    return toughness === null ? null : { properties: [{ property: "power", comparison: exactly(power) }, { property: "toughness", comparison: exactly(toughness) }] };
  });
}

/** "Twenty or more creature cards are in your graveyard", "another creature
 * is on the battlefield", "two or more creatures are blocking it": how many
 * things of a kind are so now. "All nonland permanents you control are white"
 * is that none of them isn't, and holds of none at all. The copula cannot be
 * discarded as filler in historical clauses such as "were put into". */
export function parseGroupState(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const all = c.word("all") !== null;
    const groups: { of: ObjectFilter; comparison: Comparison; existential: boolean }[] = [];
    do {
      // "An artifact card is in your graveyard" is existential, not exactly one.
      const existential = !all && (c.word("a", "an") !== null || c.isWord("another"));
      const comparison = all ? { op: "eq" as const, value: zero } : existential ? { op: "ge" as const, value: one } : parseComparison(c, g);
      const of = comparison && g.parseFilter(c);
      if (!of || !comparison || hasZone(of)) return null;
      groups.push({ of, comparison, existential });
    } while (!all && groups.length === 1 && groups[0].existential && c.word("and") !== null && c.isWord("a", "an"));
    if (c.word("are", "is") === null) return null;
    // Existential "a creature is attacking" keeps its status condition.
    if (groups[0].existential && !c.isWord("in", "on")) return null;
    const state = parseStatePredicate(c, g);
    if (!state || groups.some(({ of }) => Object.keys(state).some(key => key in of))) return null;
    const conditions = groups.map(({ of, comparison }): Condition => ({ condition: "count", of: all ? { ...of, noneOf: [state] } : { ...of, ...state }, comparison }));
    return conditions.length === 1 ? conditions[0] : { condition: "all-of", conditions };
  });
}

/** "There are two or more ki counters on this creature" states the same
 * fact as "this creature has two or more ki counters on it" (CR 122.1). */
function parseCountersOn(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const explicit = c.isWord("no", "exactly");
    const comparison = c.word("a", "an") !== null ? { op: "ge" as const, value: one } : parseComparison(c, g);
    if (!comparison || (comparison.op === "eq" && !explicit)) return null;
    const counter = c.isWord("counter", "counters") ? "any" : g.parseCounterSpec(c);
    if (!counter || c.word("counter", "counters") === null) return null;
    // "Counters among permanents you control" is the total over that group
    // (CR 122.1), the same value "the number of counters among" states.
    if (c.word("among") !== null) {
      const on = g.parseObjectRef(c);
      return on && (on.ref === "each" || on.ref === "all") ? { condition: "compare", value: { amount: "counter-count", counter, on }, comparison } : null;
    }
    if (c.word("on") === null) return null;
    const what = parseHistoricalObject(c, g);
    if (!what || what.ref === "them" || (what.ref === "that" && what.plural)) return null;
    return { condition: "is-filter", what, filter: { counterConstraints: [{ counter, comparison }] } };
  });
}

/** CR 122.1: count the permanents that each have a matching counter,
 * rather than count the total counters among those permanents. */
export function parseCountWithCounters(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const comparison = parseComparison(c, g);
    if (!comparison || comparison.op !== "ge" || comparison.value.amount !== "fixed" || comparison.value.value < 2 ||
        !c.isWord("permanents")) return null;
    const of = g.parseFilter(c);
    if (!of || of.cls !== "permanent" || of.zone || of.counterConstraints || !c.word("have") || !c.word("a", "an")) return null;
    const counter = g.parseCounterSpec(c);
    if (!counter || !c.words("counter", "on", "them")) return null;
    return { condition: "count", of: { ...of, counterConstraints: [{ counter, comparison: { op: "ge", value: one } }] }, comparison };
  });
}

/** CR 508.1b, 508.6, 603.4: how many creatures of the enclosing trigger's
 * declaration "are attacking" or "attacked" the listed defenders. "They
 * attacked" is at least one of them. The past tense prints no period, so a
 * clause that adds one ("during their last turn") is another condition.
 * https://magic.wizards.com/en/news/feature/core-set-2021-and-jumpstart-release-notes-2020-06-20 */
export function parseDeclaredAttackers(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    let comparison: Comparison | null = { op: "ge", value: one };
    if (c.word("they") === null) {
      comparison = c.word("none") !== null ? { op: "eq", value: zero } : parseComparison(c, g);
      if (!comparison || comparison.value.amount !== "fixed" || !c.words("of", "those", "creatures")) return null;
    }
    const read = c.word("attacked") !== null ? "declared" as const : c.words("are", "attacking") ? "current" as const : null;
    if (!read) return null;
    const defenders: CombatDefender[] = [];
    do {
      const who = g.parsePlayerRef(c);
      const what = who ? null : g.parseObjectRef(c);
      if (who) defenders.push({ defender: "player", who });
      else if (what) defenders.push({ defender: "object", what });
      else return null;
    } while (defenders.length === 1 && c.attempt(c =>
      c.word("or") !== null || (c.word("and") !== null && c.punct("/") && c.word("or") !== null) || null));
    return c.isPunct(",") || c.isPunct(".") || c.done() ? { condition: "declared-attackers", read, defenders, comparison } : null;
  });
}

/** CR 115.9a: exactly one occurrence of a target, even if a spell with
 * multiple target slots happens to choose the same object more than once. */
export function parseSingleTargetCondition(c: Cursor): Condition | null {
  return c.attempt(c => c.words("it", "has", "a", "single", "target") ? {
    condition: "is-filter", what: { ref: "it" }, filter: { singleTarget: true },
  } : null);
}

export function parseQualifiedCount(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    if (c.words("there", "are") || c.words("there", "is") || c.word("there's") !== null) {
      const counters = parseCountersOn(c, g);
      if (counters) return counters;
      // "There is a land card in your graveyard" is existential, not exactly one.
      const comparison = c.word("a", "an") !== null ? { op: "ge" as const, value: one } : parseComparison(c, g);
      const of = comparison && g.parseFilter(c);
      return of && comparison ? { condition: "count", of, comparison } : null;
    }
    const who = g.parsePlayerRef(c);
    if (!who || c.word("control", "controls") === null) return null;
    // Bare "you control a creature" retains its existing existential node;
    // here the explicit numeric qualifiers determine comparison semantics.
    if (!c.isWord("no", "exactly", "at", "more", "fewer")) return null;
    const comparison = parseComparison(c, g);
    const of = comparison && g.parseFilter(c);
    return of && comparison ? { condition: "compare", value: { amount: "count", who, of }, comparison } : null;
  });
}

/** Keywords are a closed registry; a named counter is not a keyword ability.
 * Keep each predicate's subject outside the filter's own relative clauses. */
export function parseHasKeyword(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const offset = c.tokens.slice(c.pos).findIndex(token => token.kind === "word" && !token.possessive &&
      ["has", "have", "doesn't", "don't", "had", "didn't"].includes(token.value));
    if (offset <= 0) return null;
    const subject = new Cursor(c.tokens.slice(c.pos, c.pos + offset));
    const what = g.parseObjectRef(subject);
    if (!what || !subject.done()) return null;
    c.pos += offset;
    // "if it didn't have decayed" in a leaves-the-battlefield trigger: the
    // past tense asks about the object as it last existed (CR 603.10a), the
    // same object that "it" already denotes there.
    const past = c.isWord("had", "didn't");
    if (past && what.ref !== "it") return null;
    const negate = c.word("doesn't", "don't", "didn't") !== null;
    if (negate ? c.word("have") === null : c.word("has", "have", "had") === null) return null;
    const keyword = parseKeywordName(c);
    if (!keyword) return null;
    // The look-back stays explicit, like "if it had counters on it".
    if (past) return negated({ condition: "is-filter", what, filter: { withAbility: [keyword] }, time: "previous" }, negate);
    return negated({ condition: "has-keyword", what, keyword }, negate);
  });
}

/** CR 106.1–3, 107.4h, 609.4b: payment history preserves actual mana, including
 * source provenance. Hybrid and Phyrexian cost symbols cannot identify the
 * mana actually spent and are intentionally not accepted as history. */
export function parseManaSpent(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    type ManaHistory = Extract<Condition, { condition: "mana-spent-to-cast" }>;
    const requirements: { mana: ManaHistory["mana"]; comparison: Comparison }[] = [];
    let source: ObjectFilter | undefined;
    if (c.peek()?.kind === "symbol") {
      const types: Record<string, ManaHistory["mana"]> = { W: "white", U: "blue", B: "black", R: "red", G: "green", C: "colorless", S: "snow" };
      const counts = new Map<ManaHistory["mana"], number>();
      while (c.peek()?.kind === "symbol") {
        const symbol = c.symbol();
        const mana = symbol && types[symbol];
        if (!mana) return null;
        counts.set(mana, (counts.get(mana) ?? 0) + 1);
      }
      // One snow-colored unit can satisfy two independent predicates, but
      // cannot pay two separate symbols. Mixed snow/type allocation needs a
      // payment-matching node rather than intersecting minima.
      if (counts.has("snow") && counts.size > 1) return null;
      for (const [mana, value] of counts) requirements.push({ mana, comparison: { op: "ge", value: { amount: "fixed", value } } });
    } else {
      const comparison = c.isWord("mana") ? { op: "gt" as const, value: zero } : parseComparison(c, g);
      if (!comparison) return null;
      // CR 105.1, 601.2h: how many different colors the mana was.
      if (c.words("colors", "of", "mana")) {
        const negate = c.word("wasn't", "weren't") !== null;
        const what = (negate || c.word("was", "were") !== null) && c.words("spent", "to", "cast") ? parseHistoricalObject(c, g) : null;
        return what && negated({ condition: "compare", value: { amount: "mana-spent", what, quantity: "distinct-colors" }, comparison }, negate);
      }
      const type = c.word("colored", "white", "blue", "black", "red", "green", "colorless", "snow");
      if (c.word("mana") === null) return null;
      const sameColor = !type && c.words("of", "the", "same", "color");
      const mana: ManaHistory["mana"] = sameColor ? "same-color" : type as Exclude<ManaHistory["mana"], "any" | "same-color"> | null ?? "any";
      requirements.push({ mana, comparison });
      if (c.word("from") !== null) {
        c.word("a", "an");
        const filter = g.parseFilter(c);
        if (!filter) return null;
        source = filter;
      }
    }
    const negate = c.word("wasn't", "weren't") !== null;
    if (!negate && c.word("was", "were") === null) return null;
    if (!c.words("spent", "to", "cast")) return null;
    const what = parseHistoricalObject(c, g);
    if (!what) return null;
    const conditions: Condition[] = requirements.map(requirement => ({ condition: "mana-spent-to-cast", what, ...requirement,
      ...(source ? { source } : {}) }));
    return negated(conditions.length === 1 ? conditions[0]! : { condition: "all-of", conditions }, negate);
  });
}

export function hasFilterZone(filter: ObjectFilter): boolean {
  return !!filter.zone || !!filter.anyOf?.some(hasFilterZone) || !!filter.allOf?.some(hasFilterZone);
}

/** Domain/delirium count the union of represented characteristics. Corrupted
 * instead tests a specific player's counters (CR 205.2b, 305.6, 122.1). */
export function parseAggregateCondition(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    if (c.words("there", "are") || c.words("there", "is") || c.word("there's") !== null) {
      const comparison = parseComparison(c, g);
      if (!comparison) return null;
      const value = parseUnit(c, { plural: true });
      // One holder's counters are that object's own test.
      return value && value.amount !== "counter-count" ? { condition: "compare", value, comparison } : null;
    }
    const among = g.parseObjectRef(c);
    if (!among || c.word("have", "has") === null) return null;
    c.word("a");
    if (c.word("total") === null) return null;
    const attribute = c.words("mana", "value") ? "mana-value" : c.word("power", "toughness");
    if (attribute !== "mana-value" && attribute !== "power" && attribute !== "toughness") return null;
    const comparison = parseComparison(c, g);
    return comparison ? { condition: "compare", value: { amount: "attribute-sum", attribute, among }, comparison } : null;
  });
}

export function parsePlayerCounters(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const who = g.parsePlayerRef(c);
    if (!who || c.word("have", "has") === null) return null;
    const article = c.isWord("a", "an");
    const comparison = parseComparison(c, g);
    if (!comparison) return null;
    // CR 122.1: "has a rad counter" is one or more. The node keeps its print.
    if (article) comparison.op = "ge";
    const counter = c.isWord("counter", "counters") ? "any" : g.parseCounterSpec(c);
    if (!counter || c.word("counter", "counters") === null) return null;
    return { condition: "player-counters", who, counter, comparison };
  });
}
