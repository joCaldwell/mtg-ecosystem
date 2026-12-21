// Battlefield-entry changes apply to the entering event itself (CR 614.1c–d,
// 614.12, 122.6, 303.4f–h, 508.4), never later counter/attachment instructions.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Amount, BattlefieldEntryModifiers, Condition, Effect, GainedAbility, ObjectFilter, ObjectRef, PlayerRef, StaticEffect } from "../ast.ts";
import type { Cursor } from "./cursor.ts";
import { parseCostList } from "./costs.ts";
import { isPluralPlayerRef, parseAmount, parseCondition, parseCount, parseCounterSpec, parseEqualTo, parseObjectRef, parsePlayerRef, parseZoneRef } from "./refs.ts";
import { parseStaticUntapSuppression } from "./untap.ts";
import { bindOtherExclusion } from "./other-exclusion.ts";
import { parseEligibleCardRef } from "./permissions.ts";
import { parseAggregateCount } from "./aggregates.ts";
import { parseOpponentUnit } from "./player-counts.ts";
import { parsePartySize } from "./quantities.ts";
import { parseCommanderCastUnit } from "./history-amounts.ts";

type EntryDetails = Pick<Extract<Effect, { effect: "move-zone" }>, "tapped" | "controller" | "from" | "entry">;
type EntryCounter = NonNullable<BattlefieldEntryModifiers["counters"]>[number];

/** CR 508.4: only the named player's own planeswalkers are alternatives. */
export function planeswalkerAlternative(c: Cursor, defender: PlayerRef | ObjectRef): boolean {
  return "player" in defender && defender.player === "that-player"
    && c.words("or", "a", "planeswalker", "they", "control");
}

/** A source zone absorbed by the object selector is still an explicit source
 * declaration; a second trailing source must not override or conjoin it. */
export function hasExplicitSourceZone(ref: ObjectRef): boolean {
  if (ref.ref === "card-extraction-group") return ref.source?.kind === "zone"
    || ref.members.some(member => hasExplicitSourceZone({ ref: "filter", ...member }));
  const filterHasZone = (filter: ObjectFilter): boolean => Boolean(filter.zone ||
    filter.allOf?.some(filterHasZone) || filter.anyOf?.some(filterHasZone));
  if ("filter" in ref && filterHasZone(ref.filter)) return true;
  if (ref.ref === "library-cards" || ref.ref === "graveyard-cards" || ref.ref === "zone-cards") return true;
  return ref.ref === "from-pool" && hasExplicitSourceZone(ref.pool);
}

function entryCounter(c: Cursor, died?: ObjectRef): EntryCounter | null {
  return c.attempt(c => {
    const article = c.isWord("a", "an");
    const count = parseCount(c);
    if (!count) return null;
    const fewer = c.word("fewer") !== null;
    if (fewer && (!died || article || count.amount !== "fixed" || count.value < 1)) return null;
    const additional = !fewer && c.word("additional") !== null;
    const counter = parseCounterSpec(c);
    if (!counter || c.word("counter", "counters") === null) return null;
    // CR 122.2, 603.10a: count the counters before death. The card being
    // returned is a new object in its owner's graveyard and has no counters.
    if (died && fewer) return { counter, count: { amount: "minus",
      a: { amount: "counter-count-before-zone-change", counter, of: died, event: "dies" }, b: count } };
    return { count, counter, ...(additional ? { additional: true } : {}) };
  });
}

function counters(c: Cursor, died?: ObjectRef): EntryCounter[] | null {
  return c.attempt(c => {
    if (c.word("with") === null) return null;
    // "with a number of +1/+1 counters on it equal to that result": one
    // object's counters, the amount determined as it moves.
    const numbered = c.attempt((c): EntryCounter[] | null => {
      if (!c.words("a", "number", "of")) return null;
      const counter = parseCounterSpec(c);
      if (!counter || c.word("counters") === null || !c.words("on", "it")) return null;
      const count = parseEqualTo(c);
      return count ? [{ count, counter }] : null;
    });
    if (numbered) return numbered;
    const first = entryCounter(c, died);
    if (!first) return null;
    const results = [first];
    while (true) {
      const next = c.attempt(c => {
        c.punct(",");
        if (c.word("and") === null) return null;
        return entryCounter(c);
      });
      if (!next) break;
      results.push(next);
    }
    if (c.word("on") === null) return null;
    const pronoun = c.word("it", "them");
    if (!pronoun || (first.count.amount === "minus" && first.count.a.amount === "counter-count-before-zone-change" && pronoun !== "it")) return null;
    return results;
  });
}

