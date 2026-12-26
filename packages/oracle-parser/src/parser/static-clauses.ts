// Base static clauses: entry replacements, CDAs, anthems, cant-effects, linked exile, and alternative costs.

import { parseTargetChoiceRequirement } from "./target-requirements.ts";
import { parsePregameDeckReveal } from "./pregame-deck.ts";
import type { Color, Condition, ObjectFilter, ObjectRef, StaticEffect } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { canonicalSubtypeName } from "../vocab.ts";
import { parseCantAction, parseGainedAbilities, parseSentences } from "./effects.ts";
import { parseStaticPrevention } from "./prevention.ts";
import { parseStaticRedirection } from "./damage-redirection.ts";
import { parseCostModification } from "./cost-modifiers.ts";
import { parseSpellAdditionalCostGrant } from "./spell-additional-costs.ts";
import { parseCostList } from "./costs.ts";
import { parseCombatStatic } from "./combat.ts";
import { parseCrewContribution } from "./crew-contribution.ts";
import { parseStaticReplacement } from "./replacement.ts";
import { parsePlayPermissionStatic } from "./permissions.ts";
import { parsePersistentRule } from "./persistent-rules.ts";
import { parseAlternativeActivationCost } from "./activation-alternative-costs.ts";
import { parsePregameRule } from "./pregame.ts";
import { parseAsTransforms, parseAsTurnedFaceUp } from "./status-actions.ts";
import { parseStaticUntapSuppression } from "./untap.ts";
import { parseEntryChoice, parseStaticEntryCounters, parseStaticEntryTappedCompound, parseStaticEscapeCounters } from "./entry.ts";
import { parseEntryCounterChoice } from "./entry-counter-choice.ts";
import { parseControlStatic } from "./control-statics.ts";
import { parsePairStatic } from "./soulbond.ts";
import { parseTriggerRule } from "./trigger-rules.ts";
import { parseStaticRule } from "./static-rules.ts";
import { parseEntryCopy } from "./entry-copy.ts";
import { parseStaticProhibition } from "./prohibitions.ts";
import { parseEntryProhibition } from "./entry-prohibitions.ts";
import { parsePlayerRuleStatic } from "./player-rules.ts";
import { parseVoteRule } from "./vote-rules.ts";
import { parseLegendRuleStatic } from "./legend-rule.ts";
import { parsePaymentRestriction } from "./payment-restrictions.ts";
import { hasFreshProtectionChoice, parseProtectionAttachmentException } from "./protection.ts";
import { parseCoordinatedCdaToughness, parseSameIsTrueSubjects } from "./characteristics.ts";
import { attachKeywordCostDefinition, parseKeywordCostDefinition } from "./ability-grants.ts";
import { intrinsicCharacteristicDefinition, ordinaryCharacteristicDefinition } from "./characteristic-origin.ts";
import { withConditionDifference } from "./condition-differences.ts";
import { isTargetedPlayerRef, parseAmount, parseComparison, parseCondition, parseDuration, parseEqualTo, parseObjectRef, parsePlayerRef } from "./refs.ts";
import { parseStaticSubjectList } from "./subject-lists.ts";
import { parseVariableConstraints } from "./variable-constraints.ts";
import { isTurnScopedModifier, parseStatic, parseStaticGroup } from "./statics.ts";
import { parseStaticModifiers, parseStaticSubject } from "./static-modifiers.ts";

/** "As ~ enters, <instructions>. ~ enters with <counters>": the final
 * sentence states counters for the same entry; it may count what the
 * instructions did ("removed this way", "revealed this way"). */
function parseAsEntersWithCounters(c: Cursor, what: ObjectRef): StaticEffect | null {
  return c.attempt((c): StaticEffect | null => {
    const start = c.pos;
    let last = -1;
    for (let i = c.tokens.length - 2; i > start; i--) {
      if (c.tokens[i].kind === "punct" && (c.tokens[i] as { value: string }).value === ".") { last = i; break; }
    }
    if (last < 0) return null;
    const body = new Cursor(c.tokens.slice(start, last + 1));
    const effects = parseSentences(body, { modalOptions: [] });
    if (!effects || !body.done()) return null;
    const tail = new Cursor(c.tokens.slice(last + 1));
    const entersWith = parseStatic(tail);
    if (entersWith?.static !== "enters-with-counters" || !tail.done() || entersWith.condition
      || JSON.stringify(entersWith.what) !== JSON.stringify(what)) return null;
    c.pos = c.tokens.length;
    return { static: "as-enters", what, effects, entersWith };
  });
}

