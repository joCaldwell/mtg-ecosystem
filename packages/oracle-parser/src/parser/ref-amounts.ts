// Counts, amounts, attribute extrema, possessive objects, and comparisons.

import type { Amount, Color, Comparison, ObjectFilter, ObjectRef } from "../ast.ts";
import { COLORS, singularize, wordNumber } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parseDiceResultAmount } from "./dice.ts";
import { endsQuantity, parseMeasured, parseUnit } from "./units.ts";
import { parsePlayerExtremum } from "./player-extrema.ts";
import { parseVoteCountAmount } from "./votes.ts";
import { parseSpeedAmount } from "./keyword-actions.ts";
import { deferredHalf } from "./half-amounts.ts";
import { parseConditionDifference } from "./condition-differences.ts";
import { parseChosenColorRef } from "./choices.ts";
import { parsePooledFilter } from "./pooled-counts.ts";
import { parseFilter } from "./ref-filters.ts";
import { isPluralPlayerRef, parsePossessivePlayer } from "./ref-players.ts";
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
    const between = parseDifferenceBetween(c);
    if (between) return between;
    if (c.words("that", "number")) return { amount: "that-number" };
    const chosenNumber = c.attempt((c): Amount | null => {
      if (c.word("the") === null) return null;
      const last = c.word("last") !== null;
      return c.words("chosen", "number") ? { amount: "chosen-number", which: last ? "last-chosen" : "chosen" } : null;
    });
    if (chosenNumber) return chosenNumber;
    const quantity = parseDevotion(c) ?? parseStated(c);
    if (quantity) return quantity;
    const attr = c.attempt(parseAttributeAmount);
    if (attr) return attr;
    const extremum = parseAttributeExtremum(c) ?? parseReferencedExtremum(c);
    if (extremum) return extremum;
    const playerExtremum = parsePlayerExtremum(c, { parseFilter });
    if (playerExtremum) return playerExtremum;
    // "The total number of" counts one pooled set ("cards in all players'
    // hands"); the pooling is stated by the counted description itself.
    if (c.words("the", "number", "of") || c.words("the", "total", "number", "of")) return parseUnit(c, { plural: true, objects: parseFilter });
    const base = c.attempt(parseCount);
    if (base) return base;
    return c.fail("amount");
  });
}

/** "The difference between its power and [its] toughness": the larger minus
 * the smaller, each measured once. */
function parseDifferenceBetween(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    if (!c.words("the", "difference", "between")) return null;
    const a = parseAmountTerm(c);
    if (!a || c.word("and") === null) return null;
    const other = a.amount === "attribute" && (a.attribute === "power" || a.attribute === "toughness")
      ? c.word(a.attribute === "power" ? "toughness" : "power") as "power" | "toughness" | null : null;
    const b = other && a.amount === "attribute" ? { ...a, of: c.alias(a.of), attribute: other } : parseAmountTerm(c);
    return b && { amount: "minus", a, b, absolute: true };
  });
}

/** CR 700.5 defines devotion only to one color or to a pair of colors.
 * Faction names and "hybrid" are not colors here and stay rejected instead of
 * becoming an unqualified symbol count. "That color" / "the chosen color" is
 * the one color an earlier instruction of this ability chose (608.2c). */
function parseDevotion(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    const who = parsePossessivePlayer(c);
    if (!who || isPluralPlayerRef(who) || !c.words("devotion", "to")) return null;
    const chosen = parseChosenColorRef(c, parseFilter);
    if (chosen) return { amount: "devotion", who, colors: chosen };
    const color = (c: Cursor) => c.attempt(c => {
      const word = c.anyWord()?.value;
      return word && COLORS.has(word) ? word as Color : null;
    });
    const first = color(c);
    if (!first) return c.fail("color");
    const second = c.attempt(c => c.word("and") !== null ? color(c) : null);
    return second === first ? null : { amount: "devotion", who, colors: second ? [first, second] : [first] };
  });
}

/** "The [total] [amount of] life you gained", "that excess damage", "the
 * total power of creatures you control", "their total mana value". */
function parseStated(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    // No printed scope: the event an earlier clause of the sentence tested
    // (CR 120.3, 120.4a, 120.10). A following "from"/"without" belongs to the
    // enclosing description ("... less than or equal to that damage from your hand").
    if (c.word("that") !== null) {
      const measure = c.word("excess") !== null ? "excess" : "dealt";
      return c.word("damage") !== null && (endsQuantity(c) || measure === "dealt" && c.isWord("from", "without"))
        ? { amount: "event-quantity", event: "damage", measure, scope: "contextual" } : null;
    }
    // "Their total power" sums the objects "they" stand for: players have no
    // power, toughness or mana value.
    const their = c.word("their") !== null;
    const the = !their && c.word("the") !== null;
    const total = c.word("total") !== null;
    const attribute = total ? c.words("mana", "value") ? "mana-value" : c.word("power", "toughness") as "power" | "toughness" | null : null;
    if (attribute && their) return { amount: "attribute-sum", attribute, among: { ref: "them" } };
    if (attribute) {
      if (c.word("of") === null) return null;
      const cast = attribute === "mana-value" && c.attempt((c): Amount | null => {
        const start = c.pos;
        if (!c.words("other", "spells") || !c.words("you've", "cast", "this", "turn") && !c.words("you", "have", "cast", "this", "turn")) return null;
        return { amount: "happened", of: c.mark({ act: "cast", who: c.mark({ player: "you" }, start + 2, start + 3), measure: "mana-value",
          excluding: { ref: "this", noun: "spell" }, during: "this-turn" }, start) };
      });
      if (cast) return cast;
      const among = parseObjectRef(c);
      return among && { amount: "attribute-sum", attribute, among };
    }
    // Every measured quantity already is the total of its matching events.
    if (!the) return null;
    c.words("amount", "of");
    return parseMeasured(c);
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

const OPERATORS: readonly [Comparison["op"], ...string[]][] = [
  ["le", "equal", "to", "or", "less", "than"], ["ge", "equal", "to", "or", "greater", "than"],
  ["ge", "at", "least"], ["le", "at", "most"], ["eq", "exactly"], ["eq", "equal", "to"],
  ["le", "less", "than", "or", "equal", "to"], ["ge", "greater", "than", "or", "equal", "to"],
  ["lt", "less", "than"], ["lt", "fewer", "than"], ["gt", "greater", "than"], ["gt", "more", "than"],
];

/** "3 or greater", "2 or less", "X", "less than 4", "exactly 2". */
export function parseComparison(c: Cursor): Comparison | null {
  return c.attempt((c): Comparison | null => {
    const op = OPERATORS.find(([, ...words]) => c.words(...words))?.[0];
    if (op) {
      const value = parseExactHalf(c) ?? parseAmount(c);
      // "At least 10 greater than your starting life total" raises the bound.
      const over = value && op === "ge" ? c.attempt(c => c.word("greater", "more") !== null && c.word("than") !== null ? parseAmount(c) : null) : null;
      return value && { op, value: over ? { amount: "plus", a: over, b: value } : value };
    }
    const value = parseAmount(c);
    if (!value) return c.fail("comparison");
    const bound = c.attempt(c => c.word("or") !== null ? c.word("greater", "more", "less", "fewer") : null);
    return { op: bound === null ? "eq" : bound === "greater" || bound === "more" ? "ge" : "le", value };
  });
}
