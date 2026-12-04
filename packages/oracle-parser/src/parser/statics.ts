// Static (continuous) abilities: anthems, CDAs, enters-tapped, can't-effects.

import { parseTargetChoiceRequirement } from "./target-requirements.ts";
import { parsePregameDeckReveal } from "./pregame-deck.ts";
import type { Amount, Color, Condition, ObjectFilter, ObjectRef, StaticEffect, StaticModifier } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import type { Token } from "../lexer.ts";
import { canonicalSubtypeName } from "../vocab.ts";
import { bindStaticOtherExclusions } from "./other-exclusion.ts";
import { parseAbilityRemoval, parseBasePt, parseCantAction, parseGainedAbilities, parsePtModifier, parseSentences } from "./effects.ts";
import { parseStaticPrevention } from "./prevention.ts";
import { parseStaticRedirection } from "./damage-redirection.ts";
import { parseCostModification } from "./cost-modifiers.ts";
import { parseSpellAdditionalCostGrant } from "./spell-additional-costs.ts";
import { parseCostList } from "./costs.ts";
import { parseCombatEffect, parseCombatStatic } from "./combat.ts";
import { parseCrewContribution } from "./crew-contribution.ts";
import { parseStaticReplacement } from "./replacement.ts";
import { parseStaticInsteadAlternative } from "./static-instead.ts";
import { parsePlayPermissionStatic, parsePlayPermissionStaticPrefix } from "./permissions.ts";
import { parsePersistentRule } from "./persistent-rules.ts";
import { parseAlternativeActivationCost } from "./activation-alternative-costs.ts";
import { parsePregameRule } from "./pregame.ts";
import { parseStaticSkip } from "./temporal.ts";
import { parseAsTransforms, parseAsTurnedFaceUp } from "./status-actions.ts";
import { parseStaticUntapSuppression } from "./untap.ts";
import { parseEntryChoice, parseStaticEntryCounters, parseStaticEntryTappedCompound, parseStaticEscapeCounters } from "./entry.ts";
import { parseEntryCounterChoice } from "./entry-counter-choice.ts";
import { parseControlStatic } from "./control-statics.ts";
import { hasValueOfChoice } from "./choices.ts";
import { parsePairStatic } from "./soulbond.ts";
import { parseTriggerRule } from "./trigger-rules.ts";
import { parseStaticRule } from "./static-rules.ts";
import { parseEntryCopy } from "./entry-copy.ts";
import { parseUnlessPayment } from "./payment-choices.ts";
import { parseStaticProhibition } from "./prohibitions.ts";
import { parseEntryProhibition } from "./entry-prohibitions.ts";
import { parsePlayerRuleStatic } from "./player-rules.ts";
import { parseVoteRule } from "./vote-rules.ts";
import { parseLegendRuleStatic } from "./legend-rule.ts";
import { parseAllCreatureTypes, parseLoseAllTypesAndAbilities } from "./type-grants.ts";
import { parsePaymentRestriction } from "./payment-restrictions.ts";
import { hasFreshProtectionChoice, parseProtectionAttachmentException } from "./protection.ts";
import { parseCharacteristicModifiers, parseCoordinatedCdaToughness, parseSameIsTrueSubjects, parseStaticBasePt } from "./characteristics.ts";
import { attachKeywordCostDefinition, parseAbilityProhibition, parseCounterProhibition, parseKeywordCostDefinition } from "./ability-grants.ts";
import { intrinsicCharacteristicDefinition, ordinaryCharacteristicDefinition } from "./characteristic-origin.ts";
import { hasCombatHistory, parseAggregateCount } from "./aggregates.ts";
import { parseOpponentUnit } from "./player-counts.ts";
import { parsePartySize } from "./quantities.ts";
import { parseCommanderCastUnit } from "./history-amounts.ts";
import { withConditionDifference } from "./condition-differences.ts";
import {
  isTargetedPlayerRef, parseAmount, parseComparison, parseCondition, parseDuration,
  isPluralPlayerRef, parseCounterSpec, parseEqualTo, parsePooledEachFilter, parseObjectRef, parsePlayerRef,
} from "./refs.ts";
import { parseStaticSubjectList } from "./subject-lists.ts";
import { parseVariableConstraints } from "./variable-constraints.ts";

function parseStaticSubject(c: Cursor): ObjectRef | null {
  return c.attempt((c): ObjectRef | null => {
    const generic = c.isWord("a", "an");
    const what = parseObjectRef(c);
    // An indefinite subject states a rule for every matching object; it is
    // not a choice of one object (CR 611.3a). Explicit counts remain counts.
    if (generic && what?.ref === "filter" && what.count?.amount === "fixed" && what.count.value === 1)
      return { ref: "each", filter: what.filter };
    return what;
  });
}

