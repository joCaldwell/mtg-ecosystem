// Postfix filter qualifiers, attachment qualifiers, and counter/ability/property constraints.

import type { Amount, Comparison, ObjectFilter, ObjectRef, PlayerRef, PropertyConstraint, ZoneRef } from "../ast.ts";
import { wordNumber } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parseCharacteristicRelationQualifier } from "./characteristic-relations.ts";
import { parseBaseStatQualifier } from "./base-stats.ts";
import { parseBlockHistoryQualifier, parseCombatActionHistoryPredicate, parseDamageHistoryPredicate } from "./history-filters.ts";
import { parseCountersPutRelation, parseDevouredRelation } from "./history-units.ts";
import { parsePastControlQualifier } from "./past-control.ts";
import { parseOtherThanDescriptions } from "./filter-exceptions.ts";
import { parseKeywordName, parseLandwalkName } from "./keywords.ts";
import { parseNegatedPredicate } from "./negated-predicates.ts";
import { parseChosenNameQualifier, parseThatChoiceQualifier, parseValueOfChoiceQualifier } from "./choices.ts";
import { parseColorSetPredicate } from "./color-predicates.ts";
import { parseComparativeAttribute, parseSameController } from "./implicit-comparisons.ts";
import { parseZoneChangeRelation } from "./zone-history.ts";
import { parseCostTapperQualifier } from "./cost-tappers.ts";
import { parseParityQualifier } from "./parity.ts";
import { parsePileRef } from "./piles.ts";
import { parseZoneChangeHistoryQualifier } from "./zone-history-filters.ts";
import { parseStickerKind } from "./stickers.ts";
import { PLURAL_PERSONAL_ZONES, parseCounterSpec, parseZoneRef } from "./refs.ts";
import { parseAttributeExtremum, parseComparison, parsePossessiveObject } from "./ref-amounts.ts";
import { parseLogicalJoin, parseObjectRelationPredicate, parseRelationObject } from "./ref-filter-heads.ts";
import { parseFilter, parseFilterExpression } from "./ref-filters.ts";
import { parseControlledByChoosers, parsePlayerRef, parsePossessivePlayer, parseWhoseControllerQualifier } from "./ref-players.ts";
import { parseObjectRef, parseObjectRelation } from "./ref-objects.ts";

const PERSONAL_ZONE_WORDS = new Set(["hand", "graveyard", "library", "hands", "graveyards", "libraries"]);

/** "that's enchanted by an Aura you control" / "with another Aura attached
 * to it": some Aura matching the description is attached (CR 303.4). */
function parseHasAttachedQualifier(c: Cursor): ObjectFilter | null {
  return c.attempt(c => {
    if (c.words("that's", "enchanted", "by") || c.words("that", "is", "enchanted", "by") || c.words("that", "are", "enchanted", "by")) {
      if (c.word("a", "an") === null) return null;
      const aura = parseFilter(c);
      return aura?.subtypes?.length === 1 && aura.subtypes[0] === "Aura" ? { hasAttached: aura } : null;
    }
    if (c.word("with") === null) return null;
    const other = c.word("another") !== null;
    if (!other && c.word("an", "a") === null) return null;
    // The noun phrase reads "Aura attached to it" as one description.
    const aura = parseFilter(c);
    const to = aura?.attachedTo;
    if (!aura || Object.keys(aura).join() !== "subtypes,attachedTo" || aura.subtypes!.join() !== "Aura" || !to || !("ref" in to) || to.ref !== "it") return null;
    return { hasAttached: { subtypes: aura.subtypes!, ...(other ? { other: true as const } : {}) } };
  });
}