/** CR 305.6, 611.3a, 702.14a–e: one ability per distinct basic land
 * subtype in the current source set, including subtypes on nonbasic lands. */
function parseLandwalkForBasicLandTypes(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    if (!c.words("for", "each", "basic", "land", "type", "among")) return null;
    const among = parseObjectRef(c);
    if (among?.ref !== "each" || among.filter.types?.length !== 1 || among.filter.types[0] !== "land" || !c.punct(",")) return null;
    const what = parseStaticSubject(c);
    if (!what || (what.ref !== "self" && what.ref !== "this") || !c.words("has", "landwalk", "of", "that", "type")) return null;
    c.punct(".");
    return c.done() ? { static: "landwalk-for-basic-land-types", what, among } : null;
  });
}

/** CR 702.142a–b: the usual attack prerequisite still applies. Only the
 * normal per-ability activation count changes, on the source's own turns. */
function parseBoastLimit(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    const what = parseStaticSubject(c);
    if (what?.ref !== "each" || what.filter.types?.length !== 1 || what.filter.types[0] !== "creature" ||
        !c.words("can", "boast", "twice", "during", "each", "of", "your", "turns", "rather", "than", "once")) return null;
    c.punct(".");
    return c.done() ? { static: "keyword-activation-limit", what, keyword: "boast", maximum: 2, normally: 1, during: "your-turn" } : null;
  });
}

/** The single characteristic predicate applies to a union of subject
 * domains (CR 109.2, 110.1, 112.1, 611.3a, 613.1). A single object may
 * qualify via multiple arms, but receives only one copy of the effect. */
function parseCharacteristicSubjectUnion(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    const generalColorSubject = c.attempt((c): ObjectRef | null => {
      if (!c.words("all", "cards", "that", "aren't", "on", "the", "battlefield") || !c.punct(",") ||
          c.word("spells") === null || !c.punct(",") || !c.words("and", "permanents") || !c.isWord("are")) return null;
      return { ref: "all", filter: { anyOf: [
        { cls: "card", outsideZone: { zone: "battlefield" } }, { cls: "spell" }, { cls: "permanent" },
      ] } };
    });
    const what = generalColorSubject ?? c.attempt((c): ObjectRef | null => {
      if (!c.words("each", "non-equipment", "artifact", "and", "non-aura", "enchantment", "you", "control", "with", "mana", "value"))
        return null;
      const comparison = parseComparison(c);
      if (!comparison || !c.isWord("is")) return null;
      return { ref: "each", filter: { anyOf: [
        { types: ["artifact"], nonSubtypes: ["Equipment"] },
        { types: ["enchantment"], nonSubtypes: ["Aura"] },
      ], control: "you", properties: [{ property: "mana-value", comparison }] } };
    });
    if (!what) return null;
    const group = parseStaticModifiers(c, what);
    if (!group || group.condition || group.conditionScope) return null;
    c.punct(".");
    return c.done() ? { static: "modify", what, modifiers: group.modifiers } : null;
  });
}

/** "You may look at cards exiled with this creature[, and you may play lands
 * and cast spells from among those cards]." A static ability's permission is
 * continuous, so the printed text needs no "any time" (CR 406.3, 611.3a).
 * The cards are this object's linked exiled cards (CR 607.2a); "those
 * cards" in the coordinated play permission are exactly those cards. */