function parseStaticMultiplier(c: Cursor): Amount | null {
  return parseAggregateCount(c, { parseObjectRef }, { singular: true }) ?? parseOpponentUnit(c, { parsePlayerRef, isPluralPlayerRef })
    ?? parsePartySize(c, "singular") ?? parseCommanderCastUnit(c) ?? c.attempt((c): Amount | null => {
    const counter = c.isWord("counter", "counters") ? "any" : parseCounterSpec(c);
    if (!counter || c.word("counter", "counters") === null) return null;
    if (c.word("on") !== null) {
      const on = parsePlayerRef(c) ?? parseObjectRef(c);
      if (on && "ref" in on && ["each", "all", "filter", "zone-cards"].includes(on.ref)) return null;
      if (on && "player" in on && isPluralPlayerRef(on)) return null;
      return on ? { amount: "counter-count", counter, on } : null;
    }
    // Collective possession is the explicit `total` over those players.
    if (c.words("your", "opponents", "have")) return { amount: "counter-count", counter, on: { player: "each-opponent" }, total: true };
    const on = parsePlayerRef(c);
    // A sum across players or objects requires an explicit aggregate. The
    // currently singular counter-count node is not such an aggregate.
    if (!on || !["you", "enchanted-player", "controller", "owner", "that-player"].includes(on.player)
      || c.word("have", "has") === null) return null;
    return { amount: "counter-count", counter, on };
  });
}

/** Continuous modifiers retain separate multipliers and conditions. Unlike a
 * resolving pump, their values are recalculated as the game state changes.
 * CR 611.3: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt */
