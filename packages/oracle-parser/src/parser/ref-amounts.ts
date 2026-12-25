// Counts, amounts, attribute extrema, possessive objects, and comparisons.

import type { Amount, Comparison, ObjectFilter, ObjectRef } from "../ast.ts";
import { singularize, wordNumber } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parseDiceResultAmount } from "./dice.ts";
import { hasCombatHistory, parseAggregateAmount } from "./aggregates.ts";
import { parsePartySize, parseQuantity } from "./quantities.ts";
import { parseManaSymbolCount } from "./mana-symbol-counts.ts";
import { parseUnlockedDoorCount } from "./rooms.ts";
import { parseKickCount } from "./history-units.ts";
import { parseAttackedPlayerCountAmount, parseOpponentCountAmount } from "./player-counts.ts";
import { parsePlayerExtremum } from "./player-extrema.ts";
import { isPluralObjectRef } from "./quantified-selections.ts";
import { parseHistoryUnit, parseTimesCastUnit } from "./history-amounts.ts";
import { parseVoteCountAmount } from "./votes.ts";
import { parseSpeedAmount } from "./keyword-actions.ts";
import { deferredHalf } from "./half-amounts.ts";
import { parseConditionDifference } from "./condition-differences.ts";
import { parseChosenColorRef } from "./choices.ts";
import { parsePooledFilter } from "./pooled-counts.ts";
import { parseCounterSpec } from "./refs.ts";
import { parseFilter } from "./ref-filters.ts";
import { isPluralPlayerRef, parsePlayerQualifiers, parsePlayerRef, parsePossessivePlayer } from "./ref-players.ts";
import { parseObjectRef } from "./ref-objects.ts";

// ---------------------------------------------------------------------------
// Amounts
// ---------------------------------------------------------------------------

/** "a"/"an"/"three"/"3"/"X" — counting words used before nouns. */
export function parseCount(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    const start = c.pos;
    const n = c.number();
    if (n !== null) return c.mark({ amount: "fixed", value: n }, start);
    if (c.word("a", "an") !== null) return c.mark({ amount: "fixed", value: 1 }, start);
    if (c.word("x") !== null) return { amount: "x" };
    const t = c.peek();
    if (t?.kind === "word" && !t.possessive) {
      const wn = wordNumber(t.value);
      if (wn !== undefined) {
        c.pos++;
        // "up to one hundred target creatures" (Baldin, Century Herdmaster).
        if (wn < 10 && c.word("hundred") !== null) return c.mark({ amount: "fixed", value: wn * 100 }, start);
        return c.mark({ amount: "fixed", value: wn }, start);
      }
    }
    return c.fail("count");
  });
}

/** Amount in effect position: "3", "X", "twice X", "half your life total, rounded up" … */
export function parseAmount(c: Cursor): Amount | null {
  return c.attempt(c => {
    const amount = parseAmountTerm(c);
    return amount ? parseAmountAdjustment(c, amount) : null;
  });
}

/** Arithmetic retains its operands; repeated additions/subtractions associate
 * left-to-right. Multipliers bind to one term before this additive suffix. */
export function parseAmountAdjustment(c: Cursor, initial: Amount): Amount | null {
  return c.attempt(c => {
    let result = initial;
    for (;;) {
      const operator = c.word("plus", "minus");
      if (!operator) return result;
      const other = parseAmountTerm(c);
      if (!other) return null;
      result = { amount: operator as "plus" | "minus", a: result, b: other };
    }
  });
}