function singular(ref: ObjectRef | PlayerRef): boolean {
  if ("player" in ref) return !isPluralPlayerRef(ref);
  if (["self", "this", "it", "enchanted", "equipped"].includes(ref.ref)) return true;
  if (ref.ref === "that") return !ref.plural;
  if (ref.ref === "related") return ref.number === "singular";
  return "count" in ref && ref.count?.amount === "fixed" && ref.count.value === 1 && !("upTo" in ref && ref.upTo);
}

/** Called immediately after a battlefield destination. Does not consume the
 * separator of a following instruction. Every modifier belongs to one move. */
export function parseBattlefieldEntryDetails(c: Cursor, died?: ObjectRef): EntryDetails | null {
  return c.attempt(c => {
    const details: EntryDetails = {};
    const entry: BattlefieldEntryModifiers = {};
    for (;;) {
      const joined = c.attempt(c => c.word("and") !== null && c.isWord("tapped", "attacking", "blocking", "attached", "with", "transformed", "converted", "face") ? true : null);
      if (c.isWord("transformed", "converted")) {
        // CR 712.11a: enters with its back face up.
        if (entry.face) return null;
        entry.face = c.word("transformed", "converted") as "transformed" | "converted";
      } else if (c.isWord("face")) {
        // CR 708.2–3: turned face down before entering; "face up" is not a modifier.
        if (entry.faceDown || !c.words("face", "down")) return null;
        entry.faceDown = {};
      } else if (c.word("tapped") !== null) {
        if (details.tapped) return null;
        details.tapped = true;
      } else if (c.word("under") !== null) {
        if (details.controller) return null;
        // "under the control of that card's owner": each card's own owner (CR 108.3).
        if (c.attempt(c => c.words("the", "control", "of", "that") && c.possessive("card") !== null && c.word("owner") !== null ? true : null)) {
          details.controller = "owner";
          continue;
        }
        if (c.word("your") !== null) details.controller = "you";
        else if (c.word("its", "their") !== null && c.possessive("owner", "owners") !== null) details.controller = "owner";
        else return null;
        if (c.word("control") === null) return null;
      } else if (c.word("from") !== null) {
        if (details.from) return null;
        const from = parseZoneRef(c);
        if (!from) return null;
        details.from = from;
      } else if (c.isWord("with")) {
        if (entry.counters) return null;
        const parsed = counters(c, died);
        if (!parsed) return null;
        entry.counters = parsed;
      } else if (c.word("attached") !== null) {
        if (entry.attachedTo || c.word("to") === null) return null;
        const to = parsePlayerRef(c) ?? parseObjectRef(c);
        // Plural sets require allocation per Aura/Equipment; they are not a
        // single common attachment destination (e.g. Storm Herald).
        if (!to || !singular(to)) return null;
        entry.attachedTo = to;
      } else if (c.word("attacking") !== null) {
        if (entry.attacking) return null;
        const defender = parsePlayerRef(c) ?? parseObjectRef(c);
        if (defender && !singular(defender)) return null;
        entry.attacking = defender ? { defender } : { choice: "entering-controller" };
        if ("defender" in entry.attacking && planeswalkerAlternative(c, entry.attacking.defender))
          entry.attacking.orPlaneswalkerTheyControl = true;
      } else if (c.word("blocking") !== null) {
        // CR 509.4: only a named attacking creature (the controller otherwise chooses).
        if (entry.blocking) return null;
        const blocked = parseObjectRef(c);
        if (!blocked || !singular(blocked)) return null;
        entry.blocking = blocked;
      } else {
        if (joined) return null;
        break;
      }
    }
    // CR 712.12a: a face-down double-faced permanent cannot also be transformed.
    if (entry.face && entry.faceDown) return null;
    return { ...details, ...(Object.keys(entry).length ? { entry } : {}) };
  });
}

/** CR 614.12a: pay/reveal choices happen before entering. The declined branch
 * changes the entry event, and cannot be represented as a resolving tap. */
export function parseEntryChoice(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    if (c.word("as") === null) return null;
    const what = parseObjectRef(c);
    if (!what || (what.ref !== "self" && what.ref !== "this") || c.word("enters") === null) return null;
    c.words("the", "battlefield");
    if (!c.punct(",") || !c.words("you", "may")) return null;
    const costs = parseCostList(c);
    if (!costs || !costs.every(cost => cost.cost === "pay-life" || cost.cost === "reveal" || cost.cost === "behold") || !c.punct(".")) return null;
    if (!c.words("if", "you", "don't") || !c.punct(",")) return null;
    const repeated = parseObjectRef(c);
    if (!repeated || !(repeated.ref === "it" || JSON.stringify(repeated) === JSON.stringify(what))) return null;
    if (c.word("enters") === null) return null;
    c.words("the", "battlefield");
    if (c.word("tapped") === null) return null;
    c.punct(".");
    if (!c.done()) return null;
    return { static: "entry-choice", what, who: { player: "you" }, costs, declined: { tapped: true } };
  });
}