function parseLinkedExileLook(c: Cursor): StaticEffect | null {
  return c.attempt((c): StaticEffect | null => {
    if (!c.words("you", "may", "look", "at")) return null;
    c.word("the");
    const what = parseObjectRef(c);
    if (what?.ref !== "related" || what.number !== "plural" || what.relation.relation !== "linked-exile" ||
      (what.relation.source.ref !== "self" && what.relation.source.ref !== "this") ||
      JSON.stringify(what.filter) !== '{"cls":"card"}' || Object.keys(what.relation).length !== 2) return null;
    const look: StaticEffect = { static: "look-permission", permission: { who: { player: "you" }, what: [what], timing: "any-time" } };
    const play = c.attempt((c): StaticEffect | null => {
      if (!c.punct(",") || c.word("and") === null) return null;
      const play = parsePlayPermissionStatic(c);
      if (!play) return null;
      const permissions = play.static === "group" ? play.effects : [play];
      for (const permission of permissions) {
        if (permission.static !== "play-permission" || permission.permission.who.player !== "you") return null;
        const from = permission.permission.fromAmong;
        if (from?.ref !== "that" || !from.plural || JSON.stringify(from.filter) !== '{"cls":"card"}') return null;
        permission.permission.fromAmong = what;
      }
      return play;
    });
    c.punct(".");
    if (!c.done()) return null;
    return play ? { static: "group", effects: [look, play] } : look;
  });
}

/** CR 607.2a, 613.1d, 613.4b: take only the stated characteristics
 * from the most recently exiled matching card. The final sentence retains
 * a subtype of the affected permanent in the same continuous effect. */
function parseLinkedCreatureCharacteristics(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    const what = parseObjectRef(c);
    if (!what || !(what.ref === "self" || (what.ref === "this" && what.noun === "creature"))
        || !c.words("has", "the")) return null;
    const attributes = c.attempt(c => {
      return c.words("power") && c.punct(",") && c.words("toughness") && c.punct(",") &&
        c.words("and", "creature", "types") ? { power: true, toughness: true, creatureTypes: true } as const : null;
    });
    if (!attributes || c.word("of") === null) return null;
    const from = c.attempt(c => {
      if (!c.words("the", "last")) return null;
      const start = c.pos;
      if (!c.words("creature", "card")) return null;
      const filter = c.mark<ObjectFilter>({ cls: "card", types: ["creature"] }, start);
      if (!c.words("exiled", "with")) return null;
      const linkedTo = parseObjectRef(c);
      return linkedTo?.ref === "it" ? { order: "last" as const, filter, linkedTo } : null;
    });
    if (!from || !c.punct(".") || !c.words("it's", "still") || c.word("a", "an") === null) return null;
    const subtype = c.peek();
    const retainSubtype = subtype?.kind === "word" && !subtype.possessive ? canonicalSubtypeName(subtype.raw) : null;
    if (!retainSubtype) return null;
    c.pos++;
    if (!c.punct(".") || !c.done()) return null;
    return { static: "linked-creature-characteristics", what, attributes, from, retainSubtype };
  });
}

