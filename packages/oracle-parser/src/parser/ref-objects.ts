// Object references, selections, targets, and related/chosen object refs.

import { parseDefiniteDescription, parseDefiniteExtremum } from "./definite-refs.ts";
import type { Amount, GroupConstraint, ObjectFilter, ObjectRef, ObjectRelation, PlayerRef } from "../ast.ts";
import type { Token } from "../lexer.ts";
import { COLORS, STATUS_WORDS, SUPERTYPES, canonicalSubtypeName, singularize } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parseGroupConstraint, validSelectionCount } from "./selection-constraints.ts";
import { parseCardExtraction as parseCardExtractionReference } from "./card-selections.ts";
import { isPluralObjectRef, parseBareTargets, parseEachOf, parseTheOther } from "./quantified-selections.ts";
import { parseExceptFor } from "./filter-exceptions.ts";
import { parseVoteLeaders } from "./votes.ts";
import { deferredHalf } from "./half-amounts.ts";
import { insideEmblem } from "./emblem-scope.ts";
import { parseNumberOfSelection } from "./counted-selections.ts";
import { parseGraveyardTopCards } from "./graveyard-order.ts";
import { parseAllZoneUnion } from "./zone-unions.ts";
import { parsePileRef } from "./piles.ts";
import { parseZoneRef, targetSelectionProvenance } from "./refs.ts";
import { parseAmount, parseComparison, parseCount, parseEqualTo } from "./ref-amounts.ts";
import { classifyNominal, nominalAt } from "./ref-filter-heads.ts";
import { parseEachFilter, parseFilter } from "./ref-filters.ts";
import { parseFilterQualifier, parsePropertyConstraint } from "./ref-filter-qualifiers.ts";
import { parsePlayerRef, parsePossessivePlayer } from "./ref-players.ts";

// ---------------------------------------------------------------------------
// Object refs
// ---------------------------------------------------------------------------

const THIS_NOUNS = new Set([
  "creature", "spell", "card", "permanent", "artifact", "enchantment", "land",
  "token", "aura", "equipment", "planeswalker", "vehicle", "class", "spacecraft", "battle", "saga", "dungeon",
]);

/** Only explicit action/selection slots opt in. Nested reference queries,
 * trigger participants, continuous subjects and historical predicates retain
 * parseObjectRef's grammar and cannot manufacture a selected group. */
export function parseObjectSelection(c: Cursor): ObjectRef | null {
  return parseObjectRefInternal(c, true);
}

/** Explicit search/reveal/card-move instruction slots only. Generic choose,
 * sacrifice/tap costs, target lists, triggers and queries do not opt in. */
export function parseCardExtraction(c: Cursor): ObjectRef | null {
  return parseCardExtractionReference(c, { parseSelection: parseObjectSelection });
}

const isTargetWord = (token: Token | undefined) => token?.kind === "word" && !token.possessive && token.value === "target";

export function parseObjectRef(c: Cursor): ObjectRef | null {
  return parseObjectRefInternal(c, false);
}