function parseHistoryAndPredicateQualifier(c: Cursor, head: ObjectFilter): ObjectFilter | null {
    const characteristicRelation = parseCharacteristicRelationQualifier(c, { parseObjectRef });
    if (characteristicRelation) return characteristicRelation;
    const combatHistory = parseCombatActionHistoryPredicate(c);
    if (combatHistory) return head.combatHistory ? null : { combatHistory };
    const blockHistory = parseBlockHistoryQualifier(c, { parseRelationObject, parsePlayerRef });
    if (blockHistory) return head.combatHistory ? null : blockHistory;
    const damageHistory = parseDamageHistoryPredicate(c, { parseRelationObject, parsePlayerRef });
    if (damageHistory) return { damageHistory };
    const controllerMatches = head.controllerMatches || head.control || head.controlledBy ? null
      : parseWhoseControllerQualifier(c) ?? parseControlledByChoosers(c);
    if (controllerMatches) return { controllerMatches };
    const zoneHistory = parseZoneChangeHistoryQualifier(c, head, { parseZoneRef, parsePossessivePlayer });
    if (zoneHistory) return zoneHistory;
    const pastControl = parsePastControlQualifier(c, head, { parsePlayerRef, parseQualifier: parseFilterQualifier });
    if (pastControl) return pastControl;
    const costTapper = parseCostTapperQualifier(c, parseObjectRef);
    if (costTapper) return head.relation ? null : costTapper;
    const parity = parseParityQualifier(c);
    if (parity) return head.parity ? null : parity;
    const attached = head.hasAttached ? null : parseHasAttachedQualifier(c);
    if (attached) return attached;
    // "permanents you own that your opponents control": a relative control
    // clause after an ownership qualifier (CR 108.3, 110.2).
    if (head.own === "you" && !head.control && !head.controlledBy
      && (c.words("that", "your", "opponents", "control") || c.words("that", "an", "opponent", "controls")))
      return { control: "opponent" };
    const predicate = c.attempt(c => {
      if (c.word("that's") === null && !c.words("that", "is") && !c.words("that", "are")) return null;
      if (c.word("both") !== null) {
        // "both red and white" states the conjunction of exactly two colors.
        const both = parseFilterExpression(c, true);
        return both && Object.keys(both).length === 1 && both.colors?.length === 2 ? both : null;
      }
      const colorSet = parseColorSetPredicate(c);
      if (colorSet) return colorSet;
      c.word("a", "an");
      return parseObjectRelationPredicate(c) ?? parseFilterExpression(c, true);
    });
    if (predicate) {
      // "that's an artifact or that has mana value 3 or less": two relative
      // clauses on one noun, either of which admits the object.
      const alternative = c.attempt(c => c.word("or") !== null && c.isWord("that") ? parseFilterQualifier(c, head) : null);
      return alternative ? { anyOf: [predicate, alternative] } : predicate;
    }
    const negatedPredicate = parseNegatedPredicate(c, c => parseFilterExpression(c, true));
    if (negatedPredicate) return negatedPredicate;
    const relation = parseObjectRelationPredicate(c);
    if (relation) return relation;
    const otherThan = c.attempt(c => {
      if (!c.words("other", "than")) return null;
      const ref = parseObjectRef(c);
      // An indefinite description can exclude a category rather than one
      // chosen object. Accept only explicit identity references here.
      return ref && (["self", "this", "it", "enchanted", "equipped", "target"].includes(ref.ref)
        || (ref.ref === "that" && !ref.plural)) ? ref : null;
    });
    if (otherThan) return { otherThan };
    // CR 702.167c: "an exiled card used to craft it" (the zone came from the prenominal "exiled").
    const craftMaterial = c.attempt((c): ObjectFilter | null => {
      if (head.cls !== "card" || head.zone?.zone !== "exile" || head.zone.owner !== undefined || !c.words("used", "to", "craft")) return null;
      const of = parseObjectRef(c);
      return of ? { relation: { relation: "craft-material", of } } : null;
    });
    if (craftMaterial) return craftMaterial;
    const otherThanKinds = parseOtherThanDescriptions(c, parseFilter);
    // Excluding the very type being selected would select nothing.
    if (otherThanKinds) return otherThanKinds.nonTypes?.some(type => head.types?.includes(type)) ? c.fail("excluded kind that is not part of the selection") : otherThanKinds;
    return null;
}