function parseStaticModifiers(c: Cursor, what: ObjectRef, allowFreshChoice = false): {
  modifiers: StaticModifier[]; condition?: Condition; conditionScope?: "each-affected-object";
} | null {
  return c.attempt((c) => {
    const modifiers: StaticModifier[] = [];
    const claims: { modifier: StaticModifier; start: number; end: number; beforeCondition: number }[] = [];
    for (;;) {
      let start = c.pos;
      let modifier: StaticModifier;
      const characteristics = parseCharacteristicModifiers(c, what, parseGainedAbilities);
      const combat = c.attempt(c => {
        if (characteristics) return null;
        const effects = parseCombatEffect(c, what);
        const effect = effects?.[0];
        return effects?.length === 1 && effect?.effect === "combat-rule" && !effect.duration && JSON.stringify(effect.what) === JSON.stringify(what) ? effect : null;
      });
      if (characteristics) {
        if (!allowFreshChoice && characteristics.some(modifier => modifier.modifier === "abilities" && hasFreshProtectionChoice(modifier.abilities))) return null;
        modifiers.push(...characteristics.slice(0, -1));
        modifier = characteristics[characteristics.length - 1];
      } else if (combat) modifier = { modifier: "combat-rule", rule: combat.rule };
      else if (c.isWord("can't") && c.peek(1)?.kind === "word" && (c.peek(1) as { value: string }).value === "have") {
        const counter = parseCounterProhibition(c);
        const abilities = counter ? null : parseAbilityProhibition(c);
        if (!counter && !abilities) return null;
        modifier = counter ? { modifier: "cant-have-counters", counter } : { modifier: "cant-have-abilities", abilities: abilities! };
      } else if (c.words("is", "goaded") || c.words("are", "goaded")) modifier = { modifier: "goaded" };
      else if (c.word("can't") !== null) {
        const action = parseCantAction(c);
        if (!action) return null;
        modifier = { modifier: "cant", action };
      } else {
        const verb = c.word("get", "gets", "have", "has", "gain", "gains", "lose", "loses");
        if (!verb) return null;
        const allCreatureTypes = parseAllCreatureTypes(c, verb);
        const typesAndAbilities = allCreatureTypes ? null : parseLoseAllTypesAndAbilities(c, verb);
        if (typesAndAbilities) {
          // Both removals are one modifier pair; a trailing qualifier would
          // reach only the second, so none is accepted after it.
          modifiers.push({ modifier: "types", change: typesAndAbilities });
          modifiers.push({ modifier: "lose-abilities", removal: { removal: "all" } });
          const next = c.attempt((c) => {
            const comma = c.punct(",");
            const and = c.word("and") !== null;
            if (!comma && !and) return null;
            return c.isWord("is", "are", "get", "gets", "have", "has", "gain", "gains") ? true : null;
          });
          if (next) continue;
          if (c.isWord("if", "for", "as", "until")) return null;
          break;
        }
        if (verb.startsWith("get")) {
          // Modifiers are cumulative (CR 613.4c): "an additional +1/+1" is
          // another ordinary modification beside the earlier one.
          c.words("an", "additional");
          const pt = parsePtModifier(c);
          if (!pt) return null;
          modifier = { modifier: "pt", power: pt.power, toughness: pt.toughness };
        } else if (allCreatureTypes) {
          modifier = { modifier: "types", change: allCreatureTypes };
        } else if (verb === "lose" || verb === "loses") {
          const removal = parseAbilityRemoval(c);
          if (!removal) return null;
          modifier = { modifier: "lose-abilities", removal };
        } else {
          const pt = verb === "have" || verb === "has" ? parseStaticBasePt(c) ?? parseBasePt(c) ?? c.attempt(c => {
            // CR 613.4b: a single base stat setting leaves the other stat alone.
            if (c.word("base") === null) return null;
            const stat = c.word("power", "toughness");
            if (!stat) return null;
            const value = c.number();
            if (value === null) return null;
            const amount = c.mark({ amount: "fixed", value }, c.pos - 1);
            return stat === "power" ? { power: amount } : { toughness: amount };
          }) : null;
          if (pt) {
            modifier = { modifier: "base-pt", ...pt,
              ...(pt.power && pt.power.amount !== "fixed" || pt.toughness && pt.toughness.amount !== "fixed" ? { valueScope: "each-affected-object" as const } : {}) };
            // "has base power and toughness 5/5 and vigilance": the one verb
            // also grants the listed abilities (CR 613.1f, 613.4b).
            const statsEnd = c.pos;
            const alsoGranted = c.attempt(c => {
              const comma = c.punct(",");
              if (c.word("and") === null && !comma) return null;
              const abilities = parseGainedAbilities(c);
              return abilities && (allowFreshChoice || !hasFreshProtectionChoice(abilities)) ? abilities : null;
            });
            if (alsoGranted) {
              modifiers.push(c.mark(modifier, start, statsEnd));
              start = statsEnd;
              modifier = { modifier: "abilities", abilities: alsoGranted };
            }
          } else {
            const abilities = parseGainedAbilities(c);
            if (!abilities || !allowFreshChoice && hasFreshProtectionChoice(abilities)) return null;
            modifier = { modifier: "abilities", abilities };
          }
        }
      }
      let beforeCondition = c.pos;
      for (;;) {
        if (!modifier.forEach && !modifier.multiplier && c.words("for", "each")) {
          const multiplier = modifier.modifier === "pt" ? parseStaticMultiplier(c) : null;
          if (multiplier) {
            modifier.multiplier = multiplier;
            modifier.valueScope = "each-affected-object";
            continue;
          }
          const forEach = parsePooledEachFilter(c);
          if (!forEach || hasCombatHistory(forEach)) return null;
          // "Each creature gets +1/+1 for each other creature that shares a
          // creature type with it": "it" is each affected object in turn, so
          // the count is taken per affected object (CR 611.3a).
          if ((what.ref === "each" || what.ref === "all") && rebindItToAffected(forEach))
            modifier.valueScope = "each-affected-object";
          modifier.forEach = forEach;
          continue;
        }
        if (!modifier.condition) {
          beforeCondition = c.pos;
          if (c.word("if") !== null) {
            const condition = parseCondition(c);
            if (!condition) return null;
            modifier.condition = condition;
            modifier.conditionScope = "each-affected-object";
            continue;
          }
          const duration = parseDuration(c);
          if (duration) {
            if (duration.duration !== "as-long-as") return null;
            modifier.condition = duration.condition;
            // "Each creature you control gets +0/+2 as long as it's not
            // attacking": "it" is each affected object in turn (CR 611.3a).
            if ((what.ref === "each" || what.ref === "all") && JSON.stringify(duration.condition).includes('{"ref":"it"}'))
              modifier.conditionScope = "each-affected-object";
            continue;
          }
          // "~ has hexproof unless it's attacking": the modification applies
          // exactly as long as the condition is false (CR 611.3a). A payment
          // is not a continuously checked state, so it is not accepted here.
          const unless = c.attempt((c): Condition | null => {
            if (c.word("unless") === null) return null;
            const condition = parseCondition(c, { purpose: "unless" });
            // Only a continuously checkable game state, never a payment,
            // an action outcome, a roll or any event history.
            if (!condition || !isStatePredicate(condition) || !isAllowlistedUnlessState(condition)) return null;
            // "it" must provably name the one subject: "this creature …
            // unless it's attacking". After a group subject ("Creatures you
            // control …", "Each creature …") it could be each member or the
            // source, so it is rejected.
            if (JSON.stringify(condition).includes('"ref":"it"') && what.ref !== "self" && what.ref !== "this") return null;
            return condition;
          });
          if (unless) {
            modifier.condition = { condition: "not", of: unless };
            continue;
          }
        }
        break;
      }
      modifiers.push(modifier);
      claims.push({ modifier, start, end: c.pos, beforeCondition });
      // "+1/+1 for each creature you control and +1/+1 for each Aura you
      // control": the shared verb gives cumulative scaled modifiers (CR 613.4c).
      for (let scaled = modifier; scaled.modifier === "pt" && scaled.forEach && !scaled.condition;) {
        const and = c.pos;
        const more = c.attempt((c): StaticModifier | null => {
          if (c.word("and") === null) return null;
          const pt = parsePtModifier(c);
          if (!pt || !c.words("for", "each")) return null;
          const forEach = parsePooledEachFilter(c);
          return forEach && !hasCombatHistory(forEach) ? { modifier: "pt", power: pt.power, toughness: pt.toughness, forEach } : null;
        });
        if (!more) break;
        modifiers.push(more);
        claims.push({ modifier: more, start: and + 1, end: c.pos, beforeCondition: c.pos });
        scaled = more;
      }
      const next = c.attempt((c) => {
        const comma = c.punct(",");
        const and = c.word("and") !== null;
        if (!comma && !and) return null;
        return c.isWord("is", "are", "isn't", "aren't", "get", "gets", "have", "has", "gain", "gains", "lose", "loses", "can't", "can", "must", "attacks", "attack", "blocks", "block", "assigns", "assign") ? true : null;
      });
      if (!next) break;
    }
    // "All other abilities" needs the abilities this same effect grants.
    if (modifiers.some(modifier => modifier.modifier === "lose-abilities" && modifier.removal.removal === "all-other") &&
        !modifiers.some(modifier => modifier.modifier === "abilities")) return c.fail("abilities granted by the same effect");
    const last = modifiers[modifiers.length - 1];
    // A single trailing condition qualifies the coordinated modifier group;
    // individually conditioned clauses, as on Tek, retain their own guards.
    if (last.condition && modifiers.slice(0, -1).every(modifier => !modifier.condition)) {
      const condition = last.condition;
      const conditionScope = last.conditionScope;
      delete last.condition;
      delete last.conditionScope;
      for (const claim of claims)
        c.mark(claim.modifier, claim.start, claim.modifier === last ? claim.beforeCondition : claim.end);
      return { modifiers, condition, ...(conditionScope ? { conditionScope } : {}) };
    }
    for (const claim of claims) c.mark(claim.modifier, claim.start, claim.end);
    return { modifiers };
  });
}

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

