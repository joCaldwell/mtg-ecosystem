// Atomic condition productions and ConditionGrammar wiring.

import { parsePrintedName } from "./token-names.ts";
import type { Condition, ObjectFilter, ObjectRef, PlayerRef } from "../ast.ts";
import { STATUS_WORDS } from "../vocab.ts";
import { isManaSymbol } from "../symbols.ts";
import { Cursor } from "./cursor.ts";
import { parseConditionExpression, type ConditionGrammar } from "./conditions.ts";
import { parseStatePredicate } from "./condition-state.ts";
import { parseAttachmentCondition } from "./attachment-conditions.ts";
import { parsePaidCosts } from "./paid-costs.ts";
import { parseChosenNameQualifier } from "./choices.ts";
import { parseColorSetPredicate } from "./color-predicates.ts";
import { parseCounterSpec, parseZoneRef } from "./refs.ts";
import { parseAmount, parseComparison, parseCount, parsePossessiveObject } from "./ref-amounts.ts";
import { parseObjectRelationPredicate } from "./ref-filter-heads.ts";
import { parseFilter, parseFilterExpression } from "./ref-filters.ts";
import { parseCounterConstraint, parsePropertyConstraint } from "./ref-filter-qualifiers.ts";
import { parsePlayerRef, parsePossessivePlayer } from "./ref-players.ts";
import { parseObjectRef } from "./ref-objects.ts";

// ---------------------------------------------------------------------------
// Conditions
// ---------------------------------------------------------------------------

/** "a blue permanent": one unqualified indefinite object, nothing more. A
 * disjunction ("a Plains or an Island and a Swamp") has no unambiguous grouping. */
function isSingleIndefinite(ref: ObjectRef): boolean {
  return ref.ref === "filter" && ref.count.amount === "fixed" && ref.count.value === 1 && Object.keys(ref).length === 3
    && !JSON.stringify(ref.filter).includes('"anyOf"');
}

export const CONDITION_GRAMMAR: ConditionGrammar = {
  parseAmount, parseComparison, parseCount, parseCounterSpec, parseFilter, parseObjectRef,
  parsePlayerRef, parsePossessivePlayer, parsePossessiveObject, parseZoneRef, parseAtomic: parseAtomicCondition,
};

export function parseCondition(c: Cursor, options?: Pick<ConditionGrammar, "purpose" | "outcomes" | "declaredAttackers">): Condition | null {
  return parseConditionExpression(c, { ...options, ...CONDITION_GRAMMAR });
}

function parseTargetingAndTurnCondition(c: Cursor): Condition | null {
    const targeting = c.attempt((c): Condition | null => {
      const what = parseObjectRef(c);
      if (!what || c.word("target", "targets") === null) return null;
      const target = c.attempt(parsePlayerRef) ?? parseObjectRef(c);
      return target ? { condition: "targets", what, target } : null;
    });
    if (targeting) return targeting;
    const compared = c.attempt((c): Condition | null => {
      const value = parseAmount(c);
      // "the amount of mana spent to cast it was less than its mana value": what
      // was paid is a fixed fact of the casting (CR 601.2h), so the past tense
      // states the same comparison. An object's past power is another question.
      if (!value || (c.word("is", "are") === null && !(value.amount === "mana-spent" && c.word("was") !== null))) return null;
      // "~'s power is odd": the object's characteristic has that parity, the
      // same test as "with odd power" (zero is even).
      const parity = value.amount === "attribute" && (value.attribute === "power" || value.attribute === "mana-value")
        ? c.word("odd", "even") as "odd" | "even" | null : null;
      if (parity && value.amount === "attribute")
        return { condition: "is-filter", what: value.of, filter: { parity: { property: value.attribute as "power" | "mana-value", parity } } };
      const comparison = parseComparison(c);
      return comparison ? { condition: "compare", value, comparison } : null;
    });
    if (compared) return compared;
    const doesNotControl = c.attempt((c): Condition | null => {
      const who = parsePlayerRef(c);
      if (!who || c.word("don't", "doesn't") === null || c.word("control") === null) return null;
      const what = parseObjectRef(c);
      return what ? { condition: "not", of: { condition: "control", who, what } } : null;
    });
    if (doesNotControl) return doesNotControl;
    // "your library has no cards in it" is "there are no cards in your
    // library", as in the replacement-condition grammar.
    const emptyLibrary = c.attempt((c): Condition | null => {
      const zone = parseZoneRef(c);
      return zone?.zone === "library" && !zone.position && c.words("has", "no", "cards", "in", "it")
        ? { condition: "count", of: { cls: "card", zone }, comparison: { op: "eq", value: { amount: "fixed", value: 0 } } } : null;
    });
    if (emptyLibrary) return emptyLibrary;
    const counted = c.attempt((c): Condition | null => {
      if (!c.words("there", "are") && !c.words("there", "is")) return null;
      const comparison = parseComparison(c);
      if (!comparison) return null;
      const of = parseFilter(c);
      return of ? { condition: "count", of, comparison } : null;
    });
    if (counted) return counted;
    if (c.words("you're", "the", "defending", "player") || c.words("you", "are", "the", "defending", "player"))
      return { condition: "is-defending-player", who: { player: "you" } };
    if (c.words("you", "do", "so") || c.words("you", "do")) return { condition: "you-do" };
    // "you may pay {E}. If you pay, ..." restates the optional payment's "if you do".
    if (c.attempt(c => c.words("you", "pay") && c.isPunct(",") ? true : null)) return { condition: "you-do" };
    const notCast = c.attempt((c): Condition | null => {
      if (!c.words("you", "don't", "cast")) return null;
      const what = parseObjectRef(c);
      if (!what) return null;
      // "this way" restates the scope the node already fixes.
      c.words("this", "way");
      return { condition: "not-cast", who: { player: "you" }, what, scope: "preceding-instruction" };
    });
    if (notCast) return notCast;
    if (c.words("you", "don't")) return { condition: "you-dont" };
    return null;
}