function parseAbilityChoiceAndTargetQualifier(c: Cursor, head: ObjectFilter): ObjectFilter | null {
    if (head.cls === "ability") {
      const abilitySource = c.attempt(c => {
        const connector = c.word("of", "from");
        if (!connector) return null;
        const source = parseRelationObject(c);
        if (!source) return null;
        if (connector === "from" && !("filter" in source && source.filter.cls === "source")) return null;
        return source;
      });
      if (abilitySource) return { abilitySource };
      const nonMana = c.attempt(c => {
        if (!c.words("that", "isn't") && !c.words("that", "aren't") && !c.words("that", "is", "not") && !c.words("that", "are", "not")) return null;
        c.word("a");
        if (c.word("mana") === null || c.word("ability", "abilities") === null) return null;
        // Overwhelming Splendor: under negation, "mana abilities or loyalty
        // abilities" excludes both kinds. Never escape to a positive OR
        // branch after consuming only the first negated alternative.
        if (c.word("or") !== null) {
          c.word("a", "an");
          if (c.word("loyalty") === null || c.word("ability", "abilities") === null || c.isWord("or", "and")) return null;
          return { manaAbility: false, loyaltyAbility: false };
        }
        return { manaAbility: false };
      });
      if (nonMana) return nonMana;
    }
    const chosenColor = c.attempt(c => {
      if (!c.words("of", "the")) return null;
      const last = c.word("last") !== null;
      if (!c.words("chosen", "color")) return null;
      return { choice: "chosen-value" as const, category: "color" as const, which: last ? "last-chosen" as const : "chosen" as const };
    });
    if (chosenColor) return { chosenColor };
    const chosenType = c.attempt(c => {
      if (!c.words("of", "the", "chosen")) return null;
      const kind = c.word("card", "creature", "land", "artifact", "enchantment", "planeswalker") as NonNullable<ObjectFilter["chosenType"]>["kind"] | null;
      if (c.word("type") === null) return null;
      // CR 205.3e and 607.2d: the chosen value remains linked to its choice;
      // a creature head cannot tell us whether "type" meant a card type.
      return { choice: "chosen-type" as const, ...(kind ? { kind } : {}) };
    });
    if (chosenType) return { chosenType };
    const valueOfChoice = parseValueOfChoiceQualifier(c);
    if (valueOfChoice) return { valueOfChoice };
    const thatChoice = parseThatChoiceQualifier(c, parseFilter);
    if (thatChoice) return thatChoice;
    const chosenName = parseChosenNameQualifier(c, parseFilter, "with");
    if (chosenName) return { chosenName };
    // CR 115.9c: "a single creature" restates the one-target requirement
    // that "targets only" already carries.
    const targetsOnly = c.attempt((c): ObjectRef | PlayerRef | null => {
      if (c.word("that") === null || c.word("target", "targets") === null || c.word("only") === null) return null;
      const single = c.attempt(c => {
        if (!c.words("a", "single")) return null;
        // CR 109.1, 110.1, 115.9c: one distinct target in either domain.
        const permanentOrPlayer = c.attempt(c => c.words("permanent", "or", "player") && (c.done() || c.isPunct("."))
          ? { cls: "permanent" as const, orPlayer: true } : null);
        return permanentOrPlayer ?? parseFilter(c);
      });
      if (single) return { ref: "filter", filter: single, count: { amount: "fixed", value: 1 } };
      return c.attempt(parsePlayerRef) ?? parseObjectRef(c);
    });
    if (targetsOnly) return { targetsOnly };
    if ((head.cls === "spell" || head.cls === "ability" || head.allOf?.some(part => part.anyOf?.some(branch => branch.cls === "spell" || branch.cls === "ability")))
        && c.words("with", "a", "single", "target")) return { singleTarget: true };
    const targets = c.attempt(c => {
      if (c.word("that") === null || c.word("target", "targets") === null) return null;
      // "targets one or more creatures": the matching targets number one or
      // more; a following "that many" / "those" counts them (CR 115.1).
      const some = c.attempt((c): ObjectRef | null => {
        if (!c.words("one", "or", "more")) return null;
        const filter = parseFilter(c);
        return filter && { ref: "filter", filter, count: { amount: "chosen", minimum: 1 } };
      });
      return some ?? c.attempt(parsePlayerRef) ?? parseObjectRef(c);
    });
    // "that targets you or a creature you control": either target suffices.
    const alternative = targets && "player" in targets ? c.attempt(c => c.word("or") !== null ? parseObjectRef(c) : null) : null;
    if (targets && alternative) return { anyOf: [{ targets }, { targets: alternative }] };
    if (targets) return { targets };
    const cast = c.attempt(c => {
      const by = parsePlayerRef(c);
      if (!by || c.word("cast", "casts") === null) return null;
      const from = c.word("from") !== null ? parseZoneRef(c) : undefined;
      if (from === null) return null;
      return { by, ...(from ? { from } : {}) };
    });
    if (cast) return { cast };
    if (c.words("not", "named")) {
      const name = c.peek();
      if (name?.kind !== "card-name") return null;
      c.pos++;
      return { notName: c.mark({ name: "literal", value: name.value }, c.pos - 1) };
    }
    if (c.word("named") !== null) {
      const name = c.peek();
      if (name?.kind !== "card-name") return null;
      c.pos++;
      return { name: c.mark({ name: "literal", value: name.value }, c.pos - 1) };
    }
    return null;
}