/** CR 109.2, 109.2b: a bare type beside a bare spell names a permanent
 * on the battlefield. A subsequent head ("creature or sorcery spell")
 * or qualifier belongs to the ordinary filter grammar.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
function parseBareSpellOrPermanent(c: Cursor): ObjectFilter | null {
  const start = c.pos;
  const connector = c.peek(1);
  if (connector?.kind !== "word" || connector.value !== "or" || connector.possessive) return null;
  // Keep speculative expectations and captures off the ordinary filter cursor.
  const probe = new Cursor(c.tokens.slice(start));
  const first = nominalAt(probe);
  probe.pos = 2;
  const second = nominalAt(probe);
  if (first?.width !== 1 || second?.width !== 1) return null;
  const spell = (n: typeof first) => n.cls === "class" && n.word === "spell";
  const permanent = (n: typeof first) => n.cls === "type" && n.word !== "instant" && n.word !== "sorcery";
  if (!(spell(first) && permanent(second) || permanent(first) && spell(second))) return null;
  probe.pos = 3;
  if (nominalAt(probe) || probe.isWord("or", "and") || parseFilterQualifier(probe, {})) return null;
  const branch = (n: typeof first, at: number): ObjectFilter => c.mark(
    spell(n) ? { cls: "spell" } : { cls: "permanent", types: [n.word] }, at, at + 1,
  );
  c.pos += 3;
  const filter: ObjectFilter = { anyOf: [branch(first, start), branch(second, start + 2)] };
  return c.mark(filter, start);
}

function parseSelectionFilter(c: Cursor, enabled: boolean, singleTarget = false, target = false): { filter: ObjectFilter; groupConstraints?: GroupConstraint[] } | null {
  return c.attempt(c => {
    const filter = (target ? parseBareSpellOrPermanent(c) : null)
      ?? parseFilter(c) ?? (singleTarget ? parseOpponentPermanentTargetFilter(c) : null);
    if (!filter) return null;
    if (!enabled) return { filter };
    const groupConstraints: GroupConstraint[] = [];
    // "controlled by the same opponent": each is controlled by an opponent,
    // and one player controls them all.
    const controlAt = c.pos;
    if (!filter.control && !filter.controlledBy && c.words("controlled", "by", "the", "same", "opponent")) {
      filter.control = "opponent";
      c.fold(filter, controlAt);
      groupConstraints.push({ constraint: "same-controller" });
    }
    for (;;) {
      const group = c.attempt(c => {
        c.word("and");
        return parseGroupConstraint(c, parseComparison);
      });
      if (group) { groupConstraints.push(group); continue; }
      // After a collective constraint, later qualifiers still restrict each
      // candidate, e.g. "different names that each have mana value X or less".
      if (!groupConstraints.length) break;
      const qualifierAt = c.pos;
      const qualifier = c.attempt((c): ObjectFilter | null => {
        const conjunction = c.word("and") !== null;
        const each = c.attempt(c => {
          if (!c.words("that", "each")) return null;
          const property = parsePropertyConstraint(c);
          return property && { properties: [property] };
        });
        const result = each ?? parseFilterQualifier(c, filter);
        if (!result) return null;
        if (conjunction) {
          const next = c.peek();
          if (c.isWord("a", "an", "another") || next?.kind === "word" && classifyNominal(next.value, next.raw)) return null;
        }
        return result;
      });
      if (!qualifier) break;
      const keys = Object.keys(qualifier) as (keyof ObjectFilter)[];
      if ((qualifier.otherThan && filter.other) || keys.some(key => filter[key] !== undefined))
        (filter.allOf ??= []).push(qualifier);
      else Object.assign(filter, qualifier);
      c.fold(filter, qualifierAt);
    }
    return { filter, ...(groupConstraints.length ? { groupConstraints } : {}) };
  });
}

/** One target from a series of permanent kinds, with the opponent controller
 * shared by the whole series. The immediate optional search by "that player"
 * refers to the chosen target's controller, whichever kind it is (CR 109.5,
 * 115.1c, 608.2c). "Nonbasic" still qualifies only the land alternative. */
function parseOpponentPermanentTargetFilter(c: Cursor): ObjectFilter | null {
  return c.attempt(c => {
    const first = c.word("artifact", "enchantment");
    if (!first || !c.punct(",")) return null;
    const second = c.word(first === "artifact" ? "enchantment" : "artifact");
    if (!second || !c.punct(",") || !c.words("or", "nonbasic", "land", "an", "opponent", "controls")) return null;
    const end = c.pos;
    if (!c.punct(".") || !c.words("that", "player", "may", "search", "their", "library")) return null;
    c.pos = end;
    return { control: "opponent", anyOf: [
      { types: [first] }, { types: [second] }, { types: ["land"], nonSupertypes: ["basic"] },
    ] };
  });
}

/** Postfix qualifiers printed after a phrase that interrupts a description
 * ("a creature of their choice with flying"). They restrict the same
 * candidates as qualifiers printed directly after the noun. A description
 * with alternative branches is left alone: the scope of a late qualifier
 * over its branches is not stated. */
