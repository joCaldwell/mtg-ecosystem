// Nominal classification, branch/union heads, ability heads, and object-relation predicates.

import type { CombatDefender, ObjectFilter, ObjectRef } from "../ast.ts";
import { CARD_TYPES, COLORS, OBJECT_CLASSES, STATUS_WORDS, SUPERTYPES, canonicalSubtypeName, singularize } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { characteristicSubtypeFamily } from "./characteristics.ts";
import { parseFilterExpression } from "./ref-filters.ts";
import { isPluralPlayerRef, parsePlayerRef } from "./ref-players.ts";
import { parseObjectRef } from "./ref-objects.ts";

// ---------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------

export type NominalClass = "type" | "class" | "subtype" | "player";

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
export function nominalAt(c: Cursor): { cls: NominalClass; word: string; width: number } | null {
  const t = c.peek();
  if (t?.kind !== "word" || t.possessive) return null;
  const next = c.peek(1);
  if (t.value === "time" && next?.kind === "word" && !next.possessive && (next.value === "lord" || next.value === "lords"))
    return { cls: "subtype", word: "Time Lord", width: 2 };
  const nominal = classifyNominal(t.value, t.raw);
  return nominal && { ...nominal, width: 1 };
}

/** May these two nominal classes appear in one or-list? ("creature or player") */
export function orCompatible(a: NominalClass, b: NominalClass): boolean {
  if (a === "class" || b === "class") return a === b;
  return true;
}

/** Repeated plural card heads under one enclosing count denote a union of
 * candidate classes, not independently counted selections. Keep prenominal
 * restrictions in their own branch; trailing qualifiers apply to the union.
 * Circuitous Route/Map the Frontier use "basic land cards and/or Gate cards".
 * CR 608.2c; https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parseRepeatedCardUnionHead(c: Cursor): ObjectFilter | null {
  return c.attempt(c => {
    const heads: { start: number; end: number }[] = [];
    let finalJoin = false;
    for (;;) {
      const start = c.pos;
      for (;;) {
        const token = c.peek();
        if (token?.kind !== "word" || token.possessive) return null;
        c.pos++;
        if (token.value === "cards") break;
        // Independent articles/counts are selection slots, not predicates.
        if (["a", "an", "another", "target", "each", "all"].includes(token.value)) return null;
      }
      heads.push({ start, end: c.pos });
      const next = c.attempt(c => {
        const comma = c.punct(",");
        const join = parseLogicalJoin(c);
        if (!comma && !join) return null;
        if (join && join !== "and-or") return null;
        if (join) finalJoin = true;
        // An effect-list comma after the final union member belongs outside.
        if (finalJoin && !join) return null;
        return true;
      });
      if (!next) break;
    }
    if (heads.length < 2 || !finalJoin) return null;
    const branches: ObjectFilter[] = [];
    for (const head of heads) {
      const sub = new Cursor(c.tokens.slice(head.start, head.end));
      const filter = parseFilterExpression(sub, false);
      if (!filter || !sub.done() || filter.cls !== "card") return null;
      const { cls: _cls, ...branch } = filter;
      branches.push(branch);
    }
    return { cls: "card", anyOf: branches };
  });
}

/** Nashi: "legendary and/or enchantment cards" unions different kinds of
 * characteristics. Adjacent "legendary enchantment cards" stays conjunctive. */
export function parseMixedCardAttributeUnionHead(c: Cursor): ObjectFilter | null {
  return c.attempt(c => {
    const atom = (c: Cursor): ObjectFilter | null => {
      const word = c.anyWord();
      if (!word) return null;
      if (SUPERTYPES.has(word.value)) return { supertypes: [word.value] };
      if (CARD_TYPES.has(word.value)) return { types: [word.value] };
      return null;
    };
    const first = atom(c);
    if (!first || parseLogicalJoin(c) !== "and-or") return null;
    const second = atom(c);
    if (!second || !!first.types === !!second.types || c.word("cards") === null) return null;
    return { cls: "card", anyOf: [first, second] };
  });
}

/** An OR can coordinate modifiers of a shared head ("instant or sorcery
 * cards") or independently qualified noun phrases ("legendary creature or
 * creature with mana value one"). Repeating the head, an article, or a
 * prenominal qualifier starts a new predicate term. A compound whose scope
 * cannot be distinguished from a shared suffix is deliberately unsupported.
 * CR 608.2c requires the complete English instruction to retain its meaning.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
/** Preserve the lexical conjunction until its grammatical role is known.
 * A union of candidate predicates is not a list of independent choices. */
