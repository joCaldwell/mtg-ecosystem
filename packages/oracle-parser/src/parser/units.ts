// What a printed quantity counts: the words after "for each" and after "the
// number of", and the measured life, damage and mana after "the amount of".
// Every unit is one number (CR 107.1, 107.3). It multiplies a quantity inside
// one instruction and never repeats the instruction.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Amount, Color, CounterSpec, EventQuantity, ObjectFilter, ObjectRef, PlayerRef } from "../ast.ts";
import { COLORS, wordNumber } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { looksBackAtCombat, parseDamageTotal, parseHappenedUnit, parseLifeChanged } from "./happened.ts";
import { isPluralObjectRef } from "./quantified-selections.ts";
import { CONDITION_GRAMMAR } from "./ref-conditions.ts";
import { parseCounterSpec, parseFilter, parseObjectRef, parsePossessiveObject } from "./refs.ts";
import { isPluralPlayerRef, parsePlayerQualifiers, parsePlayerRef } from "./ref-players.ts";

export interface UnitOptions {
  /** "The number of <units>" rather than "for each <unit>". */
  plural?: boolean;
  /** What "it" denotes in "each time it's been cast". */
  it?: Parameters<typeof parseHappenedUnit>[3];
  /** Reads the description when the unit is a matching object. Without it,
   * objects are left to a caller that keeps them as a set. */
  objects?: (c: Cursor) => ObjectFilter | null;
}

export function parseUnit(c: Cursor, { plural = false, it, objects }: UnitOptions = {}): Amount | null {
  return parsePlayers(c, plural)
    ?? parseHappenedUnit(c, CONDITION_GRAMMAR, plural, it)
    ?? parseKeywordUnit(c, plural)
    ?? (plural ? null : parseMeasured(c, true))
    ?? parseCounters(c, plural)
    ?? parseDistinct(c, plural)
    ?? (objects ? parseObjects(c, objects) : null);
}

/** CR 102.2-102.3: opponents a player has, players who meet a description,
 * every player still in the game (102.1, 104.3a) or those who lost it. */
function parsePlayers(c: Cursor, plural: boolean): Amount | null {
  return c.attempt((c): Amount | null => {
    const start = c.pos;
    // "Each of your opponents who …" is each opponent who … (CR 102.2).
    const yours = plural ? c.word("your") !== null : c.words("of", "your");
    const opponents = c.word(plural || yours ? "opponents" : "opponent") !== null;
    if (!opponents && (yours || c.word(plural ? "players" : "player") === null)) return null;
    // One player's own opponents: a quantified player would need a
    // per-player or summed reading that nothing prints.
    const holder = opponents && !yours ? c.attempt(c => {
      const who = parsePlayerRef(c);
      return who && !isPluralPlayerRef(who) && c.word("have", "has") !== null ? who : null;
    }) : null;
    if (holder) return { amount: "opponent-count", who: holder };
    if (!opponents && c.words("who", plural ? "have" : "has", "lost", "the", "game")) return { amount: "lost-player-count" };
    const base = c.mark({ player: opponents ? "each-opponent" : "each-player" } as PlayerRef, start);
    if (!opponents && (plural ? c.words("in", "the", "game") : c.isPunct("."))) return { amount: "player-count", of: base };
    const filter = parsePlayerQualifiers(c, base);
    return filter && { amount: "player-count", of: { player: "filtered", base, filter } };
  });
}