export function parseResumedFilterQualifiers(c: Cursor, filter: ObjectFilter): ObjectFilter {
  if (filter.anyOf || filter.allOf) return filter;
  const result = structuredClone(filter);
  for (;;) {
    const qualifier = parseFilterQualifier(c, result);
    if (!qualifier) return result;
    const keys = Object.keys(qualifier) as (keyof ObjectFilter)[];
    if ((qualifier.otherThan && result.other) || keys.some(key => result[key] !== undefined)) (result.allOf ??= []).push(qualifier);
    else Object.assign(result, qualifier);
  }
}

/** "of an opponent's choice", "of their choice", "of that player's choice"
 * after a target: another player chooses it (CR 601.2c, 603.3d). Your own
 * choice is the default and never printed this way. */
function parseTargetChooser(c: Cursor): PlayerRef | null {
  return c.attempt(c => {
    if (c.word("of") === null) return null;
    const chooser = parsePossessivePlayer(c);
    if (!chooser || c.word("choice") === null) return null;
    return chooser.player === "an-opponent" || chooser.player === "they" || chooser.player === "that-player" ? chooser : null;
  });
}

function parsePoolAndZoneObjectRef(c: Cursor, groups: boolean): ObjectRef | null {
    const eachOf = parseEachOf(c, c => parseObjectRefInternal(c, groups));
    if (eachOf) return eachOf;
    const leaders = parseVoteLeaders(c, parseFilter);
    if (leaders) return leaders;
    // "Either of them" selects one member of the established pair or group,
    // exactly as "one of them" does.
    const either = c.attempt((c): ObjectRef | null => {
      if (!c.words("either", "of")) return null;
      const pool = parseObjectRef(c);
      return pool && isPluralObjectRef(pool) ? { ref: "from-pool", pool, count: { amount: "fixed", value: 1 } } : null;
    });
    if (either) return either;
    const selection = c.attempt((c): ObjectRef | null => {
      const upTo = c.words("up", "to");
      const count = parseAmount(c);
      if (!count || c.word("of") === null) return null;
      const pool = parseObjectRef(c);
      if (!pool || !validSelectionCount(count)) return null;
      const constraint = groups ? parseGroupConstraint(c, parseComparison) : null;
      return { ref: "from-pool", pool, count, ...(upTo ? { upTo: true } : {}), ...(constraint ? { groupConstraints: [constraint] } : {}) };
    });
    if (selection) return selection;
    const rest = c.attempt((c): ObjectRef | null => {
      if (!c.words("the", "rest")) return null;
      if (c.word("of") === null) return { ref: "rest" };
      const of = parseObjectRef(c);
      return of && { ref: "rest", of };
    });
    if (rest) return rest;
    // CR 701.47c: the Army chosen by the preceding amass.
    if (c.words("the", "amassed", "army") || c.words("the", "army", "you", "amassed")) return { ref: "amassed-army" };
    const other = groups ? parseTheOther(c) : null;
    if (other) return other;
    const owned = c.attempt((c): ObjectRef | null => {
      const owner = parsePossessivePlayer(c);
      if (!owner) return null;
      // CR 903.3, 702.124e: ownership of the designation persists across zones;
      // singular "your commander" selects either one when both qualify.
      // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
      if (c.word("commander") !== null) return { ref: "commander", owner, count: { amount: "fixed", value: 1 } };
      const zone = c.word("graveyard", "hand", "library") as "graveyard" | "hand" | "library" | null;
      return zone && { ref: "zone-cards", zone, owner };
    });
    if (owned) return owned;
    // "The cards from/in your hand" is that zone's complete contents.
    const contents = c.attempt((c): ObjectRef | null => {
      if (!c.words("the", "cards") || c.word("from", "in") === null) return null;
      const owner = parsePossessivePlayer(c);
      const zone = owner && c.word("graveyard", "hand", "library") as "graveyard" | "hand" | "library" | null;
      return owner && zone ? { ref: "zone-cards", zone, owner } : null;
    });
    if (contents) return contents;
    // "All graveyards" as an object is every card in each player's graveyard,
    // the same set as "each player's graveyard" (CR 400.1, 404.1).
    if (c.words("all", "graveyards")) return { ref: "zone-cards", zone: "graveyard", owner: { player: "each-player" } };
    if (c.attempt(c => c.word("all") !== null && c.possessive("opponents") !== null && c.word("graveyards") !== null ? true : null))
      return { ref: "zone-cards", zone: "graveyard", owner: { player: "each-opponent" } };
    const chosen = parseChosenObjectRef(c);
    if (chosen) return chosen;
    const related = parseRelatedRef(c);
    if (related) return related;
    const library = c.attempt((c): ObjectRef | null => {
      if (c.word("the") === null) return null;
      const position = c.word("top", "bottom");
      if (!position) return null;
      const stated = parseAmount(c);
      const noun = c.word("card", "cards");
      if (noun === null) return null;
      // A bare plural "cards" prints no count; that node stays unlocated.
      const count = stated ?? (noun === "card" ? c.mark({ amount: "fixed", value: 1 }, c.pos - 1)
        : { amount: "fixed" as const, value: 1 });
      if (c.word("of") === null) return null;
      const of = parseZoneRef(c);
      if (of?.zone !== "library" || of.position) return null;
      return { ref: "library-cards", position: position as "top" | "bottom", count, of };
    });
    if (library) return library;
    // "cards equal to its power from the top of its owner's library": the top
    // N cards of that library (CR 401.1), the amount fixed as it resolves.
    const equalCount = c.attempt((c): ObjectRef | null => {
      if (c.word("cards") === null) return null;
      const before = parseEqualTo(c);
      if (!c.words("from", "the", "top", "of")) return null;
      const of = parseZoneRef(c);
      if (of?.zone !== "library" || of.position) return null;
      const count = before ?? parseEqualTo(c);
      if (!count) return null;
      return { ref: "library-cards", position: "top", count, of };
    });
    if (equalCount) return equalCount;
    const graveyardTop = parseGraveyardTopCards(c, { parseAmount, parseFilter, parseZoneRef });
    if (graveyardTop) return graveyardTop;
    const pile = parsePileRef(c, parsePossessivePlayer);
    if (pile) return pile;
    if (c.selfref()) return { ref: "self" };
    if (c.word("it", "itself") !== null) return { ref: "it" };
    if (c.word("them", "they") !== null) return { ref: "them" };
    return null;
}