function parseStaticDelegatedBase(c: Cursor): StaticEffect | null {
    const linked = parseLinkedExileLook(c) ?? parseLinkedCreatureCharacteristics(c);
    if (linked) return linked;
    const entryCopy = parseEntryCopy(c, parseGainedAbilities);
    if (entryCopy) return entryCopy;
    const persistent = parsePersistentRule(c) ?? parsePregameRule(c, body => parseSentences(body, { modalOptions: [] }));
    if (persistent) return persistent;
    const targetRequirement = parseTargetChoiceRequirement(c) ?? parsePregameDeckReveal(c);
    if (targetRequirement) return targetRequirement;
    const control = parseControlStatic(c);
    if (control) return control;
    const triggerRule = parseTriggerRule(c);
    if (triggerRule) return triggerRule;
    const rule = parseStaticRule(c);
    if (rule) return rule;
    const prohibition = parseStaticProhibition(c);
    if (prohibition) return prohibition;
    const entryProhibition = parseEntryProhibition(c);
    if (entryProhibition) return entryProhibition;
    const playerRule = parsePlayerRuleStatic(c) ?? parseVoteRule(c);
    if (playerRule) return playerRule;
    const legendRule = parseLegendRuleStatic(c);
    if (legendRule) return legendRule;
    const entryChoice = parseEntryChoice(c);
    if (entryChoice) return entryChoice;
    const alternativeCost = parseAlternativeCost(c) ?? parseAlternativeActivationCost(c);
    if (alternativeCost) return alternativeCost;
    const replacement = parseStaticReplacement(c, parseSentences);
    if (replacement) return replacement;
    const costModification = parseCostModification(c) ?? parseSpellAdditionalCostGrant(c);
    if (costModification) return costModification;
    const paymentRestriction = c.attempt((c): StaticEffect | null => {
      const restriction = parsePaymentRestriction(c, "cast-this-spell");
      return restriction && c.done() ? { static: "payment-restriction", what: { ref: "this", noun: "spell" }, restriction } : null;
    });
    if (paymentRestriction) return paymentRestriction;
    const variableConstraints = c.attempt((c): StaticEffect | null => {
      const constraints = parseVariableConstraints(c);
      return constraints && c.done() ? { static: "variable-constraints", what: { ref: "this", noun: "spell" }, constraints } : null;
    });
    if (variableConstraints) return variableConstraints;
    const combat = parseCombatStatic(c) ?? parseCrewContribution(c);
    if (combat) return combat;
    const untapSuppression = parseStaticUntapSuppression(c);
    if (untapSuppression) return untapSuppression;
    const prevention = parseStaticPrevention(c, parseSentences);
    if (prevention) return prevention;
    const redirection = parseStaticRedirection(c);
    if (redirection) return redirection;
    // "As long as <condition>, <static>" / entry replacement "If <condition>"
    const conditioned = c.attempt((c): StaticEffect | null => {
      // "During your turn" / "During turns other than yours" state the same
      // continuously checked condition as "as long as it's [not] your turn".
      const turn: Condition | null = c.words("during", "your", "turn") ? { condition: "turn", who: { player: "you" } }
        : c.words("during", "turns", "other", "than", "yours") ? { condition: "not", of: { condition: "turn", who: { player: "you" } } } : null;
      if (!turn && !c.words("as", "long", "as") && c.word("if") === null) return null;
      const condition = turn ?? parseCondition(c);
      if (!condition || !c.punct(",")) return null;
      // "…, this spell costs {X} less to cast, where X is the difference":
      // the compared quantities define it (CR 608.2c).
      const inner = withConditionDifference(condition, () => parsePairStatic(c, condition, parseStaticModifiers) ?? parseStaticBase(c) ?? parseStaticGroup(c), true);
      if (!inner) return null;
      // Preserve both an outer condition and any nested/trailing condition.
      // A conditional characteristic-setting ability is not a CDA (604.3a).
      const effect = ordinaryCharacteristicDefinition(inner);
      if (turn && !isTurnScopedModifier(effect)) return c.fail("turn-scoped characteristic or ability modifier");
      return { static: "conditional", condition, effect };
    });
    if (conditioned) return conditioned;

    const asFaceUp = parseAsTurnedFaceUp(c, body => parseSentences(body, { modalOptions: [] }));
    if (asFaceUp) return asFaceUp;
    const asTransforms = parseAsTransforms(c, body => parseSentences(body, { modalOptions: [] }));
    if (asTransforms) return asTransforms;
    return null;
}