function parseControlCondition(c: Cursor): Condition | null {
    const control = c.attempt((c): Condition | null => {
      let who: PlayerRef | null = null;
      if (c.word("you") !== null) who = { player: "you" };
      else if (c.words("an", "opponent")) who = { player: "an-opponent" };
      // "As long as any player controls a black permanent": some player does.
      else if (c.words("any", "player")) who = { player: "a-player" };
      else if (c.words("that", "player")) who = { player: "that-player" };
      // "unless they control a commander": only a player controls objects.
      else if (c.isWord("they") && c.tokens.slice(c.pos + 1, c.pos + 2).some(next => "value" in next && next.value === "control")) { c.pos++; who = { player: "they" }; }
      else if (c.words("defending", "player")) who = { player: "defending-player" };
      else if (c.words("your", "team")) who = { player: "your-team" };
      // "no opponent controls a white creature": no opponent controls one.
      const none = !who && c.words("no", "opponent");
      if (none) who = { player: "an-opponent" };
      if (!who) return null;
      if (c.word("control", "controls") === null) return null;
      if (none) {
        if (!c.isWord("a", "an")) return null;
        const what = parseObjectRef(c);
        return what?.ref === "filter" ? { condition: "not", of: { condition: "control", who, what } } : null;
      }
      const counted = c.attempt((c): Condition | null => {
        const comparison = parseComparison(c);
        if (!comparison || comparison.op === "eq") return null;
        const of = parseFilter(c);
        return of ? { condition: "compare", value: { amount: "count", who, of }, comparison } : null;
      });
      if (counted) return counted;
      // "the creature with the greatest power or tied for the greatest
      // power": the tie clause makes the definite article claim no
      // uniqueness, so controlling any creature with that power suffices.
      const tied = c.attempt((c): ObjectRef | null => {
        if (c.word("the") === null) return null;
        const start = c.pos;
        const filter = parseFilter(c);
        const words = c.tokens.slice(start, c.pos);
        if (!filter || Object.keys(filter).join() !== "types,properties" || filter.properties?.length !== 1
          || !words.some(token => token.kind === "word" && token.value === "tied")) return null;
        return { ref: "filter", filter, count: { amount: "fixed", value: 1 } };
      });
      const what = tied ?? parseObjectRef(c);
      if (!what) return null;
      // "you control a blue permanent and a black permanent": each
      // existence is tested on its own, so one blue-black permanent satisfies both.
      const also = !tied && isSingleIndefinite(what) ? c.attempt(c => {
        if (c.word("and") === null || !c.isWord("a", "an")) return null;
        const second = parseObjectRef(c);
        return second && isSingleIndefinite(second) ? second : null;
      }) : null;
      // "you control artifacts named Crown of Empires and Throne of Empires":
      // one of each, as no artifact has both names (CR 201.2).
      const named = what.ref === "each" && what.filter.name?.name === "literal" ? c.attempt((c): Condition | null => {
        const start = c.pos + 1;
        const value = c.word("and") !== null ? parsePrintedName(c) : null;
        if (!value) return null;
        const one = (filter: ObjectFilter): Condition => ({ condition: "control", who: structuredClone(who), what: { ref: "filter", filter, count: { amount: "fixed", value: 1 } } });
        return { condition: "all-of", conditions: [one(what.filter), one({ ...structuredClone(what.filter), name: c.mark({ name: "literal", value }, start) })] };
      }) : null;
      if (named) return named;
      if (also) return { condition: "all-of", conditions: [{ condition: "control", who, what }, { condition: "control", who: structuredClone(who), what: also }] };
      // "you control a God, a Demigod, or a legendary enchantment": a comma
      // list of indefinites ending in "or" is satisfied by any one of them.
      const alternatives = !tied && isSingleIndefinite(what) ? c.attempt(c => {
        const more: ObjectFilter[] = [];
        for (;;) {
          if (!c.punct(",")) return null;
          const last = c.word("or") !== null;
          if (!c.isWord("a", "an")) return null;
          const next = parseObjectRef(c);
          if (!next || next.ref !== "filter") return null;
          // The object grammar reads the tail "a Demigod, or a legendary
          // enchantment" as its own two-item list; that closes this one.
          const tail = !last && Object.keys(next.filter).join() === "anyOf" && next.count.amount === "fixed" && next.count.value === 1;
          if (tail) { more.push(...next.filter.anyOf!); return more.length >= 2 ? more : null; }
          if (!isSingleIndefinite(next)) return null;
          more.push(next.filter);
          if (last) return more.length >= 2 ? more : null;
        }
      }) : null;
      if (alternatives && what.ref === "filter")
        return { condition: "control", who, what: { ref: "filter", filter: { anyOf: [what.filter, ...alternatives] }, count: what.count } };
      return { condition: "control", who, what };
    });
    if (control) return control;

    const controlled = c.attempt((c): Condition | null => {
      const who = parsePlayerRef(c);
      if (!who || c.word("controlled") === null) return null;
      // Only an already identified object has an earlier existence to ask
      // about; "controlled a creature" would be a history of some period.
      const what = parseObjectRef(c);
      if (!what) return null;
      // Faerie Fencing: "if you controlled a Faerie as you cast this spell"
      // asks about control at that moment (CR 601.2), not on resolution.
      if (c.words("as", "you", "cast", "this", "spell")) return { condition: "control", who, what, asOf: "casting" };
      if (!(what.ref === "it" || (what.ref === "that" && !what.plural))) return null;
      return { condition: "control", who, what, time: "previous" };
    });
    if (controlled) return controlled;
    return null;
}

