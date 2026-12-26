// Nominal classification, ability heads, and object-relation predicates.

import type { CombatDefender, ObjectFilter, ObjectRef } from "../ast.ts";
import { CARD_TYPES, OBJECT_CLASSES, canonicalSubtypeName, singularize } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { isPluralPlayerRef, parsePlayerRef } from "./ref-players.ts";
import { parseObjectRef } from "./ref-objects.ts";

// ---------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------

export type NominalClass = "type" | "class" | "subtype" | "player";
export interface Nominal { cls: NominalClass; word: string; width: number }

/** Canonical subtype form: singularized, first letter capitalized ("Elves" → "Elf"). */
export function canonicalSubtype(raw: string): string {
  const subtype = canonicalSubtypeName(raw);
  if (!subtype) throw new Error(`Not a recognized subtype: ${raw}`);
  return subtype;
}

export function classifyNominal(value: string, raw: string): { cls: NominalClass; word: string } | null {
  const singular = singularize(value);
  if (CARD_TYPES.has(singular)) return { cls: "type", word: singular };
  if (OBJECT_CLASSES.has(singular)) return { cls: "class", word: singular };
  if (singular === "player" || singular === "opponent") return { cls: "player", word: singular };
  const subtype = canonicalSubtypeName(raw);
  if (subtype) return { cls: "subtype", word: subtype };
  return null;
}

/** The nominal at the cursor and its token width. "Time Lord" is the one
 * two-word creature subtype (CR 205.3m), so it can join a nominal list
 * ("a Time Lord or Alien spell") like any one-word subtype. */
export function nominalAt(c: Cursor): Nominal | null {
  const t = c.peek();
  if (t?.kind !== "word" || t.possessive) return null;
  const next = c.peek(1);
  if (t.value === "time" && next?.kind === "word" && !next.possessive && (next.value === "lord" || next.value === "lords"))
    return { cls: "subtype", word: "Time Lord", width: 2 };
  const nominal = classifyNominal(t.value, t.raw);
  return nominal && { ...nominal, width: 1 };
}

/** Preserve the lexical conjunction until its grammatical role is known.
 * A union of candidate predicates is not a list of independent choices. */
export type Join = "and" | "or" | "and-or";
export function parseLogicalJoin(c: Cursor): Join | null {
  return c.attempt(c => {
    if (c.word("and") !== null) {
      if (!c.punct("/")) return "and";
      return c.word("or") !== null ? "and-or" : null;
    }
    return c.word("or") !== null ? "or" : null;
  });
}

/** CR 113.3, 605.1 and 606.1: ability category, mana-ability status,
 * loyalty-ability status, and source identity are separate constraints. */
export function parseAbilityHead(c: Cursor): ObjectFilter | null {
  return c.attempt(c => {
    const f: ObjectFilter = { cls: "ability" };
    const mana = c.word("mana", "nonmana", "non-mana");
    if (mana) f.manaAbility = mana === "mana";
    // CR 702.142a, 702.177a, 702.49, 702.193: abilities named by their keyword.
    // 702.107 outlast, 702.128 embalm, 702.129 eternalize.
    const keywords = ["boast", "exhaust", "ninjutsu", "power-up", "outlast", "embalm", "eternalize"];
    const keyword = mana ? null : c.word(...keywords);
    if (keyword) {
      // "an eternalize or embalm ability": either keyword's ability.
      const alternatives = [keyword];
      for (let next = c.attempt(c => c.word("or") !== null ? c.word(...keywords) : null); next; next = c.attempt(c => c.word("or") !== null ? c.word(...keywords) : null))
        alternatives.push(next);
      if (c.word("ability", "abilities") === null) return null;
      if (alternatives.length === 1) f.abilityKeyword = keyword;
      else f.anyOf = alternatives.map(abilityKeyword => ({ abilityKeyword }));
      return f;
    }
    const kind = c.word("activated", "triggered", "static");
    if (kind) {
      const kinds = [kind as "activated" | "triggered" | "static"];
      let connector: "and" | "or" | undefined;
      let mixed = false;
      while (c.attempt(c => {
        const join = c.word("or", "and") as "or" | "and" | null;
        if (!join) return null;
        const next = c.word("activated", "triggered", "static");
        if (!next) return null;
        if (connector && connector !== join) { mixed = true; return null; }
        connector = join;
        kinds.push(next as "activated" | "triggered" | "static");
        return true;
      })) { /* category lists select alternative ability kinds */ }
      const head = c.word("ability", "abilities");
      if (mixed || !head || (connector === "and" && head !== "abilities")) return null;
      if (kinds.length === 1) f.abilityKind = kinds[0];
      else f.anyOf = kinds.map(abilityKind => ({ abilityKind }));
      return f;
    }
    if (c.word("loyalty") !== null) f.loyaltyAbility = true;
    if ((!mana && !f.loyaltyAbility) || c.word("ability", "abilities") === null) return null;
    return f;
  });
}