function parseStaticEntryAndCdaBase(c: Cursor): StaticEffect | null {
    // Choices made as a permanent enters are replacement instructions, not
    // triggered abilities (CR 614.1c). Keep the complete associated body.
    const asEnters = c.attempt((c): StaticEffect | null => {
      if (c.word("as") === null) return null;
      const what = parseStaticSubject(c);
      if (!what || c.word("enters", "enter") === null) return null;
      c.words("the", "battlefield");
      if (!c.punct(",")) return null;
      const bodyAt = c.pos;
      const effects = parseSentences(c, { modalOptions: [] });
      if (effects && c.done()) return { static: "as-enters", what, effects };
      c.pos = bodyAt;
      return parseAsEntersWithCounters(c, what);
    });
    if (asEnters) return asEnters;

    // CR 614.1d / 614.12: these are replacement effects, and the condition is
    // checked as the permanent would enter, rather than being an ETB trigger.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    // "~ enters (the battlefield)? tapped (if/unless <condition>)?"
    const entersTapped = c.attempt((c): StaticEffect | null => {
      const what = parseStaticSubject(c);
      if (!what) return null;
      if (c.word("enters", "enter") === null) return null;
      c.words("the", "battlefield");
      if (c.word("untapped") !== null) {
        c.punct(".");
        return c.done() ? { static: "enters-untapped", what } : null;
      }
      if (c.word("prepared") !== null) { // CR 723.3a
        c.punct(".");
        return c.done() ? { static: "enters-prepared", what } : null;
      }
      if (c.word("tapped") === null) return null;
      const conditionKind = c.word("if", "unless") as "if" | "unless" | null;
      const condition = conditionKind ? parseCondition(c) : null;
      if (conditionKind && !condition) return null;
      c.punct(".");
      if (!c.done() && !c.isWord("otherwise")) return null;
      return { static: "enters-tapped", what,
        ...(condition && conditionKind ? { condition, conditionKind } : {}) };
    });
    if (entersTapped) return entersTapped;

    // "~ enters with N <kind> counters on it."
    const entersWithCounters = parseStaticEntryCounters(c, parseGainedAbilities)
      ?? parseStaticEntryTappedCompound(c, parseGainedAbilities) ?? parseStaticEscapeCounters(c) ?? parseEntryCounterChoice(c);
    if (entersWithCounters) return entersWithCounters;

    // CDA: "~'s power and toughness are each equal to <amount>." /
    //      "~'s power is equal to <amount>."
    const cda = c.attempt((c): StaticEffect | null => {
      let what: ObjectRef | null = null;
      if (c.selfrefPossessive()) what = { ref: "self" };
      else if (c.word("its") !== null) what = { ref: "it" };
      else if (c.word("this") !== null) {
        const noun = c.possessive("creature", "token", "permanent", "artifact", "land", "enchantment", "vehicle");
        if (noun) what = { ref: "this", noun };
      }
      if (!what) return null;
      let stat: "power" | "toughness" | "both";
      if (c.words("power", "and", "toughness")) stat = "both";
      else {
        const w = c.word("power", "toughness");
        if (!w) return null;
        stat = w as "power" | "toughness";
      }
      if (c.word("is", "are") === null) return null;
      c.word("each");
      const value = parseEqualTo(c) ?? parseAmount(c);
      if (!value) return null;
      const toughness = stat === "power" ? parseCoordinatedCdaToughness(c, value) : null;
      c.punct(".");
      if (!c.done() && !c.isWord("otherwise")) return null;
      if (toughness) return c.done() ? { static: "group", effects: [{ static: "cda-pt", what, stat, value },
        { static: "cda-pt", what: structuredClone(what), stat: "toughness", value: toughness }] } : null;
      return { static: "cda-pt", what, stat, value };
    });
    if (cda) return cda;

    // Self-defining color CDAs function in all zones (CR 105.2, 604.3a).
    // An anthem affecting other objects is a different kind of static effect.
    const colors = c.attempt((c): StaticEffect | null => {
      const what = parseStaticSubject(c);
      if (!what || (what.ref !== "self" && what.ref !== "this")) return null;
      if (c.word("is") === null) return null;
      let colors: Color[];
      if (c.words("all", "colors")) colors = ["white", "blue", "black", "red", "green"];
      else if (c.word("colorless") !== null) colors = [];
      else return null;
      c.punct(".");
      // A rider such as Fallaji Wayfarer's color-identity exception must not
      // disappear simply because its preceding color sentence was supported.
      if (!c.done() && !c.isWord("otherwise")) return null;
      return { static: "cda-colors", what, operation: "set", colors };
    });
    if (colors) return colors;
    return null;
}