function parseTargetAndDemonstrativeRef(c: Cursor, groups: boolean): ObjectRef | null {
    const anyTarget = c.attempt((c): ObjectRef | null => {
      if (c.word("any") === null) return null;
      const token = c.peek();
      if (c.word("target") === null) return null;
      const chosenBy = parseTargetChooser(c);
      // CR 115.4: "any target that isn't a Dragon" excludes matching objects.
      const excluding = !chosenBy ? c.attempt(c => c.words("that", "isn't") && c.word("a", "an") !== null ? parseFilter(c) : null) : null;
      return { ref: "any-target", ...(chosenBy ? { chosenBy } : {}), ...(excluding ? { excluding } : {}), ...targetSelectionProvenance(token) };
    });
    if (anyTarget) return anyTarget;

    const chosenTargets = c.attempt((c): ObjectRef | null => {
      const countAt = c.pos;
      const count: Amount | null = c.words("any", "number", "of")
        ? { amount: "chosen", minimum: 0 }
        : c.words("one", "or", "two")
          ? { amount: "chosen", minimum: 1, maximum: { amount: "fixed", value: 2 } }
          : (groups || isTargetWord(c.peek(3)) || isTargetWord(c.peek(4)) && c.peek(3)?.kind === "word" && (c.peek(3) as { value: string }).value === "other") && c.words("one", "or", "more")
            ? { amount: "chosen", minimum: 1 } : null;
      if (!count) return null;
      c.mark(count, countAt);
      const pluralTarget = c.peek();
      if (c.word("targets") !== null) return { ref: "any-target", count, ...targetSelectionProvenance(pluralTarget) };
      const otherAt = c.pos;
      const other = c.word("other") !== null;
      const targetToken = c.peek();
      const target = c.word("target") !== null;
      const selected = parseSelectionFilter(c, groups);
      if (!selected) return null;
      if (other) {
        selected.filter.other = true;
        c.fold(selected.filter, otherAt, otherAt + 1);
      }
      return target ? { ref: "target", ...selected, count, ...targetSelectionProvenance(targetToken) } : { ref: "filter", ...selected, count };
    });
    if (chosenTargets) return chosenTargets;

    const thisRef = c.attempt((c): ObjectRef | null => {
      if (c.word("this") === null) return null;
      const noun = c.anyWord();
      if (!noun) return null;
      // Explicit source nouns can be subtypes too: "this Siege", "this
      // Case", or "this Saga". Require a closed, singular subtype, never an
      // arbitrary prose word or a plural selector (CR 201.5 / 205.3).
      if (noun.value === "emblem") return insideEmblem() ? { ref: "this", noun: "emblem" } : null;
      const subtype = canonicalSubtypeName(noun.raw);
      if (!THIS_NOUNS.has(noun.value) && (!subtype || noun.value !== subtype.toLowerCase())) return null;
      return { ref: "this", noun: noun.value };
    });
    if (thisRef) return thisRef;

    const thatRef = c.attempt((c): ObjectRef | null => {
      const word = c.word("that", "those");
      if (!word) return null;
      // One established recipient in either domain (an earlier "any target"),
      // as in prevention.ts; never that permanent plus some other player.
      if (word === "that" && c.words("permanent", "or", "player")) return { ref: "that", filter: { cls: "permanent", orPlayer: true } };
      const filter = parseFilter(c);
      if (!filter) return null;
      return { ref: "that", filter, ...(word === "those" ? { plural: true } : {}) };
    });
    if (thatRef) return thatRef;
    // "the creature that died": the creature whose death triggered the
    // ability, as "that creature" (CR 603.10a looks back in time for it).
    const theDied = c.attempt((c): ObjectRef | null =>
      c.words("the", "creature", "that", "died") ? { ref: "that", filter: { types: ["creature"] } } : null);
    if (theDied) return theDied;
    // "Whenever enchanted creature deals damage to a creature, destroy the
    // other creature": one definite participant of the event, contrasted with
    // another one; "other" stays the unresolved lexical contrast.
    const theOther = c.attempt((c): ObjectRef | null => {
      if (!c.words("the", "other")) return null;
      const filter = parseFilter(c);
      const noun = c.tokens[c.pos - 1];
      if (!filter || noun?.kind !== "word" || singularize(noun.value) !== noun.value) return null;
      if (Object.keys(filter).some(key => key !== "types" && key !== "subtypes" && key !== "cls") || filter.other) return null;
      return { ref: "that", filter: { ...filter, other: true } };
    });
    if (theOther) return theOther;

    const targetRef = c.attempt((c): ObjectRef | null => {
      const anotherAt = c.pos;
      const another = c.word("another") !== null;
      const upTo = c.words("up", "to");
      // "Up to that many target ...": the count is the symbolic anaphoric amount
      // (a repeated payment's count, the previous instruction's number).
      const thatMany = upTo ? c.attempt((c): Amount | null => c.words("that", "many") ? { amount: "that-much" } : null) : null;
      const stated = thatMany ?? c.attempt(parseCount);
      const count: Amount = stated ?? { amount: "fixed", value: 1 };
      const otherAt = c.pos;
      const other = c.word("other") !== null;
      const token = c.peek();
      if (c.word("target") === null) return null;
      const singleTarget = !another && !other && !upTo && count.amount === "fixed" && count.value === 1;
      const selected = parseSelectionFilter(c, groups, singleTarget, true);
      if (!selected || !validSelectionCount(count)) return null;
      if (another || other) {
        selected.filter.other = true;
        const exclusionAt = another ? anotherAt : otherAt;
        c.fold(selected.filter, exclusionAt, exclusionAt + 1);
      }
      if (another && (upTo || count.amount !== "fixed" || count.value !== 1)) return null;
      // "up to four target cards from a player's graveyard": one player's
      // graveyard holds every target, as "from a single graveyard" says.
      const zone = selected.filter.zone;
      const owner = zone?.owner;
      if (zone && typeof owner === "object" && owner !== null && "player" in owner && owner.player === "a-player"
        && (upTo || count.amount !== "fixed" || count.value !== 1)) selected.filter.zone = { ...zone, owner: "any-single" };
      const chosenBy = !selected.groupConstraints ? parseTargetChooser(c) : null;
      if (chosenBy) selected.filter = parseResumedFilterQualifiers(c, selected.filter);
      if (!stated) c.implicit(count, "implied-singular-target");
      return { ref: "target", ...selected, count, ...(upTo ? { upTo: true } : {}), ...(chosenBy ? { chosenBy } : {}), ...targetSelectionProvenance(token) };
    });
    if (targetRef) return targetRef;
    const bareTargets = parseBareTargets(c, c => {
      const position = c.pos;
      const noun = parseFilter(c) !== null || c.isWord("player", "players", "opponent", "opponents");
      c.pos = position;
      return noun;
    });
    if (bareTargets) return bareTargets;
    return null;
}