export function parseLogicalJoin(c: Cursor): "and" | "or" | "and-or" | null {
  return c.attempt(c => {
    if (c.word("and") !== null) {
      if (!c.punct("/")) return "and";
      return c.word("or") !== null ? "and-or" : null;
    }
    return c.word("or") !== null ? "or" : null;
  });
}

/** A relative predicate can enumerate singular categories with repeated
 * articles: Lovisa's "that's a Barbarian, a Warrior, or a Berserker".
 * Require the explicit final OR before treating any intermediate comma as
 * union; repeated articles in ordinary selections still denote separate slots. */
export function hasArticleNominalOrTail(c: Cursor): boolean {
  const probe = new Cursor(c.tokens.slice(c.pos));
  for (;;) {
    if (probe.word("a", "an") === null) return false;
    const nominal = probe.peek();
    if (nominal?.kind !== "word" || nominal.possessive || !classifyNominal(nominal.value, nominal.raw)) return false;
    probe.pos++;
    const comma = probe.punct(",");
    const join = parseLogicalJoin(probe);
    if (join === "or") return true;
    if (join || !comma) return false;
  }
}

export function nominalOrScope(c: Cursor, previous: { cls: NominalClass; word: string }): "shared" | "branch" | "ambiguous" {
  const start = c.isPunct(",") ? 1 : 0;
  const probe = new Cursor(c.tokens.slice(c.pos + start));
  const join = parseLogicalJoin(probe);
  if (join !== "or" && join !== "and-or") return "shared";
  const afterJoin = start + probe.pos;
  const first = c.peek(afterJoin);
  if (first?.kind !== "word" || first.possessive) return "shared";
  if (["a", "an", "another", "other", "colorless", "multicolored", "monocolored", "activated", "triggered", "static", "mana", "loyalty"].includes(first.value)
    || COLORS.has(first.value) || SUPERTYPES.has(first.value) || STATUS_WORDS.has(first.value)
    || first.value.startsWith("non")) return "branch";
  // "permanent or suspended card": the status of a card (CR 702.62b).
  const afterFirst = c.peek(afterJoin + 1);
  if (first.value === "suspended" && afterFirst?.kind === "word" && (afterFirst.value === "card" || afterFirst.value === "cards")) return "branch";
  const nouns: { cls: NominalClass; word: string }[] = [];
  for (let offset = afterJoin; ; offset++) {
    const token = c.peek(offset);
    if (token?.kind !== "word" || token.possessive) break;
    const nominal = classifyNominal(token.value, token.raw);
    if (!nominal) break;
    nouns.push(nominal);
  }
  if (nouns.some(noun => noun.cls === previous.cls && noun.word === previous.word)) return "branch";
  // A class head can qualify either card type; a type/class head can qualify
  // either subtype. A second alternative with further same-level modifiers
  // needs explicit grouping instead of intersecting them with both branches.
  if (nouns.slice(1).some(noun => noun.cls !== "class" && !(previous.cls === "subtype" && noun.cls === "type"))) return "ambiguous";
  return "shared";
}

/** Whose noun is the card type after a list's closing member? It reaches back
 * only to subtypes of that type (CR 205.3c): "Elf or Goblin creature" shares
 * it. A Vehicle or Saga is no kind of creature (CR 205.3g-h, 301.7), so in
 * "Vehicle or artifact creature" it belongs to the last member alone. A list
 * that allows both readings ("Elf or artifact creature") is ambiguous. */
export function typeHeadScope(earlier: { cls: NominalClass; word: string }[], last: { cls: NominalClass }, types: string[]): "shared" | "last" | "ambiguous" {
  const head = types.at(-1);
  if (!head) return "shared";
  const reached = earlier.filter(noun => noun.cls !== "subtype" || subtypeBelongsTo(noun.word, head)).length;
  if (reached === 0) return "last";
  return reached === earlier.length && last.cls === "subtype" && types.length === 1 ? "shared" : "ambiguous";
}

/** CR 205.3k, 205.3m: instants and sorceries share their subtypes, as do creatures and kindreds. */
function subtypeBelongsTo(subtype: string, type: string): boolean {
  const family = characteristicSubtypeFamily(subtype);
  return family === "spell" ? type === "instant" || type === "sorcery" : family === type || (family === "creature" && type === "kindred");
}