function parseStaticModifyAndCantBase(c: Cursor): StaticEffect | null {
    const subjectList = parseStaticSubjectList(c, { parseStaticSubject, parsePlayerRef, parseStaticModifiers, parseAmount });
    if (subjectList) return subjectList;

    // CR 113.1b: players can have abilities, too. "You" and "each player"
    // are player references, never capitalized creature subtypes.
    const playerAbilities = c.attempt((c): StaticEffect | null => {
      const who = parsePlayerRef(c);
      if (!who || c.word("have", "has") === null) return null;
      const abilities = parseGainedAbilities(c);
      if (!abilities || hasFreshProtectionChoice(abilities)) return null;
      const duration = parseDuration(c);
      if (duration && duration.duration !== "as-long-as") return null;
      c.punct(".");
      if (!c.done() && !c.isWord("otherwise")) return null;
      const effect: StaticEffect = { static: "player-abilities", who, abilities };
      return duration ? { static: "conditional", condition: duration.condition, effect } : effect;
    });
    if (playerAbilities) return playerAbilities;

    // "<subject> can't <action> (as long as <condition>)?"
    const cant = c.attempt((c): StaticEffect | null => {
      const what = parseStaticSubject(c);
      if (!what) return null;
      if (c.word("can't") === null) return null;
      const action = parseCantAction(c);
      if (!action) return null;
      let condition: Condition | undefined;
      const cond = c.attempt((c): Condition | null => {
        if (!c.words("as", "long", "as")) return null;
        return parseCondition(c);
      });
      if (cond) condition = cond;
      let conditionKind: "unless" | undefined;
      if (!condition && c.word("unless") !== null) {
        const unless = parseCondition(c);
        if (!unless) return null;
        // CR 508.1h / 509.1d: a payment here is a cost to attack or block.
        if (unless.condition === "pays" && typeof action === "string" && ["attack", "block", "attack-or-block"].includes(action)) return c.fail("cost to attack or block");
        condition = unless;
        conditionKind = "unless";
      }
      c.punct(".");
      if (!c.done() && !c.isWord("otherwise")) return null;
      return { static: "cant", what, action, condition, ...(conditionKind ? { conditionKind } : {}) };
    });
    if (cant) return cant;

    // Anthem: "<subject> get(s)/have/gain(s) <modifiers> (as long as …)?"
    // A targeted subject or a one-shot duration ("until end of turn") means this
    // is resolution text, not a continuous ability — reject and let the spell
    // parser take it.
    const modify = c.attempt((c): StaticEffect | null => {
      // "it's" carries the verb of a characteristic statement about "it".
      const what = c.isWord("it's") ? { ref: "it" as const } : parseStaticSubject(c);
      if (!what || what.ref === "target") return null;
      const group = parseStaticModifiers(c, what);
      if (!group) return null;
      const binding = c.attempt((c) => {
        if (!c.punct(",") || !c.words("where", "x", "is")) return null;
        return parseAmount(c);
      });
      const protectionModifiers = parseProtectionAttachmentException(c, what, group.modifiers);
      // "…has flashback. The flashback cost is equal to its mana cost."
      const costAt = c.pos;
      const costDefinition = c.attempt(c => c.punct(".") ? parseKeywordCostDefinition(c) : null);
      if (costDefinition && !attachKeywordCostDefinition(c, costAt, group.modifiers, costDefinition)) return c.fail("one preceding grant of that cost keyword");
      c.punct(".");
      const sameIsTrue = !group.condition && !binding && !protectionModifiers ? parseSameIsTrueSubjects(c, what, group.modifiers) : null;
      if (sameIsTrue) {
        c.punct(".");
        if (!c.done()) return null;
        return { static: "group", effects: [what, ...sameIsTrue].map((what): StaticEffect =>
          ({ static: "modify", what, modifiers: structuredClone(group.modifiers) })) };
      }
      if (!c.done() && !c.isWord("otherwise")) return null;
      return intrinsicCharacteristicDefinition({ static: "modify", what, modifiers: protectionModifiers ?? group.modifiers, condition: group.condition, duration: undefined,
        ...(group.conditionScope ? { conditionScope: group.conditionScope } : {}),
        ...(binding ? { bindings: [{ variable: "x" as const, value: binding }] } : {}) });
    });
    if (modify) return modify;
    const supportedScope = parseLandwalkForBasicLandTypes(c) ?? parseBoastLimit(c) ?? parseCharacteristicSubjectUnion(c);
    if (supportedScope) return supportedScope;
    return null;
}