/** Rebinds "it" in a per-object count of an "each"/"all" static to the
 * affected object (CR 611.3a), in place so printed spans stay attached.
 * Quoted abilities keep their own "it". Returns whether any ref changed. */
function rebindItToAffected(node: unknown): boolean {
  if (Array.isArray(node)) return node.map(rebindItToAffected).some(Boolean);
  if (!node || typeof node !== "object") return false;
  const record = node as Record<string, unknown>;
  if (record.ref === "it" && Object.keys(record).length === 1) { record.ref = "affected-object"; return true; }
  return Object.entries(record).filter(([key]) => key !== "abilities" && key !== "ability")
    .map(([, value]) => rebindItToAffected(value)).some(Boolean);
}

export function parseStatic(c: Cursor): StaticEffect | null {
  return c.attempt((c): StaticEffect | null => {
    if (c.words("as", "you", "cascade")) {
      if (!c.punct(",") || !c.words("you", "may", "put", "a", "land", "card", "from", "among", "the", "exiled", "cards")
        || !c.words("onto", "the", "battlefield", "tapped")) return null;
      c.punct(".");
      if (!c.done()) return c.fail("end of cascade instruction");
      return { static: "as-cascade", controller: { player: "you" },
        choice: { optional: true, from: { ref: "cascade-exiled-cards" }, filter: { types: ["land"], cls: "card" },
          count: 1, to: "battlefield", tapped: true } };
    }
    // A printed ability never opens with a bare pronoun statement: "It's a …"
    // needs the clause that establishes "it" (a condition, or the preceding
    // instruction it completes), so it is not a free-standing static ability.
    if (c.isWord("it's")) return c.fail("static subject");
    const effect = parseStaticUnbound(c);
    if (!effect) return null;
    if (containsStaticTarget(effect)) return c.fail("static effects without announced targets");
    if (hasValueOfChoice(effect)) return c.fail("static effects without resolution-time value choices");
    return bindStaticOtherExclusions(effect) ?? c.fail("unambiguous other-object exclusion");
  });
}

/** Static abilities do not announce targets (CR 115.1, 604.1). Targets in a
 * granted spell/activated/triggered ability belong to that separate scope.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt */
function containsStaticTarget(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(containsStaticTarget);
  if ("kind" in value && typeof value.kind === "string" && ["spell", "static", "activated", "triggered", "loyalty", "keywords", "saga", "max-speed", "infinity"].includes(value.kind)) return false;
  // A reflexive ability's targets are chosen as it is put on the stack (603.12, 603.3d).
  if ("effect" in value && value.effect === "create-reflexive-trigger") return false;
  if (("ref" in value && (value.ref === "target" || value.ref === "any-target")) || ("to" in value && value.to === "any-target") ||
      ("player" in value && ["target-player", "target-opponent"].includes(String(value.player)))) return true;
  return Object.values(value).some(containsStaticTarget);
}

export function hasUnsupportedStaticTargets(c: Cursor): boolean {
  const start = c.pos;
  const effect = parseStaticUnbound(c);
  c.pos = start;
  return effect !== null && containsStaticTarget(effect);
}

/** A failed static binding must not turn into a one-shot spell on fallback. */
export function hasUnboundStaticOther(c: Cursor): boolean {
  const start = c.pos;
  const effect = parseStaticUnbound(c);
  c.pos = start;
  return effect !== null && bindStaticOtherExclusions(effect) === null;
}

/** A continuous "has/gets ... if" instruction that fails its complete static
 * grammar must not become a one-shot resolving grant on classifier fallback.
 * Explicit temporary durations remain resolution text. */