/** Units a keyword or a game rule defines. */
function parseKeywordUnit(c: Cursor, plural: boolean): Amount | null {
  return c.attempt((c): Amount | null => {
    // CR 702.33, 702.140d: "time it was kicked", "times this creature has mutated".
    if (c.word(plural ? "times" : "time") !== null) {
      const of = parseObjectRef(c);
      if (!of || !["it", "self", "this", "that"].includes(of.ref)) return null;
      return c.words("has", "mutated") ? { amount: "mutation-count", of } : c.words("was", "kicked") ? { amount: "kicker-count", of } : null;
    }
    // CR 700.8a: the game computes the size of a party, from zero to four. It
    // is no count of the Clerics, Rogues, Warriors and Wizards controlled.
    if (c.words(plural ? "creatures" : "creature", "in", "your", "party")) return { amount: "party-size", who: { player: "you" } };
    // CR 701.22a: each card the scry action looked at.
    if (c.words(plural ? "cards" : "card", "looked", "at", "while", "scrying", "this", "way")) return { amount: "event-quantity", event: "scry-looked-at", scope: "this-way" };
    // CR 705.2: the flips won in the coin-flip instruction this refers to.
    if (c.word(plural ? "flips" : "flip") !== null) return c.word("you") !== null && c.word("won", "win") !== null
      ? { amount: "event-quantity", event: "coin-flip", result: "win", who: { player: "you" }, scope: "contextual" } : null;
    if (plural && c.words("colors", "in", "your")) return c.possessive("commander", "commanders") !== null && c.words("color", "identity")
      ? { amount: "commander-color-identity-count", whose: { player: "you" } } : null;
    // CR 709.5c.
    if (plural && c.words("unlocked", "doors", "among")) {
      const among = parseFilter(c);
      return among?.subtypes?.includes("Room") ? { amount: "unlocked-door-count", among } : null;
    }
    // Chroma (CR 207.2c): a hybrid or Phyrexian symbol is a symbol of each of
    // its colors (107.4e-f). This is not devotion (700.5).
    const color = c.anyWord()?.value;
    if (!color || !COLORS.has(color) || !c.words("mana", plural ? "symbols" : "symbol", "in", "the", "mana", "costs", "of")) return null;
    const among = parseFilter(c);
    return among && !among.relation ? { amount: "mana-symbols", color: color as Color, in: among } : null;
  });
}

/** A kind word that makes the phrase something else: a kind iterator ("each
 * kind of counter"), a group size ("each five counters") or a contrast. */
const NOT_A_KIND = new Set(["kind", "kinds", "type", "types", "of", "each", "other", "additional", "different"]);

/** CR 122.1: counters are no objects. A holder's counters, all of the counters
 * of a group added together (`total`), or those the stated removal actually
 * removed (608.2h). */
function parseCounters(c: Cursor, plural: boolean): Amount | null {
  return c.attempt((c): Amount | null => {
    const noun = plural ? ["counter", "counters"] : ["counter"];
    const counter: CounterSpec | "any" | null = c.isWord(...noun) ? "any" : parseCounterSpec(c);
    if (!counter || c.word(...noun) === null) return null;
    if (counter !== "any" && counter.type.split(" ").some(word => NOT_A_KIND.has(word) || wordNumber(word) !== undefined)) return null;
    if (c.words("removed", "this", "way")) return { amount: "event-quantity", event: "counter-removal", counter, scope: "this-way" };
    const held = (on: ObjectRef | PlayerRef, total: boolean): Amount => ({ amount: "counter-count", counter, on, ...(total ? { total: true as const } : {}) });
    const among = c.word("among") !== null;
    if (among || c.word("on") !== null) {
      if (among && c.words("players", "and", "permanents"))
        return { amount: "plus", a: held({ player: "each-player" }, true), b: held({ ref: "each", filter: { cls: "permanent" } }, true) };
      // "On each opponent" denotes separately evaluated values, not a sum.
      if (c.isWord("each")) return null;
      const player = among ? null : parsePlayerRef(c);
      if (player) return isPluralPlayerRef(player) ? null : held(player, false);
      const on = parseObjectRef(c);
      if (!on || on.ref === "filter") return null;
      // A following zone phrase qualifies the enclosing selection: counters
      // are on permanents and players.
      if (on.ref === "that" && on.filter.zone) return c.fail("counted object without a zone qualifier");
      if (among && !isPluralObjectRef(on)) return null;
      // "On them" may speak of each of them in turn; a described group is summed.
      return held(on, on.ref === "each" || on.ref === "all");
    }
    // "Your opponents have" is collective possession; "each player has" is not.
    if (c.words("your", "opponents", "have")) return held({ player: "each-opponent" }, true);
    const on = parsePlayerRef(c);
    return on && !isPluralPlayerRef(on) && c.word("have", "has") !== null ? held(on, false) : null;
  });
}