function parseAmountTerm(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    if (c.punct("-")) {
      const value = c.number();
      return value === null ? null : { amount: "fixed", value: -value };
    }
    const product = c.attempt((c): Amount | null => {
      const token = c.peek();
      if (token?.kind !== "number" && !(token?.kind === "word" && !token.possessive && wordNumber(token.value) !== undefined)) return null;
      const factor = parseCount(c);
      if (factor?.amount !== "fixed" || c.word("times") === null) return null;
      const of = parseAmountTerm(c);
      return of && { amount: "product", factors: [factor, of] };
    });
    if (product) return product;
    if (c.words("twice")) {
      const of = parseAmountTerm(c);
      if (!of) return null;
      return { amount: "twice", of };
    }
    if (c.words("half")) {
      const of = parseAmountTerm(c);
      if (!of) return null;
      // CR 107.1a: fractions must not acquire an invented rounding rule.
      // Oracle instructions state the direction when division can occur;
      // when it follows the whole instruction the step resolves it.
      const stated = c.attempt(c => { c.punct(","); return c.words("rounded") ? true : null; });
      if (!stated) return deferredHalf(of);
      const round = c.word("up", "down") as "up" | "down" | null;
      if (!round) return null;
      return { amount: "half", of, round };
    }
    const preventionQuantity = c.attempt((c): Amount | null => {
      c.word("the");
      return c.words("damage", "prevented", "this", "way")
        ? { amount: "prevention-event-quantity", quantity: "prevented" } : null;
    });
    if (preventionQuantity) return preventionQuantity;
    if (c.words("that", "much") || c.words("that", "many")) return { amount: "that-much" };
    const voteCount = parseVoteCountAmount(c) ?? parseSpeedAmount(c);
    if (voteCount) return voteCount;
    const diceResult = parseDiceResultAmount(c);
    if (diceResult) return diceResult;
    const difference = parseConditionDifference(c);
    if (difference) return difference;
    if (c.words("that", "number")) return { amount: "that-number" };
    const chosenNumber = c.attempt((c): Amount | null => {
      if (c.word("the") === null) return null;
      const last = c.word("last") !== null;
      return c.words("chosen", "number") ? { amount: "chosen-number", which: last ? "last-chosen" : "chosen" } : null;
    });
    if (chosenNumber) return chosenNumber;
    const quantity = parseQuantity(c, { parseObjectRef, parsePlayerRef, parsePossessivePlayer, isPluralPlayerRef, parseChosenColor: c => parseChosenColorRef(c, parseFilter) });
    if (quantity) return quantity;
    const attr = c.attempt(parseAttributeAmount);
    if (attr) return attr;
    const extremum = parseAttributeExtremum(c) ?? parseReferencedExtremum(c);
    if (extremum) return extremum;
    const opponentCount = parseOpponentCountAmount(c, { parsePlayerRef, isPluralPlayerRef, parsePlayerQualifiers });
    if (opponentCount) return opponentCount;
    const attackedPlayers = parseAttackedPlayerCountAmount(c);
    if (attackedPlayers) return attackedPlayers;
    const playerExtremum = parsePlayerExtremum(c, { parseFilter });
    if (playerExtremum) return playerExtremum;
    const aggregate = parseAggregateAmount(c, { parseObjectRef });
    if (aggregate) return aggregate;
    // "The total number of" counts one pooled set ("cards in all players'
    // hands"); the pooling is stated by the counted description itself.
    if (c.attempt((c) => (c.words("the", "number", "of") || c.words("the", "total", "number", "of") ? true : null))) {
      const kicks = parseKickCount(c, parseObjectRef);
      if (kicks) return kicks;
      const party = parsePartySize(c, "plural");
      if (party) return party;
      const symbols = parseManaSymbolCount(c, parseFilter);
      if (symbols) return symbols;
      const identity = c.attempt((c): Amount | null => {
        if (!c.words("colors", "in", "your") || c.possessive("commander", "commanders") === null
          || !c.words("color", "identity")) return null;
        return { amount: "commander-color-identity-count", whose: { player: "you" } };
      });
      if (identity) return identity;
      const doors = parseUnlockedDoorCount(c);
      if (doors) return doors;
      if (c.words("cards", "looked", "at", "while", "scrying", "this", "way")) return { amount: "event-quantity", event: "scry-looked-at", scope: "this-way" };
      const counters = c.attempt((c): Amount | null => {
        // Counter kinds are distinct from the number of counters (CR 122.1).
        if (c.isWord("different", "kinds", "types", "each", "of")) return null;
        const counter = c.isWord("counter", "counters") ? "any" : parseCounterSpec(c);
        if (!counter || c.word("counter", "counters") === null) return null;
        if (c.words("removed", "this", "way")) return { amount: "event-quantity", event: "counter-removal", counter, scope: "this-way" };
        if (c.word("on") !== null) {
          const on = parsePlayerRef(c) ?? parseObjectRef(c);
          // Counters exist on permanents and players; a following zone phrase
          // qualifies the enclosing selection, never this counted object.
          if (on && "ref" in on && on.ref === "that" && on.filter.zone) return c.fail("counted object without a zone qualifier");
          return on && { amount: "counter-count", counter, on };
        }
        // "Counters among permanents you control": the same total as the
        // counters on them; "among" always ranges over a group.
        if (c.word("among") !== null) {
          const on = parseObjectRef(c);
          return on && isPluralObjectRef(on) ? { amount: "counter-count", counter, on } : null;
        }
        // CR 122.1: player counters belong to that player, including
        // experience, poison, and energy counters. "Have" is current state;
        // past-tense possession needs an explicit history representation.
        const on = parsePlayerRef(c);
        // "Each player has" denotes separately evaluated values, not an
        // implicitly summed total. Wait for an explicit per-player binding.
        return on && !isPluralPlayerRef(on) && c.word("have", "has") !== null ? { amount: "counter-count", counter, on } : null;
      });
      if (counters) return counters;
      // "The number of spells you've cast this turn": completed actions.
      const history = parseHistoryUnit(c) ?? parseTimesCastUnit(c, true, { ref: "it" });
      if (history) return history;
      const countedAt = c.pos;
      let of = parseFilter(c);
      // "Reveal a creature card with mana value less than or equal to the
      // number of lands you control from among them": the pool qualifies the
      // enclosing selection, as a following zone phrase does for counters.
      if (of?.fromAmong) {
        const from = c.tokens.findIndex((token, index) => index >= countedAt && index < c.pos && token.kind === "word"
          && token.value === "from" && c.tokens[index + 1]?.kind === "word" && (c.tokens[index + 1] as { value: string }).value === "among");
        const counted = from > countedAt ? new Cursor(c.tokens.slice(countedAt, from)) : null;
        const narrowed = counted && parseFilter(counted);
        if (!counted || !narrowed || !counted.done() || narrowed.fromAmong) return null;
        c.pos = from;
        of = narrowed;
      }
      if (!of || hasCombatHistory(of)) return null;
      return { amount: "count", of };
    }
    const base = c.attempt(parseCount);
    if (base) return base;
    return c.fail("amount");
  });
}