function parseQuantifiedAndBareObjectRef(c: Cursor, groups: boolean): ObjectRef | null {
    const eachRef = c.attempt((c): ObjectRef | null => {
      if (c.word("each") === null) return null;
      const filter = parseEachFilter(c);
      if (!filter) return null;
      return { ref: "each", filter: parseExceptFor(c, filter, parseFilter) ?? filter };
    });
    if (eachRef) return eachRef;

    const allRef = c.attempt((c): ObjectRef | null => {
      if (c.word("all") === null) return null;
      c.word("the");
      const filter = parseFilter(c);
      if (!filter) return null;
      return { ref: "all", filter: parseAllZoneUnion(c, filter) ?? parseExceptFor(c, filter, parseFilter) ?? filter };
    });
    if (allRef) return allRef;

    const equippedRef = c.attempt((c): ObjectRef | null => {
      const kind = c.word("equipped", "enchanted", "fortified");
      if (!kind) return null;
      const noun = c.anyWord();
      if (!noun) return null;
      // CR 301.6: a Fortification is attached to a land.
      if (kind === "fortified") return noun.value === "land" ? { ref: "fortified", noun: "land" } : null;
      const subtype = canonicalSubtypeName(noun.raw);
      // "enchanted Forest" denotes this Aura's attached object (303.4b),
      // whereas "enchanted Forests" is a filter over multiple objects.
      if (!THIS_NOUNS.has(noun.value) && (!subtype || noun.value !== subtype.toLowerCase())) return null;
      return { ref: kind as "equipped" | "enchanted", noun: noun.value };
    });
    if (equippedRef) return equippedRef;

    const numberOf = parseNumberOfSelection(c, { parseFilter, parseEqualTo });
    if (numberOf) return numberOf;

    // CR 107.1a: "half the creatures they control, rounded down" selects a
    // half-sized subset of that set; the rounding is stated by the step.
    const halfRef = c.attempt((c): ObjectRef | null => {
      if (!c.words("half", "the")) return null;
      const selected = parseSelectionFilter(c, groups);
      if (!selected || selected.groupConstraints) return null;
      const count = deferredHalf({ amount: "count", of: structuredClone(selected.filter) });
      return count && { ref: "filter", ...selected, count };
    });
    if (halfRef) return halfRef;

    const countedRef = c.attempt((c): ObjectRef | null => {
      const upTo = c.words("up", "to");
      const another = c.word("another") !== null;
      const count: Amount | null = another ? c.mark({ amount: "fixed", value: 1 }, c.pos - 1) : parseAmount(c);
      if (!count) return null;
      const selected = parseSelectionFilter(c, groups);
      if (!selected || !validSelectionCount(count)) return null;
      if (another) {
        selected.filter.other = true;
        // The same "another" token is already the recorded count. The
        // filter keeps its noun phrase and the containing reference owns both.
        c.hull(selected.filter);
      }
      return { ref: "filter", ...selected, count, ...(upTo ? { upTo: true } : {}) };
    });
    if (countedRef) return countedRef;

    const definite = parseDefiniteDescription(c, { parseFilter, number: relatedNumber })
      ?? parseDefiniteExtremum(c, { parseFilter, number: relatedNumber });
    if (definite) return definite;

    // Bare plural filter: "creatures you control" — semantically "each".
    const bare = parseFilter(c);
    if (bare) return { ref: "each", filter: bare };
    return null;
}