function parseLifePaymentAndPropertyCondition(c: Cursor): Condition | null {
    const life = c.attempt((c): Condition | null => {
      const who = parsePlayerRef(c);
      if (!who) return null;
      if (c.word("have", "has") === null) return null;
      const comparison = parseComparison(c);
      if (!comparison) return null;
      if (c.word("life") === null) return null;
      // "At least 15 life more than your starting life total" (CR 103.4)
      // raises the bound; it is not a second, separate comparison.
      if (c.words("more", "than")) {
        const of = parsePossessivePlayer(c);
        if (!of || comparison.op !== "ge" || !c.words("starting", "life", "total")) return null;
        return { condition: "life-total", who, comparison: { op: "ge",
          value: { amount: "plus", a: { amount: "starting-life-total", of }, b: comparison.value } } };
      }
      return { condition: "life-total", who, comparison };
    });
    if (life) return life;

    const pays = c.attempt((c): Condition | null => {
      // "Any player" offers the payment to every player; one paying suffices.
      const who: PlayerRef | null = c.words("any", "player") ? { player: "a-player" } : parsePlayerRef(c);
      if (!who) return null;
      if (c.word("pays") === null) return null;
      const paid = parsePaidCosts(c);
      if (paid) return { condition: "pays", who, cost: paid };
      // Mana symbols or "N life".
      const symbols: string[] = [];
      let s;
      while ((s = c.attempt((c) => {
        const token = c.peek();
        return token?.kind === "symbol" && isManaSymbol(token.value) ? c.symbol() : c.fail("mana symbol");
      })) !== null) symbols.push(s);
      if (symbols.length > 0) return { condition: "pays", who, cost: [{ cost: "mana", symbols }] };
      const amount = parseAmount(c);
      if (amount && c.word("life") !== null)
        return { condition: "pays", who, cost: [{ cost: "pay-life", amount }] };
      return null;
    });
    if (pays) return pays;

    const hasProperty = c.attempt((c): Condition | null => {
      // Limit the subject cursor so a relative-reference filter cannot swallow
      // the predicate: "that creature has power 4" tests the referred creature.
      const offset = c.tokens.slice(c.pos).findIndex(t => t.kind === "word" && !t.possessive && ["has", "have", "had"].includes(t.value));
      if (offset <= 0) return null;
      const subject = new Cursor(c.tokens.slice(c.pos, c.pos + offset));
      const what = parseObjectRef(subject);
      if (!what || !subject.done()) return null;
      c.pos += offset;
      const previous = c.isWord("had");
      const property = parsePropertyConstraint(c, true);
      const chosenName = property ? null : parseChosenNameQualifier(c, parseFilter, "have");
      const filter = property ? { properties: [property] } : chosenName ? { chosenName } : parseCounterConstraint(c, true);
      if (!filter) return null;
      return { condition: "is-filter", what, filter, ...(previous ? { time: "previous" as const } : {}) };
    });
    if (hasProperty) return hasProperty;

    const lacksCounters = c.attempt((c): Condition | null => {
      const offset = c.tokens.slice(c.pos).findIndex(t => t.kind === "word" && !t.possessive && ["doesn't", "don't"].includes(t.value));
      if (offset <= 0) return null;
      const subject = new Cursor(c.tokens.slice(c.pos, c.pos + offset));
      const what = parseObjectRef(subject);
      if (!what || !subject.done()) return null;
      c.pos += offset + 1;
      const filter = parseCounterConstraint(c, true);
      if (!filter) return null;
      // A bare "they" does not say whether it denotes objects or a player.
      // Counter kinds only players can have (CR 122.1) settle it; any other
      // kind on a bare plural pronoun stays unsupported instead of guessing.
      if (what.ref === "them") {
        const constraint = filter.counterConstraints?.[0];
        const playerOnly = constraint && typeof constraint.counter !== "string" && ["rad", "poison", "energy", "experience", "ticket"].includes(constraint.counter.type);
        if (!constraint || typeof constraint.counter === "string" || !playerOnly) return c.fail("subject of a counter test");
        return { condition: "not", of: { condition: "player-counters", who: { player: "they" }, counter: constraint.counter, comparison: constraint.comparison } };
      }
      return { condition: "not", of: { condition: "is-filter", what, filter } };
    });
    if (lacksCounters) return lacksCounters;

    // "Its power was 3 or greater" states "it had power 3 or greater".
    const pastAttribute = c.attempt((c): Condition | null => {
      const what = parsePossessiveObject(c);
      if (!what) return null;
      const property = c.words("mana", "value") ? "mana-value" : c.word("power", "toughness") as "power" | "toughness" | null;
      if (!property || c.word("was") === null) return null;
      const comparison = parseComparison(c);
      return comparison && { condition: "is-filter", what, filter: { properties: [{ property, comparison }] }, time: "previous" };
    });
    if (pastAttribute) return pastAttribute;

    const attached = parseAttachmentCondition(c, { parseComparison, parseFilter, parseObjectRef, parseRelation: parseObjectRelationPredicate });
    if (attached) return attached;
    return null;
}