export function hasUnsupportedStaticConditional(c: Cursor): boolean {
  const start = c.pos;
  const freshObjectChoice = c.attempt(c => {
    const what = parseStaticSubject(c);
    if (!what || containsStaticTarget(what)) return null;
    const group = parseStaticModifiers(c, what, true);
    return group?.modifiers.some(modifier => modifier.modifier === "abilities" && hasFreshProtectionChoice(modifier.abilities)) ? true : null;
  });
  c.pos = start;
  if (freshObjectChoice) return true;
  const freshPlayerChoice = c.attempt(c => {
    const who = parsePlayerRef(c);
    if (!who || isTargetedPlayerRef(who) || c.word("have", "has") === null) return null;
    const abilities = parseGainedAbilities(c);
    if (!abilities || !hasFreshProtectionChoice(abilities)) return null;
    const duration = parseDuration(c);
    return !duration || duration.duration === "as-long-as" ? true : null;
  });
  c.pos = start;
  if (freshPlayerChoice) return true;
  // CR 508.1g-h / 509.1f-g: these payments are declaration costs, not
  // optional payments made while resolving an instruction (CR 118.12a).
  const declarationCost = c.attempt(c => {
    if (!parseStaticSubject(c) || c.word("can't") === null) return null;
    const action = parseCantAction(c);
    if (!["attack", "block", "attack-or-block"].includes(typeof action === "string" ? action : "") || c.word("unless") === null) return null;
    return parseUnlessPayment(c) ? true : null;
  });
  c.pos = start;
  if (declarationCost) return true;
  const matched = c.attempt(c => {
    const what = parseStaticSubject(c);
    if (!what || what.ref === "target") return null;
    const verb = c.word("has", "have", "get", "gets");
    if (!verb) return null;
    // Ignore durations inside the granted keyword/quoted ability; those do
    // not give this outer grant a resolution-time duration.
    if (verb === "get" || verb === "gets") {
      if (!parsePtModifier(c)) return null;
    } else if (!parseGainedAbilities(c)) return null;
    // Only an outer duration on this first instruction distinguishes a
    // resolving pump. A later sentence's temporary grant, or a duration in
    // a coordinated quoted ability, cannot give the opening static a lifetime.
    // CR 611.3a-b and 614.15 distinguish continually evaluated modifiers from
    // self-replacement effects of a resolving spell/ability.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    let quoted = false;
    const remaining = c.tokens.slice(c.pos).filter(token => {
      if (token.kind === "punct" && token.value === '"') {
        quoted = !quoted;
        return false;
      }
      return !quoted;
    });
    const isWord = (values: string[]) => (token: typeof remaining[number] | undefined) => token?.kind === "word" && !token.possessive && values.includes(token.value);
    const firstIf = remaining.findIndex(isWord(["if"]));
    if (firstIf < 0) return null;
    const firstPeriod = remaining.findIndex(token => token.kind === "punct" && token.value === ".");
    const beforeCondition = remaining.slice(0, firstPeriod < 0 ? firstIf : Math.min(firstIf, firstPeriod));
    const temporary = beforeCondition.some(isWord(["until"])) || beforeCondition.some((token, index) =>
      token.kind === "word" && token.value === "this" && isWord(["turn", "combat"])(beforeCondition[index + 1]));
    return !temporary ? true : null;
  });
  c.pos = start;
  return matched === true;
}

function parseStaticUnbound(c: Cursor): StaticEffect | null {
  return c.attempt((c): StaticEffect | null => {
    const prevention = parseStaticPrevention(c, parseSentences);
    if (prevention) return prevention;
    const permission = parsePlayPermissionStatic(c);
    if (permission) return permission;
    // "If a spell cast this way would be put into your graveyard, exile it
    // instead." is a replacement effect (CR 614.1a) of the same static
    // ability, watching the spells its cast permission lets a player cast.
    const castReplacement = c.attempt((c): StaticEffect | null => {
      const permitted = parsePlayPermissionStaticPrefix(c);
      if (permitted?.static !== "play-permission" || permitted.permission.action !== "cast") return null;
      const rider = parseStaticReplacement(c, parseSentences, { afterCastPermission: true });
      return rider && { static: "group", effects: [permitted, rider] };
    });
    if (castReplacement) return castReplacement;
    const untapSuppression = parseStaticUntapSuppression(c);
    if (untapSuppression) return untapSuppression;
    const damageRetention = c.attempt((c): StaticEffect | null => {
      if (!c.words("damage", "isn't", "removed", "from")) return null;
      const what = parseObjectRef(c);
      if (!what || what.ref !== "self" && what.ref !== "this" || !c.words("during", "cleanup", "steps")) return null;
      c.punct(".");
      return c.done() ? { static: "retain-damage-during-cleanup", what } : null;
    });
    if (damageRetention) return damageRetention;
    const skip = parseStaticSkip(c, { player: parsePlayerRef, condition: parseCondition });
    if (skip) return skip;
    const alternative = parseStaticInsteadAlternative(c, c => parseStaticBase(c) ?? parseStaticGroup(c), (c, what) => parseStaticModifiers(c, what));
    if (alternative) return alternative;
    const effect = parseStaticBase(c) ?? parseStaticGroup(c);
    if (!effect) return null;
    if (c.word("otherwise") === null) return effect;
    c.punct(",");
    const otherwise = parseStaticBase(c);
    if (!otherwise || !c.done()) return null;
    if (effect.static === "conditional") return { ...effect, otherwise };
    if (effect.static === "modify" && effect.condition) {
      if (effect.conditionScope) return c.fail("per-object static otherwise branch");
      const { condition, ...inner } = effect;
      return { static: "conditional", condition, effect: inner, otherwise };
    }
    return c.fail("condition for static otherwise branch");
  });
}