/** CR 107.2: numeric information, including maxima/minima, remains symbolic
 * until evaluated. This is a value comparison, never an arbitrary choice of
 * one object with that value (ties are preserved by the consuming filter).
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parseAttributeExtremum(c: Cursor): Extract<Amount, { amount: "attribute-extremum" }> | null {
  return c.attempt(c => {
    c.word("the");
    const adjective = c.word("greatest", "highest", "least", "lowest");
    if (!adjective) return null;
    const attribute = c.words("mana", "value") ? "mana-value" : c.word("power", "toughness");
    if (attribute !== "mana-value" && attribute !== "power" && attribute !== "toughness") return null;
    // "has the least power or is tied for least power among …": the value
    // comparison already admits every tied object.
    const stat = attribute === "mana-value" ? ["mana", "value"] : [attribute];
    c.attempt(c => c.words("or", "is", "tied", "for", "the", adjective, ...stat)
      || c.words("or", "is", "tied", "for", adjective, ...stat) || null);
    // "The greatest mana value of a commander you own" is the extremum over the
    // objects that description matches, like "among commanders you own".
    const viaAmong = c.word("among") !== null;
    if (!viaAmong && !c.words("of", "a") && !c.words("of", "an")) return null;
    // CR 903.3: "your commanders" are the cards you own that have the
    // commander designation, in whatever zone they are.
    const commanders = viaAmong ? c.attempt((c): ObjectFilter | null => {
      const start = c.pos;
      return c.words("your", "commanders") ? c.mark({ commander: true, own: "you" }, start) : null;
    }) : null;
    if (commanders) return { amount: "attribute-extremum", extremum: adjective === "greatest" || adjective === "highest" ? "maximum" : "minimum", attribute, among: commanders };
    const first = parseFilter(c);
    const among = first && viaAmong ? (parsePooledFilter(c, first, parseFilter, false) ?? first) : first;
    return among && { amount: "attribute-extremum", extremum: adjective === "greatest" || adjective === "highest" ? "maximum" : "minimum", attribute, among };
  });
}

/** "the greatest power among them / those creatures": the extremum over
 * objects an earlier clause identified (CR 107.2). */