export function parseStaticBase(c: Cursor): StaticEffect | null {
  return c.attempt((c): StaticEffect | null =>
    parseStaticDelegatedBase(c)
    ?? parseStaticEntryAndCdaBase(c)
    ?? parseStaticModifyAndCantBase(c)
    ?? c.fail("static ability"));
}

/** Alternative payment choices happen during casting (CR 118.9, 601.2b/f),
 * so the same sacrifice/exile wording must not become a resolving effect.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
function parseAlternativeCost(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    let useLimit: { maximum: number; period: "turn"; during: "your" | "any" } | undefined;
    if (c.words("once", "during", "each", "of", "your", "turns")) useLimit = { maximum: 1, period: "turn", during: "your" };
    else if (c.words("once", "each", "turn")) useLimit = { maximum: 1, period: "turn", during: "any" };
    if (useLimit && !c.punct(",")) return null;
    const conditional = c.word("if") !== null;
    let condition = conditional ? parseCondition(c) : null;
    if (conditional && (!condition || !c.punct(","))) return null;
    // "rather than pay this spell's mana cost, you may have an opponent gain
    // 3 life": the same choice with the cost stated last (Invigorate).
    const inverted = !useLimit ? c.attempt((c): StaticEffect | null => {
      if (!c.words("rather", "than", "pay", "this") || c.possessive("spell") === null || !c.words("mana", "cost")) return null;
      if (!c.punct(",") || !c.words("you", "may", "have")) return null;
      const who = parsePlayerRef(c);
      if (!who || isTargetedPlayerRef(who) || c.word("gain", "gains") === null) return null;
      const amount = parseAmount(c);
      if (!amount || c.word("life") === null) return null;
      c.punct(".");
      if (!c.done()) return null;
      return { static: "alternative-cost", who: { player: "you" }, spells: { ref: "this", noun: "spell" },
        costs: [{ cost: "have-gain-life", who, amount }], ...(condition ? { condition } : {}) };
    }) : null;
    if (inverted) return inverted;
    if (!c.words("you", "may")) return null;
    const costs = parseCostList(c);
    if (!costs || !c.words("rather", "than", "pay")) return null;
    let spells: ObjectRef;
    if (c.words("the", "mana", "cost", "for")) {
      const what = parseObjectRef(c);
      if (!what) return null;
      spells = what;
    } else if (c.words("this") && c.possessive("spell") && c.words("mana", "cost")) {
      spells = { ref: "this", noun: "spell" };
    } else if (c.selfrefPossessive() && c.words("mana", "cost")) {
      spells = { ref: "self" };
    } else return null;
    if (c.word("if") !== null) {
      if (conditional) return null;
      condition = parseCondition(c);
      if (!condition) return null;
    }
    const bindings = c.attempt(c => {
      if (!useLimit || spells.ref !== "filter" || !spells.filter.properties?.some(
        property => property.property === "mana-value" && property.comparison.value.amount === "x")
        || costs.some(cost => cost.cost === "mana" && cost.symbols.includes("X"))
        || !c.punct(",") || !c.words("where", "x", "is")) return null;
      const value = parseAmount(c);
      return value?.amount === "counter-count" ? [{ variable: "x" as const, value }] : null;
    });
    c.punct(".");
    // "Spend only mana produced by Treasures to cast it this way."
    const paymentRestriction = !c.done() && (spells.ref === "this" || spells.ref === "self") ? parsePaymentRestriction(c, "cast-it-this-way") : null;
    if (!c.done()) return null;
    // A per-turn limit counts uses among a class of spells, not one spell.
    if (useLimit && (spells.ref === "this" || spells.ref === "self")) return null;
    return { static: "alternative-cost", who: { player: "you" }, spells, costs, ...(condition ? { condition } : {}), ...(useLimit ? { useLimit } : {}),
      ...(paymentRestriction ? { paymentRestriction } : {}), ...(bindings ? { bindings } : {}) };
  });
}