function parseControlOwnershipAndZoneQualifier(c: Cursor): ObjectFilter | null {
    // Control (CR 108.4) and ownership (108.3) are independent; "but" joins
    // the two requirements on the same object.
    if (c.words("you", "control", "but", "don't", "own")) return { control: "you", own: "not-you" };
    if (c.words("you", "own", "but", "don't", "control")) return { own: "you", control: "not-you" };
    // "you (both) own and control": both requirements, "both" only stresses it.
    if (c.words("you", "own", "and", "control") || c.words("you", "both", "own", "and", "control")) return { own: "you", control: "you" };
    if (c.words("you", "control")) return { control: "you" };
    // "creatures you controlled as you cast this spell": the past tense is
    // control at that moment. The enclosing definition must consume and
    // record the moment (Sentence.bindings asOf), or the line fails.
    if (c.attempt(c => {
      if (!c.words("you", "controlled")) return null;
      const moment = c.tokens.slice(c.pos, c.pos + 5).map(t => t.kind === "word" ? t.value : "").join(" ");
      return moment === "as you cast this spell" || moment === "as you activate this ability" ? true : null;
    })) return { control: "you" };
    if (c.words("you", "don't", "control")) return { control: "not-you" };
    if (c.words("an", "opponent", "controls") || c.words("your", "opponents", "control")) return { control: "opponent" };
    if (c.words("that", "player", "controls") || c.words("that", "opponent", "controls")) return { control: "that-player" };
    if (c.words("you", "own")) return { own: "you" };
    if (c.words("you", "don't", "own")) return { own: "not-you" };
    // CR 123.4: "with a sticker on it" is a stickered object; a named kind
    // requires at least one sticker of that kind (123.1).
    const sticker = c.attempt(c => {
      if (c.word("with") === null) return null;
      const kind = parseStickerKind(c);
      return kind && c.word("on") !== null && c.word("it", "them") !== null ? kind : null;
    });
    if (sticker) return { sticker };
    // "with {X} in its mana cost" (CR 107.3, 202.1).
    const manaCostContains = c.attempt(c => {
      if (c.word("with") === null) return null;
      const token = c.peek();
      if (token?.kind !== "symbol" || token.value !== "X") return null;
      c.pos++;
      return c.words("in", "its", "mana", "cost") || c.words("in", "their", "mana", "costs") ? [token.value] : null;
    });
    if (manaCostContains) return { manaCostContains };
    // CR 102.4: "creatures your team controls".
    if (c.words("your", "team", "controls")) return { controlledBy: { player: "your-team" } };
    const controlledBy = c.attempt(c => {
      const who = parsePlayerRef(c);
      if (!who || c.word("control", "controls") === null) return null;
      return who;
    });
    if (controlledBy) return { controlledBy };
    // "controlled by the chosen player" is the passive of "<player> controls".
    const passive = c.attempt((c): ObjectFilter | null => {
      if (!c.words("controlled", "by") || c.isWord("players")) return null;
      if (c.words("you")) return { control: "you" };
      if (c.words("an", "opponent") || c.words("your", "opponents")) return { control: "opponent" };
      const who = parsePlayerRef(c);
      return who && { controlledBy: who };
    });
    if (passive) return passive;
    // CR 108.3: the owner is fixed, whoever controls the object and whatever
    // zone it is in. "An opponent" / "your opponents" is any opponent of yours.
    if (c.words("an", "opponent", "owns") || c.words("your", "opponents", "own")) return { own: "opponent" };
    const ownedBy = c.attempt(c => {
      const who = parsePlayerRef(c);
      if (!who || c.word("own", "owns") === null) return null;
      return who;
    });
    if (ownedBy) return { ownedBy };
    const fromAmong = c.attempt(c => {
      if (!c.words("from", "among")) return null;
      return parseObjectRef(c);
    });
    if (fromAmong) return { fromAmong };
    if (c.words("from", "outside", "the", "game")) return { outsideGame: true };
    let preposition: string | null = null;
    const zone = c.attempt(c => {
      // "creature cards total in all graveyards": "total" restates that the
      // pooled zones are counted together (CR 404.1).
      const total = c.word("total") !== null;
      preposition = c.word("in", "from");
      if (preposition === null || (total && preposition !== "in")) return null;
      const zone = parseZoneRef(c);
      return !total || zone?.owner === "all-players" || zone?.owner === "all-opponents" ? zone : null;
    });
    if (zone) {
      // "from your hand or graveyard": the candidate is in either of that
      // player's zones; the shared possessive covers the bare second zone.
      const alternative = c.attempt((c): ZoneRef | null => {
        if (zone.position || !zone.owner || !["hand", "graveyard", "library"].includes(zone.zone)) return null;
        const join = parseLogicalJoin(c);
        if (join !== "or" && join !== "and-or") return null;
        const second = c.word("hand", "graveyard", "library") as "hand" | "graveyard" | "library" | null;
        // A following "and"/"or" that adds a third zone is not a two-zone
        // union; one that starts the next verb ("… or graveyard and exile it")
        // ends the zone phrase.
        const after = c.peek(1);
        const more = c.isWord("or", "and") && after?.kind === "word" && PERSONAL_ZONE_WORDS.has(after.value);
        if (!second || second === zone.zone || more || c.isPunct("/")) return null;
        return { zone: second, owner: zone.owner };
      });
      if (alternative) return { anyOf: [{ zone }, { zone: alternative }] };
      // "in graveyards and libraries": ownerless plural zones joined by and/or
      // (members of either zone, whoever owns them; CR 400.1).
      const pooled = c.attempt((c): ZoneRef | null => {
        if (preposition !== "in") return null;
        const previous = c.tokens[c.pos - 1];
        if (zone.owner || zone.position || previous?.kind !== "word" || previous.value !== PLURAL_PERSONAL_ZONES[zone.zone]) return null;
        if (c.word("and", "or") === null) return null;
        const word = c.word(...Object.values(PLURAL_PERSONAL_ZONES));
        const second = Object.keys(PLURAL_PERSONAL_ZONES).find(key => PLURAL_PERSONAL_ZONES[key] === word);
        if (!second || second === zone.zone || c.isWord("and", "or") || c.isPunct("/")) return null;
        return { zone: second as ZoneRef["zone"] };
      });
      return pooled ? { anyOf: [{ zone }, { zone: pooled }] } : { zone };
    }
    const fromPool = c.attempt(c => {
      if (c.word("from") === null) return null;
      if (c.word("it") !== null) return { ref: "it" as const };
      if (c.word("them") !== null) return { ref: "them" as const };
      return null;
    });
    if (fromPool) return { fromAmong: fromPool };
    // "in the pile of their choice" / "from the chosen pile" (CR 700.3b).
    const inPile = c.attempt(c => c.word("in", "from") !== null ? parsePileRef(c, parsePossessivePlayer) : null);
    if (inPile) return { fromAmong: inPile };
    if (c.words("on", "the", "battlefield")) return { zone: c.mark({ zone: "battlefield" }, c.pos - 2) };
    if (c.words("that", "aren't", "on", "the", "battlefield") || c.words("that", "isn't", "on", "the", "battlefield"))
      return { outsideZone: { zone: "battlefield" } };
    return null;
}