function multiplier(c: Cursor, subject: ObjectRef): Amount | null {
  return c.attempt(c => {
    const aggregate = c.attempt(c => c.word("each") !== null
      ? parseAggregateCount(c, { parseObjectRef }, { singular: true }) : null);
    const kicks = aggregate ? null : c.attempt((c): Amount | null => {
      if (!c.words("each", "time")) return null;
      const of = c.word("it", "he", "she") !== null ? subject : parseObjectRef(c);
      return of && c.words("was", "kicked") ? { amount: "kicker-count", of } : null;
    });
    const counterCount = aggregate || kicks ? null : c.attempt((c): Amount | null => {
      if (c.word("each") === null || c.isWord("different", "kind", "type", "color")) return null;
      const counter = c.isWord("counter", "counters") ? "any" : parseCounterSpec(c);
      if (!counter || c.word("counter", "counters") === null) return null;
      // "for each counter removed this way": the counters an instruction of
      // the same replacement removed (CR 614.12, 608.2c).
      if (c.words("removed", "this", "way")) return { amount: "event-quantity", event: "counter-removal", counter, scope: "this-way" };
      if (c.word("on", "among") === null) return null;
      const on = parseObjectRef(c);
      return on ? { amount: "counter-count", counter, on } : null;
    });
    const players = aggregate || kicks || counterCount ? null : c.attempt(c => c.word("each") !== null
      ? parseOpponentUnit(c, { parsePlayerRef, isPluralPlayerRef }) ?? parsePartySize(c, "singular") ?? parseCommanderCastUnit(c) : null);
    let result: Amount;
    if (aggregate || kicks || counterCount || players) result = (aggregate ?? kicks ?? counterCount ?? players)!;
    else {
      const ref = parseEligibleCardRef(c, { distributive: true });
      if (ref?.ref !== "each") return null;
      const filter = bindOtherExclusion(ref.filter, subject);
      if (!filter) return null;
      result = { amount: "count", of: filter };
    }
    if (c.attempt(c => c.word("and") !== null && c.isWord("each") ? true : null)) {
      const next = multiplier(c, subject);
      if (!next) return null;
      return { amount: "plus", a: result, b: next };
    }
    return result;
  });
}

/** Entry quantities are evaluated as the permanent would enter (614.12),
 * including originating-spell kicker history (400.7d, 702.33). */
export function parseStaticEntryCounters(c: Cursor, parseAbilities?: AbilityListParser): StaticEffect | null {
  return c.attempt(c => {
    const what = parseObjectRef(c);
    if (!what || c.word("enters", "enter") === null) return null;
    c.words("the", "battlefield");
    return parseEntryWith(c, what, parseAbilities);
  });
}

/** CR 702.138c: "[This permanent] escapes with [counters]" means "If this
 * permanent escaped, it enters with [those counters]". Only the plain
 * counter form; its own trailing condition or added abilities are rejected. */
export function parseStaticEscapeCounters(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    const what = parseObjectRef(c);
    if (!what || (what.ref !== "self" && what.ref !== "this") || c.word("escapes") === null) return null;
    const entry = parseEntryWith(c, what);
    if (entry?.static !== "enters-with-counters" || entry.condition || entry.multiplier || entry.bindings) return null;
    return { ...entry, condition: { condition: "keyword-choice", keyword: "escape", what }, conditionKind: "if" };
  });
}

type AbilityListParser = (c: Cursor) => GainedAbility[] | null;

/** "with <counters> on it[, where X is …][ and with <abilities>]", after the
 * entering subject. Several counter kinds, and abilities the permanent
 * enters with, are separate parts of the same entry event (CR 614.1c). */