export function hasFilterScope(filter: ObjectFilter, key: "zone" | "control" | "controlledBy" | "own" | "cast" | "fromAmong" | "relation" | "attachedTo" | "blocking" | "blockedBy" | "abilitySource"): boolean {
  return filter[key] !== undefined || (filter.allOf ?? []).some(term => hasFilterScope(term, key))
    || (filter.anyOf ?? []).some(term => hasFilterScope(term, key));
}

/** "an artifact or non-Aura enchantment card from your graveyard", "a Dragon
 * creature card or an Ugin planeswalker card from your graveyard": the card
 * head and the zone phrase close the whole coordinated description, so each
 * alternative is a card in that zone. Only plain characteristic words may
 * precede the closing phrase; any other trailing qualifier ("with mana value
 * 3 or less") stays unsupported because its reach is not stated. */
const SHARED_CARD_KEYS = new Set(["types", "subtypes", "nonTypes", "nonSubtypes", "supertypes", "nonSupertypes", "colors", "nonColors", "cls", "zone"]);
function shareClosingCardZone(first: ObjectFilter, second: ObjectFilter): ObjectFilter {
  if (second.cls !== "card" || !second.zone || first.zone || (first.cls !== undefined && first.cls !== "card")) return first;
  const plain = (filter: ObjectFilter, ignore: string[]) => Object.keys(filter).every(key => SHARED_CARD_KEYS.has(key) || ignore.includes(key));
  if (!plain(first, ["other"]) || !plain(second, [])) return first;
  return { ...first, cls: "card", zone: second.zone };
}

export function joinFilterBranches(first: ObjectFilter, second: ObjectFilter, articled = false): ObjectFilter | null {
  // "a Mount creature card or a Plains card from among them": the pool a
  // selection is made from is the source of every alternative, exactly as
  // in "an Aura or Equipment card from among them" (CR 608.2c).
  const pooled = hoistSelectionPool(first, [second], articled);
  if (pooled) {
    const joined = joinFilterBranches(first, pooled.members[0]);
    return joined && { ...joined, fromAmong: pooled.fromAmong };
  }
  first = shareClosingCardZone(first, second);
  // "legendary creatures or artifact creatures you control" does not state
  // unambiguously whether the final control restriction covers both branches.
  // Do not turn it into either unrestricted legendary creatures or a shared
  // controller without a separately supported grammar for that scope.
  for (const key of ["zone", "control", "controlledBy", "own", "cast", "fromAmong", "relation", "attachedTo", "blocking", "blockedBy", "abilitySource"] as const) {
    if (!hasFilterScope(first, key) && hasFilterScope(second, key)) return null;
  }
  // Leading "another/other" excludes the source from the whole selection,
  // including both alternatives in Isamaru and Yoshimaru's trigger.
  const { other, ...term } = first;
  return { ...(other ? { other } : {}), anyOf: [term, second] };
}

/** The last alternative's trailing "from among …" pool, removed from it,
 * when no other alternative names a pool of its own. */
export function hoistSelectionPool(first: ObjectFilter, members: ObjectFilter[], articled = false): { fromAmong: ObjectRef; members: ObjectFilter[] } | null {
  const last = members.at(-1)!;
  if (!last.fromAmong || hasFilterScope(first, "fromAmong") || members.slice(0, -1).some(member => hasFilterScope(member, "fromAmong"))) return null;
  const { fromAmong, ...rest } = last;
  if (hasFilterScope(rest, "fromAmong")) return null;
  // Without its own article, a last alternative's postnominal qualifier
  // ("land and/or legendary permanent cards with mana value X or less")
  // may describe every alternative; that scope stays unsupported.
  if (!articled && (Object.keys(rest) as (keyof ObjectFilter)[]).some(key => !PRENOMINAL_KEYS.has(key))) return null;
  return { fromAmong, members: [...members.slice(0, -1), rest] };
}
const PRENOMINAL_KEYS = new Set<keyof ObjectFilter>(["cls", "types", "subtypes", "supertypes", "colors", "nonColors", "colorless", "multicolored",
  "monocolored", "nonTypes", "nonSubtypes", "nonSupertypes", "nonToken", "nonCommander", "status", "permanent", "allOf"]);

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