function parseStatAndRelationQualifier(c: Cursor, head: ObjectFilter): ObjectFilter | null {
    // "with power or toughness 4 or greater": either value satisfies the
    // one stated comparison.
    const eitherStat = c.attempt((c): ObjectFilter | null => {
      if (!c.words("with", "power", "or", "toughness")) return null;
      const comparison = parseComparison(c);
      return comparison && { anyOf: [{ properties: [{ property: "power", comparison }] },
        { properties: [{ property: "toughness", comparison: structuredClone(comparison) }] }] };
    });
    if (eitherStat) return eitherStat;
    // "an ability … without {T} in its activation cost" (CR 107.5).
    if (head.cls === "ability") {
      const tapSymbolInCost = c.attempt(c => {
        const preposition = c.word("with", "without");
        return preposition && c.symbol() === "T" && c.words("in", "its", "activation", "cost") ? preposition === "with" : null;
      });
      if (tapSymbolInCost !== null) return { tapSymbolInCost };
    }
    const baseStat = parseBaseStatQualifier(c, parseComparison);
    if (baseStat) return baseStat;
    // CR 716.1: an Adventurer card has an Adventure (a second set of
    // characteristics); "has an Adventure" tests for that.
    if (c.words("that", "has", "an", "adventure") || c.words("that", "have", "an", "adventure") || c.words("with", "an", "adventure")) return { adventure: true };
    const comparative = parseComparativeAttribute(c, { parseObjectRef });
    if (comparative) return comparative;
    const sameController = parseSameController(c);
    if (sameController) return sameController;
    const tied = parseTiedExtremum(c, head);
    if (tied) return tied;
    const property = parsePropertyConstraint(c);
    // "a creature with the greatest power among creatures that player
    // controls" is one of those creatures, not any creature with that power.
    if (property && poolMembers.has(property)) {
      const value = property.comparison.value as Extract<Amount, { amount: "attribute-extremum" }>;
      return { properties: [property], allOf: [structuredClone(value.among)] };
    }
    if (property) {
      // CR 202.3: an explicit disjunction of two mana values is a set of
      // values, not an interval. The remaining qualifier applies to both.
      const alternative = property.property === "mana-value" && property.comparison.op === "eq" &&
        property.comparison.value.amount === "fixed" ? c.attempt(c => {
          if (c.word("or") === null) return null;
          return c.number();
        }) : null;
      if (alternative !== null) return { allOf: [{ anyOf: [
        { properties: [property] },
        { properties: [{ property: "mana-value", comparison: { op: "eq", value: { amount: "fixed", value: alternative } } }] },
      ] }] };
      return { properties: [property] };
    }
    // "cards exiled this way that weren't cast" leaves "this way" to the
    // preceding participle; the cast meant is the same one.
    if (c.words("not", "cast", "this", "way") || c.words("that", "weren't", "cast", "this", "way")
      || c.words("that", "wasn't", "cast", "this", "way") || c.words("that", "weren't", "cast")) return { notCastThisWay: true };
    // CR 305.6: a "basic land type" is one of these subtypes, regardless
    // of whether the land has the basic supertype.
    if (head.cls === "card" && head.types?.length === 1 && head.types[0] === "land" &&
        c.words("with", "a", "basic", "land", "type")) return {
      anyOf: ["Plains", "Island", "Swamp", "Mountain", "Forest"].map(type => ({ subtypes: [type] })),
    };
    const zoneChange = parseZoneChangeRelation(c, parseZoneRef);
    if (zoneChange) return { relation: zoneChange };
    const eventRelation = parseObjectRelation(c) ?? parseDevouredRelation(c, parseObjectRef) ?? parseCountersPutRelation(c, parseCounterSpec);
    if (eventRelation) return { relation: eventRelation };
    return parseCounterConstraint(c) ?? parseAbilityConstraint(c);
}