function parseEntryWith(c: Cursor, what: ObjectRef, parseAbilities?: AbilityListParser): StaticEffect | null {
  return c.attempt((c): StaticEffect | null => {
    if (c.word("with") === null) return null;
    let dynamic = c.words("a", "number", "of");
    if (!dynamic) {
      // "with +1/+1 counters on it equal to N" is the same as "a number of
      // +1/+1 counters on it equal to N": the plural count is the amount.
      const start = c.pos;
      c.word("additional");
      dynamic = parseCounterSpec(c) !== null && c.word("counters") !== null
        && c.word("on") !== null && c.word("it", "him", "her", "them") !== null && c.isWord("equal");
      c.pos = start;
    }
    // "with twice X +1/+1 counters" (the doubled value of X) and "with an
    // additional X +1/+1 counters" (X more than it would otherwise get).
    const lead = dynamic ? null : c.attempt((c): { count: Amount; additional: boolean } | null => {
      const twice = c.word("twice") !== null;
      const additional = !twice && c.words("an", "additional");
      return (twice || additional) && c.word("x") !== null
        ? { count: twice ? { amount: "twice", of: { amount: "x" } } : { amount: "x" }, additional } : null;
    });
    let count = dynamic ? null : lead ? lead.count : parseCount(c);
    if (!dynamic && !count) return null;
    const additional = lead ? lead.additional : c.word("additional") !== null;
    const counter = parseCounterSpec(c);
    if (!counter || c.word("counter", "counters") === null) return null;
    // "two +1/+1 counters and a lifelink counter on it" (Dust Animus)
    const more: EntryCounter[] = [];
    while (!dynamic) {
      const next = c.attempt(c => {
        const comma = c.punct(",");
        if (c.word("and") === null && !comma) return null;
        return entryCounter(c);
      });
      if (!next) break;
      more.push(next);
    }
    if (c.word("on") !== null && c.word("it", "him", "her", "them") === null) return null;
    if (dynamic) count = parseEqualTo(c);
    if (!count) return null;
    const repeated = c.word("for") !== null ? multiplier(c, what) : undefined;
    if (repeated === null) return null;
    // "a +1/+1 counter on it for each other red creature you control and a
    // +1/+1 counter on it for each other green creature you control": each
    // part carries its own multiplier, so no multiplier is shared.
    const multiplied: StaticEffect[] = [];
    while (repeated && !more.length) {
      const next = c.attempt((c): StaticEffect | null => {
        if (c.word("and") === null) return null;
        const count = parseCount(c);
        const counter = count && parseCounterSpec(c);
        if (!count || !counter || c.word("counter", "counters") === null || c.word("on") === null
          || c.word("it", "him", "her", "them") === null || c.word("for") === null) return null;
        const each = multiplier(c, what);
        return each ? { static: "enters-with-counters", what, counter, count, multiplier: each } : null;
      });
      if (!next) break;
      multiplied.push(next);
    }
    // Only a printed X count can be defined; a definition is never dangling.
    const binding = count.amount !== "x" ? null : c.attempt(c => {
      if (!c.punct(",") || !c.words("where", "x", "is")) return null;
      return parseAmount(c);
    });
    const abilities = parseAbilities ? c.attempt(c => c.words("and", "with") ? parseAbilities(c) : null) : null;
    const conditionKind = c.word("if", "unless") as "if" | "unless" | null;
    const condition: Condition | null = conditionKind ? parseCondition(c) : null;
    if (conditionKind && !condition) return null;
    c.punct(".");
    if (!c.done() && !c.isWord("otherwise")) return null;
    const first: StaticEffect = { static: "enters-with-counters", what, counter, count,
      ...(additional ? { additional: true } : {}), ...(repeated ? { multiplier: repeated } : {}),
      ...(condition && conditionKind ? { condition, conditionKind } : {}),
      ...(binding ? { bindings: [{ variable: "x" as const, value: binding }] } : {}) };
    if (multiplied.length) return binding || condition || abilities ? null : { static: "group", effects: [first, ...multiplied] };
    if (!more.length && !abilities) return first;
    // A shared multiplier, definition or condition over several parts has no
    // single owner in the group; keep those combinations unsupported.
    if (repeated || binding || condition) return null;
    return { static: "group", effects: [first,
      ...more.map((item): StaticEffect => ({ static: "enters-with-counters", what, counter: item.counter, count: item.count,
        ...(item.additional ? { additional: true as const } : {}) })),
      ...(abilities ? [{ static: "enters-with-abilities" as const, what, abilities }] : [])] };
  });
}

/** "~ enters tapped with …" / "… tapped and doesn't untap during your untap
 * step": independent rules about the same permanent. Tapped and counters
 * modify one entry event (CR 614.1c–d, 614.12). "Tapped and with …" is the
 * same pair of entry modifications as "tapped with …". */
export function parseStaticEntryTappedCompound(c: Cursor, parseAbilities?: AbilityListParser): StaticEffect | null {
  return c.attempt((c): StaticEffect | null => {
    const what = parseObjectRef(c);
    if (!what || (what.ref !== "self" && what.ref !== "this") || c.word("enters") === null) return null;
    c.words("the", "battlefield");
    if (c.word("tapped") === null) return null;
    const and = c.attempt(c => c.word("and") !== null && !c.isWord("with") ? true : null) === true;
    if (!and) c.attempt(c => c.word("and") !== null && c.isWord("with") ? true : null);
    const second = and ? parseStaticUntapSuppression(c, what) : parseEntryWith(c, what, parseAbilities);
    // A trailing condition after the conjunction could govern either clause.
    if (!second || !c.done() || (and && second.static !== "untap-step-suppression")) return null;
    return { static: "group", effects: [{ static: "enters-tapped", what }, ...(second.static === "group" ? second.effects : [second])] };
  });
}