function parseObjectRefInternal(c: Cursor, groups: boolean): ObjectRef | null {
  return c.attempt((c): ObjectRef | null =>
    parsePoolAndZoneObjectRef(c, groups)
    ?? parseTargetAndDemonstrativeRef(c, groups)
    ?? parseQuantifiedAndBareObjectRef(c, groups)
    ?? c.fail("object"));
}

const RESULT_EVENTS = {
  exiled: "exile", sacrificed: "sacrifice", discarded: "discard", revealed: "reveal", destroyed: "destroy",
} as const;
/** Participles that name an event result only with an explicit "this way"
 * link: tapped is otherwise a status and returned/drawn have no bare
 * definite form ("the tapped creature" is a current-state description). */
const LINKED_RESULT_EVENTS = {
  tapped: "tap", returned: "return", countered: "counter", milled: "mill", drawn: "draw", chosen: "choose", created: "create", goaded: "goad",
} as const;
/** "The milled card(s)" does have a bare definite form: milled is never a
 * status, so it can only name the cards a mill just moved (CR 701.17a). */
const DEFINITE_RESULT_EVENTS = { ...RESULT_EVENTS, milled: "mill" } as const;

/** CR 607.1–2: "exiled with" is an explicit link, not an arbitrary object in
 * exile. Bare definite result references can be linked or within the same
 * resolution, so leave their contextual antecedent symbolic until binding.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parseObjectRelation(c: Cursor): ObjectRelation | null {
  return c.attempt(c => {
    const who = parsePlayerRef(c);
    const event = c.word("exiled", "sacrificed", "discarded", "revealed", "destroyed") as keyof typeof RESULT_EVENTS | null;
    if (!event && !who && c.words("put", "onto", "the", "battlefield", "with")) {
      // CR 607.2a: linked to the ability of the source that put it there.
      const source = parseObjectRef(c);
      return source && (source.ref === "this" || source.ref === "self") ? { relation: "linked-entry", source } : null;
    }
    if (!event && !who && c.words("created", "with")) {
      // CR 607.2c: linked to the token-making ability printed on the source.
      const source = parseObjectRef(c);
      return source && { relation: "linked-creation", source };
    }
    if (!event) {
      const linked = c.word("tapped", "returned", "countered", "milled", "drawn", "chosen", "created", "goaded") as keyof typeof LINKED_RESULT_EVENTS | null;
      if (!linked || !c.words("this", "way")) return null;
      return { relation: "event-result", event: LINKED_RESULT_EVENTS[linked], scope: "this-way", ...(who ? { who } : {}) };
    }
    let relation: ObjectRelation;
    if (c.words("this", "way")) relation = { relation: "event-result", event: RESULT_EVENTS[event], scope: "this-way" };
    else if (event === "exiled" && c.word("with") !== null) {
      const source = parseObjectRef(c);
      if (!source) return null;
      relation = { relation: "linked-exile", source };
    } else if (event === "exiled" && c.words("used", "to", "craft")) {
      const of = parseObjectRef(c);
      if (!of) return null;
      relation = { relation: "craft-material", of };
    } else return null;
    if (who) relation.who = who;
    if (c.words("this", "turn")) relation.period = "this-turn";
    return relation;
  });
}

/** Number belongs to the outer noun phrase, never a nested qualifier's noun.
 * Card/spell/token/permanent is the head of "creature cards"; otherwise the
 * rightmost prenominal type/subtype is the head. Unknown heads stay rejected. */