function parseStatusFilterAndRemainsCondition(c: Cursor): Condition | null {
    const isFilter = c.attempt((c): Condition | null => {
      let what: ObjectRef | null = null;
      let time: "previous" | undefined;
      let negate = false;
      if (c.word("it's") !== null) { what = { ref: "it" }; negate = c.word("not") !== null; }
      else {
        what = parseObjectRef(c);
        if (!what) return null;
        const verb = c.word("is", "was", "isn't", "wasn't");
        if (verb === null) return null;
        if (verb === "was" || verb === "wasn't") time = "previous";
        negate = verb === "isn't" || verb === "wasn't" || c.word("not") !== null;
      }
      // "Still" only restates that it was so before.
      if (!negate) c.word("still");
      const wrap = (of: Condition): Condition => negate ? { condition: "not", of } : of;
      // "A creature is attacking you": at least one matching creature attacks that
      // player or permanent (CR 508.1b); the status node carries no defender.
      if (!time && what.ref === "filter" && !what.upTo && what.count.amount === "fixed" && what.count.value === 1 && !what.groupConstraints) {
        const attacking = c.attempt(c => c.isWord("attacking") ? parseObjectRelationPredicate(c) : null);
        if (attacking) return wrap({ condition: "count", of: { ...what.filter, ...attacking }, comparison: { op: "ge", value: { amount: "fixed", value: 1 } } });
      }
      c.word("a", "an");
      const status = c.attempt((c) => {
        const w = c.anyWord();
        if (!w || !STATUS_WORDS.has(w.value)) return null;
        // CR 506.5: attacking/blocking alone is a status of its own.
        return (w.value === "attacking" || w.value === "blocking") && c.word("alone") !== null ? `${w.value}-alone` : w.value;
      });
      // "is attacking or blocking", "is white and untapped": further statuses
      // joined by one connector hold of the same object, either-or ("or") or
      // all-of ("and"). A negation distributes over "or" only ("isn't attacking
      // or blocking" is neither), and a past status is never chained.
      const moreStatuses = (first: Condition): Condition | null => {
        if (time) return first;
        const parts = [first];
        let connector: "and" | "or" | undefined;
        for (;;) {
          const next = c.attempt((c): { connector: "and" | "or"; status: string } | null => {
            const word = c.word("and", "or") as "and" | "or" | null;
            const w = word && c.anyWord();
            return word && w && STATUS_WORDS.has(w.value) && (!connector || connector === word) ? { connector: word, status: w.value } : null;
          });
          if (!next) break;
          connector = next.connector;
          parts.push({ condition: "status", what, status: next.status });
        }
        if (parts.length === 1) return first;
        if (negate && connector === "and") return c.fail("negated status conjunction");
        return { condition: connector === "or" ? "any-of" : "all-of", conditions: parts };
      };
      if (!time && c.words("being", "declared", "as", "an", "attacker"))
        return wrap({ condition: "being-declared-attacker", what });
      // "it was attacking or blocking alone": the trailing "alone" qualifies
      // both statuses (CR 506.5), one of which held as it last existed.
      if (status === "attacking" && time && c.words("or", "blocking", "alone"))
        return wrap({ condition: "any-of", conditions: (["attacking-alone", "blocking-alone"] as const).map(status =>
          ({ condition: "status" as const, what, status, time })) });
      if (status) {
        const chained = moreStatuses({ condition: "status", what, status, ...(time ? { time } : {}) });
        return chained && wrap(chained);
      }
      // A predicate may be adjective-only: "isn't legendary", "it's red".
      const filter = parseColorSetPredicate(c) ?? parseFilter(c) ?? (what.ref === "filter" ? parseFilterExpression(c, { predicate: true }) : parseStatePredicate(c, { parseZoneRef }));
      if (!filter) return null;
      const chained = moreStatuses({ condition: "is-filter", what, filter, ...(time ? { time } : {}) });
      return chained && wrap(chained);
    });
    if (isFilter) return isFilter;

    const remains = c.attempt((c): Condition | null => {
      const what = parseObjectRef(c);
      if (!what) return null;
      if (c.word("remains", "remain") === null) return null;
      if (c.word("exiled") !== null) return { condition: "remains", what, zone: { zone: "exile" } };
      const status = c.attempt(c => {
        const word = c.anyWord();
        return word && STATUS_WORDS.has(word.value) ? word.value : null;
      });
      if (status) return { condition: "status", what, status };
      c.word("on", "in");
      const zone = parseZoneRef(c);
      if (!zone) return null;
      return { condition: "remains", what, zone };
    });
    if (remains) return remains;
    return null;
}

function parseAtomicCondition(c: Cursor): Condition | null {
  return c.attempt((c): Condition | null =>
    parseTargetingAndTurnCondition(c)
    ?? parseControlCondition(c)
    ?? parseLifePaymentAndPropertyCondition(c)
    ?? parseStatusFilterAndRemainsCondition(c)
    ?? c.fail("condition"));
}