function parseReferencedExtremum(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    c.word("the");
    const adjective = c.word("greatest", "highest", "least", "lowest");
    const attribute = adjective && (c.words("mana", "value") ? "mana-value" : c.word("power", "toughness"));
    if (!adjective || (attribute !== "mana-value" && attribute !== "power" && attribute !== "toughness") || !c.word("among")) return null;
    const among = c.word("them") !== null ? { ref: "them" as const } : c.isWord("those") ? parseObjectRef(c) : null;
    if (!among || (among.ref !== "them" && !(among.ref === "that" && among.plural))) return null;
    return { amount: "referenced-extremum", extremum: adjective === "greatest" || adjective === "highest" ? "maximum" : "minimum", attribute, among };
  });
}

/** Possessive object phrases retain their referenced object, including target
 * identity when present. Only one explicitly singular object is supported;
 * plural possessors need distributive semantics, not an arbitrary singleton.
 * CR 109.4 and 608.2h keep controller information dependent on that object.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parsePossessiveObject(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    if (c.selfrefPossessive()) return { ref: "self" };
    if (c.word("its") !== null) return { ref: "it" };
    if (!c.isWord("this", "that", "target", "enchanted", "equipped", "the")) return null;
    // Split at the first possessive head only. Parsing a later possessive
    // would accidentally absorb a nested player's qualifier as the possessor.
    let offset = 0;
    while (true) {
      const token = c.peek(offset);
      if (!token || token.kind === "punct") return null;
      if (token.kind === "word" && token.possessive) break;
      offset++;
    }
    const head = c.peek(offset);
    if (head?.kind !== "word") return null;
    const tokens = c.tokens.slice(c.pos, c.pos + offset);
    tokens.push({ ...head, possessive: false });
    const subject = new Cursor(tokens);
    const of = parseObjectRef(subject);
    if (!of || !subject.done()) return null;
    const singular = of.ref === "this" || of.ref === "enchanted" || of.ref === "equipped" || of.ref === "amassed-army"
      || (of.ref === "that" && !of.plural && head.value === singularize(head.value))
      || (of.ref === "related" && of.number === "singular")
      || (of.ref === "target" && of.count.amount === "fixed" && of.count.value === 1 && !of.upTo
        && head.value === singularize(head.value));
    if (!singular) return null;
    c.pos += offset + 1;
    return of;
  });
}

/** "its power", "that creature's power", "enchanted player's life total" */
function parseAttributeAmount(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    const life = c.attempt((c): Amount | null => {
      const of = parsePossessivePlayer(c);
      if (of && c.words("starting", "life", "total")) return { amount: "starting-life-total", of };
      return of && c.words("life", "total") ? { amount: "life-total" as const, of } : null;
    });
    if (life) return life;
    // "the power of the exiled card" states the same value as "the exiled
    // card's power"; only one singular object has a single such value.
    const stated = c.attempt((c): Amount | null => {
      if (c.word("the") === null) return null;
      const attribute = c.words("mana", "value") ? "mana-value" : (c.word("power", "toughness") as "power" | "toughness" | null);
      if (!attribute || c.word("of") === null) return null;
      const of = parseObjectRef(c);
      const singular = of && (of.ref === "self" || of.ref === "it" || of.ref === "this" || of.ref === "enchanted" || of.ref === "equipped" || of.ref === "amassed-army"
        || (of.ref === "that" && !of.plural) || ((of.ref === "related" || of.ref === "choice-result") && of.number === "singular")
        || (of.ref === "target" && of.count.amount === "fixed" && of.count.value === 1 && !of.upTo));
      return of && singular ? { amount: "attribute", of, attribute } : null;
    });
    if (stated) return stated;
    const of = parsePossessiveObject(c);
    if (!of) return null;
    // CR 208.4b: "its base power" ignores effects and counters that only modify it.
    const base = c.word("base") !== null;
    const stat = !base && c.words("mana", "value")
      ? "mana-value"
      : (c.word("power", "toughness") as "power" | "toughness" | null);
    if (!stat) return null;
    const attribute = base ? (stat === "power" ? "base-power" : stat === "toughness" ? "base-toughness" : null) : stat;
    return attribute && { amount: "attribute", of, attribute };
  });
}