/** Parse independently continuous clauses joined by "and" or a sentence
 * boundary. This grammar never converts resolving Effect nodes into statics.
 * The conjunction inherits only its explicit preceding grammatical subject;
 * pronouns inside granted abilities retain their separate source scope.
 * CR 611.3: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt */
function parseStaticGroup(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    const tokens = c.tokens.slice(c.pos);
    const subjectCursor = new Cursor(tokens);
    const subject = parseStaticSubject(subjectCursor);
    if (!subject || subject.ref === "target") return null;
    const subjectTokens = tokens.slice(0, subjectCursor.pos);
    let quoted = false;
    for (let index = subjectCursor.pos; index < tokens.length; index++) {
      const token = tokens[index];
      if (token.kind === "punct" && token.value === '"') { quoted = !quoted; continue; }
      if (quoted) continue;
      const isAnd = token.kind === "word" && !token.possessive && token.value === "and";
      const isPeriod = token.kind === "punct" && token.value === ".";
      if (!isAnd && !isPeriod) continue;
      let end = index;
      const previous = tokens[end - 1];
      if (previous?.kind === "punct" && previous.value === ",") end--;
      const leftCursor = new Cursor(tokens.slice(0, end));
      const left = parseStaticBase(leftCursor);
      if (!left || !leftCursor.done()) continue;
      // Separate entry replacement abilities can share a paragraph. Their
      // group represents the same entering source, not sequential resolving
      // tap/choose actions (CR 614.1c-d, 614.12, 616.1).
      const entry = isPeriod && (left.static === "enters-tapped" || left.static === "enters-with-counters") &&
        (subject.ref === "this" || subject.ref === "self");
      // A sentence boundary closes a condition's scope: "Equipped creature
      // gets +1/+1. As long as it's red, it has trample." (Tenza, Godo's
      // Maul). Only a conjunction leaves a trailing condition ambiguous.
      const clause = (effect: StaticEffect): boolean => isUngovernedStaticClause(effect) || (isPeriod && isSentenceStaticClause(effect));
      if (!entry && !clause(left)) continue;
      let tail = tokens.slice(index + 1);
      if (entry && tail[0]?.kind === "word" && tail[0].value === "as" && tail[1]?.kind === "word" && tail[1].value === "it")
        tail = [tail[0], ...subjectTokens, ...tail.slice(2)];
      const remaining = staticContinuationTokens(tail, subject, subjectTokens, isAnd);
      if (!remaining) continue;
      const rightCursor = new Cursor(remaining);
      const right = parseStaticUnbound(rightCursor);
      if (!right || !rightCursor.done() || (entry ? right.static !== "as-enters" : !clause(right))) continue;
      // A conditional sentence accepted only at the sentence boundary may
      // name no second singular object: "As long as this Equipment is
      // tapped, it doesn't untap …" leaves "it" ambiguous.
      if (!entry && !isUngovernedStaticClause(right) && namesAnotherObject(tail)) continue;
      if (entry && right.static === "as-enters" && JSON.stringify(right.what) !== JSON.stringify(subject)) continue;
      // "..., where X is ..." can bind the preceding instruction as well.
      // Do not assign a final binding solely to the right clause when a left
      // clause also depends on that same free variable.
      if (containsField(right, "variable", "x") && containsField(left, "amount", "x")) continue;
      // A quoted continuation needs its own enclosure. Keep the inherited
      // subject at the earlier clause so its tokens cannot overlap the grant.
      const printedSubject = "what" in left && left.what;
      if (c.printed && remaining[0] === subjectTokens[0] && printedSubject &&
        typeof printedSubject === "object" && containsField(right, "gained", "quoted")) {
        const inherit = (clause: StaticEffect): void => {
          if (clause.static === "group") clause.effects.forEach(inherit);
          else if ("what" in clause && clause.what && typeof clause.what === "object" &&
            JSON.stringify(clause.what) === JSON.stringify(printedSubject))
            c.realias(clause.what, printedSubject);
        };
        inherit(right);
      }
      c.pos = c.tokens.length;
      return { static: "group", effects: [left, ...(right.static === "group" ? right.effects : [right])] };
    }
    return null;
  });
}