export function parseFilterQualifier(c: Cursor, head: ObjectFilter): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    const start = c.pos;
    const first = parseHistoryAndPredicateQualifier(c, head);
    if (first || c.pos !== start) return first;
    const second = parseAbilityChoiceAndTargetQualifier(c, head);
    if (second || c.pos !== start) return second;
    const third = parseControlOwnershipAndZoneQualifier(c);
    if (third || c.pos !== start) return third;
    return parseStatAndRelationQualifier(c, head);
  });
}

/** CR 122.1: presence means at least one counter, absence means zero. Counter
 * kinds are kept separate and these constraints bind to each selected object.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parseCounterConstraint(c: Cursor, predicate = false): ObjectFilter | null {
  return c.attempt(c => {
    // "that has a +1/+1 counter on it" / "that doesn't have …" restate
    // "with" / "without" as a relative clause.
    const connector = predicate ? c.word("has", "have", "had") : c.word("with", "without")
      ?? (c.words("that", "has") || c.words("that", "have") ? "with" : null)
      ?? (c.words("that", "doesn't", "have") || c.words("that", "don't", "have") ? "without" : null);
    if (!connector) return null;
    const absence = connector === "without" || c.word("no") !== null;
    let comparison: Comparison;
    if (absence) {
      c.word("any", "a", "an");
      const quantity = c.peek();
      if (quantity?.kind === "number" || (quantity?.kind === "word" && wordNumber(quantity.value) !== undefined)) return null;
      comparison = { op: "eq", value: { amount: "fixed", value: 0 } };
    } else if (c.word("a", "an", "any") !== null) {
      comparison = { op: "ge", value: { amount: "fixed", value: 1 } };
    } else {
      // A bare plural P/T kind ("-1/-1 counters") must not start a number.
      const start = c.pos;
      const bareKind = c.attempt(c => {
        const spec = parseCounterSpec(c);
        return spec && "type" in spec && spec.type.includes("/") && c.isWord("counters") ? true : null;
      });
      c.pos = start;
      comparison = (bareKind ? null : parseComparison(c)) ?? { op: "ge", value: { amount: "fixed", value: 1 } };
    }
    // Parity and counter-kind cardinality require different semantic nodes.
    if (c.isWord("odd", "even", "different", "kinds", "types", "each", "of", "more", "fewer", "less", "at", "least", "most")) return null;
    const counter = c.isWord("counter", "counters") ? "any" : parseCounterSpec(c);
    if (!counter || c.word("counter", "counters") === null) return null;
    if (c.word("on") !== null && c.word("it", "them") === null) return null;
    return { counterConstraints: [{ counter, comparison }] };
  });
}

/** Bare keyword-name tests use the same closed registry as keyword abilities.
 * Under negation, "without flying or reach" requires both to be absent.
 * CR 702.1: a keyword can stand for one or more abilities.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
function parseAbilityConstraint(c: Cursor): ObjectFilter | null {
  return c.attempt(c => {
    // "a spell that has convoke" states the same test as "with convoke".
    // So does "each of those cards that has suspend" (any head, singular
    // or plural agreement).
    const mode = c.word("with", "without") ?? (c.words("that", "has") || c.words("that", "have") ? "with" : null);
    if (!mode) return null;
    if (mode === "with" && c.words("no", "abilities")) return { hasAbilities: false };
    // "with a morph ability" / "with morph abilities" name the keyword ability.
    const indefinite = c.word("a", "an") !== null;
    const first = parseKeywordName(c) ?? parseLandwalkName(c)?.name ?? null;
    if (!first) return null;
    const noun = c.word("ability", "abilities");
    if (indefinite && noun !== "ability") return null;
    const names = [first];
    let join: "and" | "or" | undefined;
    for (;;) {
      const next = c.attempt(c => {
        const comma = c.punct(",");
        const lexical = parseLogicalJoin(c);
        const connector = lexical === "and-or" ? "or" : lexical;
        if (!comma && !connector) return null;
        const name = parseKeywordName(c) ?? parseLandwalkName(c)?.name ?? null;
        return name && { connector, name };
      });
      if (!next) break;
      if (next.connector) {
        if (join && next.connector !== join) return c.fail("unambiguous keyword list");
        join = next.connector;
      }
      names.push(next.name);
    }
    if (names.length > 1 && !join) return c.fail("explicit keyword-list conjunction");
    if (mode === "with") return join === "or" ? { anyOf: names.map(name => ({ withAbility: [name] })) } : { withAbility: names };
    // The unparenthesized negated-AND form is ambiguous; leave it unsupported.
    if (join === "and") return c.fail("unambiguous negated keyword list");
    return { withoutAbility: names };
  });
}

/** Constraints stated as "with the greatest power among <pool>": the object
 * is a member of that pool, unlike "power less than the greatest power". */