const CHARACTERISTICS = [
  [["basic", "land", "type"], ["basic", "land", "types"], "basic-land-type"],
  [["kind", "of", "counter"], ["kinds", "of", "counters"], "counter-kind"],
  [["card", "type"], ["card", "types"], "card-type"],
  [["permanent", "type"], ["permanent", "types"], "permanent-type"],
  [["creature", "type"], ["creature", "types"], "creature-type"],
  [["mana", "value"], ["mana", "values"], "mana-value"],
  [["power"], ["powers"], "power"],
  [["color"], ["colors"], "color"],
] as const;

/** Different values rather than objects (CR 105.2c, 110.4, 205.2b, 205.3,
 * 305.6). A singular descriptor still counts the distinct values, not one
 * representative. */
function parseDistinct(c: Cursor, plural: boolean): Amount | null {
  return c.attempt((c): Amount | null => {
    // CR 201.2b: the counted set is the stated objects themselves.
    if (c.words("differently", "named")) {
      const among = parseObjectRef(c);
      return among && (among.ref === "each" || among.ref === "all") ? { amount: "distinct-count", characteristic: "name", among } : null;
    }
    // "For each of its colors": the colors that one object is (CR 105.2).
    if (!plural && c.word("of") !== null) {
      const among = parsePossessiveObject(c);
      return among && c.word("colors") !== null ? { amount: "distinct-count", characteristic: "color", among } : null;
    }
    c.word("different");
    const characteristic = CHARACTERISTICS.find(([one, many]) => c.words(...(plural ? many : one)))?.[2];
    if (!characteristic) return null;
    if (characteristic === "color" && c.words("of", "mana", "spent", "to", "cast")) {
      const what = parseObjectRef(c);
      return what && { amount: "mana-spent", what, quantity: "distinct-colors" };
    }
    // "The number of colors that spell is": the same value for one object.
    const is = characteristic === "color" && plural && c.attempt(c => {
      const of = parseObjectRef(c);
      return of && (of.ref === "it" || (of.ref === "that" && !of.plural)) && c.word("is") !== null ? of : null;
    });
    if (is) return { amount: "distinct-count", characteristic, among: is };
    const among = c.word("among") !== null ? parseObjectRef(c) : null;
    return among && { amount: "distinct-count", characteristic, among };
  });
}

/** The matching objects themselves. */
function parseObjects(c: Cursor, read: (c: Cursor) => ObjectFilter | null): Amount | null {
  return c.attempt((c): Amount | null => {
    const start = c.pos;
    let of = read(c);
    // "The number of lands you control from among them": the pool qualifies
    // the enclosing selection, as a following zone phrase does for counters.
    if (of?.fromAmong) {
      const from = c.tokens.findIndex((token, index) => index >= start && index < c.pos && token.kind === "word" && token.value === "from"
        && c.tokens[index + 1]?.kind === "word" && (c.tokens[index + 1] as { value: string }).value === "among");
      const counted = from > start ? new Cursor(c.tokens.slice(start, from)) : null;
      of = counted && read(counted);
      if (!counted?.done() || of?.fromAmong) return null;
      c.pos = from;
    }
    return of && !looksBackAtCombat(of) ? { amount: "count", of } : null;
  });
}

// ---------------------------------------------------------------------------
// Life, damage and mana: measured, not counted
// ---------------------------------------------------------------------------

/** An event quantity without a printed scope refers to an event established
 * by its context. Reject a following clause that would give it a different
 * scope ("this turn", "when it entered", "so far", "by sources ...") rather
 * than silently dropping that scope. */
export function endsQuantity(c: Cursor): boolean {
  return c.done() || c.peek()?.kind === "punct" || c.isWord("rounded", "plus", "minus", "until", "to");
}

/** Whose life or payment it was. Perfect and simple past name the same
 * completed events; a quantified group would need its own reading. */
function parseWhose(c: Cursor): PlayerRef | null {
  return c.attempt((c): PlayerRef | null => {
    if (c.word("you've") !== null) return { player: "you" };
    if (c.word("they've") !== null) return { player: "they" };
    const who = parsePlayerRef(c);
    if (!who || isPluralPlayerRef(who)) return null;
    c.word("have", "has");
    return who;
  });
}

/** What was measured and in which event: "life you gained this turn",
 * "excess damage dealt to it this way", "mana spent to cast it", "{E} paid
 * this way". After "for each" life is printed as "1 life"; the other stuffs
 * are counted by the piece already. */