function containsField(value: unknown, key: string, expected: string): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(item => containsField(item, key, expected));
  if (key in value && (value as Record<string, unknown>)[key] === expected) return true;
  return Object.values(value).some(item => containsField(item, key, expected));
}

/** The active-player prefix is represented for continuous modifiers and
 * player ability grants; permissions, prevention and cost rules scoped to a
 * turn keep their own grammars. */
function isTurnScopedModifier(effect: StaticEffect): boolean {
  if (effect.static === "group") return effect.effects.every(isTurnScopedModifier);
  if (effect.static === "conditional") return !effect.otherwise && isTurnScopedModifier(effect.effect);
  // A static prevention applies to each damage event while the turn condition holds.
  // Combat damage is assigned once, in that turn's combat damage step.
  if (effect.static === "combat-rule" && effect.rule.rule === "damage-assignment-value") return true;
  return effect.static === "modify" || effect.static === "player-abilities" || effect.static === "prevent-damage"
    || effect.static === "activation-timing";
}

function isUngovernedStaticClause(effect: StaticEffect): boolean {
  if (effect.static === "group") return effect.effects.every(isUngovernedStaticClause);
  if (!["modify", "cant", "combat-rule", "untap-step-suppression", "player-abilities", "prohibit", "cast-limit"].includes(effect.static)) return false;
  // A trailing condition could govern the whole conjunction. Keep those
  // forms unsupported until their scope has an explicit representation.
  return !hasOuterCondition(effect);
}

/** Unquoted words that introduce or name a singular object other than the
 * continued subject. */
function namesAnotherObject(tokens: Token[]): boolean {
  let quoted = false;
  return tokens.some(token => {
    if (token.kind === "punct" && token.value === '"') { quoted = !quoted; return false; }
    if (quoted) return false;
    if (token.kind === "selfref") return true;
    return token.kind === "word" && ["this", "that", "target", "another", "enchanted", "equipped"].includes(token.value);
  });
}

/** A complete static sentence whose own condition, leading or trailing,
 * cannot reach a neighbouring sentence. */
function isSentenceStaticClause(effect: StaticEffect): boolean {
  if (effect.static === "group") return effect.effects.every(isSentenceStaticClause);
  if (effect.static === "conditional") return !effect.otherwise && isSentenceStaticClause(effect.effect);
  return ["modify", "cant", "combat-rule", "untap-step-suppression", "player-abilities", "prohibit", "cast-limit"].includes(effect.static);
}

function hasOuterCondition(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(hasOuterCondition);
  if ("gained" in value && value.gained === "quoted") return false;
  if ("condition" in value && value.condition) return true;
  if ("prohibition" in value && "when" in value && value.when) return true;
  return Object.values(value).some(hasOuterCondition);
}

function staticContinuationTokens(tokens: Token[], subject: ObjectRef, subjectTokens: Token[], conjunction: boolean): Token[] | null {
  const word = (token: Token | undefined, value: string) => token?.kind === "word" && !token.possessive && token.value === value;
  // "As long as it's legendary, it gets an additional +2/+2.": both
  // pronouns of a following conditional sentence name the preceding subject.
  // That one sentence is restated with its condition trailing ("Equipped
  // creature gets an additional +2/+2 as long as equipped creature is
  // legendary"), which has the same meaning and keeps the condition inside
  // its own sentence; any later sentence follows unchanged.
  if (!conjunction && word(tokens[0], "as") && word(tokens[1], "long") && word(tokens[2], "as")) {
    const isPunct = (token: Token | undefined, value: string) => token?.kind === "punct" && token.value === value;
    const comma = tokens.findIndex(token => isPunct(token, ",") || isPunct(token, '"') || isPunct(token, "."));
    if (comma < 0 || !isPunct(tokens[comma], ",")) return null;
    let end = tokens.findIndex((token, index) => index > comma && (isPunct(token, ".") || isPunct(token, '"')));
    if (end < 0) end = tokens.length;
    else if (!isPunct(tokens[end], ".")) return null;
    const condition = pronounSubject(tokens.slice(3, comma), subject, subjectTokens) ?? tokens.slice(3, comma);
    const body = pronounSubject(tokens.slice(comma + 1, end), subject, subjectTokens);
    if (!body) return null;
    // "they also have vigilance": "also" only marks the added modification.
    const also = word(body[subjectTokens.length], "also") ? 1 : 0;
    return [...body.slice(0, subjectTokens.length), ...body.slice(subjectTokens.length + also),
      ...tokens.slice(0, 3), ...condition, ...tokens.slice(end)];
  }
  const first = tokens[0];
  if (!first) return null;
  if (first.kind !== "word" || first.possessive) return tokens;
  if (first.value === "its" && ["self", "this", "enchanted", "equipped"].includes(subject.ref)) {
    const last = subjectTokens[subjectTokens.length - 1];
    if (last?.kind === "word" || last?.kind === "selfref")
      return [...subjectTokens.slice(0, -1), { ...last, possessive: true }, ...tokens.slice(1)];
  }
  if (first.value === "it" || first.value === "they") {
    const explicitlyEach = subjectTokens[0]?.kind === "word" && subjectTokens[0].value === "each";
    const plural = subject.ref === "each" ? !explicitlyEach : subject.ref === "them" ? true :
      "count" in subject && subject.count?.amount === "fixed" ? subject.count.value !== 1 :
      ["self", "this", "enchanted", "equipped", "it", "that"].includes(subject.ref) ? false : undefined;
    if (plural === undefined || plural !== (first.value === "they")) return null;
    return [...subjectTokens, ...tokens.slice(1)];
  }
  if (conjunction && ["get", "gets", "has", "have", "gain", "gains", "lose", "loses", "can't", "can", "doesn't", "don't", "must", "attack", "attacks", "block", "blocks"].includes(first.value))
    return [...subjectTokens, ...tokens];
  return tokens;
}