const poolMembers = new WeakSet<PropertyConstraint>();

/** "the creature with the least power", "target creature you control with
 * the greatest power", "each creature with the greatest mana value": with no
 * printed "among", the compared objects are the ones the head describes (CR
 * 107.2); every tied object matches, which an optional "or tied for the
 * greatest power" restates. Power and toughness only compare creatures (CR
 * 208.1); mana value is defined for every object (CR 202.3). A later
 * qualifier would narrow the object but not the compared set, so the
 * extremum must close the description. */
function parseTiedExtremum(c: Cursor, head: ObjectFilter): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    if (!head.types?.length && !head.cls) return null;
    if (!c.words("with", "the")) return null;
    const adjective = c.word("greatest", "least", "highest", "lowest");
    const attribute = adjective && (c.words("mana", "value") ? "mana-value" : head.types?.includes("creature") ? c.word("power", "toughness") : null);
    if (!adjective || (attribute !== "power" && attribute !== "toughness" && attribute !== "mana-value")) return null;
    const stat = attribute === "mana-value" ? ["mana", "value"] : [attribute];
    c.attempt(c => c.words("or", "tied", "for", "the", adjective, ...stat) || c.words("or", "tied", "for", adjective, ...stat) || null);
    if (c.isWord("among", "of", "you", "your", "that", "in", "on", "an", "a", "they", "controlled", "from", "other", "and", "or", "with", "without", "named")) return null;
    const value: Amount = { amount: "attribute-extremum", extremum: adjective === "greatest" || adjective === "highest" ? "maximum" : "minimum", attribute, among: structuredClone(head) };
    return { properties: [{ property: attribute, comparison: { op: "eq", value } }] };
  });
}