export function parseMeasured(c: Cursor, unit = false): Amount | null {
  return c.attempt((c): Amount | null => {
    const spent = parseSpent(c);
    if (spent) return spent;
    // CR 107.14: energy actually paid.
    if (c.attempt(c => c.symbol() === "E" ? true : null)) return c.words("paid", "this", "way") ? { amount: "event-quantity", event: "energy-paid", scope: "this-way" } : null;
    if (c.word("mana") !== null) return c.attempt((c): Amount | null => {
      const who = c.isWord("paid") ? null : parseWhose(c);
      return c.words("paid", "this", "way") ? { amount: "event-quantity", event: "mana-paid", ...(who ? { who } : {}), scope: "this-way" } : null;
    });
    if (unit && c.number() !== 1) return null;
    if (c.isWord("life")) return parseLife(c);
    return parseDamageTotal(c, CONDITION_GRAMMAR) ?? parseDamage(c);
  });
}

/** CR 601.2f, 609.4b: units of mana actually spent, optionally only those one
 * kind of source produced (106.3), never the cost or the mana value. {S} is
 * mana from snow sources (107.4h). */
function parseSpent(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    const quantity = c.word("mana") !== null ? "total" : c.symbol() === "S" ? "snow" : null;
    if (!quantity) return null;
    const source = quantity === "total" && c.word("from") !== null ? c.word("a", "an") !== null && parseFilter(c) : undefined;
    if (source === false || source === null) return null;
    c.words("that", "was");
    const what = c.words("spent", "to", "cast") ? parseObjectRef(c) : null;
    return what && { amount: "mana-spent", what, quantity, ...(source ? { source } : {}) };
  });
}

/** Life paid or lost to damage is life lost (CR 119.2-119.4). */
function parseLife(c: Cursor): Amount | null {
  c.word("life");
  // "The life paid as it entered" (CR 607.2g).
  if (c.words("paid", "as")) {
    const of = parseObjectRef(c);
    return of && ["self", "this", "it"].includes(of.ref) && c.word("entered") !== null ? { amount: "entry-payment", of, paid: "life" } : null;
  }
  return parseLifeChanged(c, { ...CONDITION_GRAMMAR, isPluralPlayerRef }) ?? c.attempt((c): Amount | null => {
    const who = c.isWord("gained", "lost") ? undefined : parseWhose(c);
    const change = who === null ? null : c.word("gained", "lost") as "gained" | "lost" | null;
    const scope = change && (c.words("this", "way") ? "this-way" : who && endsQuantity(c) ? "contextual" : null);
    return scope && { amount: "event-quantity", event: "life-change", change: change!, ...(who ? { who } : {}), scope };
  });
}

/** "[Excess] damage [<source>] dealt [to <recipient>]" and its event. Damage
 * that was prevented or replaced was not dealt (CR 120.3-120.4, 615.6). */
function parseDamage(c: Cursor): Amount | null {
  return c.attempt((c): Amount | null => {
    type Damage = Extract<EventQuantity, { event: "damage" }>;
    const measure = c.word("excess") !== null ? "excess" : "dealt";
    if (c.word("damage") === null) return null;
    // Only an already identified object can be a participant of an earlier
    // event; a fresh quantified description would be a different query.
    const participant = (c: Cursor): ObjectRef | null => c.attempt(c => {
      const what = parseObjectRef(c);
      return what && ["self", "this", "it", "them", "that", "enchanted", "equipped"].includes(what.ref) ? what : null;
    });
    const by = c.isWord("dealt") ? undefined : participant(c);
    if (by === null || c.word("dealt") === null) return null;
    let to: Damage["to"];
    if (c.word("to") !== null) {
      to = c.attempt(c => {
        const who = parsePlayerRef(c);
        return who && !isPluralPlayerRef(who) ? who : null;
      }) ?? participant(c) ?? undefined;
      if (!to) return null;
    }
    const scope = c.words("this", "way") ? "this-way" : endsQuantity(c) ? "contextual" : null;
    return scope && { amount: "event-quantity", event: "damage", measure, ...(by ? { by } : {}), ...(to ? { to } : {}), scope };
  });
}