/** Current-state predicates a static ability can check continuously (CR
 * 611.3a). Anything scoped to an event, a roll, a choice or a history is a
 * resolution outcome, not a state. */
const STATE_CONDITIONS = new Set(["control", "count", "control-count", "status", "compare", "is-filter", "has-keyword",
  "cards-in-hand", "not", "any-of", "all-of", "designation", "most-common-color", "life-total", "completed-dungeon",
  "player-counters", "your-turn", "not-your-turn", "day-night", "full-party", "paired", "opponent-count", "current-phase"]);
/** Quantities of the current game state, never of an event, payment, choice
 * or history (e.g. "the amount of mana spent to cast it"). */
const STATE_AMOUNTS = new Set(["fixed", "count", "attribute", "attribute-extremum", "attribute-sum", "counter-count", "devotion",
  "distinct-count", "life-total", "life-total-extremum", "opponent-count", "party-size", "player-count", "speed",
  "starting-life-total", "plus", "minus", "half", "twice", "product", "per-player-extremum", "commander-color-identity-count"]);

function isStatePredicate(condition: Condition): boolean {
  let state = true;
  const visit = (value: unknown): void => {
    if (!state || !value || typeof value !== "object") return;
    if (Array.isArray(value)) { value.forEach(visit); return; }
    const node = value as Record<string, unknown>;
    if (typeof node.condition === "string" && !STATE_CONDITIONS.has(node.condition)) state = false;
    if (typeof node.amount === "string" && !STATE_AMOUNTS.has(node.amount)) state = false;
    if ("scope" in node || "roll" in node || "window" in node || "during" in node) state = false;
    Object.values(node).forEach(visit);
  };
  visit(condition);
  return state;
}

/** The exact states a static "unless" accepts: the object's own combat or
 * tap status ("unless it's attacking [or blocking]", Tadeas, Juniper
 * Ascendant) and the turn or phase ("unless it's your main phase"). */
function isAllowlistedUnlessState(condition: Condition): boolean {
  if (condition.condition === "any-of") return condition.conditions.every(isAllowlistedUnlessState);
  if (condition.condition === "status") {
    const ref = (condition.what as { ref?: unknown }).ref;
    return Object.keys(condition).length === 3 && (ref === "it" || ref === "self" || ref === "this") &&
      ["attacking", "blocking", "tapped", "untapped"].includes(condition.status as string);
  }
  return condition.condition === "current-phase" || condition.condition === "your-turn" || condition.condition === "not-your-turn";
}

/** Replace a leading "it"/"they" (or "it's"/"they're") with the preceding
 * subject, when its number agrees; null when there is no such pronoun. */
function pronounSubject(tokens: Token[], subject: ObjectRef, subjectTokens: Token[]): Token[] | null {
  const first = tokens[0];
  if (first?.kind !== "word" || first.possessive) return null;
  const contraction = first.value === "it's" ? "is" : first.value === "they're" ? "are" : null;
  const singular = first.value === "it" || first.value === "it's";
  if (!singular && first.value !== "they" && first.value !== "they're") return null;
  if (subject.ref !== "self" && subject.ref !== "this" && subject.ref !== "enchanted" && subject.ref !== "equipped" &&
    !(subject.ref === "each" && subjectTokens[0]?.kind === "word" && subjectTokens[0].value !== "each")) return null;
  if (singular !== (subject.ref !== "each")) return null;
  const verb: Token[] = contraction ? [{ kind: "word", value: contraction, raw: contraction, possessive: false }] : [];
  return [...subjectTokens, ...verb, ...tokens.slice(1)];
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

function parseStaticBase(c: Cursor): StaticEffect | null {
  return c.attempt((c): StaticEffect | null => {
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
      const turn: Condition | null = c.words("during", "your", "turn") ? { condition: "your-turn" }
        : c.words("during", "turns", "other", "than", "yours") ? { condition: "not-your-turn" } : null;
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
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
      if (c.word("prepared") !== null) { // CR 722.3a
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

    return c.fail("static ability");
  });
}

/** Alternative payment choices happen during casting (CR 118.9, 601.2b/f),
 * so the same sacrifice/exile wording must not become a resolving effect.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt */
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