/** "with power 2 or less", "with mana value 3 or greater" */
export function parsePropertyConstraint(c: Cursor, past = false): PropertyConstraint | null {
  return c.attempt((c): PropertyConstraint | null => {
    // A bare "has base power 2" is a continuous effect on the subject
    // ("target creature has base power 2 until end of turn"), not a filter.
    const bareHas = !c.isWord("with", "of", "that");
    if (!c.words("with") && !c.words("of") && !c.words("that", "has") && !c.words("that", "have") && c.word("has", "have") === null && !(past && c.word("had") !== null)) return null;
    if (bareHas && c.isWord("base")) return null;
    const extremum = parseAttributeExtremum(c);
    if (extremum) {
      const constraint: PropertyConstraint = { property: extremum.attribute, comparison: { op: "eq", value: extremum } };
      poolMembers.add(constraint);
      return constraint;
    }
    // "with that spell's mana value": equal to that one object's value,
    // the same constraint as "with mana value equal to that spell's mana value".
    const shared = c.tokens[c.pos - 1]?.kind === "word" && (c.tokens[c.pos - 1] as { value: string }).value === "with" ? c.attempt((c): PropertyConstraint | null => {
      const of = parsePossessiveObject(c);
      const property = of && (c.words("mana", "value") ? "mana-value" : c.word("power", "toughness") as "power" | "toughness" | null);
      return of && property ? { property, comparison: { op: "eq", value: { amount: "attribute", of, attribute: property } } } : null;
    }) : null;
    if (shared) return shared;
    let property: PropertyConstraint["property"];
    const base = c.word("base") !== null;
    if (!base && c.words("mana", "value")) property = "mana-value";
    else {
      const w = c.word("power", "toughness");
      if (!w) return null;
      property = base ? (w === "power" ? "base-power" : "base-toughness") : w as "power" | "toughness";
    }
    // "base power and toughness" without the N/N form is not one comparison.
    if (base && c.isWord("and")) return null;
    const comparison = parseComparison(c);
    if (!comparison) return null;
    return { property, comparison };
  });
}