/** "equal to <amount>" tail used by damage/life effects. */
export function parseEqualTo(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    if (!c.words("equal", "to")) return null;
    const first = parseAmount(c);
    const second = first && c.attempt(c => {
      if (c.word("or") === null) return null;
      const second = parseAmount(c);
      return second && c.punct(",") && c.words("whichever", "is", "greater") ? second : null;
    });
    return second ? { amount: "greater-of", of: [first, second] } : first;
  });
}

// ---------------------------------------------------------------------------
// Comparisons
// ---------------------------------------------------------------------------

/** "3 or greater", "2 or less", "X", "less than 4", "exactly 2" */
/** An unrounded "half X" compared against: the exact half (CR 107.1a
 * concerns generated numbers; a comparison generates none). A stated
 * rounding keeps the ordinary amount. */
function parseExactHalf(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    if (c.word("half") === null) return null;
    const of = parseAmountTerm(c);
    if (!of || c.attempt(c => c.punct(",") && c.isWord("rounded") ? true : null) || c.isWord("rounded", "plus", "minus")) return null;
    return { amount: "half", of, round: "exact" };
  });
}

export function parseComparison(c: Cursor): Comparison | null {
  return c.attempt((c): Comparison | null => {
    const half = c.attempt((c): Comparison | null => {
      const op = c.words("less", "than", "or", "equal", "to") ? "le" : c.words("greater", "than", "or", "equal", "to") ? "ge"
        : c.words("less", "than") ? "lt" : c.words("greater", "than") ? "gt" : null;
      const value = op && parseExactHalf(c);
      return value ? { op, value } : null;
    });
    if (half) return half;
    if (c.words("at", "least")) {
      const value = parseAmount(c);
      return value && { op: "ge", value };
    }
    if (c.words("at", "most")) {
      const value = parseAmount(c);
      return value && { op: "le", value };
    }
    if (c.words("less", "than", "or", "equal", "to")) {
      const value = parseAmount(c);
      return value && { op: "le", value };
    }
    if (c.words("greater", "than", "or", "equal", "to")) {
      const value = parseAmount(c);
      return value && { op: "ge", value };
    }
    if (c.words("equal", "to")) {
      const value = parseAmount(c);
      return value && { op: "eq", value };
    }
    if (c.words("less", "than") || c.words("fewer", "than")) {
      const v = parseAmount(c);
      return v && { op: "lt", value: v };
    }
    if (c.words("greater", "than") || c.words("more", "than")) {
      const v = parseAmount(c);
      return v && { op: "gt", value: v };
    }
    if (c.words("exactly")) {
      const v = parseAmount(c);
      return v && { op: "eq", value: v };
    }
    const v = c.attempt(parseAmount);
    if (!v) return c.fail("comparison");
    if (c.attempt((c) => (c.word("or") !== null && c.word("greater", "more") !== null ? true : null)))
      return { op: "ge", value: v };
    if (c.attempt((c) => (c.word("or") !== null && c.word("less", "fewer") !== null ? true : null)))
      return { op: "le", value: v };
    return { op: "eq", value: v };
  });
}