/** A coordinated qualifier after a complete relational operand can modify
 * either that operand or the outer subject. Keep that scope unsupported;
 * prenominal conjunctions ("a red and green creature") remain unambiguous. */
export function parseRelationObject(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    const start = c.pos;
    const object = parseObjectRef(c);
    if (!object) return null;
    // These predicates test membership, not a new chosen group or a
    // universal relationship. Explicit cardinalities/universals require a
    // separate relation quantifier; do not erase them into membership.
    const first = c.tokens[start];
    if (first?.kind === "word" && first.value === "each" && object.ref !== "each") return null;
    if (object.ref === "all" || (object.ref === "each" && first?.kind === "word" && first.value === "each")
      || ("upTo" in object && object.upTo)
      || ("count" in object && object.count && (object.count.amount !== "fixed" || object.count.value !== 1))) return null;
    for (let end = start + 1; end < c.pos; end++) {
      const token = c.tokens[end];
      if (token.kind !== "word" || token.possessive || token.value !== "and") continue;
      const before = new Cursor(c.tokens.slice(start, end));
      if (parseObjectRef(before) && before.done()) return null;
    }
    return object;
  });
}

/** The relation is directed from each matching object to the referenced
 * object(s); a filter/set operand means at least one member must be related.
 * CR 701.3/303.4 (attachment), 509.1g-h (blocking vs being blocked). */
export function parseObjectRelationPredicate(c: Cursor): ObjectFilter | null {
  return c.attempt(c => {
    if (c.words("attached", "to")) {
      const attachedTo = parsePlayerRef(c) ?? parseRelationObject(c);
      return attachedTo && { attachedTo };
    }
    if (c.word("attacking") !== null) {
      // CR 508.1b / 506.4c: the player or permanent each matching creature
      // is attacking; printed alternatives are retained separately.
      const defender = (c: Cursor): CombatDefender | null => c.attempt((c): CombatDefender | null => {
        // "attacking one of your opponents": whichever single opponent it attacks.
        if (c.words("one", "of", "your", "opponents")) return { defender: "player", who: { player: "an-opponent" } };
        // "Creatures attacking your opponents": each attacks one of them (CR 506.4c).
        if (c.attempt(c => c.words("your", "opponents") && !c.isWord("control", "controls", "own", "owns") ? true : null))
          return { defender: "player", who: { player: "an-opponent" } };
        const who = parsePlayerRef(c);
        if (who) return isPluralPlayerRef(who) ? null : { defender: "player", who };
        const what = parseRelationObject(c);
        // A bare plural pronoun may stand for players ("attacking them").
        return what && what.ref !== "them" ? { defender: "object", what } : null;
      });
      const firstDefender = defender(c);
      if (!firstDefender) return null;
      const attacking = [firstDefender];
      while (c.attempt(c => {
        if (c.word("or") === null) return null;
        const next = defender(c);
        if (!next) return null;
        attacking.push(next);
        return true;
      })) { /* e.g. you or a planeswalker you control */ }
      return { attacking };
    }
    const first = c.word("blocking", "blocked");
    if (first) {
      const alternatives = [first];
      const joined = c.attempt(c => {
        if (c.word("or") === null) return null;
        c.word("being");
        const second = c.word("blocking", "blocked");
        return second && second !== first ? second : null;
      });
      if (joined) alternatives.push(joined);
      if (alternatives[alternatives.length - 1] === "blocked" && c.word("by") === null) return null;
      const object = parseRelationObject(c);
      if (!object) return null;
      const predicates = alternatives.map(direction => direction === "blocking" ? { blocking: object } : { blockedBy: object });
      return predicates.length === 1 ? predicates[0] : { anyOf: predicates };
    }
    const inverse = c.attempt(c => {
      if (c.words("it's", "blocking")) return { ref: "it" as const };
      if (!c.isWord("this", "that", "it") && c.peek()?.kind !== "selfref") return null;
      const object = parseObjectRef(c);
      return object && c.word("is") !== null && c.word("blocking") !== null ? object : null;
    });
    return inverse && { blockedBy: inverse };
  });
}

/**
 * Structured card/object filter: "tapped artifact", "nonbasic land",
 * "instant or sorcery card in your graveyard", "Elves you control", …
 * Consumes at least one nominal (type/class/subtype) or fails.
 */