function relatedNumber(c: Cursor, start: number, end: number): "singular" | "plural" | null {
  let number: "singular" | "plural" | null = null;
  for (let pos = start; pos < end; pos++) {
    const token = c.tokens[pos];
    if (token?.kind !== "word" || token.possessive) break;
    const nominal = classifyNominal(token.value, token.raw);
    if (nominal && nominal.cls !== "player") {
      number = token.value === nominal.word.toLowerCase() ? "singular" : "plural";
    } else if (number && (token.value === "and" || token.value === "or")) {
      // "instant and sorcery cards": a coordinated prenominal list; the
      // number is that of the head noun after it. Without a following
      // nominal the coordination belongs to the outer sentence.
      const next = c.tokens[pos + 1];
      if (next?.kind !== "word" || next.possessive || !classifyNominal(next.value, next.raw)) break;
    } else if (!COLORS.has(token.value) && !SUPERTYPES.has(token.value) && !STATUS_WORDS.has(token.value)
      && !["other", "nonland", "noncreature", "nontoken", "colorless", "multicolored", "monocolored"].includes(token.value)) break;
  }
  return number;
}

/** CR601.2c, 608.2d and 607.2d keep announcement, resolution and linked
 * choices distinct. This lexical result reference captures none of those
 * automatically. It also never introduces a fresh target selection ID.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
function parseChosenObjectRef(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    if (c.word("the") === null) return null;
    const last = c.word("last") !== null;
    if (c.word("chosen") === null) return null;
    const start = c.pos;
    const filter = parseFilter(c);
    if (!filter || filter.orPlayer || c.isWord("type", "types", "name", "names")) return null;
    const number = relatedNumber(c, start, c.pos);
    return number ? { ref: "choice-result", number, filter, which: last ? "last-chosen" : "chosen", scope: "contextual" } : null;
  });
}

function parseRelatedRef(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    const definite = c.word("the") !== null;
    // "all revealed cards": every card of that event result, i.e. the same
    // set as the plural definite form. "All exiled cards" is not accepted
    // here: it describes cards currently in exile, whatever exiled them.
    const all = !definite && c.attempt(c => c.word("all") !== null && c.isWord("revealed") ? true : null) === true;
    // "those exiled cards" / "that exiled card": the demonstrative names the
    // same event result as the definite article; its number must agree.
    const demonstrative = definite || all ? null : c.attempt(c => {
      const word = c.word("those", "that");
      return word && c.isWord("exiled", "revealed") ? word : null;
    });
    const event = definite || all || demonstrative ? c.word("exiled", "sacrificed", "discarded", "revealed", "destroyed") as keyof typeof DEFINITE_RESULT_EVENTS | null
      ?? (definite ? c.word("milled") as "milled" | null : null) : null;
    const start = c.pos;
    const parsed = parseFilter(c);
    if (!parsed) return null;
    const number = relatedNumber(c, start, c.pos);
    if (!number || (all && number !== "plural")) return null;
    if (demonstrative && (demonstrative === "those") !== (number === "plural")) return null;
    if (event) {
      // A second explicit relation would need its own separately bound scope.
      if (parsed.relation) return null;
      // CR 702.167c: "the exiled cards used to craft it" are the craft materials.
      const craft = event === "exiled" ? c.attempt(c => c.words("used", "to", "craft") ? parseObjectRef(c) : null) : null;
      if (craft) return { ref: "related", number, filter: parsed, relation: { relation: "craft-material", of: craft } };
      return { ref: "related", number, filter: parsed, relation: { relation: "event-result", event: DEFINITE_RESULT_EVENTS[event], scope: "contextual" } };
    }
    if (!parsed.relation) return null;
    const { relation, ...filter } = parsed;
    return { ref: "related", number, filter, relation };
  });
}
