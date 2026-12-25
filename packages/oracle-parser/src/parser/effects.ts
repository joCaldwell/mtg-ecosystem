// Effect sentence parsing: the imperative text of spells, trigger bodies,
// and activated-ability bodies.

import type {
  Ability, AbilityRemoval, Amount, AnnouncementTime, CantAction, Condition, CounterSpec, DamageTarget, Duration, Effect, GainedAbility,
  ObjectFilter, ObjectRef, PlayerRef, Sentence, SignedAmount,
  ZoneRef, SpecifiedTokenSpec, TokenSpec,
} from "../ast.ts";
import type { Token } from "../lexer.ts";
import { CARD_TYPES, COLORS, canonicalSubtypeName, singularize } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parseKeyword } from "./keywords.ts";
import { parseCostList, parseEnergyPayment } from "./costs.ts";
import { parseStatedPayment } from "./amount-payments.ts";
import { parseDelayedPrefix, parseDelayedSuffix } from "./delayed.ts";
import { parsePlayInstruction, parsePermissionSpellAbilities } from "./permissions.ts";
import { parseGrantRider, registerRiderGrantParser, registerRiderSentenceParser } from "./permission-riders.ts";
import { parseLoyaltyLimitEffect } from "./activation-rules.ts";
import { parseTargetingEffect } from "./targeting-rules.ts";
import { parseLookPermissionEffect } from "./persistent-rules.ts";
import { parseUntapSuppressionEffect } from "./untap.ts";
import { liftCardExileCounters, parseDefiniteCardExileCounters, parseExileCounters, parseExileUntil, parseRepeatedHandExile } from "./linked-exile.ts";
import { parseAddManaEffect, parseManaRetention, parseManaSpendingRules } from "./mana.ts";
import { parsePrevention, parsePreventionSentence } from "./prevention.ts";
import { parseRedirectionSentence } from "./damage-redirection.ts";
import { parseAttackedRecipient, parseCombatEffect } from "./combat.ts";
import { parseCoordinatedReplacement, parseReplacementSentence } from "./replacement.ts";
import { parseResolutionReplacement } from "./resolution-replacement.ts";
import { parseTokenSpec, parseTokenStatsSentence } from "./token-spec.ts";
import { parseBecomeCopyExceptions } from "./entry-copy.ts";
import { parseObjectActions } from "./object-actions.ts";
import { foldFaceDownCharacteristics, followsFaceInstruction, matchesDestroyedThisWay, parseStatusAction } from "./status-actions.ts";
import { parseStickerAction } from "./stickers.ts";
import { parseBattlefieldEntryDetails, hasExplicitSourceZone } from "./entry.ts";
import { parseUnlessPayment } from "./payment-choices.ts";
import { parseOfferedDamageFallback, parseUnlessDamage } from "./unless-damage.ts";
import { parseNamedOptions, parseValueChoice } from "./choices.ts";
import { parseSelfReplacement, withSelfReplacement } from "./self-replacement.ts";
import { foldCounterDestination } from "./counter-destination.ts";
import { parseModalEffect } from "./modal.ts";
import { carryClonedGrants, carryPrintedOrigin, carryPrintedToken } from "../printed/capture.ts";
import { SentenceRecorder, recordWhole } from "./sentence-spans.ts";
import { parseProhibitionEffect } from "./prohibitions.ts";
import { parseUntargetable } from "./untargetable.ts";
import { parsePlayerRuleEffect } from "./player-rules.ts";
import { parseLegendRuleEffect } from "./legend-rule.ts";
import { parseEndEffectAction } from "./effect-endings.ts";
import { parseAllCreatureTypes } from "./type-grants.ts";
import { parseCostModificationEffect } from "./cost-modifiers.ts";
import { foldCopyRetarget, parseStackCopy, parseChooseNewTargets, parseOpponentCopyBonus, type StackCopyInputProof } from "./stack-copy.ts";
import { castCopiesAreCreated, parseCardCopy, parseEachCardCopyCast } from "./card-copy.ts";
import { parseDiceRoll } from "./dice.ts";
import { foldCounterTotalLimit } from "./counter-limits.ts";
import { foldCoinFlipOutcome, parseDivisionTargets, parseQuantityOp, parseRandomSelection, quantityOpAcceptsDuration } from "./quantity-ops.ts";
import { clashOutcomeHasClash, parseClashOutcomeCondition, parseKeywordActionStep } from "./keyword-actions.ts";
import { parseBeheldCondition } from "./behold.ts";
import { parseVoteResultCondition, parseVoteRiderChoice, voteReferencesResolved } from "./votes.ts";
import { parseOnePile, parsePileStep, pileReferencesResolved } from "./piles.ts";
import { parseSearchZones } from "./search.ts";
import { parseLibraryScan } from "./library-scan.ts";
import { parseLibraryTopMana } from "./library-top-mana.ts";
import { parseContextualLibraryPlacement, parseLibraryDepth, parseSameLibraryPlacement, parseSplitPairMember } from "./library-placement.ts";
import { parseCounterChoice } from "./counter-choices.ts";
import { foldMillRepetition, parseExileAndSearchPlacement, parseExileReturnReplacement, parsePermanentRepresentatives, parseRestSacrifice, parseDistinctFights, parsePerObjectCounterKind, parseLinkedOwnersBottomPlacement, parseGroupedSearchPlacement, parseGroupedRevealPlacements } from "./compound-results.ts";
import { disjointPools } from "./pooled-counts.ts";
import { parseRemoveCountedCounters } from "./counter-anaphora.ts";
import { parsePlacementChoice } from "./placement-choices.ts";
import { isPluralTargetPlayers, parsePluralTargetPlayers } from "./player-targets.ts";
import { forEachContinuationsScoped, parseForEach, parseGoadedCombatTrigger } from "./for-each.ts";
import { parseExceptFor } from "./filter-exceptions.ts";
import { parseCommanderCastUnit, parseHistoryUnit } from "./history-amounts.ts";
import { parseTemporal, parseUpkeepInsertion } from "./temporal.ts";
import { foldRetainedTypeSentence, parseResolvingCharacteristics } from "./resolving-characteristics.ts";
import { parseBecomeChoice } from "./characteristic-choices.ts";
import { parseOtherPlayerMay, parsePlayerGroupActor, performedBy } from "./player-actors.ts";
import { anyOneOfAnswered, parseAnyOnePlayerMay } from "./any-player.ts";
import { parseManaSpentUnit } from "./mana-spent-units.ts";
import { parseVillainousChoice } from "./villainous-choice.ts";
import { labelsChosenFirst, parseChooseFriendOrFoe } from "./friend-or-foe.ts";
import { parseDoesTheSame } from "./same-instruction.ts";
import { parseOtherPlayerCausative } from "./causatives.ts";
import { parseInheritedCounters } from "./counter-inheritance.ts";
import { foldExtremumTieRule } from "./extremum-ties.ts";
import { parseRepeatProcess } from "./repeat-process.ts";
import { parsePlayerControl } from "./player-control.ts";
import { parseMiscEffect } from "./misc-effects.ts";
import { parseSetLifeTotal } from "./life-totals.ts";
import { parseChangeTargets, parseRandomReselectionOfSingleTarget, parseRandomReselectionOfSpellAndCopy,
  parseEnteredPermanentExchange, parsePairedPlayerAttackRule } from "./target-changes.ts";
import { parseChangeText } from "./text-changes.ts";
import { parseNextSpellModification } from "./next-spell.ts";
import { hasCombatHistory, parseAggregateCount } from "./aggregates.ts";
import { isPluralObjectRef, parseDistributiveDamage, parseTheOther } from "./quantified-selections.ts";
import { parseUnitQuantity } from "./quantities.ts";
import { parseAttackedPlayerUnit, parseOpponentUnit } from "./player-counts.ts";
import { parseCounterUnit, scaleByUnit } from "./counter-quantities.ts";
import { parseKickCount } from "./history-units.ts";
import { ownNameAsThisToken } from "./token-names.ts";
import { foldUnpreventableClause, foldUnpreventableSentence } from "./damage-riders.ts";
import { foldExcessDamageSentence } from "./excess-damage.ts";
import { parseInvertedBattlefieldMove } from "./inverted-moves.ts";
import { parseElidedCounterRemoval } from "./counter-alternatives.ts";
import { foldEntrySentence } from "./entry-sentences.ts";
import { carriesFreshChoice, parseCoordinatedSubjects, parseCopyPairFollowup } from "./subject-lists.ts";
import { defineChosenDifference, withConditionDifference } from "./condition-differences.ts";
import { withinEmblem } from "./emblem-scope.ts";
import { deferredHalf, parseHalfOwnLibrary, parseHalfOwnLife, parseThirdOwnLife, parseWithSentenceRounding, resolveDeferredRounding, resolveRoundingHere, roundingFollowsSentence, withDeferredRounding } from "./half-amounts.ts";
import { splitsSharedScope } from "./shared-scope.ts";
import {
  attachKeywordCostDefinition, grantsSuspendAfterCounterFilter, parseAbilitiesOf, parseAbilityProhibitionEffect, parseBareSuspendGrant, parseDeferredCostKeyword,
  parseKeywordChoiceGrant, parseKeywordCostDefinition, parseKeywordFamilyRemoval, parseProtectionChoiceGrant,
} from "./ability-grants.ts";
import {
  parseAmount, parseAmountAdjustment, parseCondition, parseCount, parseCounterSpec,
  parseDuration, parseEqualTo, parseFilter, parsePooledEachFilter, parseObjectRef, parseObjectSelection, parseCardExtraction, parsePlayerRef, parsePossessiveObject,
  parseZoneRef, isTargetedPlayerRef, isPluralPlayerRef, parsePossessivePlayer,
} from "./refs.ts";
import { parseResumedFilterQualifiers, targetSelectionProvenance } from "./refs.ts";
import { parsePaidCosts } from "./paid-costs.ts";

// Late-bound full-line parser, used for quoted abilities ("gains '{T}: …'").
// Registered by parser/index.ts to avoid a hard import cycle.
let lineParser: ((tokens: Token[], options: Token[][]) => Ability | null) | null = null;
export function registerLineParser(fn: (tokens: Token[], options: Token[][]) => Ability | null): void {
  lineParser = fn;
}

export interface EffectContext {
  /** Modal bullet options (token lists), when the line owns "Choose one —" bullets. */
  modalOptions: Token[][];
  /** Subject of the previous step, for "…and gains flying" with elided subject. */
  lastSubject?: ObjectRef;
  /** Actor of a coordinated conjugated verb, e.g. "opponent draws ... and discards". */
  lastPlayer?: PlayerRef;
  /** A token-specific immediate-trigger copy proof, never inherited by a
   * newly created/quoted body. The marker is immutable across backtracking. */
  stackCopyInput?: StackCopyInputProof;
  /** The current body belongs to one proven trigger, never a nested body. */
  triggerScope?: "cast" | "leaves-self" | "dies-self" | "adds-mana-chosen" | "taps-for-mana-chosen" | "stack-single-target" | "enters-permanent" | "first-upkeep" | "declared-attackers";
  /** Only result-table row parsers set this; fresh nested bodies do not inherit it. */
  allowRollAgain?: boolean;
  /** Actor of an elided imperative verb after "[player] may"; set only while
   * parseStep parses the instruction that "may" governs. */
  impliedActor?: PlayerRef;
  /** "You gain life and draw cards equal to its power": the amount printed
   * once after the second verb, read at token `at` and owned by that verb's
   * instruction; the first instruction holds an alias of it. */
  sharedTrailingAmount?: { at: number; end: number; amount: Amount };
}

function containsEffect(value: unknown, kind: Effect["effect"]): boolean {
  if (Array.isArray(value)) return value.some(item => containsEffect(item, kind));
  if (!value || typeof value !== "object") return false;
  if ("effect" in value && value.effect === kind) return true;
  return Object.values(value).some(item => containsEffect(item, kind));
}

// ---------------------------------------------------------------------------
// Sentences
// ---------------------------------------------------------------------------

/** "If all chose A, … If all chose B, … Otherwise, …": the fallback follows
 * neither, and no instruction changes what was chosen (CR 608.2c). */
function neitherChoice(first: Sentence | undefined, second: Sentence): Condition | null {
  const [a, b] = [first?.condition, second.condition];
  return a?.condition === "chose-option" && b?.condition === "chose-option" && a.option !== b.option &&
      a.who.player === b.who.player && !first?.otherwise
    ? { condition: "all-of", conditions: [{ condition: "not", of: a }, { condition: "not", of: b }] } : null;
}

/** "If each opponent chose silence, … deals 4 damage to each of them": them
 * are the players the condition names. */
function damageTheChoosers({ condition, steps }: Sentence): void {
  if (condition?.condition !== "chose-option") return;
  for (const step of steps)
    if (step.effect === "damage" && step.to.to === "object" && step.to.ref.ref === "each" && step.to.ref.filter.fromAmong?.ref === "them")
      step.to = { to: "player", ref: condition.who };
}

export function parseSentences(c: Cursor, ctx: EffectContext): Sentence[] | null {
  const previousSubject = ctx.lastSubject;
  const previousPlayer = ctx.lastPlayer;
  const start = c.pos;
  const result = c.attempt((c): Sentence[] | null => {
    const addedStep = ctx.triggerScope === "first-upkeep" && parseUpkeepInsertion(c);
    if (addedStep) return [{ steps: [addedStep] }];
    const reselection = ctx.triggerScope === "stack-single-target" && parseRandomReselectionOfSingleTarget(c);
    if (reselection) return [{ steps: [reselection] }];
    const exchange = ctx.triggerScope === "enters-permanent" && parseEnteredPermanentExchange(c);
    if (exchange) return exchange;
    const topMana = parseLibraryTopMana(c);
    if (topMana) return [{ steps: [topMana] }];
    const sentences: Sentence[] = [];
    const recorder = new SentenceRecorder(c, sentences, ctx.modalOptions);
    while (!c.done()) {
      if (!recorder.step()) return c.fail("a sentence that states something of the instruction it completes");
      const lastSentence = sentences.at(-1);
      const clauseStart = c.pos;
      // Outcome clauses of a coin flip (CR 705.2) belong to that flip.
      const totalLimit = foldCounterTotalLimit(c, lastSentence);
      if (totalLimit === null) return null;
      if (totalLimit) continue;
      const flipOutcome = foldCoinFlipOutcome(c, lastSentence, body => parseSentences(body, { modalOptions: ctx.modalOptions }));
      if (flipOutcome === null) return null;
      if (flipOutcome === "folded") continue;
      if (lastSentence) {
        const replacement = parseSelfReplacement(c, lastSentence, body => parseSentences(body, { modalOptions: ctx.modalOptions }));
        if (replacement) {
          // The step prints the instruction it replaces too.
          c.fold(replacement, recorder.lastStart());
          sentences[sentences.length - 1] = withSelfReplacement(lastSentence, replacement);
          continue;
        }
        if (foldCounterDestination(c, lastSentence)) continue;
        if (sentences.length === 1 && foldMillRepetition(c, lastSentence)) continue;
        const continuation = parseExileAndSearchPlacement(c, lastSentence, parseShuffle)
          ?? parseGroupedSearchPlacement(c, lastSentence, sentences.at(-2)) ?? parseGroupedRevealPlacements(c, lastSentence)
          ?? parseDistinctFights(c, lastSentence) ?? parseRestSacrifice(c, lastSentence) ?? parseRandomReselectionOfSpellAndCopy(c, lastSentence)
          ?? (sentences.length === 1 ? parsePairedPlayerAttackRule(c, lastSentence) : null);
        if (continuation) { sentences.push(continuation); continue; }
        if (foldCopyAbilityGrant(c, lastSentence)) continue;
        const freeGrant = parseConditionalFreeGrant(c, lastSentence);
        if (freeGrant) { sentences.push(freeGrant); continue; }
        if (foldSuspendCastingCost(c, lastSentence)) continue;
        const cast = ctx.triggerScope === "cast" && sentences.length === 1 ? parseCastMatchingTrigger(c, lastSentence) : null;
        if (cast) { sentences.push(cast); continue; }
        if (foldUnpreventableSentence(c, lastSentence)) continue;
        if (foldExcessDamageSentence(c, lastSentence)) continue;
        if (foldEntrySentence(c, lastSentence)) continue;
        const tieRule = foldExtremumTieRule(c, sentences, { parseFilter, parsePlayerRef, parseSteps: c => parseSteps(c, ctx) });
        if (tieRule === null) return null;
        if (tieRule) continue;
      }
      if (lastSentence && foldRetainedTypeSentence(c, lastSentence)) continue;
      if (lastSentence && foldFaceDownCharacteristics(c, lastSentence)) continue;
      if (lastSentence && followsFaceInstruction(lastSentence) && c.isWord("it's", "they're")) return c.fail("face-down characteristics that agree with the face-down instruction");
      // "The flashback cost is equal to its mana cost." completes the cost
      // keyword granted by the directly preceding instruction.
      const costDefinition = lastSentence ? parseKeywordCostDefinition(c) : null;
      if (costDefinition) {
        if (!attachKeywordCostDefinition(c, clauseStart, lastSentence!.steps, costDefinition)) return c.fail("one preceding grant of that cost keyword");
        if (!c.punct(".") && !c.done()) return null;
        continue;
      }
      const previousStep = sentences[sentences.length - 1]?.steps.at(-1);
      if (containsEffect(previousStep, "grant-play-permission")) {
        const permission = previousStep?.effect === "grant-play-permission" ? parsePermissionSpellAbilities(c, previousStep.permission) : null;
        if (permission && previousStep?.effect === "grant-play-permission") {
          previousStep.permission = permission;
          c.fold(previousStep, clauseStart);
          continue;
        }
        if (previousStep && parseGrantRider(c, previousStep)) continue;
        // "That creature gains haste." after a cast permission describes the
        // permanent the permitted spell becomes; it is a rider on the
        // permission or nothing, never a grant made as the permission is created.
        if (c.isWord("that") && c.peek(1)?.kind === "word" && ["creature", "permanent", "artifact", "enchantment", "planeswalker"].includes((c.peek(1) as { value: string }).value)
            && c.peek(2)?.kind === "word" && ["gains", "has", "gets", "enters"].includes((c.peek(2) as { value: string }).value))
          return c.fail("represented rider on the permitted spell's permanent");
        const dependent = c.attempt(c => {
          if (!c.words("if", "you") || c.word("do", "don't") === null) return null;
          return true;
        });
        if (dependent) return c.fail("represented future permission-dependent instruction");
      }
      // "If you don't cast it, …" tests the optional cast of the directly
      // preceding instruction; anywhere else it has no referent.
      if (c.attempt(c => c.words("if", "you", "don't", "cast") ? true : null)) {
        c.pos -= 4;
        const offered = previousStep?.effect === "play-card" && previousStep.optional === true && previousStep.instruction.action === "cast"
          && previousStep.instruction.who.player === "you";
        if (!offered || sentences[sentences.length - 1].steps.length !== 1) return c.fail("optional cast instruction directly before 'if you don't cast it'");
      }
      // "That spell has/gains …" right after a cast/play instruction is about
      // the spell cast with it (CR 601.2f, 608.2c). Unless it was folded into
      // the permission above it must not become a free-standing grant to
      // some other spell on the stack.
      if (previousStep && (containsEffect(previousStep, "grant-play-permission") || containsEffect(previousStep, "play-card"))) {
        const spellGrant = c.attempt(c => (c.words("that", "spell") && c.word("has", "gains") !== null)
          || (c.words("those", "spells") && c.word("have", "gain") !== null) ? true : null);
        if (spellGrant) return c.fail("abilities of a spell cast with the preceding permission");
        // After a lasting permission the spell doesn't exist yet, so no
        // resolving instruction can be about "that spell" either.
        if (containsEffect(previousStep, "grant-play-permission") && c.attempt(c => (c.words("that", "spell") || c.words("those", "spells")) ? true : null))
          return c.fail("rider of the preceding permission");
      }
      // "Otherwise, …" attaches to the previous sentence.
      if (sentences.length > 0 && c.attempt((c) => (c.word("otherwise") !== null ? true : null))) {
        const previous = sentences[sentences.length - 1];
        if (!previous.condition || previous.otherwise) return c.fail("one otherwise branch after a condition");
        const neither = neitherChoice(sentences.at(-2), previous);
        c.punct(",");
        // An elided actor in the fallback is you, never the player of the
        // sentence it replaces ("If they do, they … Otherwise, exile …").
        ctx.lastSubject = undefined;
        ctx.lastPlayer = undefined;
        // The fallback states its own actors: an imperative here is yours,
        // not an elided action of the player named in the instruction before.
        ctx.lastSubject = undefined;
        ctx.lastPlayer = undefined;
        const steps = parseSteps(c, ctx);
        if (!steps) return null;
        if (!c.punct(".") && !c.done()) return null;
        if (neither) {
          // "Otherwise" prints no "if", so this sentence has no kind.
          sentences.push({ condition: neither, steps });
          continue;
        }
        const on = otherwiseScope(previous, steps);
        if (!on) return c.fail("unambiguous otherwise condition or action outcome");
        previous.otherwise = { on, steps };
        continue;
      }
      const previousSentence = sentences[sentences.length - 1];
      const previous = previousSentence?.steps.at(-1);
      // CR 106.6: "this mana" / "that mana" sentences qualify the mana just
      // produced; they are not further instructions of this ability.
      if (previous?.effect === "add-mana" && !previous.riders && !previousSentence.otherwise &&
          previousSentence.steps.filter(step => step.effect === "add-mana").length === 1) {
        const from = c.pos;
        const rules = parseManaSpendingRules(c, body => parseSentences(body, { modalOptions: [] }), !previous.restriction);
        if (rules) {
          Object.assign(previous, rules);
          c.fold(previous, from);
          c.fold(previousSentence, from);
          continue;
        }
      }
      // CR 500.5: the same holds for how long that mana stays unspent.
      const produced = previousSentence && !previousSentence.otherwise ? previousSentence.steps.filter(step => step.effect === "add-mana") : [];
      if (produced.length === 1 && produced[0].effect === "add-mana" && !produced[0].keptUntil) {
        const keptUntil = parseManaRetention(c, produced[0].who);
        if (keptUntil) {
          produced[0].keptUntil = keptUntil;
          c.fold(produced[0], clauseStart);
          continue;
        }
      }
      const ending = parseEndEffectAction(c, sentences);
      if (ending === false) return c.fail("open-ended continuous effect for 'this effect'");
      if (ending) { sentences.push({ steps: [ending] }); continue; }
      const offered = parseOfferedDamageFallback(c, c => parseSentence(c, ctx));
      if (offered) { sentences.push(offered); continue; }
      const copyContinuation = parseEachCardCopyCast(c, previousSentence) ?? parseOpponentCopyBonus(c, previousSentence);
      if (copyContinuation) { sentences.push(copyContinuation); continue; }
      const repeatedHandExile = sentences.length === 1 && parseRepeatedHandExile(c, previousSentence);
      if (repeatedHandExile) { sentences.push(...repeatedHandExile); continue; }
      const goaded = parseGoadedCombatTrigger(c, sentences.at(-2), previousSentence);
      if (goaded) { sentences.push(goaded); continue; }
      const sameInstruction = parseDoesTheSame(c, sentences.at(-1));
      if (sameInstruction) { sentences.push(sameInstruction); continue; }
      // CR 111.3: the token's printed power and toughness, stated after it.
      if (previous?.effect === "create-token" && !previousSentence.otherwise && "types" in previous.token &&
          previous.token.types.includes("creature") && !previous.token.power && !previous.token.toughness &&
          previous.count.amount === "fixed" && previous.count.value === 1 && !previous.forEach &&
          !(previous.who && isPluralPlayerRef(previous.who)) &&
          !previousSentence.steps.slice(0, -1).some(step => containsEffect(step, "create-token"))) {
        const stats = parseTokenStatsSentence(c);
        if (stats) {
          previous.token.power = stats.power;
          previous.token.toughness = stats.toughness;
          c.fold(previous.token, clauseStart);
          c.fold(previous, clauseStart);
          continue;
        }
      }
      const tokenDefinition = containsEffect(sentences, "create-token") && hasTokenDefinitionSubject(c);
      const from = c.pos;
      const beginsThen = c.isWord("then");
      const s = (roundingFollowsSentence(c) ? parseWithSentenceRounding(c, () => parseSentence(c, ctx)) : parseSentence(c, ctx))
        ?? (previousSentence && sentences.length === 1 ? parseCopyPairFollowup(c, previousSentence, { parseObjectRef, parsePtModifier }) : null);
      if (!s) break; // leave the cursor at the failed sentence; caller decides
      if (!clashOutcomeHasClash(sentences, s, containsEffect)) return c.fail("clash before its result is tested");
      if (!voteReferencesResolved(sentences, s)) return c.fail("vote offering the choice that its result names");
      if (!pileReferencesResolved(sentences, s)) return c.fail("separation into piles (and a pile choice) before a pile is used");
      const suffix = conditionalSuffixes.get(s);
      if (suffix) {
        if (tokenDefinition) return c.fail("complete copiable token definition");
        sentences.push(s, suffix);
        continue;
      }
      const thenPrefix = thenPrefixes.get(s);
      if (thenPrefix) {
        if (tokenDefinition) return c.fail("complete copiable token definition");
        // The prefix is a sentence of its own: it must pass the same
        // antecedent checks as any other, before the conditional half does.
        if (!clashOutcomeHasClash(sentences, thenPrefix, containsEffect) || !voteReferencesResolved(sentences, thenPrefix) ||
          !pileReferencesResolved(sentences, thenPrefix)) return c.fail("resolved references before a conditional final instruction");
        // "the chosen spell/permanent" needs exactly one earlier choice of one object.
        if (JSON.stringify(s.steps).includes('"ref":"choice-result"') && !singleEarlierChoice(sentences))
          return c.fail("one chosen object before a conditional final instruction");
        const withPrefix = [...sentences, thenPrefix];
        if (!clashOutcomeHasClash(withPrefix, s, containsEffect) || !voteReferencesResolved(withPrefix, s) ||
          !pileReferencesResolved(withPrefix, s)) return c.fail("resolved references before a conditional final instruction");
        sentences.push(thenPrefix, s);
        continue;
      }
      if (beginsThen && previousSentence?.condition && containsEffect(previousSentence.steps, "search") &&
          s.steps[0]?.effect === "shuffle" && s.steps[0].who.player === "that-player" && !s.condition) {
        if (!foldConditionalSearchShuffle(previousSentence, s)) return c.fail("represented conditional search/shuffle continuation");
        continue;
      }
      // CR 707.10c: choosing new targets for a just-created copy happens
      // before the copy is placed on the stack. Attach only an unambiguous
      // adjacent rider; keep other symbolic references explicitly unresolved.
      if (previousSentence?.steps.length === 1 && !previousSentence.condition && !previousSentence.otherwise && !previousSentence.bindings &&
          s.steps.length === 1 && !s.condition && !s.otherwise && !s.bindings &&
          !containsEffect(sentences.slice(0, -1), "copy-stack-object")) {
        const copy = foldCopyRetarget(previousSentence.steps[0], s.steps[0]);
        if (copy) { previousSentence.steps[0] = copy; continue; }
      }
      const regeneration = s.steps[0];
      if (regeneration?.effect === "cant" && regeneration.action === "be-regenerated") {
        if (!regeneration.duration) {
          if (previousSentence?.otherwise || s.steps.length !== 1 || s.condition || s.otherwise || s.bindings ||
              regeneration.optional || regeneration.forEach || !foldRegenerationRider(c, previous, regeneration.what, from))
            return c.fail("unambiguous preceding destruction for regeneration rider");
          continue;
        }
        if (containsEffect(previous, "destroy")) return c.fail("explicit scope of lasting regeneration prohibition");
      }
      if (tokenDefinition) {
        const definition = s.steps[0];
        // CR 111.3 / 707.2: "It has ..." completes the token's printed,
        // copiable characteristics; "It gains ..." is a resolving grant.
        // Keep temporary grants as effects. Unsupported definitions fail.
        if (definition?.effect === "gain-abilities" && definition.duration) {
          sentences.push(s);
          continue;
        }
        if (previous?.effect !== "create-token" || previousSentence?.steps.slice(0, -1).some(step => containsEffect(step, "create-token")) || previousSentence?.otherwise ||
            s.steps.length !== 1 || s.condition || s.otherwise || s.bindings ||
            definition?.effect !== "gain-abilities" ||
            definition.optional || definition.forEach || !("types" in previous.token))
          return c.fail("complete copiable token definition");
        if (!("ref" in definition.what) || !matchesCreatedTokens(definition.what, previous)) return c.fail("matching token-definition subject and cardinality");
        // A copiable definition has no resolution-time choice (CR 111.3).
        if (definition.abilities.some(ability => ability.gained === "keyword-choice" || ability.gained === "keyword" && ability.costDefinition))
          return c.fail("complete copiable token definition");
        for (const ability of definition.abilities) {
          if (ability.gained === "keyword" && !ability.protectionAttachmentException) previous.token.keywords.push(ability.keyword);
          else (previous.token.abilities ??= []).push(ability);
        }
        c.fold(previous.token, from);
        c.fold(previous, from);
        continue;
      }
      sentences.push(s);
    }
    if (!forEachContinuationsScoped(c, sentences)) return c.fail("a fully scoped continuation after quantified instructions");
    if (!anyOneOfAnswered(sentences)) return c.fail("'if a player does' after an instruction any one player may perform");
    if (!labelsChosenFirst(sentences)) return c.fail("friend-or-foe labels chosen before they are used");
    if (!castCopiesAreCreated(sentences)) return c.fail("card copy made before 'the copy' is cast");
    markConditionalContinuations(c, sentences);
    if (grantsSuspendAfterCounterFilter(sentences)) return c.fail("exile with counters, not a counter filter, before a suspend grant");
    sentences.forEach(damageTheChoosers);
    return sentences.length ? recorder.finish(sentences) : null;
  });
  if (result === null) { ctx.lastSubject = previousSubject; ctx.lastPlayer = previousPlayer; }
  else recordWhole(c, start, result);
  return result;
}

/** See Sentence.afterConditional. A sentence is marked when the sentence
 * before it is conditional (or itself marked) and this sentence, having no
 * condition of its own, refers back by pronoun or demonstrative. The parser
 * cannot tell whether that antecedent was introduced by the conditional
 * instruction ("If you do, put a Vampire card onto the battlefield. It gains
 * indestructible.") or precedes it, so it never asserts either reading. A
 * sentence about "the rest" alone is the unconditional clean-up of an
 * earlier look or reveal and is not marked. */
function markConditionalContinuations(c: Cursor, sentences: Sentence[]): void {
  const anaphor = /"ref":"(?:it|them|that|related|choice-result|copy-result)"|"to":"them"|"recipient":"they"/;
  for (let i = 1; i < sentences.length; i++) {
    const previous = sentences[i - 1], current = sentences[i];
    if (current.condition) continue;
    // The kindless "all-of" is an "Otherwise" after two choices' sentences.
    const governed = previous.afterConditional !== undefined || (previous.condition !== undefined &&
      (previous.conditionKind === "if" || (!previous.conditionKind && previous.condition.condition === "all-of")));
    if (governed && anaphor.test(JSON.stringify(current.steps))) {
      current.afterConditional = "scope-unresolved";
      c.hull(current);
    }
  }
}

/** CR 400.7a, 608.3f, 707.10f: the ability grant follows the copy, not
 * its model. A conditional grant is distinct from a copiable exception. */
function foldCopyAbilityGrant(c: Cursor, previous: Sentence): boolean {
  const copy = previous.steps.length === 1 ? previous.steps[0] : undefined;
  if (previous.condition || previous.otherwise || previous.bindings || copy?.effect !== "copy-stack-object" ||
      (copy.what.ref !== "trigger-event-object" || copy.what.event !== "cast") || copy.count.amount !== "fixed" || copy.count.value !== 1 ||
      copy.optional || copy.forEach || copy.copyExceptions || copy.copyGrant) return false;
  const abilities = c.attempt(c => {
    if (c.word("if") === null || !c.word("it's") && !c.words("it", "is")
      || !c.words("a", "permanent", "spell") || !c.punct(",") || !c.words("the", "copy", "gains")) return null;
    const grants = parseGainedAbilities(c, { allowFreshProtectionChoices: false });
    if (!grants || !c.punct(".")) return null;
    return grants;
  });
  if (!abilities) return false;
  copy.copyGrant = { only: "permanent-spell", abilities };
  return true;
}

/** The revealed card will be the second spell only as proposed for casting.
 * Powerbalance ruling: https://magic.wizards.com/en/news/feature/modern-horizons-3-release-notes */
function parseCastMatchingTrigger(c: Cursor, previous: Sentence): Sentence | null {
  const reveal = previous.steps.length === 1 ? previous.steps[0] : undefined;
  if (previous.condition || previous.otherwise || previous.bindings || reveal?.effect !== "reveal"
    || !reveal.optional || reveal.who.player !== "you" || reveal.what.ref !== "library-cards"
    || reveal.what.position !== "top" || reveal.what.count.amount !== "fixed" || reveal.what.count.value !== 1) return null;
  return c.attempt(c => {
    if (!c.words("if", "you", "do") || !c.punct(",")
      || !c.words("you", "may", "cast", "that", "card", "without", "paying", "its", "mana", "cost", "if",
        "the", "two", "spells", "have", "the", "same", "mana", "value")
      || !c.punct(".") || !c.done()) return null;
    return { condition: { condition: "you-do" }, conditionKind: "if", steps: [
      { effect: "play-card", optional: true, instruction: {
        who: { player: "you" }, action: "cast", what: { ref: "that", filter: { cls: "card" } },
        alternativeCost: { cost: "without-mana-cost" },
        condition: { condition: "proposed-spell-matches-trigger-mana-value",
          triggerSpell: { ref: "trigger-event-object", event: "cast" } },
      } },
    ] };
  });
}

/** "If this spell was cast from a graveyard, you may play cards this way
 * without paying their mana costs": a second permission for the same cards and
 * as long, beside the one that asks their own costs (CR 118.9, 611.2a). */
function parseConditionalFreeGrant(c: Cursor, previous: Sentence): Sentence | null {
  const grant = previous.steps.length === 1 ? previous.steps[0] : undefined;
  if (previous.condition || previous.otherwise || previous.bindings || grant?.effect !== "grant-play-permission" ||
      grant.permission.action !== "play" || grant.permission.who.player !== "you" || grant.permission.alternativeCost
      || grant.permission.usingKeyword) return null;
  const condition = c.attempt(c => {
    if (!c.words("if", "this", "spell", "was", "cast", "from", "a", "graveyard") || !c.punct(",")
        || !c.words("you", "may", "play", "cards", "this", "way", "without", "paying", "their", "mana", "costs")
        || !c.punct(".")) return null;
    return { condition: "was-cast", what: { ref: "this", noun: "spell" }, from: { zone: "graveyard", owner: "any" } } as const;
  });
  if (!condition) return null;
  const permission = { ...structuredClone(grant.permission), alternativeCost: { cost: "without-mana-cost" } as const };
  return { steps: [{ ...structuredClone(grant), permission }], condition, conditionKind: "if" };
}

/** The suspend cost replaces the mana cost during the optional cast itself. */
function foldSuspendCastingCost(c: Cursor, previous: Sentence): boolean {
  const cast = previous.steps.length === 1 ? previous.steps[0] : undefined;
  if (previous.condition || previous.otherwise || previous.bindings || cast?.effect !== "play-card"
    || !cast.optional || cast.instruction.action !== "cast" || cast.instruction.who.player !== "you"
    || cast.instruction.alternativeCost || cast.instruction.usingKeyword) return false;
  const { from, what } = cast.instruction;
  if (!from || "anyOf" in from || from.zone !== "hand" || from.owner !== "your"
    || what.ref !== "filter" || what.filter.cls !== "spell" || !what.filter.withAbility?.includes("suspend")
    || what.count.amount !== "fixed" || what.count.value !== 1) return false;
  const cost = c.attempt(c => c.words("if", "you", "do") && c.punct(",")
    && c.words("pay", "its", "suspend", "cost", "rather", "than", "its", "mana", "cost") && c.punct(".") ? true : null);
  if (!cost) return false;
  cast.instruction.usingKeyword = "suspend";
  return true;
}

/** The searched player's shuffle completes this conditional instruction,
 * even when Oracle separates it with a full stop. Keep one condition check
 * around the entire sequence, not a reevaluation after changing the zones.
 * This is a dependent search-owner continuation, not a general `then` rule.
 * Deicide's official original wording and rulings:
 * https://magic.wizards.com/en/news/feature/release-notes-2014-04-23
 * CR608.2c: ordinary English requires reading the complete instruction. */
function foldConditionalSearchShuffle(previous: Sentence, next: Sentence): boolean {
  if (previous.conditionKind !== "if" || previous.otherwise || previous.bindings || previous.steps.length !== 2 ||
      next.condition || next.otherwise || next.bindings || next.steps.length !== 1) return false;
  const [search, exile] = previous.steps, shuffle = next.steps[0];
  if (search.effect !== "search" || search.optional || search.forEach || search.duration || search.zones.selection !== "all" ||
      exile.effect !== "exile" || exile.what.ref !== "them" || exile.optional || exile.forEach || exile.duration || exile.from ||
      shuffle.effect !== "shuffle" || shuffle.who.player !== "that-player" || shuffle.optional || shuffle.forEach || shuffle.duration ||
      shuffle.library.owner === undefined || JSON.stringify(shuffle.library.owner) !== JSON.stringify(shuffle.who)) return false;
  const library = search.zones.of.find(zone => zone.zone === "library");
  if (!library || !library.owner || typeof library.owner !== "object" || library.position ||
      search.zones.of.some(zone => zone.position || JSON.stringify(zone.owner) !== JSON.stringify(library.owner))) return false;
  previous.steps.push(shuffle);
  return true;
}

function hasTokenDefinitionSubject(c: Cursor): boolean {
  if (!c.isWord("it", "they", "that", "those")) return false;
  const offset = c.tokens.slice(c.pos).findIndex(t => t.kind === "word" && !t.possessive && ["has", "have"].includes(t.value));
  if (offset <= 0) return false;
  const subject = new Cursor(c.tokens.slice(c.pos, c.pos + offset));
  return parseObjectRef(subject) !== null && subject.done();
}

/** The plural set created for several players shares one token definition.
 * A noun identifying those tokens is checked against the stated token spec;
 * it cannot silently identify an unrelated existing permanent (CR 111.3). */
function matchesCreatedTokens(ref: ObjectRef, create: Extract<Effect, { effect: "create-token" }>): boolean {
  if (!("types" in create.token)) return false;
  const token = create.token;
  const singular = create.count.amount === "fixed" && create.count.value === 1 &&
    !(create.who && isPluralPlayerRef(create.who)) && !create.forEach;
  if (ref.ref === "it") return singular;
  if (ref.ref === "them") return !singular;
  if (ref.ref !== "that" || !!ref.plural === singular) return false;
  const f = ref.filter;
  return Object.keys(f).length > 0 && Object.keys(f).every(key => ["cls", "types", "subtypes"].includes(key)) &&
    (!f.cls || f.cls === "token" || f.cls === "permanent") &&
    (!f.types || f.types.every(type => token.types.includes(type))) &&
    (!f.subtypes || f.subtypes.every(type => token.subtypes.includes(type)));
}

/** Oracle's optional battlefield placement followed by another placement
 * tests whether the first action actually happened, not merely its condition.
 * Matter Reshaper explicitly covers failure for ANY reason; Aid from the
 * Cowl and Treasure Chest also cover declining an eligible placement.
 * https://magic.wizards.com/en/news/feature/oath-gatewatch-release-notes-2016-01-13
 * https://magic.wizards.com/en/news/feature/aether-revolt-release-notes-2017-01-06
 * https://magic.wizards.com/en/news/feature/adventures-forgotten-realms-release-notes-2021-07-09
 * Other optional/grouped actions require a separately established scope. */
function otherwiseScope(previous: Sentence, fallback: Effect[]): NonNullable<Sentence["otherwise"]>["on"] | null {
  const hasOptional = previous.steps.some(step => step.optional || step.effect === "optional-group");
  if (!hasOptional) return previous.conditionKind === "unless" ? "condition-true" : "condition-false";
  if (previous.conditionKind !== "if" || previous.steps.length !== 1 || fallback.length !== 1) return null;
  const action = previous.steps[0], alternative = fallback[0];
  if (action.effect !== "move-zone" || !action.optional || action.forEach || action.to.zone !== "battlefield" ||
      alternative.effect !== "move-zone" || alternative.forEach) return null;
  const cardAnaphor = (ref: ObjectRef) => ref.ref === "it" ||
    (ref.ref === "that" && !ref.plural && ref.filter.cls === "card" && Object.keys(ref.filter).length === 1);
  if (!cardAnaphor(action.what) || !cardAnaphor(alternative.what)) return null;
  return "action-not-performed";
}

/** CR 608.2c explicitly names this look-ahead interpretation. The ban applies
 * to the destruction event itself; it is not a later continuous effect.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
function foldRegenerationRider(c: Cursor, previous: Effect | undefined, what: ObjectRef, clause: number | Effect): boolean {
  if (!previous) return false;
  const steps = previous.effect === "simultaneous" ? previous.steps : [previous];
  if (!steps.length || steps.some(step => step.effect !== "destroy")) return false;
  const destroys = steps as Extract<Effect, { effect: "destroy" }>[];
  const singular = (ref: ObjectRef): boolean => ["self", "this", "it", "enchanted", "equipped", "extremum"].includes(ref.ref) ||
    (ref.ref === "that" && !ref.plural) || ("count" in ref && ref.count?.amount === "fixed" && ref.count.value === 1);
  const one = destroys.length === 1 && singular(destroys[0].what);
  let matches = what.ref === "it" ? one : what.ref === "them" ? !one : matchesDestroyedThisWay(what, destroys);
  if (what.ref === "that" && destroys.length === 1 && !what.plural && one) {
    const base = destroys[0].what;
    const keys = Object.keys(what.filter);
    if (keys.length === 1 && what.filter.types?.length === 1) {
      const type = what.filter.types[0];
      matches = ("filter" in base && base.filter.types?.includes(type)) ||
        ("noun" in base && base.noun === type) || false;
    }
  }
  // "Those creatures can't be regenerated" after a multi-object destruction:
  // the plural anaphor names the destroyed objects (CR 608.2c), certain only
  // when every destroyed object is of the stated card type.
  if (what.ref === "that" && what.plural && !one && !matches) {
    const type = what.filter.types?.length === 1 && Object.keys(what.filter).length === 1 ? what.filter.types[0] : undefined;
    matches = type !== undefined && destroys.every(({ what: destroyed }) =>
      (destroyed.ref === "target" || destroyed.ref === "filter" || destroyed.ref === "each" || destroyed.ref === "all") &&
      destroyed.filter.types?.includes(type) === true && !destroyed.filter.anyOf && !destroyed.filter.allOf);
  }
  if (!matches) return false;
  for (const destroy of destroys) {
    destroy.regenerationForbidden = true;
    if (destroy !== previous) c.hull(destroy);
  }
  if (typeof clause === "number") c.fold(previous, clause);
  else c.foldOrigin(previous, clause);
  return true;
}

/** "Starting with you, each player may pay any amount of mana.": one
 * instruction carried out by each of several players, whose choices are
 * made in turn order from the stated player (CR 101.4). */
function parseStartingWith(c: Cursor, parseBody: () => Effect[] | null): Effect[] | null {
  return c.attempt(c => {
    const start = c.pos;
    if (!c.words("starting", "with")) return null;
    const first = parsePlayerRef(c);
    if (first?.player !== "you" || !c.punct(",")) return null;
    const body = c.pos;
    const steps = parseBody();
    const step = steps?.length === 1 ? steps[0] : null;
    if (!step || !("who" in step) || !step.who || !("player" in step.who) || !isPluralPlayerRef(step.who)) return null;
    if (step.decidedBy && JSON.stringify(step.decidedBy) !== JSON.stringify(step.who)) return null;
    step.startingWith = first;
    c.fold(step, start, body);
    return steps;
  });
}

function parseSentence(c: Cursor, ctx: EffectContext): Sentence | null {
  const previousSubject = ctx.lastSubject;
  const previousPlayer = ctx.lastPlayer;
  const result = c.attempt((c): Sentence | null => {
    // Elided subjects are local to a coordinated instruction, not a later
    // sentence that happens to have a compatible verb.
    ctx.lastSubject = undefined;
    ctx.lastPlayer = undefined;
    if (c.word("then") !== null) c.punct(",");
    const sentence: Sentence = { steps: [] };

    // Leading duration: "Until end of turn, target creature gains flying."
    const durationStart = c.pos;
    const leadingDuration = c.attempt((c) => {
      const d = parseDuration(c);
      if (!d || !c.punct(",")) return null;
      return d;
    });

    const durationEnd = c.pos;
    const prevention = parsePreventionSentence(c, ctx, parseSentences, { leadingDuration: leadingDuration ?? undefined });
    if (prevention) return prevention;
    const redirection = parseRedirectionSentence(c, { leadingDuration: leadingDuration ?? undefined });
    if (redirection) return redirection;
    const representatives = !leadingDuration ? parsePermanentRepresentatives(c) : null;
    if (representatives) return representatives;
    const replacement = !leadingDuration ? parseExileReturnReplacement(c, parseSentences) : null;
    const resolvingReplacement = replacement ?? parseReplacementSentence(c, ctx, parseSentences, { leadingDuration: leadingDuration ?? undefined });
    if (resolvingReplacement) return resolvingReplacement;
    const resolving = leadingDuration ? null : parseResolutionReplacement(c, ctx, parseSentences);
    if (resolving) return resolving;

    if (c.attempt((c) => (c.word("if") !== null ? true : null))) {
      const condition = parseConditionClause(c);
      if (!condition) return null;
      if (!c.punct(",")) return null;
      sentence.condition = condition;
      sentence.conditionKind = "if";
    } else {
      // "Unless any player pays {2}, search …, then shuffle.": a leading
      // payment offer governs the whole sentence (CR 118.12a), unlike a
      // trailing one after several instructions.
      const offer = c.attempt(c => {
        if (c.word("unless") === null) return null;
        const offered = parseUnlessPayment(c) ?? parseUnlessDamage(c) ?? parseCondition(c, { purpose: "unless" });
        return offered?.condition === "pays" && c.punct(",") ? offered : null;
      });
      if (offer) { sentence.condition = offer; sentence.conditionKind = "unless"; }
    }
    // "Unless you pay {B}{B}{B}, tap this creature and sacrifice a land.":
    // a leading payment clause governs the whole sentence (CR 118.12). The
    // payment ends at the first comma, so the instruction is never read as
    // part of a cost list.
    const leadingUnless = sentence.condition ? null : c.attempt(c => {
      if (c.word("unless") === null) return null;
      const comma = c.tokens.findIndex((token, i) => i >= c.pos && token.kind === "punct" && token.value === ",");
      if (comma < 0) return null;
      const payment = new Cursor(c.tokens.slice(c.pos, comma));
      const condition = parseUnlessPayment(payment);
      if (!condition || !payment.done()) return null;
      c.pos = comma + 1;
      return condition;
    });
    if (leadingUnless) {
      sentence.condition = leadingUnless;
      sentence.conditionKind = "unless";
    }

    // "For each A vote, <instruction>": the instruction repeats per vote.
    const leadingRiderStart = c.pos;
    const leadingVote = c.attempt(c => {
      if (!c.words("for", "each")) return null;
      const choice = parseVoteRiderChoice(c);
      return choice && c.punct(",") ? choice : null;
    });
    // "For each flip you won, create …": a leading quantity unit scales the
    // instruction's quantity within one event, as the trailing rider does.
    const leadingUnit = leadingVote ? null : c.attempt(c => {
      if (!c.words("for", "each")) return null;
      const unit = parseUnitQuantity(c, { parseObjectRef, parsePlayerRef, parsePossessivePlayer, isPluralPlayerRef });
      return unit && c.punct(",") ? unit : null;
    });
    // "For each spell you've cast this turn, create …": a count of completed
    // actions scales one token creation (CR 608.2i).
    const leadingHistory = leadingVote || leadingUnit ? null : c.attempt(c => {
      if (!c.words("for", "each")) return null;
      const unit = parseHistoryUnit(c);
      return unit && c.punct(",") ? unit : null;
    });
    const leadingScale = leadingUnit ?? leadingHistory;
    const stepsStart = c.pos;
    const steps = withConditionDifference(sentence.condition, () => parseSteps(c, ctx, leadingDuration ?? undefined), true)
      ?? (leadingDuration || leadingVote || leadingScale ? null : parseStartingWith(c, () => withConditionDifference(sentence.condition, () => parseSteps(c, ctx), true)));
    if (!steps) return null;
    if (steps.length === 1 && !sentence.condition) defineChosenDifference(steps[0]);
    if (leadingScale) {
      if (leadingHistory && (steps.length !== 1 || steps[0].effect !== "create-token")) return c.fail("one token creation scaled by the leading count");
      if (!steps.every(step => canScaleQuantity(step) && !step.forEach && !step.forEachVote && !step.optional)) return c.fail("a quantity scaled by the leading unit");
      steps.forEach(step => scaleQuantity(step, leadingScale));
      if (steps.length === 1) c.fold(steps[0], leadingRiderStart, stepsStart);
      else for (const step of steps) c.hull(step);
    }
    // CR 608.2c: "destroy X and it can't be regenerated" is the same
    // destruction-event rider as the separate-sentence form, not a lasting effect.
    const ban = steps.at(-1);
    if (steps.length >= 2 && ban?.effect === "cant" && ban.action === "be-regenerated" && !ban.duration &&
        !ban.optional && !ban.forEach && foldRegenerationRider(c, steps.at(-2), ban.what, ban)) steps.pop();
    if (leadingVote) {
      if (steps.length !== 1 || steps[0].forEach || steps[0].forEachVote) return c.fail("one instruction repeated per vote");
      applyVoteRider(steps, leadingVote);
      c.fold(steps[0], leadingRiderStart, stepsStart);
    }
    if (steps.length === 1) {
      const payment = steps[0];
      if (payment.effect === "pay-cost" && payment.optional && !payment.times && payment.costs.length === 1
          && payment.costs[0].cost === "mana" && payment.costs[0].symbols.includes("X")) {
        const maximumAt = c.pos;
        const maximum = c.attempt(c => c.punct(",") && c.words("where", "x", "is", "less", "than", "or", "equal", "to")
          ? parseAmount(c) : null);
        if (maximum) {
          if (maximum.amount !== "event-quantity" || maximum.event !== "life-change" || maximum.change !== "gained"
            || maximum.scope !== "contextual" || maximum.who?.player !== "you" || payment.who.player !== "you")
            return c.fail("a bound from the amount of life gained");
          payment.variableConstraints = [{ variable: "x", maximum }];
          c.fold(payment, maximumAt);
        }
      }
    }
    if (leadingDuration) {
      for (const [index, step] of steps.entries()) {
        if (!setDuration(step, index === 0 ? leadingDuration : c.alias(leadingDuration)))
          return c.fail("duration on a continuous effect or permission");
        if (index === 0) c.fold(step, durationStart, durationEnd);
        else c.hull(step);
      }
    }
    sentence.steps = steps;
    const coordinatedReplacement = parseCoordinatedReplacement(c, ctx, parseSentences);
    if (coordinatedReplacement) sentence.steps = [...steps, ...coordinatedReplacement];

    const binding = c.attempt((c) => {
      if (!c.punct(",") || !c.words("where", "x", "is")) return null;
      const value = parseAmount(c);
      if (!value) return null;
      const asOf = parseAnnouncementTime(c);
      // "... as this ability resolves" states the time a resolving
      // instruction's X is determined anyway (CR 608.2h); it adds nothing.
      if (!asOf) c.attempt(c => c.words("as", "this") && (c.words("ability", "resolves") || c.words("spell", "resolves")) ? true : null);
      return { variable: "x" as const, value, ...(asOf ? { asOf } : {}) };
    });
    if (binding) {
      sentence.bindings = [binding];
      // "Scry X, where X is …, then draw three cards": the definition closes
      // the first instruction and the sequence continues in the same sentence.
      // A search's found cards are put somewhere in the same comma chain:
      // "Search …for up to X basic land cards, where X is …, put those cards onto the battlefield".
      const searched = sentence.steps.at(-1)?.effect === "search";
      const later = c.attempt(c => (c.punct(",") && (c.word("then") !== null || searched) ? parseSteps(c, ctx) : null));
      if (later) sentence.steps = [...sentence.steps, ...later];
    }

    const tailCondition = c.word("unless", "if");
    if (tailCondition && leadingUnless) return c.fail("one payment clause scope");
    if (tailCondition && sentence.conditionKind === "unless") return c.fail("one condition for a leading unless");
    let prefix: Sentence | undefined;
    if (tailCondition && steps.length !== 1) {
      const plain = !sentence.condition && !leadingDuration && !leadingVote && !leadingScale && !sentence.bindings && sentence.steps === steps;
      const before = plain ? thenPrefixSteps(c, stepsStart, c.pos - 1, steps, ctx) : null;
      if (!before) return c.fail("unambiguous conditional instruction scope");
      prefix = { steps: before };
      sentence.steps = steps.slice(-1);
    }
    // The split cannot keep a per-member condition: when the conditional
    // instruction acts on or for any group of players or objects, its
    // condition could be meant for each member ("… deals 2 damage to each
    // opponent if that player controls a Swamp"), which one sentence-level
    // condition cannot state.
    if (tailCondition) {
      const condition = (tailCondition === "unless" ? parseUnlessPayment(c) ?? parseUnlessDamage(c) : null) ??
        parseCondition(c, tailCondition === "unless" ? { purpose: "unless" }
          : { outcomes: true, declaredAttackers: ctx.triggerScope === "declared-attackers" || undefined });
      if (!condition) return null;
      if (sentence.condition) {
        sentence.condition = { condition: "all-of", conditions: [sentence.condition, tailCondition === "unless" ? { condition: "not", of: condition } : condition] };
        sentence.conditionKind = "if";
      } else {
        sentence.condition = condition;
        sentence.conditionKind = tailCondition as "unless" | "if";
        if (tailCondition === "if") sentence.conditionPosition = "after";
      }
      // "... unless its controller pays {X}, where X is ...": the definition
      // follows the clause that uses it and still belongs to this instruction.
      const lateBinding = sentence.bindings ? null : c.attempt((c) => {
        if (!c.punct(",") || !c.words("where", "x", "is")) return null;
        return parseAmount(c);
      });
      // After a ", then" split the definition could serve either half.
      if (lateBinding && prefix) return c.fail("one instruction for a trailing X definition");
      if (lateBinding) sentence.bindings = [{ variable: "x", value: lateBinding }];
    }
    // "Put a +1/+1 counter on it if it's a creature and a loyalty counter on
    // it if it's a planeswalker": the second placement elides "put" and
    // carries its own condition, so it is an instruction of its own.
    const suffix = tailCondition === "if" && !prefix && sentence.steps.length === 1 && sentence.steps[0].effect === "put-counters"
      && sentence.conditionPosition === "after" ? c.attempt((c): Sentence | null => {
        if (c.word("and") === null) return null;
        const placed = parseCounterGroup(c);
        if (!placed || placed.length !== 1 || c.word("if") === null) return null;
        const condition = parseCondition(c, { outcomes: true });
        return condition && { steps: placed, condition, conditionKind: "if", conditionPosition: "after" };
      }) : null;

    if (prefix && !isAllowlistedSplit(prefix.steps, sentence.steps, sentence.condition))
      return c.fail("unambiguous conditional instruction scope");
    if (!c.punct(".") && !c.done()) return null;
    if (prefix) thenPrefixes.set(sentence, prefix);
    if (suffix) conditionalSuffixes.set(sentence, suffix);
    return sentence;
  });
  if (result === null) { ctx.lastSubject = previousSubject; ctx.lastPlayer = previousPlayer; }
  return result;
}

/** The instructions before ", then" in a sentence whose trailing "if" or
 * "unless" clause governs only its final instruction (CR 608.2c): "Surveil
 * 2, then counter the chosen spell unless its controller pays {1} …";
 * "… reveals the top card of their library, then puts it onto the
 * battlefield if it's a permanent card." Accepted only when the text before
 * the last ", then" parses, alone, to exactly every step but the last, so
 * the final step is precisely the instruction after "then". Coordination
 * with "and" or a comma alone stays ambiguous and keeps failing. */
const thenPrefixes = new WeakMap<Sentence, Sentence>();
/** A second conditional instruction sharing the sentence's elided verb. */
const conditionalSuffixes = new WeakMap<Sentence, Sentence>();

function thenPrefixSteps(c: Cursor, start: number, end: number, steps: Effect[], ctx: EffectContext): Effect[] | null {
  let then = -1;
  for (let i = end - 1; i > start; i--) {
    const token = c.tokens[i];
    const comma = c.tokens[i - 1];
    if (token.kind === "punct" && token.value === '"') return null;
    if (token.kind === "word" && !token.possessive && token.value === "then" && comma?.kind === "punct" && comma.value === ",") { then = i; break; }
  }
  if (then < 0) return null;
  // Any group anywhere in the instruction (an actor, a source, a target, an
  // affected set) may make the condition per member; the sentence-level
  // condition cannot keep that partition (Vaevictis Asmadi, the Dire).
  if (hasGroupReference(steps)) return null;
  const subject = ctx.lastSubject, player = ctx.lastPlayer;
  const body = new Cursor(c.tokens.slice(start, then - 1));
  const before = parseSteps(body, ctx);
  ctx.lastSubject = subject; ctx.lastPlayer = player;
  if (!before || !body.done() || JSON.stringify(before) !== JSON.stringify(steps.slice(0, -1))) return null;
  return steps.slice(0, -1);
}

/** The ", then … if/unless" split accepts only these exact instruction shapes,
 * each acting for you on singular objects (Swallowed by Leviathan, Phantasmal
 * Sphere, Retraced Image, Quag Feast). Anything else keeps the guard. */
const json = (value: unknown) => JSON.stringify(value);
const keysAre = (value: object, keys: string[]) => json(Object.keys(value).sort()) === json([...keys].sort());
const YOU = '{"player":"you"}';
const isFixed = (amount: unknown) => !!amount && typeof amount === "object" && (amount as { amount?: unknown }).amount === "fixed";
const isSelf = (ref: unknown) => !!ref && typeof ref === "object" && ["self", "this"].includes((ref as { ref?: unknown }).ref as string) &&
  Object.keys(ref).every(key => key === "ref" || key === "noun");

/** Exactly one earlier instruction chose objects, and it chose exactly one. */
function singleEarlierChoice(sentences: Sentence[]): boolean {
  const choices = sentences.flatMap(sentence => sentence.steps).filter(step => step.effect === "declare-target" || step.effect === "choose-object");
  if (choices.length !== 1) return false;
  const what = (choices[0] as { what?: unknown }).what as { count?: unknown; upTo?: unknown } | undefined;
  return !!what && JSON.stringify(what.count) === '{"amount":"fixed","value":1}' && !what.upTo;
}

const isChosen = (what: unknown) => !!what && typeof what === "object" && (what as { ref?: unknown }).ref === "choice-result" &&
  (what as { number?: unknown }).number === "singular";
const forYou = (step: Effect, kinds: Effect["effect"][]) => kinds.includes(step.effect) &&
  keysAre(step, ["effect", "who", "amount"]) && json((step as { who?: unknown }).who) === YOU && isFixed((step as { amount?: unknown }).amount);
const isLook = (step: Effect) => (step.effect === "surveil" || step.effect === "scry") && isFixed(step.amount) &&
  (keysAre(step, ["effect", "amount"]) || (keysAre(step, ["effect", "who", "amount"]) && json(step.who) === YOU));

/** Exact rows, each pairing the instruction before ", then", the conditional
 * instruction, and what the condition may refer to (CR 608.2c). A pronoun
 * in the condition ("it", "its controller", "that …") is allowed only in a
 * row whose single antecedent is fixed by the shapes themselves:
 * - Swallowed by Leviathan: surveil, then counter the chosen spell; "its" is
 *   that spell (surveil introduces no single object).
 * - Phantasmal Sphere: a counter on this creature, then sacrifice this
 *   creature; "it" is this creature.
 * - Retraced Image: reveal a card from your hand, then put that card onto the
 *   battlefield; "that card" and "it" are the revealed card.
 * - Quag Feast: mill a fixed number of cards, then destroy the chosen
 *   permanent; "its" is the chosen permanent.
 * Otherwise only instructions for you, with no object or player pronoun in
 * the condition: draw / gain life / mill / scry / surveil, then lose or gain
 * life, draw, or exile your top card. */
function isAllowlistedSplit(prefix: Effect[], conditional: Effect[], condition: Condition | undefined): boolean {
  if (conditional.length !== 1 || !condition) return false;
  const [step] = conditional;
  const only = prefix.length === 1 ? prefix[0] : undefined;
  if (only && isLook(only) && step.effect === "counter" && keysAre(step, ["effect", "what"]) && isChosen(step.what)) return true;
  if (only?.effect === "put-counters" && keysAre(only, ["effect", "on", "counter", "count"]) && isSelf(only.on) && isFixed(only.count) &&
    step.effect === "sacrifice" && keysAre(step, ["effect", "who", "what"]) && json(step.who) === YOU && json(step.what) === json(only.on)) return true;
  if (only?.effect === "reveal" && keysAre(only, ["effect", "who", "what"]) && json(only.who) === YOU &&
    json(only.what) === '{"ref":"filter","filter":{"cls":"card","zone":{"zone":"hand","owner":"your"}},"count":{"amount":"fixed","value":1}}' &&
    step.effect === "move-zone" && keysAre(step, ["effect", "what", "to"]) && json(step.what) === '{"ref":"that","filter":{"cls":"card"}}' &&
    json(step.to) === '{"zone":"battlefield"}') return true;
  if (only && forYou(only, ["mill"]) && step.effect === "destroy" && keysAre(step, ["effect", "what"]) && isChosen(step.what)) return true;
  // Rows whose condition may name nothing in the sentence: only you and
  // quantified descriptions ("you control a Swamp"), never another player,
  // an object, or a relation to one ("its owner", "its controller").
  let names = false;
  const visit = (value: unknown): void => {
    if (names || !value || typeof value !== "object") return;
    if (Array.isArray(value)) { value.forEach(visit); return; }
    const node = value as Record<string, unknown>;
    if (typeof node.player === "string" && node.player !== "you") names = true;
    if (typeof node.ref === "string" && node.ref !== "filter") names = true;
    if ("of" in node && typeof node.of === "object" && node.of && "ref" in node.of) names = true;
    // Zone and control relations: "its owner's hand", "that player controls".
    for (const key of ["owner", "control", "controller"]) {
      const relation = node[key];
      if (typeof relation === "string" && relation !== "your" && relation !== "you") names = true;
    }
    Object.values(node).forEach(visit);
  };
  visit(condition);
  if (names) return false;
  return prefix.every(earlier => forYou(earlier, ["draw", "gain-life", "mill"]) || isLook(earlier)) &&
    (forYou(step, ["lose-life", "gain-life", "draw"]) || (step.effect === "exile" && keysAre(step, ["effect", "what"]) &&
      json(step.what) === '{"ref":"library-cards","position":"top","count":{"amount":"fixed","value":1},"of":{"zone":"library","owner":"your"}}'));
}

/** Any player group, or an object reference that may denote several objects
 * (a fixed count of exactly one, such as "the top card of your library", is
 * not a group). */
function hasGroupReference(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(hasGroupReference);
  const node = value as Record<string, unknown>;
  if (typeof node.player === "string" && isPluralPlayerRef(node as PlayerRef)) return true;
  if (node.ref === "each" || node.ref === "all" || node.ref === "them" || node.ref === "rest" ||
    (node.ref !== undefined && (node.plural === true || node.number === "plural")) ||
    (node.ref !== undefined && node.count !== undefined && JSON.stringify(node.count) !== '{"amount":"fixed","value":1}')) return true;
  return Object.values(node).some(hasGroupReference);
}

/** "as you cast this spell" / "as you activate this ability" (CR 601.2, 602.2). */
function parseAnnouncementTime(c: Cursor): AnnouncementTime | null {
  if (c.words("as", "you", "cast", "this", "spell")) return "casting";
  if (c.words("as", "you", "activate", "this", "ability")) return "activation";
  return null;
}

function parseConditionClause(c: Cursor) {
  return parseClashOutcomeCondition(c) ?? parseVoteResultCondition(c) ?? parseBeheldCondition(c) ?? parseCondition(c, { outcomes: true });
}

const ELIDED_MODIFIER_VERBS = ["gain", "gains", "get", "gets", "has", "have", "lose", "loses", "become", "becomes"];
const COORDINATED_MODIFIERS = new Set<Effect["effect"]>(["pump", "gain-abilities", "player-gain-abilities", "lose-abilities", "set-pt", "become",
  "modify-characteristics", "combat-rule", "cant", "untap-step-suppression"]);

/** The subject of another player's "may", including "any opponent may". */
const anyOrPlayerRef = (c: Cursor): PlayerRef | null => parseAnyOnePlayerMay(c) ?? parsePlayerRef(c);

function foldOptional(c: Cursor, step: Effect, prefix: number, body: number, limit: number, decider?: PlayerRef): void {
  if (!c.printed || !step.optional) return;
  if (decider && "who" in step && step.who === decider) step.who = c.alias(decider);
  else if (!decider && "who" in step && step.who?.player === "you" && c.printed.origin(step.who)?.basis === "implicit")
    c.mark(step.who, prefix, prefix + 1, "complete-production");
  if (!c.printed.origin(step)) c.mark(step, body, limit);
  c.fold(step, prefix, body);
}

function parseSteps(c: Cursor, ctx: EffectContext, leadingDuration?: Duration): Effect[] | null {
  const previousSubject = ctx.lastSubject;
  const previousPlayer = ctx.lastPlayer;
  const result = c.attempt((c): Effect[] | null => {
    const steps: Effect[] = [];
    type Choice = { start: number; end: number; prefix: number; body: number; limit: number; who?: PlayerRef };
    const choices: Choice[] = [];
    let choice: Choice | undefined;
    let modifierGroupStart = 0;
    // "[Player] may [instruction]": tried only where the instruction does
    // not parse otherwise, and every effect must then be that player's own.
    const otherMay = (c: Cursor, who: PlayerRef | null): Effect[] | null => c.attempt(c => {
      if (!who) return null;
      if (c.isWord("have")) return parseOtherPlayerCausative(c, who, c => parseStep(c, ctx, { leadingDuration }), parsePlayerRef);
      const first = parseStep(c, ctx, { leadingDuration, mayActor: who });
      const parsed = first && parseStepAlternatives(c, ctx, first, leadingDuration, who);
      if (!parsed) return null;
      return performedBy(parsed, who) ? parsed : c.fail("instruction performed by the player who may");
    });
    for (;;) {
      const from = c.pos;
      let prefix = from;
      let body = from;
      let sharedModifiers = false;
      let bareAnd = false;
      let sharesChoice = false;
      let parsed: Effect[] | null;
      let optional: boolean;
      let decidedBy: PlayerRef | undefined;
      if (steps.length === 0) {
        optional = c.attempt((c) => (c.words("you", "may") ? true : null)) === true;
        body = c.pos;
        parsed = parseStep(c, ctx, { optionalConsumed: optional, leadingDuration });
        if (parsed) parsed = parseStepAlternatives(c, ctx, parsed, leadingDuration);
        else if (!optional) {
          const other = c.attempt(c => {
            const who = parseOtherPlayerMay(c, anyOrPlayerRef);
            body = c.pos;
            const parsed = otherMay(c, who);
            return who && parsed ? { who, parsed } : null;
          });
          if (other) { parsed = other.parsed; optional = true; decidedBy = other.who; }
        }
        if (!parsed) return null;
      } else {
        // Continuation requires a connector: ", (then|and)" / "then" / "and".
        const cont = c.attempt((c): { parsed: Effect[]; optional: boolean; decidedBy?: PlayerRef } | null => {
          if (c.isPunct(",")) {
            c.punct(",");
            // "gets +1/+0, becomes black, and gains shadow until end of turn":
            // a comma list of elided-subject modifiers is one coordination.
            if (c.word("then") === null) { c.word("and"); sharedModifiers = c.isWord(...ELIDED_MODIFIER_VERBS); }
          } else if (c.word("then") === null) {
            if (c.word("and") === null) return null;
            sharedModifiers = c.isWord(...ELIDED_MODIFIER_VERBS);
            bareAnd = !sharedModifiers;
          }
          prefix = c.pos;
          const opt = c.attempt((c) => (c.words("you", "may") ? true : null)) === true;
          body = c.pos;
          // A single "may" governs coordinated verbs with an elided actor.
          // A newly stated subject or another "may" begins a new instruction.
          sharesChoice = !opt && c.isWord("draw", "discard", "sacrifice", "pay", "gain", "lose", "create", "put", "return", "exile", "destroy", "counter", "tap", "untap", "search", "shuffle", "reveal", "add", "scry", "surveil", "mill", "transform", "convert", "attach", "unattach", "copy", "choose", "roll",
            "remove", "blight", "recruit", "look", "regenerate", "proliferate", "populate", "investigate", "discover", "amass", "adapt", "bolster", "support", "collect", "behold", "get", "skip", "take", "cast", "play", "prevent", "end", "have");
          // Another player's "may" also governs its coordinated verbs.
          if (sharesChoice && choice?.who) {
            const p = otherMay(c, choice.who);
            return p && { parsed: p, optional: false };
          }
          const first = parseStep(c, ctx, { optionalConsumed: opt, leadingDuration });
          const p = first && parseStepAlternatives(c, ctx, first, leadingDuration);
          if (p) return { parsed: p, optional: opt };
          if (opt) return null;
          const who = parseOtherPlayerMay(c, anyOrPlayerRef);
          body = c.pos;
          const other = otherMay(c, who);
          return who && other ? { parsed: other, optional: true, decidedBy: who } : null;
        });
        if (!cont) break;
        parsed = cont.parsed;
        optional = cont.optional;
        decidedBy = cont.decidedBy;
      }
      // In a lasting permission, "may" describes the permitted action; the
      // creation of that permission is mandatory (CR 611.2a).
      if (parsed.every(effect => effect.effect === "grant-play-permission" || effect.effect === "grant-look-permission" || effect.effect === "additional-land-plays" || effect.effect === "loyalty-activation-limit"
        || (effect.effect === "combat-rule" && effect.rule.rule === "assign-as-unblocked" && effect.rule.chooser !== undefined))) {
        if (optional && parsed.length === 1) c.fold(parsed[0], prefix, body);
        optional = false;
      }
      if (optional) {
        choice = { start: steps.length, end: steps.length, prefix, body, limit: body, ...(decidedBy ? { who: decidedBy } : {}) };
        choices.push(choice);
      } else if (!sharesChoice) choice = undefined;
      // "A get +2/+0 and B get +0/+2 until end of turn": modifiers with their
      // own subjects joined by a bare "and" are one coordination as well, so
      // the single trailing duration reaches each of them (CR 611.2a).
      if (bareAnd && !optional && parsed.every(effect => COORDINATED_MODIFIERS.has(effect.effect))) sharedModifiers = true;
      if (!sharedModifiers) modifierGroupStart = steps.length;
      // A rider on a multi-object instruction applies to every emitted effect.
      // Elided coordinated modifiers share their trailing duration (CR 611.2a).
      // https://media.wizards.com/2026/downloads/MagicCompRules%2020260819.txt
      const last = parsed[parsed.length - 1];
      attachRiders(c, parsed);
      // "Destroy X and it can't be regenerated" modifies that destruction
      // (CR 608.2c), exactly like the separate-sentence rider.
      if (parsed.length === 1 && last.effect === "cant" && last.action === "be-regenerated" && !last.duration && steps.length > 0) {
        if (optional || last.forEach || !foldRegenerationRider(c, steps[steps.length - 1], last.what, from))
          return c.fail("unambiguous preceding destruction for regeneration rider");
        continue;
      }
      if (parsed.length === 1 && last.effect === "cant" && last.action === "be-regenerated" && last.duration &&
          steps.length > 0 && containsEffect(steps[steps.length - 1], "destroy"))
        return c.fail("explicit scope of lasting regeneration prohibition");
      for (const e of parsed) {
        if (optional && e.effect !== "grant-play-permission" && e.effect !== "grant-look-permission") e.optional = true;
        if (decidedBy) e.decidedBy = decidedBy;
        if (last.duration) e.duration = e === last ? last.duration : c.alias(last.duration);
        if (last.forEach) e.forEach = e === last ? last.forEach : c.alias(last.forEach);
        if (last.forEachBeyond) e.forEachBeyond = last.forEachBeyond;
        if (sharedModifiers && last.duration) {
          for (let i = steps.length - 1; i >= modifierGroupStart; i--) {
            const previous = steps[i];
            if (!COORDINATED_MODIFIERS.has(previous.effect)) break;
            if (previous.duration) break;
            previous.duration = c.alias(last.duration);
            c.hull(previous);
          }
        }
      }
      // A coordinated multi-object instruction is simultaneous (CR 608.2c);
      // separate instructions joined by "then" remain separate steps.
      if (parsed.length > 1) {
        const children = parsed.map(original => {
          const { optional: _optional, decidedBy: _decidedBy, ...step } = original;
          return carryPrintedOrigin(original, step);
        });
        parsed = [c.mark({ effect: "simultaneous", steps: children,
          ...(optional ? { optional: true as const } : {}), ...(decidedBy ? { decidedBy } : {}) }, body)];
      }
      foldUnpreventableClause(c, parsed);
      const actionEnd = c.pos;
      const delayed = parseDelayedSuffix(c, parsed);
      if (delayed) {
        if (optional && choice && parsed.length === 1)
          foldOptional(c, parsed[0], prefix, body, actionEnd, decidedBy);
        parsed = delayed;
      }
      steps.push(...parsed);
      if (choice) {
        choice.end = steps.length;
        choice.limit = c.pos;
      }
    }
    // Preserve one choice for "may A and B", not independent optional A/B.
    for (const group of choices.reverse()) {
      if (group.end - group.start < 2) {
        const step = steps[group.start];
        if (step) foldOptional(c, step, group.prefix, group.body, group.limit, group.who);
        continue;
      }
      const who = group.who ?? c.mark({ player: "you" }, group.prefix, group.prefix + 1);
      // Members of "you may A and B" share the group's printed "you".
      const shared = !group.who && c.printed?.origin(who) ? who : undefined;
      const children = steps.slice(group.start, group.end).map(original => {
        const { optional: _optional, decidedBy: _decidedBy, ...step } = original;
        if (group.who && "who" in step && step.who === group.who) step.who = c.alias(group.who);
        else if (shared && "who" in step && step.who?.player === "you" && Object.keys(step.who).length === 1 &&
          c.printed!.origin(step.who)?.basis === "implicit") c.realias(step.who, shared);
        return carryPrintedOrigin(original, step);
      });
      steps.splice(group.start, group.end - group.start,
        c.mark({ effect: "optional-group", who, steps: children }, group.prefix, group.limit));
    }
    return steps.length ? steps : null;
  });
  if (result === null) { ctx.lastSubject = previousSubject; ctx.lastPlayer = previousPlayer; }
  return result;
}

/** "Sacrifice an artifact or discard a card": complete alternative
 * instructions of one actor, who performs exactly one of them (CR 608.2d).
 * Only actions whose performer is unambiguous are coordinated this way; a
 * rider after the last alternative must be valid for the whole choice. */
const ALTERNATIVE_ACTIONS = new Set<Effect["effect"]>(["sacrifice", "discard", "pay-cost", "tap", "untap", "damage", "destroy",
  "exile", "return-to-hand", "move-zone", "draw", "mill", "gain-life", "lose-life", "put-counters", "remove-counters",
  "create-token", "blight", "unlock-door"]);
function parseStepAlternatives(c: Cursor, ctx: EffectContext, first: Effect[], leadingDuration?: Duration, mayActor?: PlayerRef): Effect[] | null {
  if (first.length !== 1) return first;
  const options = [first[0]];
  for (;;) {
    const next = c.attempt((c): Effect | null => {
      c.punct(",");
      if (c.word("or") === null) return null;
      const elided = mayActor ? null : parseElidedCounterRemoval(c, options[options.length - 1], parseObjectRef);
      if (elided) return elided;
      const step = parseStep(c, ctx, { leadingDuration, mayActor });
      return step?.length === 1 ? step[0] : null;
    });
    if (!next) break;
    options.push(next);
  }
  if (options.length === 1) return first;
  const actor = (e: Effect): PlayerRef | undefined => "who" in e ? e.who : undefined;
  const who = actor(options[0]) ?? c.imperativeController();
  if (isPluralPlayerRef(who) || options.some(option => !ALTERNATIVE_ACTIONS.has(option.effect) || option.optional ||
      option.forEach || option.duration || JSON.stringify(actor(option) ?? { player: "you" }) !== JSON.stringify(who)))
    return c.fail("alternative instructions of one actor");
  return [{ effect: "choice", who: actor(options[0]) ? c.alias(who) : who, options }];
}

/** An aggregate scales a quantity within the same event. It must never turn
 * one damage/token/life instruction into a sequence of smaller events. Mana
 * whose type depends on an iterated color needs a value iterator, not this
 * scalar production (CR 608.2c/h). */
function canScaleQuantity(e: Effect): boolean {
  return ["draw", "mill", "gain-life", "lose-life", "damage", "create-token", "get-counters", "put-counters", "pump"].includes(e.effect);
}
function scaleQuantity(e: Effect, multiplier: Amount): void {
  const product = (amount: Amount): Amount => ({ amount: "product", factors: [amount, multiplier] });
  switch (e.effect) {
    case "draw": case "mill": case "gain-life": case "lose-life": case "damage": e.amount = product(e.amount); break;
    case "create-token": case "get-counters": case "put-counters": e.count = product(e.count); break;
    case "pump":
      e.power = { ...e.power, amount: product(e.power.amount) };
      e.toughness = { ...e.toughness, amount: product(e.toughness.amount) };
      break;
  }
}
/** A per-vote repeat scales an amount where one event can carry it (the
 * "for each" convention above) and otherwise repeats the instruction. */
function applyVoteRider(effects: Effect[], choice: string): void {
  if (effects.every(canScaleQuantity)) effects.forEach(effect => scaleQuantity(effect, { amount: "vote-count", choice }));
  else effects.forEach(effect => { effect.forEachVote = { choice }; });
}
function attachRiders(c: Cursor, effects: Effect[]): void {
  const e = effects[effects.length - 1];
  let scaled = false;
  for (;;) {
    const from = c.pos;
    const fold = () => {
      if (effects.length === 1) c.fold(e, from);
      else for (const step of effects) c.hull(step);
    };
    if (!scaled && !e.forEach && !e.forEachVote) {
      const choice = c.attempt(c => (c.words("for", "each") ? parseVoteRiderChoice(c) : null));
      if (choice) {
        applyVoteRider(effects, choice);
        scaled = true;
        fold();
        continue;
      }
    }
    if (!scaled && !e.forEach && !e.forEachVote && effects.length === 1 && e.effect === "copy-stack-object") {
      // CR 707.10, 903.8: "copy it for each time you've cast your commander
      // …": that many copies, put onto the stack together.
      // "Copy it for each kind of counter among permanents you control": as
      // many copies as the aggregate counts.
      const unit = c.attempt(c => c.words("for", "each") ? parseCommanderCastUnit(c) ?? parseAggregateCount(c, { parseObjectRef }, { singular: true }) : null);
      if (unit) {
        e.count = { amount: "product", factors: [e.count, unit] };
        scaled = true;
        fold();
        continue;
      }
    }
    if (!scaled && !e.forEach && !e.forEachVote && effects.length === 1 && !canScaleQuantity(e)) {
      // "Sacrifice a permanent for each 1 life you lost": a unit of life
      // scales the one instruction's quantity, as counters do below.
      const unit = c.attempt(c => {
        const life = c.words("for", "each") ? parseUnitQuantity(c, { parseObjectRef, parsePlayerRef, parsePossessivePlayer, isPluralPlayerRef })
          ?? parseOpponentUnit(c, { parsePlayerRef, isPluralPlayerRef }) : null;
        return life && scaleByUnit(e, life) ? life : null;
      });
      if (unit) {
        scaled = true;
        fold();
        continue;
      }
    }
    if (!scaled && !e.forEach && !e.forEachVote) {
      // CR 122.1: counters are not objects; they scale the quantity instead.
      const counted = c.attempt(c => {
        const unit = c.words("for", "each") ? parseCounterUnit(c, { parseCounterSpec, parseObjectRef, parsePlayerRef, isPluralPlayerRef })
          ?? parseKickCount(c, parseObjectRef) ?? parseManaSpentUnit(c)
          // "Add {C} for each card you've drawn this turn": a completed-action count.
          ?? (effects.length === 1 && e.effect === "add-mana" ? parseHistoryUnit(c) : null) : null;
        if (!unit) return null;
        if (effects.every(canScaleQuantity)) { effects.forEach(effect => scaleQuantity(effect, unit)); return true; }
        return effects.length === 1 && scaleByUnit(e, unit) ? true : null;
      });
      if (counted) {
        scaled = true;
        fold();
        continue;
      }
    }
    if (!scaled && !e.forEach && effects.every(canScaleQuantity)) {
      const aggregate = c.attempt(c => c.words("for", "each")
        ? parseAggregateCount(c, { parseObjectRef }, { singular: true })
          ?? parseUnitQuantity(c, { parseObjectRef, parsePlayerRef, parsePossessivePlayer, isPluralPlayerRef })
          ?? parseOpponentUnit(c, { parsePlayerRef, isPluralPlayerRef }) ?? parseAttackedPlayerUnit(c) ?? parseHistoryUnit(c)
          ?? parseCommanderCastUnit(c) : null);
      if (aggregate) {
        effects.forEach(effect => scaleQuantity(effect, aggregate));
        scaled = true;
        fold();
        continue;
      }
    }
    if (!scaled && !e.forEach && effects.length === 1 && e.effect === "add-mana") {
      // "Add one mana of that color for each different power among …": a
      // distinct-value count scales the one production, as counters do.
      const aggregate = c.attempt(c => {
        const unit = c.words("for", "each") ? parseAggregateCount(c, { parseObjectRef }, { singular: true }) : null;
        return unit?.amount === "distinct-count" && scaleByUnit(e, unit) ? true : null;
      });
      if (aggregate) {
        scaled = true;
        fold();
        continue;
      }
    }
    if (!scaled && !e.forEach && e.effect !== "choice" && e.effect !== "put-counters-of") {
      const forEach = c.attempt((c) => {
        if (!c.words("for", "each")) return null;
        const filter = parsePooledEachFilter(c);
        if (!filter || hasCombatHistory(filter)) return null;
        return { filter, beyond: c.words("beyond", "the", "first") };
      });
      if (forEach) {
        e.forEach = forEach.filter;
        if (forEach.beyond) e.forEachBeyond = 1;
        fold();
        continue;
      }
    }
    if (!e.duration) {
      const duration = c.attempt(c => {
        const duration = parseDuration(c);
        return duration && setDuration(e, duration) ? duration : null;
      });
      if (duration) {
        e.duration = duration;
        fold();
        continue;
      }
    }
    break;
  }
}

/** One-shot actions do not acquire continuous-effect semantics just because
 * a duration follows them. Delayed triggers with a stated lifetime recur
 * during that lifetime rather than firing only once (CR 603.7b, 611.2a).
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
function setDuration(effect: Effect, duration: Duration): boolean {
  if (effect.effect === "simultaneous" || effect.effect === "optional-group") {
    const children = carryClonedGrants(effect.steps, structuredClone(effect.steps));
    if (!children.every(step => setDuration(step, duration))) return false;
    effect.steps = children;
    return true;
  }
  if (effect.effect === "choice") {
    const options = carryClonedGrants(effect.options, structuredClone(effect.options));
    if (!options.every(option => setDuration(option, duration))) return false;
    effect.options = options;
    return true;
  }
  // "phases out until ~ leaves the battlefield": it stays phased out, skipping
  // its phasing in (CR 702.26b), until that object leaves (CR 611.2b).
  if (effect.effect === "phase-out") return duration.duration === "until-leaves-battlefield";
  // One member per line: parallel edits to this list merge cleanly.
  const continuous = new Set([
    "pump",
    "set-pt",
    "gain-abilities",
    "player-gain-abilities",
    "lose-abilities",
    "gain-control",
    "become",
    "modify-characteristics",
    "cant",
    "combat-rule",
    "player-combat-rule",
    "prevent-damage",
    "create-replacement",
    "untap-step-suppression",
    "grant-play-permission",
    "grant-look-permission",
    "prohibit",
    "cast-limit",
    "player-rule",
    "legend-rule-exemption",
    "skip-time",
    "cost-modification",
    "additional-land-plays",
    "cant-have-abilities",
    "change-text",
    "targeting-as-though",
  ]);
  if (effect.effect !== "create-delayed-trigger" && !continuous.has(effect.effect) && !quantityOpAcceptsDuration(effect)) return false;
  if (effect.duration && JSON.stringify(effect.duration) !== JSON.stringify(duration)) return false;
  if (effect.effect === "create-delayed-trigger") effect.occurrence = effect.nextOnly ? "next" : "each";
  effect.duration = duration;
  return true;
}

// ---------------------------------------------------------------------------
// Individual effects
// ---------------------------------------------------------------------------

interface StepOptions { optionalConsumed?: boolean; leadingDuration?: Duration;
  /** The other player whose "may" governs this instruction. */
  mayActor?: PlayerRef }
type StepParser = (c: Cursor, ctx: EffectContext, options?: StepOptions) => Effect[] | null;

/** Every step production has the same rollback contract, including context. */
function transactionalStep(parser: StepParser): StepParser {
  return (c, ctx, options) => {
    const previousSubject = ctx.lastSubject;
    const previousPlayer = ctx.lastPlayer;
    const result = c.attempt(() => parser(c, ctx, options));
    if (result === null) { ctx.lastSubject = previousSubject; ctx.lastPlayer = previousPlayer; }
    return result;
  };
}

function parseStep(c: Cursor, ctx: EffectContext, options?: StepOptions): Effect[] | null {
  const start = c.pos;
  const previousSubject = ctx.lastSubject;
  const previousPlayer = ctx.lastPlayer;
  const previousImplied = ctx.impliedActor;
  ctx.impliedActor = options?.mayActor;
  const result = c.attempt((c): Effect[] | null => {
    if (options?.optionalConsumed) ctx.lastPlayer = c.imperativeController();
    if (options?.mayActor) ctx.lastPlayer = options.mayActor;
    // Causative "may have [object] deal/become ..." has the same optional
    // resolution action; "have" is not a gained-ability instruction here.
    // "You may have [player] [do something]": you decide, that player acts.
    let causativeActor: PlayerRef | null = null;
    if (options?.optionalConsumed && c.word("have") !== null) {
      const subjectStart = c.pos;
      causativeActor = c.attempt(parsePlayerRef);
      c.pos = subjectStart;
      if (!causativeActor && !parseObjectRef(c) && !c.words("two", "target", "players") && !parsePossessiveObject(c)
        && !(parsePossessivePlayer(c) && c.words("life", "total")) && !c.words("the", "base")) return null;
      c.pos = subjectStart;
    }
    for (const p of STEP_PARSERS) {
      const r = withDeferredRounding(() => p(c, ctx, options));
      if (!r) continue;
      // CR 107.1a: "half X ..., rounded down" states its direction last.
      const roundingAt = c.pos;
      if (!resolveDeferredRounding(c, r)) return c.fail("rounding direction");
      if (r.length === 1) c.fold(r[0], roundingAt);
      // The named player must be the one performing every instruction; a
      // parse that put that player in any other role is not this sentence.
      if (causativeActor && !performedBy(r, causativeActor)) return c.fail("instruction performed by the player named after 'have'");
      // One printed fresh choice must not be duplicated by subject elision.
      if (ctx.lastSubject && carriesFreshChoice(ctx.lastSubject)) ctx.lastSubject = undefined;
      if (r.length === 1) c.mark(r[0], start);
      return r;
    }
    return c.fail("effect");
  });
  ctx.impliedActor = previousImplied;
  if (result === null) { ctx.lastSubject = previousSubject; ctx.lastPlayer = previousPlayer; }
  return result;
}

/** "target creature and target land" → list; single ref → [ref]. */
function parseObjectRefList(c: Cursor, parseSelection = parseObjectSelection): ObjectRef[] | null {
  return c.attempt((c): ObjectRef[] | null => {
    const first = parseSelection(c);
    if (!first) return null;
    const refs = [first];
    let sharedScope = false;
    let lastStart = c.pos;
    const item = (c: Cursor, previous: ObjectRef): { ref: ObjectRef; startPos: number; shared: boolean } | null => {
      const start = c.peek();
      const startPos = c.pos;
      // "All creatures and graveyards": the determiner "all" distributes over
      // the elided "all graveyards", every card in each graveyard (CR 404.1).
      // A zone-qualified first member ("all cards from your hand and
      // graveyards") instead lists zones, which this ellipsis cannot read.
      const nxt = previous.ref === "all" && !previous.filter.zone && c.word("graveyards") !== null
        ? c.mark<ObjectRef>({ ref: "zone-cards", zone: "graveyard", owner: { player: "each-player" } }, startPos)
        : parseSelection(c);
      if (!nxt) return null;
      // A pronoun followed by a finite verb is the subject of the next
      // instruction ("tap that creature and it doesn't untap ..."), not
      // another object of this one.
      if ((nxt.ref === "it" || nxt.ref === "them") && c.isWord(...PRONOUN_SUBJECT_VERBS)) return null;
      return { ref: nxt, startPos, shared: splitsSharedScope(previous, nxt, start) };
    };
    while (
      c.attempt((c) => {
        // "A, B, and C": a comma list of objects closed by "and" (only
        // after the first object; an unclosed comma ends the phrase).
        const items: { ref: ObjectRef; startPos: number; shared: boolean }[] = [];
        if (refs.length === 1) {
          while (c.attempt(c => {
            if (!c.punct(",") || c.isWord("and")) return null;
            const next = item(c, items.at(-1)?.ref ?? refs[refs.length - 1]);
            return next && items.push(next);
          })) { /* middle members */ }
          if (items.length && !c.punct(",")) return null;
        }
        if (c.word("and") === null) return null;
        const last = item(c, items.at(-1)?.ref ?? refs[refs.length - 1]);
        if (!last) return null;
        for (const next of [...items, last]) {
          lastStart = next.startPos;
          if (next.shared) sharedScope = true;
          refs.push(next.ref);
        }
        return true;
      })
    ) { /* keep going */ }
    if (sharedScope) return c.fail("represented shared qualifier of coordinated 'each' nouns");
    // A slot group owns the entire coordinated card extraction. Combining
    // it with a second ordinary list would erase branch/source scope when
    // its parser rejected mixed conjunctions in the full noun phrase.
    if (refs.length > 1 && refs.some(ref => ref.ref === "card-extraction-group"))
      return c.fail("one complete coordinated card-extraction group");
    shareTrailingCardSource(c, refs, lastStart);
    const cardFilters = refs.flatMap(ref => "filter" in ref && ref.filter.cls === "card" ? [ref.filter] : []);
    if (cardFilters.some(hasSelectionPool) && cardFilters.some(filter => !hasSelectionPool(filter)))
      return c.fail("unambiguous source scope for coordinated card selections");
    return refs;
  });
}

/** "Target instant card and target sorcery card from your graveyard": a
 * description that says "card" denotes a card in the zone named with it
 * (CR 109.2a), and the only zone named for the earlier target cards is the
 * one closing the coordinated phrase. Each target keeps its own selection;
 * only that closing zone is shared. Anything else stays unscoped. */
function shareTrailingCardSource(c: Cursor, refs: ObjectRef[], lastStart: number): void {
  const last = refs.at(-1)!;
  if (refs.length < 2 || !("filter" in last) || last.filter.cls !== "card" || !last.filter.zone) return;
  if (!["target", "all", "each"].includes(last.ref) || last.filter.fromAmong || last.filter.relation) return;
  const earlier = refs.slice(0, -1);
  if (!earlier.every(ref => ref.ref === "target" && ref.filter.cls === "card" && !hasSelectionPool(ref.filter))) return;
  // The zone must be the phrase's final words, not an inner qualifier.
  let from = -1;
  for (let i = lastStart; i < c.pos; i++) {
    const token = c.tokens[i];
    if (token.kind === "word" && !token.possessive && token.value === "from") from = i;
  }
  if (from < 0) return;
  const tail = new Cursor(c.tokens.slice(from + 1, c.pos));
  const zone = parseZoneRef(tail);
  if (!zone || !tail.done() || JSON.stringify(zone) !== JSON.stringify(last.filter.zone)) return;
  for (const ref of earlier) if (ref.ref === "target") {
    ref.filter.zone = c.alias(last.filter.zone);
    c.hull(ref.filter);
  }
}

const PRONOUN_SUBJECT_VERBS = ["doesn't", "don't", "can't", "deals", "deal", "gets", "get", "gains", "gain",
  "loses", "lose", "becomes", "become", "fights", "fight", "has", "have", "phases", "phase"];

/** "Also" is additive only after an earlier sentence of the same text. */
function followsEarlierSentence(c: Cursor): boolean {
  return c.tokens.slice(0, c.pos).some(token => token.kind === "punct" && token.value === ".");
}

function hasSelectionPool(filter: ObjectFilter): boolean {
  return !!(filter.zone || filter.fromAmong || filter.relation ||
    filter.allOf?.some(hasSelectionPool) || filter.anyOf?.every(hasSelectionPool));
}

/** Imperative verbs act for you; coordinated conjugated verbs retain their
 * stated actor. A sentence boundary resets that elision context. */
function parseActor(c: Cursor, ctx: EffectContext, imperative: string, conjugated: string, allowGroup = false): PlayerRef | null {
  return c.attempt(c => {
    const explicit = (allowGroup ? parsePlayerGroupActor(c, parsePlayerRef) : null) ?? parsePluralTargetPlayers(c) ?? parsePlayerRef(c);
    // "Also" marks an instruction as one more after the earlier ones, which
    // every instruction in sequence already is (CR 608.2c); no operand.
    if (c.isWord("also") && followsEarlierSentence(c)) c.pos++;
    const verb = c.word(imperative, conjugated);
    if (!verb) return null;
    const retainsPluralActor = ctx.lastPlayer?.player === "they" || ctx.lastPlayer?.player === "group" || ctx.lastPlayer?.player === "those-players"
      || (!!ctx.lastPlayer && isPluralTargetPlayers(ctx.lastPlayer));
    const who = explicit ?? (verb === imperative && ctx.impliedActor ? ctx.impliedActor
      : verb === imperative && !retainsPluralActor ? c.elidedController(ctx.lastPlayer) : ctx.lastPlayer && c.alias(ctx.lastPlayer));
    if (!who) return c.fail("actor of conjugated effect");
    if (who.player === "group" && !allowGroup) return c.fail("supported grouped-player action");
    if (who.player === "group" && verb !== imperative) return c.fail("plural grouped-player verb");
    ctx.lastPlayer = who;
    return who;
  }, "preserve");
}

const parseDraw: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "draw", "draws", true);
  if (!who) return null;
  // "An additional card" is one more draw event beside the step's own
  // turn-based draw (CR 504.1) or an earlier instruction; the instruction
  // itself is an ordinary one-card draw (CR 121.2).
  // "Two additional cards" is likewise an ordinary two-card draw. "Up to N" is
  // a number the drawing player chooses from zero to N (CR 121.2).
  const upTo = c.words("up", "to");
  // "Draw another card" is the same: one more card than drawn before.
  let amount = c.words("an", "additional") || (c.isWord("another") && c.peek(1)?.kind === "word" && (c.peek(1) as { value: string }).value === "card" && c.word("another") !== null)
    ? { amount: "fixed" as const, value: 1 } : c.attempt(parseAmount);
  if (upTo) {
    if (!amount) return null;
    amount = { amount: "chosen", minimum: 0, maximum: amount };
  } else if (amount) c.word("additional");
  if (c.word("card", "cards") === null) return null;
  if (!amount && who.player === "each-player" && ctx.triggerScope === "leaves-self") {
    amount = c.attempt(c => {
      if (!c.words("equal", "to", "the", "amount", "of", "damage", "dealt", "to")) return null;
      const to = parseObjectRef(c);
      if (!to || !["self", "this"].includes(to.ref) || !c.words("this", "turn", "by", "sources", "they", "controlled"))
        return null;
      return { amount: "damage-history-total", to, during: "this-turn", sourceControllerAtDamage: { player: "they" } } satisfies Amount;
    });
  }
  const shared = !amount && ctx.sharedTrailingAmount?.at === c.pos ? ctx.sharedTrailingAmount : undefined;
  if (shared) {
    ctx.sharedTrailingAmount = undefined;
    c.pos = shared.end;
    return [{ effect: "draw", who, amount: shared.amount }];
  }
  if (!amount) amount = parseEqualTo(c);
  if (!amount) return null;
  amount = parseAmountAdjustment(c, amount);
  if (!amount) return null;
  return [{ effect: "draw", who, amount }];
});

// Energy/ticket symbols represent counters on players (CR 107.14, 107.17,
// 122). Emblems live in the command zone with the stated abilities (CR 114).
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
const parseGet: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "get", "gets");
  if (!who) return null;
  const symbolCounters = c.attempt((c): Effect[] | null => {
    const start = c.pos;
    const symbol = c.symbol();
    if (symbol !== "E" && symbol !== "TK") return null;
    let count = 1;
    for (;;) {
      const next = c.peek();
      if (next?.kind !== "symbol" || next.value !== symbol) break;
      c.pos++; count++;
    }
    return [{ effect: "get-counters", who, counter: { type: symbol === "E" ? "energy" : "ticket" }, count: c.mark({ amount: "fixed", value: count }, start) }];
  });
  if (symbolCounters) return symbolCounters;
  // CR 107.14: with a stated number the {E} symbol is the unit: "six {E}",
  // "that many {E}", "an amount of {E} equal to its mana value".
  const energy = c.attempt((c): Effect[] | null => {
    let unitAt = c.pos;
    const unit = (c: Cursor) => {
      unitAt = c.pos;
      const symbol = c.peek();
      return symbol?.kind === "symbol" && symbol.value === "E" && c.symbol() !== null;
    };
    let count: Amount | null;
    if (c.words("an", "amount", "of")) count = unit(c) && c.words("equal", "to") ? parseAmount(c) : null;
    else {
      count = parseAmount(c);
      if (!unit(c)) return null;
    }
    return count && [{ effect: "get-counters", who, counter: c.mark({ type: "energy" }, unitAt, unitAt + 1), count }];
  });
  if (energy) return energy;
  if (c.words("an", "emblem", "with")) {
    const abilities = withinEmblem(() => parseGainedAbilities(c, { allowFreshProtectionChoices: false }));
    return abilities ? [{ effect: "get-emblem", who, abilities }] : null;
  }
  // "half X rad counters, rounded up": the step resolves the trailing rounding (CR 107.1a).
  const half = c.attempt((c): Amount | null => {
    if (c.word("half") === null) return null;
    const of = parseCount(c);
    return of && deferredHalf(of);
  });
  // "a number of poison counters equal to …"; "that many rad counters" keeps
  // the contextual quantity symbolic, as "that many" does elsewhere.
  const dynamic = !half && c.words("a", "number", "of");
  let count = half ?? (dynamic ? null : c.words("that", "many") ? { amount: "that-much" } : parseCount(c));
  if (!count && !dynamic) return null;
  const counter = parseCounterSpec(c);
  if (!counter || c.word("counter", "counters") === null) return null;
  if (dynamic) count = parseEqualTo(c);
  return count && [{ effect: "get-counters", who, counter, count }];
});

const parseChoose: StepParser = transactionalStep((c, ctx, options) => {
  // "Secretly choose an opponent": a hidden choice, never the public one
  // (CR 101.1, 701.20a); only your own imperative has a printed case.
  const secret = !ctx.impliedActor && c.attempt(c => c.words("secretly", "choose") && c.words("an", "opponent") ? true : null);
  if (secret) return [{ effect: "choose-object", who: c.imperativeController(), what: { player: "an-opponent" }, secret: true }];
  // CR 101.4: "each opponent secretly chooses silence or snitch, then the
  // choices are revealed".
  const hidden = c.attempt((c): Effect | null => {
    const who = parsePlayerRef(c);
    if (!who || !c.words("secretly", "chooses")) return null;
    const named = parseNamedOptions(c, c => c.punct(",") !== null && c.words("then", "the", "choices", "are", "revealed"));
    if (!named) return null;
    ctx.lastPlayer = who;
    return { effect: "choose-option", who, options: named, secret: true };
  }, "preserve");
  if (hidden) return [hidden];
  const who = parseActor(c, ctx, "choose", "chooses");
  if (!who) return null;
  // CR 101.4: "choose left or right" names a seat direction.
  if (c.words("left", "or", "right")) return [{ effect: "choose-direction", who }];
  const pair = who.player === "you" && c.attempt(c => {
    if (c.word("two") === null) return null;
    const token = c.peek();
    if (!c.words("target", "players") || !c.isPunct(".")) return null;
    return { effect: "declare-target", what: { player: "target-player", count: { amount: "fixed", value: 2 },
      ...targetSelectionProvenance(token) } } satisfies Effect;
  });
  if (pair) return options?.optionalConsumed ? null : [pair];
  const value = parseValueChoice(c, parseFilter);
  if (value) return [{ effect: "choose-value", who, ...value }];
  const named = parseNamedOptions(c);
  if (named) return [{ effect: "choose-option", who, options: named }];
  const kicked = who.player === "you" ? parseKickedAdditionalTargets(c) : null;
  if (kicked) return options?.optionalConsumed ? c.fail("mandatory target announcement") : [{ effect: "declare-target", what: kicked }];
  // "Choose target creature you control and target creature you don't
  // control": each target is announced as the spell is cast (CR 601.2c).
  const targets = who.player === "you" ? c.attempt(c => {
    const refs = parseObjectRefList(c);
    return refs && refs.length > 1 && refs.every(ref => ref.ref === "target") ? refs : null;
  }) : null;
  if (targets) return targets.map((what): Effect => ({ effect: "declare-target", what }));
  const crossZone = who.player === "you" ? parsePermanentOrSuspendedTarget(c) : null;
  if (crossZone) return options?.optionalConsumed ? c.fail("mandatory target announcement") : [{ effect: "declare-target", what: crossZone }];
  const what = c.attempt(parsePlayerRef) ?? parseObjectSelection(c);
  if (!what || ("ref" in what && what.ref === "each")) return null;
  const targeted = "ref" in what ? what.ref === "target" || what.ref === "any-target" : isTargetedPlayerRef(what);
  if (targeted && who.player !== "you") return null;
  // Keeper of the Flame: "target opponent who has more life than you do as
  // you activate this ability" qualifies the target only at activation.
  const asOf = targeted && "player" in what && what.player === "filtered" ? parseAnnouncementTime(c) : null;
  return targeted ? [{ effect: "declare-target", what, ...(asOf ? { asOf } : {}) }] : [{ effect: "choose-object", who, what }];
});

/** "Choose any target, then choose another target for each time this spell
 * was kicked": one more distinct target of the same description per kicker
 * payment, all announced as the spell is cast (CR 115.3, 601.2c, 702.33d).
 * The description is one target selection with that total count. */
function parseKickedAdditionalTargets(c: Cursor): ObjectRef | null {
  return c.attempt((c): ObjectRef | null => {
    const start = c.pos;
    const first = parseObjectSelection(c);
    if (!first || (first.ref !== "any-target" && first.ref !== "target") || first.upTo || first.count?.amount !== undefined
      && !(first.count.amount === "fixed" && first.count.value === 1)) return null;
    if (!c.punct(",") || c.word("then") === null || c.word("choose") === null || c.word("another") === null) return null;
    // "another target [creature]" restates the first description.
    if (c.word("target") === null) return null;
    if (first.ref === "target") {
      const restated = parseFilter(c);
      if (!restated || JSON.stringify(restated) !== JSON.stringify(first.filter)) return null;
    }
    const forAt = c.pos;
    if (!c.words("for", "each")) return null;
    const kicks = parseKickCount(c, parseObjectRef);
    if (kicks?.amount !== "kicker-count" || kicks.of.ref !== "this") return null;
    const one = first.count ?? c.implicit({ amount: "fixed", value: 1 } as Amount, "implied-singular-target");
    const count: Amount = c.hull({ amount: "plus", a: one, b: kicks }, forAt, c.pos);
    return c.mark({ ...first, count } as ObjectRef, start);
  });
}

/** CR 115.3, 702.62b: one target, either a battlefield permanent or an
 * exiled suspended card, with eligibility scoped to each alternative. */
function parsePermanentOrSuspendedTarget(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    const start = c.pos;
    if (!c.words("target", "permanent") || !c.words("you", "control", "or")) return null;
    const first = new Cursor(c.tokens.slice(start, c.pos - 1));
    const what = parseObjectRef(first);
    const second = parseFilter(c);
    if (what?.ref !== "target" || !first.done() || second?.cls !== "card"
      || !second.status?.includes("suspended") || !disjointPools(what.filter, second)) return null;
    return { ...what, filter: { anyOf: [what.filter, second] } };
  });
}

const parseDamage: StepParser = transactionalStep((c, ctx) => {
  const distributive = parseDistributiveDamage(c, { parseObjectRef, parseDamageTarget });
  if (distributive) return distributive;
  // "... gets +2/+0 until end of turn and deals 1 damage to you": the
  // coordinated verb keeps the stated subject as its damage source.
  const source = parseObjectRef(c) ?? (c.isWord("deals", "deal") ? ctx.lastSubject ?? null : null);
  if (!source) return null;
  // "~ also deals …": one more instruction in sequence (CR 608.2c), as in parseActor.
  if (c.isWord("also") && followsEarlierSentence(c)) c.pos++;
  if (c.word("deal", "deals") === null) return null;
  let amount = c.attempt(parseAmount);
  if (c.word("damage") === null) return null;
  // "half X damage, rounded down, to …": each half states its own rounding (CR 107.1a).
  if (amount && resolveRoundingHere(c, amount)) c.punct(",");
  if (!amount) {
    amount = parseEqualTo(c);
  }
  const divided = c.words("divided", "as", "you", "choose", "among");
  if (divided) {
    if (!amount) return null;
    const among = parseDivisionTargets(c);
    if (!among || (among.ref !== "target" && among.ref !== "any-target")) return null;
    return [{ effect: "damage", source, amount, to: { to: "divided", among } }];
  }
  // Split equally by the game; no division is announced.
  const evenly = c.attempt(c => c.words("divided", "evenly") && c.punct(",") && c.words("rounded", "down") && c.punct(",") && c.word("among") !== null ? true : null);
  if (evenly) {
    const among = parseObjectRef(c);
    return among && amount ? [{ effect: "damage", source, amount, to: { to: "divided", among, evenly: "round-down" } }] : null;
  }
  if (c.word("to") === null) return null;
  const to = parseDamageTarget(c);
  if (!to) return null;
  if (!amount) amount = parseEqualTo(c);
  if (!amount) return null;
  const effects: Effect[] = [{ effect: "damage", source, amount, to }];
  // One source dealing different quantities to several recipients is one
  // simultaneous damage instruction, distinct from two sequential deals.
  for (;;) {
    const additional = c.attempt((c): Effect | null => {
      c.punct(",");
      if (c.word("and") === null) return null;
      const amount = parseAmount(c);
      if (!amount || c.word("damage") === null) return null;
      if (resolveRoundingHere(c, amount)) c.punct(",");
      if (c.word("to") === null) return null;
      const to = parseDamageTarget(c);
      return to ? { effect: "damage", source, amount, to } : null;
    });
    if (!additional) break;
    effects.push(additional);
  }
  return effects;
});

/** CR 115.1, 115.3: one target selection across an opponent and opposing
 * permanents. A control clause on one listing does not qualify its siblings. */
function parseOpposingDamageTarget(c: Cursor): DamageTarget | null {
  return c.attempt(c => {
    const target = c.peek();
    if (!c.words("target", "opponent") || !c.punct(",")) return null;
    const creature = parseFilter(c);
    if (creature?.types?.length !== 1 || creature.types[0] !== "creature" || creature.control !== "opponent"
      || !c.punct(",") || c.word("or") === null) return null;
    const planeswalker = parseFilter(c);
    if (planeswalker?.types?.length !== 1 || planeswalker.types[0] !== "planeswalker"
      || planeswalker.control !== "opponent") return null;
    return { to: "object", ref: { ref: "target", filter: { orOpponent: true, anyOf: [creature, planeswalker] },
      count: { amount: "fixed", value: 1 }, ...targetSelectionProvenance(target) } };
  });
}

function parseDamageTarget(c: Cursor): DamageTarget | null {
  return c.attempt((c): DamageTarget | null => {
    const attacked = parseAttackedRecipient(c);
    if (attacked) return attacked;
    const opposing = parseOpposingDamageTarget(c);
    if (opposing) return opposing;
    const recipient = (c: Cursor): PlayerRef | ObjectRef | null =>
      c.attempt(c => {
        const player = parsePlayerRef(c);
        return player && !c.isWord("or") ? player : null;
      }) ?? parseObjectRef(c);
    const first = recipient(c);
    if (!first) return null;
    const refs = [first];
    let sharedScope = false;
    for (;;) {
      const next = c.attempt(c => {
        if (c.word("and") === null) return null;
        const start = c.peek();
        const next = recipient(c);
        if (next && splitsSharedScope(refs[refs.length - 1], next, start)) sharedScope = true;
        // An explicitly stated actor starts the following instruction, not
        // another damage recipient: "...to a creature and you gain 2 life."
        if (next && "player" in next && c.isWord("may", "gain", "gains", "lose", "loses", "draw", "draws", "discard", "discards", "sacrifice", "sacrifices", "create", "creates", "put", "puts", "exile", "exiles", "return", "returns", "tap", "taps", "untap", "untaps", "reveal", "reveals", "shuffle", "shuffles", "scry", "scries", "surveil", "surveils")) return null;
        return next;
      });
      if (!next) break;
      refs.push(next);
    }
    if (sharedScope) return c.fail("represented shared qualifier of coordinated 'each' nouns");
    if (refs.length > 1) return { to: "each", refs };
    if ("player" in first) return { to: "player", ref: first };
    if (first.ref === "them") return { to: "player", ref: { player: "they" } };
    return first.ref === "any-target" && !first.count && !first.other && !first.chosenBy && !first.excluding
      ? { to: "any-target", ...(first.selectionId ? { selectionId: first.selectionId } : {}) }
      : { to: "object", ref: first };
  });
}

const parseDestroy: StepParser = transactionalStep((c) => {
  if (c.word("destroy") === null) return null;
  const refs = parseObjectRefList(c);
  if (!refs) return null;
  return refs.map((what): Effect => ({ effect: "destroy", what }));
});

const parseExile: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "exile", "exiles");
  if (!who) return null;
  const actor = who.player === "you" ? {} : { who };
  const definite = parseDefiniteCardExileCounters(c);
  const original = ctx.stackCopyInput?.casterIsYou && c.attempt((c): ObjectRef | null => {
    if (!c.words("the", "spell", "you", "cast")) return null;
    return { ref: "trigger-event-object", event: "cast" };
  });
  if (original && c.isWord("from")) return c.fail("the triggering spell currently on the stack");
  let refs = definite ? definite.what : original ? [original] : parseObjectRefList(c);
  if (!refs) return null;
  const lifted = definite ?? liftCardExileCounters(refs);
  if (lifted) refs = lifted.what;
  const from = c.attempt(c => c.word("from") !== null ? parseZoneRef(c) : null);
  if (c.isWord("until")) {
    if (lifted) return null;
    const linked = parseExileUntil(c, refs, from ?? undefined);
    return linked ? [{ ...linked, ...actor }] : null;
  }
  // CR 406.3: exiled face down is information-bearing.
  // CR 406.4, 701.24a: "in a face-down pile" is face down and kept as one pile.
  const pile = c.words("in", "a", "face-down", "pile");
  const faceDown = pile || c.words("face", "down");
  const counters = lifted ? lifted.counters : parseExileCounters(c, refs, from ?? undefined);
  return refs.map((what): Effect => ({ effect: "exile", what, ...(from ? { from } : {}), ...(counters ? { counters } : {}), ...actor, ...(faceDown ? { faceDown: true as const } : {}), ...(pile ? { pile: true as const } : {}) }));
});

const parseCounterSpell: StepParser = transactionalStep((c) => {
  if (c.word("counter") === null) return null;
  const what = parseObjectRef(c);
  if (!what) return null;
  return [{ effect: "counter", what }];
});

/** "your hand" / "its owner's hand" / "their hand" after "return … to". */
function parseHandDestination(c: Cursor): "your" | "owner" | "their" | null {
  return c.attempt((c): "your" | "owner" | "their" | null => {
    let to: "your" | "owner" | "their";
    if (c.word("your") !== null) to = "your";
    else {
      const pronoun = c.word("their", "its");
      if (pronoun === null) return null;
      if (c.possessive("owner", "owners") !== null) to = "owner";
      else if (pronoun === "their" && c.isWord("hand")) to = "their";
      else return null;
    }
    return c.word("hand", "hands") !== null ? to : null;
  });
}

const parseReturn: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "return", "returns");
  if (!who) return null;
  const actor = who.player === "you" ? {} : { who };
  const inverted = parseInvertedBattlefieldMove(c, "return", c => parseObjectRefList(c, parseCardExtraction));
  if (inverted) return inverted.map(move => ({ ...move, ...actor }));
  // "Return to your hand all creature cards …": the destination may precede
  // the objects (the same move as "return … to your hand").
  const fronted = c.attempt(c => c.word("to") !== null ? parseHandDestination(c) : null);
  const refs = parseObjectRefList(c, parseCardExtraction);
  if (!refs) return null;
  const from = c.attempt(c => c.word("from") !== null ? parseZoneRef(c) : null);
  if (fronted && c.isWord("to")) return null;
  // CR 110.2: "return that card under your control" implies the battlefield.
  const implicitBattlefield = !fronted && c.isWord("under") && refs.length === 1
    && refs[0].ref === "that" && !refs[0].plural && refs[0].filter.cls === "card";
  if (!fronted && !implicitBattlefield && c.word("to") === null) return null;
  const toHand = fronted ?? c.attempt(parseHandDestination);
  // "Their hand" is only a complete destination for cards taken from one
  // player's graveyard, whose owner that player is (CR 400.3, 404.1).
  if (toHand === "their" && !(from ? from.zone === "graveyard" && !!from.owner
    : refs.every(ref => "filter" in ref && ref.filter.zone?.zone === "graveyard" && !!ref.filter.zone.owner))) return null;
  // "Return all creatures to their owners' hands except for Krakens": the
  // postposed exception narrows the one returned set, as it does in place.
  if (toHand && refs.length === 1 && (refs[0].ref === "all" || refs[0].ref === "each")) {
    const narrowed = parseExceptFor(c, refs[0].filter, parseFilter);
    if (narrowed) refs[0] = { ...refs[0], filter: narrowed };
  }
  if (toHand) return refs.map((what): Effect => ({ effect: "return-to-hand", what, to: toHand, ...(from ? { from } : {}), ...actor }));
  const destinationStart = c.pos;
  if (implicitBattlefield || c.words("the", "battlefield")) {
    const to = implicitBattlefield ? c.implicit({ zone: "battlefield" }, "default-zone")
      : c.mark({ zone: "battlefield" }, destinationStart);
    const died = ctx.triggerScope === "dies-self" && refs.length === 1 && refs[0].ref === "it" ? refs[0] : undefined;
    const details = parseBattlefieldEntryDetails(c, died);
    if (!details || implicitBattlefield && !details.controller || details.from && (from || refs.some(hasExplicitSourceZone))) return null;
    // "Return this card and target land card from your graveyard": the one
    // stated zone is where both are.
    const shared = refs.flatMap(ref => ref.ref === "target" && ref.filter.zone ? [ref.filter.zone] : []);
    const origin = (what: ObjectRef) => from ?? (what.ref === "this" && what.noun === "card" && shared.length === 1 ? c.alias(shared[0]) : null);
    return refs.map((what, index): Effect => {
      const zone = origin(what);
      return { effect: "move-zone", what, to: index === 0 ? to : c.alias(to), ...details, ...(zone ? { from: zone } : {}), ...actor };
    });
  }
  // "Return it to the command zone" / "to its owner's graveyard": the same
  // move as "put", to the stated zone (CR 400.3: always its owner's zone).
  const to = parseZoneRef(c);
  if (!to || to.position || !(to.zone === "command" || (to.zone === "graveyard" && to.owner === "its-owner"))) return null;
  return refs.map((what, index): Effect => ({ effect: "move-zone", what, to: index === 0 ? to : c.alias(to),
    ...(from ? { from: index === 0 ? from : c.alias(from) } : {}), ...actor }));
});

const parseCreateToken: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "create", "creates", true);
  if (!who) return null;
  // "Create your choice of A, B, or C": the same choice the creator makes
  // for "create A, B, or C" (CR 608.2d), printed explicitly.
  const yourChoice = who.player === "you" && c.words("your", "choice", "of");
  const nameAt = c.pos;
  const literal = yourChoice ? undefined : c.peek()?.kind === "card-name" ? c.next() : undefined;
  if (literal && !c.punct(",")) return null;
  const dynamic = !yourChoice && c.words("a", "number", "of");
  let count: Amount | null = dynamic ? null : parseAmount(c);
  if (!dynamic && !count) return null;
  const tokenName = literal?.kind === "card-name" ? { tokenName: literal.value } : {};
  const token = parseTokenSpec(c, c => parseGainedAbilities(c, { allowFreshProtectionChoices: false, ...tokenName }), parseTokenSpecLike);
  if (!token) return null;
  if (literal?.kind === "card-name") {
    if (!("types" in token) || token.name) return null;
    token.name = literal.value;
    c.fold(token, nameAt, nameAt + 1);
  }
  if (dynamic) count = parseEqualTo(c);
  if (!count) return null;
  const creator = who.player !== "you" ? { who } : {};
  const created: Effect[] = [{ effect: "create-token", count, token, ...creator }];
  // One create instruction listing several kinds of token makes them all at
  // once (CR 608.2c); "or" offers the creator one of them (CR 608.2d).
  let connector: "and" | "or" | null = null;
  for (;;) {
    const next: { count: Amount; token: TokenSpec; word: "and" | "or" | null } | null = !dynamic && !literal && !connector ? c.attempt(c => {
      const comma = c.punct(",");
      const word = c.word("and", "or") as "and" | "or" | null;
      if (!comma && !word) return null;
      const count = parseAmount(c);
      const token = count && parseTokenSpec(c, c => parseGainedAbilities(c, { allowFreshProtectionChoices: false }), parseTokenSpecLike);
      return count && token ? { count, token, word } : null;
    }) : null;
    if (!next) break;
    created.push({ effect: "create-token", count: next.count, token: next.token, ...creator });
    connector = next.word;
  }
  if (yourChoice && connector !== "or") return null;
  if (created.length === 1) return created;
  // A comma-separated list ends with its coordinator; otherwise the comma
  // began a different instruction.
  if (!connector) return null;
  if (connector === "or") return isPluralPlayerRef(who) ? null : [{ effect: "choice", who, options: created }];
  return created;
});

const parseTapUntap: StepParser = transactionalStep((c, ctx) => {
  const tapped = parseActor(c, ctx, "tap", "taps");
  const who = tapped ?? parseActor(c, ctx, "untap", "untaps");
  if (!who) return null;
  const either = !!tapped && c.attempt(c => c.word("or") !== null && c.word("untap", "untaps") !== null ? true : null) === true;
  const refs = parseObjectRefList(c);
  if (!refs) return null;
  const actor = who.player === "you" ? {} : { who };
  if (either) {
    // One object, tapped or untapped as the actor chooses on resolution.
    if (refs.length !== 1) return c.fail("one object to tap or untap");
    return [{ effect: "choice", who, options: [{ effect: "tap", what: refs[0], ...actor }, { effect: "untap", what: refs[0], ...actor }] }];
  }
  return refs.map((what): Effect => ({ effect: tapped ? "tap" : "untap", what, ...actor }));
});

/** CR 101.4, 608.2c, 701.21a: "all [types] and nonbasic lands they
 * control" is one collection per actor. The final controller qualifies the
 * union. "Nonbasic" qualifies just the land branch. */
function parseControlledNonbasicUnion(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    const start = c.pos;
    if (c.word("all") === null) return null;
    const filterStart = c.pos;
    const terms: ObjectFilter[] = [];
    for (;;) {
      const termStart = c.pos;
      const noun = c.word("artifacts", "battles", "creatures", "enchantments", "planeswalkers");
      if (!noun) return null;
      const type = singularize(noun);
      if (terms.some(term => term.types?.includes(type))) return null;
      terms.push(c.mark({ types: [type] }, termStart));
      const comma = c.punct(",");
      if (c.word("and") !== null) break;
      if (!comma) return null;
    }
    const landStart = c.pos;
    if (!c.words("nonbasic", "lands")) return null;
    terms.push(c.mark({ types: ["land"], nonSupertypes: ["basic"] }, landStart));
    const union = c.hull({ anyOf: terms }, filterStart);
    const control = c.pos;
    if (!c.words("they", "control") || !c.isPunct(".")) return null;
    const controlledBy = c.mark({ player: "they" } as const, control, control + 1);
    const filter: ObjectFilter = c.mark({ allOf: [union], controlledBy }, filterStart);
    return c.mark({ ref: "all", filter }, start);
  });
}

const parseSacrifice: StepParser = transactionalStep((c, ctx) => {
  // "That player chooses and sacrifices one of those creatures": the
  // sacrificing player chooses among the identified objects, as with "one of
  // them of their choice" (CR 701.21a).
  const chooser = c.attempt((c): PlayerRef | null => {
    const who = parsePlayerRef(c);
    return who && c.words("chooses", "and") && c.isWord("sacrifices") ? who : null;
  });
  if (chooser) {
    c.pos++;
    const what = parseObjectRef(c);
    if (what?.ref !== "from-pool") return null;
    ctx.lastPlayer = chooser;
    return [{ effect: "sacrifice", who: chooser, what, chosenBy: c.alias(chooser) }];
  }
  const actorAt = c.pos;
  const who = parseActor(c, ctx, "sacrifice", "sacrifices", true);
  if (!who) return null;
  // "You and that player each sacrifice": only a printed group subject; an
  // elided group actor of a coordinated sacrifice stays unsupported.
  if (who.player === "group" && !(c.tokens[actorAt]?.kind === "word" && (c.tokens[actorAt] as { value: string }).value === "you"))
    return c.fail("explicit grouped sacrifice subject");
  const greatest = who.player === "each-opponent" && c.attempt((c): ObjectRef | null => {
    // CR 701.21a: each player sacrifices their own permanent. The greatest
    // power is compared within each player's controlled creatures.
    const start = c.pos;
    if (!c.words("a", "creature", "they", "control", "with", "the", "greatest", "power")) return null;
    const pool: ObjectFilter = { types: ["creature"], controlledBy: { player: "they" } };
    return { ref: "filter", count: c.mark({ amount: "fixed", value: 1 }, start, start + 1), filter: { ...pool, properties: [{
      property: "power", comparison: { op: "eq", value: { amount: "attribute-extremum",
        attribute: "power", extremum: "maximum", among: { ...pool } } },
    }] } };
  });
  const controlledUnion = who.player === "each-player" || who.player === "each-opponent"
    ? parseControlledNonbasicUnion(c) : null;
  const what = greatest || controlledUnion || parseObjectRef(c);
  if (!what) return null;
  const chosenBy = c.attempt((c): PlayerRef | null => {
    if (c.word("of") === null) return null;
    // Demonic Hordes: "sacrifice a land of an opponent's choice" — an
    // opponent, not the sacrificing player, chooses the land (as with
    // parseTargetChooser's "of an opponent's choice").
    if (c.attempt(c => c.word("an") !== null && c.possessive("opponent") !== null && c.word("choice") !== null ? true : null))
      return { player: "an-opponent" };
    const start = c.pos;
    const whose = c.word("your", "their");
    if (!whose || c.word("choice") === null) return null;
    return whose === "your" ? c.mark({ player: "you" }, start, start + 1) : c.alias(who);
  });
  // "a creature of their choice with flying": the same description as "a
  // creature with flying of their choice" (CR 701.21a).
  if (chosenBy && what.ref === "filter") what.filter = parseResumedFilterQualifiers(c, what.filter);
  return [{ effect: "sacrifice", who, what, ...(chosenBy ? { chosenBy } : {}) }];
});

const parseDiscard: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "discard", "discards");
  if (!who) return null;
  if (c.attempt((c) => (c.words("your", "hand") || c.words("their", "hand") || c.words("their", "hands") ? true : null)))
    return [{ effect: "discard", who, what: "hand" }];
  // "discards cards equal to …" states the count after the noun, as mill does.
  const counted = c.attempt((c): ObjectRef | null => {
    const count = c.word("cards") !== null ? parseEqualTo(c) : null;
    return count && { ref: "filter", filter: { cls: "card" }, count };
  });
  // "discard one or more land cards": the discarding player chooses how many.
  const chosen = counted ? null : c.attempt((c): ObjectRef | null => {
    const countAt = c.pos;
    if (!c.words("one", "or", "more")) return null;
    const count = c.mark({ amount: "chosen" as const, minimum: 1 }, countAt);
    const filter = parseFilter(c);
    return filter && filter.cls === "card" && !filter.zone ? { ref: "filter", filter, count } : null;
  });
  const what = counted ?? chosen ?? parseObjectRef(c);
  if (!what) return null;
  const random = c.attempt((c) => (c.words("at", "random") ? true : null)) === true;
  return [{ effect: "discard", who, what, random: random || undefined }];
});

const parseMill: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "mill", "mills");
  if (!who) return null;
  const half = c.attempt(parseHalfOwnLibrary);
  if (half) return [{ effect: "mill", who, amount: half }];
  let amount = c.attempt(parseAmount);
  if (c.word("card", "cards") === null) return null;
  // "mills cards equal to …" states the same quantity after the noun.
  if (!amount) amount = parseEqualTo(c);
  if (!amount) return null;
  return [{ effect: "mill", who, amount }];
});

const parseScrySurveil: StepParser = transactionalStep((c, ctx) => {
  const verb = c.word("scry", "surveil");
  if (!verb) return null;
  const amount = parseCount(c);
  if (!amount) return null;
  // "Each opponent may scry 1": the may-governing player is the actor.
  return [{ effect: verb as "scry" | "surveil", amount, ...(ctx.impliedActor ? { who: ctx.impliedActor } : {}) }];
});

// Keyword actions have closed, rules-defined semantics (CR 701). Keeping
// their names typed is analogous to keyword abilities, not a raw-text escape.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
const parseKeywordAction: StepParser = transactionalStep((c, ctx) => {
  // "Each opponent may investigate": the player whose "may" governs it acts.
  const plain = c.word("proliferate", "populate", "investigate");
  if (plain) return [{ effect: "keyword-action", action: plain as "proliferate" | "populate" | "investigate", who: ctx.impliedActor ?? c.imperativeController() }];
  const counted = c.word("discover", "adapt", "monstrosity", "bolster", "support");
  if (counted) {
    const amount = parseCount(c);
    if (!amount) return null;
    if (counted === "discover") return [{ effect: "discover", who: ctx.impliedActor ?? c.imperativeController(), amount }];
    return [{ effect: counted as "adapt" | "monstrosity" | "bolster" | "support", amount }];
  }
  if (c.word("amass") !== null) {
    const word = c.anyWord();
    const subtype = word && canonicalSubtypeName(word.raw);
    if (!subtype) return null;
    const amount = parseCount(c);
    return amount ? [{ effect: "amass", subtype, amount }] : null;
  }
  const what = parseObjectRef(c);
  if (!what) return null;
  const verb = c.word("explore", "explores", "connive", "connives");
  if (!verb) return null;
  return [{ effect: verb.startsWith("explor") ? "explore" : "connive", what }];
});

const parsePay: StepParser = transactionalStep((c, ctx) => {
  const who = c.attempt(parsePlayerRef) ?? ctx.impliedActor ?? c.imperativeController();
  if (c.word("pay", "pays") === null) return null;
  const paid = parsePaidCosts(c);
  if (paid) return [{ effect: "pay-cost", who, costs: paid }];
  const costs = parseCostList(c);
  if (costs) {
    // Repeated payment (Adversary cycle, Tranquil Frillback): the player picks how many times.
    const times = c.attempt((c): "any-number" | { upTo: Amount } | null => {
      if (c.words("any", "number", "of", "times")) return "any-number";
      if (!c.words("up", "to")) return null;
      const count = parseCount(c);
      return count && c.word("times") !== null ? { upTo: count } : null;
    });
    return [{ effect: "pay-cost", who, costs, ...(times ? { times } : {}) }];
  }
  const energy = parseEnergyPayment(c);
  if (energy) return [{ effect: "pay-cost", who, costs: [energy] }];
  const stated = parseStatedPayment(c);
  if (stated) return [{ effect: "pay-cost", who, costs: [stated] }];
  const amount = parseAmount(c);
  if (!amount || c.word("life") === null) return null;
  return [{ effect: "pay-cost", who, costs: [{ cost: "pay-life", amount }] }];
});

const parsePut: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "put", "puts");
  if (!who) return null;
  const actor = who.player === "you" ? {} : { who };
  const contextual = parseContextualLibraryPlacement(c, who, c.pos - 1);
  if (contextual) return contextual.map(move => ({ ...move, ...actor }));
  const inverted = parseInvertedBattlefieldMove(c, "put", c => parseObjectRefList(c, parseCardExtraction));
  if (inverted) return inverted.map(move => ({ ...move, ...actor }));
  const placementChoice = parsePlacementChoice(c, who);
  if (placementChoice) return [placementChoice];
  const counterChoice = parseCounterChoice(c, who, parseObjectRef);
  if (counterChoice) return [counterChoice];

  // Each shared put instruction is simultaneous; individual counter kinds
  // and amounts remain distinct. CR 122.6 / 608.2c (see source below).
  const counters = parseCounterGroup(c);
  if (counters) {
    for (;;) {
      const next = c.attempt(c => {
        const comma = c.punct(",");
        const and = c.word("and") !== null;
        if (!comma && !and) return null;
        return parseCounterGroup(c);
      });
      if (!next) break;
      counters.push(...next);
    }
    return counters.map(counter => ({ ...counter, ...actor }));
  }

  // Shared put verb: each group has its own destination. All groups remain
  // one instruction, unlike an explicit "then put" (CR 608.2c).
  // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
  const first = parsePutGroup(c, [], who);
  if (!first) return null;
  const moves = first;
  for (;;) {
    const next = c.attempt(c => {
      c.punct(",");
      if (c.word("and") === null) return null;
      return parsePutGroup(c, moves, who);
    });
    if (!next) break;
    moves.push(...next);
  }
  return moves.map(move => ({ ...move, ...actor }));
});

/** One simultaneous counter action on two disjoint sets. A separately
 * stated "each" qualifies only its own branch (CR 122.1, 702.62b). */
function parseDisjointCounterRecipients(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    if (!c.isWord("each")) return null;
    const start = c.pos;
    let split = start + 1;
    while (split < c.tokens.length) {
      const token = c.tokens[split];
      if (token.kind === "punct") return null;
      const after = c.tokens[split + 1];
      if (token.kind === "word" && !token.possessive && token.value === "and"
        && after?.kind === "word" && !after.possessive && after.value === "each") break;
      split++;
    }
    if (split === c.tokens.length) return null;
    const first = new Cursor(c.tokens.slice(start, split));
    const left = parseObjectRef(first);
    c.pos = split + 1;
    const right = parseObjectRef(c);
    if (left?.ref !== "each" || !first.done() || right?.ref !== "each" || !disjointPools(left.filter, right.filter)) return null;
    return { ref: "each", filter: { anyOf: [left.filter, right.filter] } };
  });
}

function parseCounterGroup(c: Cursor): Extract<Effect, { effect: "put-counters" }>[] | null {
  return c.attempt(c => {
    // "put +1/+1 counters on that creature equal to its power" states the
    // count only through its "equal to" clause, like "a number of".
    const dynamic = c.words("a", "number", "of") || c.attempt(c => {
      const start = c.pos;
      const counted = c.attempt(parseAmount) !== null;
      c.pos = start;
      const bare = !counted && parseCounterSpec(c) !== null && c.isWord("counters");
      c.pos = start;
      return bare || null;
    }) === true;
    const spec = (c: Cursor): { counter: CounterSpec; count: Amount; upTo?: true } | null => c.attempt(c => {
      // "Up to X counters": the player chooses how many, from zero to X.
      const upTo = c.words("up", "to");
      // "another counter" adds one counter; it is not another selected object.
      const count: Amount | null = c.word("another") !== null ? c.mark({ amount: "fixed", value: 1 }, c.pos - 1) : parseAmount(c);
      const counter = count && parseCounterSpec(c);
      return count && counter && c.word("counter", "counters") !== null ? { counter, count, ...(upTo ? { upTo: true as const } : {}) } : null;
    });
    if (dynamic) {
      const counter = parseCounterSpec(c);
      if (!counter || c.word("counter", "counters") === null) return null;
      let count = parseEqualTo(c);
      if (c.word("on") === null) return null;
      const eachOf = c.words("each", "of");
      const recipients = eachOf ? parseObjectRefList(c) : (() => { const ref = parseObjectRef(c); return ref ? [ref] : null; })();
      if (!recipients) return null;
      count ??= parseEqualTo(c);
      return count ? recipients.map(on => ({ effect: "put-counters", on, count: count!, counter })) : null;
    }
    const first = spec(c);
    if (!first) return null;
    const specs = [first];
    for (;;) {
      const next = c.attempt(c => {
        const comma = c.punct(",");
        const and = c.word("and") !== null;
        if (!comma && !and) return null;
        return spec(c);
      });
      if (!next) break;
      specs.push(next);
    }
    if (c.word("on") === null) return null;
    const eachOf = c.words("each", "of");
    // "… on the other": the remaining member after "one of those creatures".
    const recipients = eachOf ? parseObjectRefList(c) : (() => {
      const ref = parseDisjointCounterRecipients(c) ?? parseObjectRef(c) ?? parseTheOther(c);
      return ref ? [ref] : null;
    })();
    if (!recipients) return null;
    return recipients.flatMap(on => specs.map(spec => ({ effect: "put-counters" as const, on, ...spec })));
  });
}

type ZoneMove = Extract<Effect, { effect: "move-zone" }>;
function parsePutGroup(c: Cursor, earlier: ZoneMove[] = [], who: PlayerRef = { player: "you" }): ZoneMove[] | null {
  return c.attempt(c => {
    const pair = parseSplitPairMember(c, earlier) ?? (earlier.length ? null : parseOnePile(c, who));
    const bounded = !pair && c.attempt(c => {
      if (!c.isWord("one")) return null;
      const start = c.pos;
      if (!c.words("one") || !c.punct(",") || !c.words("two") || !c.punct(",") || !c.words("or", "three")) return null;
      c.pos = start;
      const ref = parseDivisionTargets(c);
      if (ref?.ref !== "target" || ref.filter.cls !== "card") return null;
      const source = c.tokens[c.pos - 1];
      if (source?.kind === "word" && source.value === "graveyards" &&
        ref.filter.zone?.zone === "graveyard" && !ref.filter.zone.owner) {
        // CR 400.1: a candidate may come from any of the players' graveyards.
        ref.filter.zone = { zone: "graveyard", owner: "all-players" };
      }
      return ref;
    });
    const refs = pair ? [pair] : bounded ? [bounded] : parseObjectRefList(c, parseCardExtraction);
    if (!refs) return null;
    const previous = earlier.at(-1)?.to;
    const sameLibrary = previous && parseSameLibraryPlacement(c, previous);
    if (sameLibrary) return refs.map(what => ({ effect: "move-zone", what, ...sameLibrary }));
    // "back on top of your library" restates where a looked-at card came
    // from; the explicit library position is its complete destination.
    const back = c.word("back") !== null;
    // "Put this card from your graveyard onto the battlefield": the origin
    // follows the object, exactly as in "Return this card from ... to ...".
    const origin = back || refs.some(hasExplicitSourceZone) ? null
      : c.attempt(c => c.word("from") !== null ? parseZoneRef(c) : null);
    if (c.word("onto", "into", "on", "in") === null) return null;
    const destinationStart = c.pos;
    const stated = parseZoneRef(c);
    const depth = stated && parseLibraryDepth(c, stated);
    const to = depth ? c.mark(depth, destinationStart, c.pos, "complete-production") : stated;
    if (!to || bounded && to.zone !== "battlefield" || (back && !(to.zone === "library" && to.position))) return null;
    const details = parseZoneMoveDetails(c, to);
    if (!details || (details.from && (origin || refs.some(hasExplicitSourceZone)))) return null;
    return refs.map((what, index) => ({ effect: "move-zone", what, to: index === 0 ? to : c.alias(to), ...details,
      ...(origin ? { from: index === 0 ? origin : c.alias(origin) } : {}) }));
  });
}
function parseZoneMoveDetails(c: Cursor, to: ZoneRef): Pick<ZoneMove, "tapped" | "controller" | "order" | "from" | "entry"> | null {
  return c.attempt(c => {
    if (to.zone === "battlefield") return parseBattlefieldEntryDetails(c);
    const order = c.attempt(c => {
      if (c.word("in") === null) return null;
      if (c.words("any", "order")) return "any" as const;
      if (c.words("a", "random", "order") || c.words("random", "order")) return "random" as const;
      return null;
    });
    if (order && !to.position) return null;
    // "into your hand from the command zone": the printed origin of the move.
    const from = c.attempt(c => c.word("from") !== null ? parseZoneRef(c) : null);
    return { ...(order ? { order } : {}), ...(from ? { from } : {}) };
  });
}

const parseAddMana: StepParser = transactionalStep((c, ctx) => {
  const triggerMana = c.attempt((c): Effect[] | null => {
    const tapped = ctx.triggerScope === "taps-for-mana-chosen";
    if (tapped ? !c.words("its", "controller", "adds") : ctx.triggerScope !== "adds-mana-chosen" || c.word("add") === null)
      return null;
    if (!c.words("an", "additional", "one", "mana", "of", "that", "color") || !c.isPunct(".")) return null;
    const who: PlayerRef = tapped ? { player: "controller", of: { ref: "it" } } : c.imperativeController();
    return [{ effect: "add-mana", who, mana: { mana: "trigger-event-color", amount: { amount: "fixed", value: 1 } } }];
  });
  if (triggerMana) return triggerMana;
  const result = parseAddManaEffect(c, ctx.lastPlayer);
  if (!result) return null;
  ctx.lastPlayer = result.actor;
  return result.effects;
});

const parseSearch: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "search", "searches");
  if (!who) return null;
  const zones = parseSearchZones(c);
  if (!zones) return null;
  if (c.word("for") === null) return null;
  const what = parseCardExtraction(c);
  if (!what) return null;
  return [{ effect: "search", who, zones, for: what }];
});

const parseShuffle: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "shuffle", "shuffles");
  if (!who) return null;
  const into = c.attempt((c): Effect | null => {
    const first = parseObjectRef(c);
    if (!first) return null;
    const what = [first];
    for (;;) {
      const next = c.attempt((c): ObjectRef | null => {
        const comma = c.punct(",");
        const and = c.word("and") !== null;
        if (!comma && !and) return null;
        const explicit = parseObjectRef(c);
        if (explicit) return explicit;
        // Shared possessive in "their hand and graveyard" applies to both
        // zones. Do not infer an owner for an unrelated bare card selection.
        const previous = what.at(-1)!;
        if (previous.ref !== "zone-cards") return null;
        const zone = c.word("hand", "graveyard") as "hand" | "graveyard" | null;
        return zone ? { ref: "zone-cards", zone, owner: previous.owner } : null;
      });
      if (!next) break;
      what.push(next);
    }
    if (c.word("into") === null) return null;
    const library = parseZoneRef(c);
    if (library?.zone !== "library" || library.position || !library.owner) return null;
    const last = c.tokens[c.pos - 1];
    if (last?.kind === "word" && last.value === "libraries") return null; // per-owner grouping remains unsupported
    return { effect: "shuffle-into-library", who, what, library };
  });
  if (into) return [into];
  const library: ZoneRef = parseZoneRef(c) ?? c.implicit({ zone: "library", owner: c.alias(who) }, "default-zone");
  if (library.zone !== "library" || library.position) return null;
  return [{ effect: "shuffle", who, library }];
});

/** "Shuffle your library, then exile the top card.": the library that the
 * preceding imperative clause just shuffled is the one meant; the "of" phrase
 * is not printed. Only that exact antecedent is accepted. */
const parseTopOfShuffledLibrary: StepParser = transactionalStep((c, ctx) => {
  if (c.pos < 5) return null;
  const before = c.tokens.slice(c.pos - 5, c.pos);
  const expected = ["shuffle", "your", "library", ",", "then"];
  if (!before.every((token, i) => (token.kind === "word" && !token.possessive || token.kind === "punct") && token.value === expected[i])) return null;
  // Creative Technique: "it" names the just-shuffled library. Scanning does
  // not move any card, including the stopping card (CR 609.3, 701.20b).
  if (c.pos === expected.length && ctx.lastPlayer?.player === "you" &&
      c.words("reveal", "cards", "from", "the", "top", "of", "it", "until", "you", "reveal", "a", "nonland", "card")) {
    if (!c.done() && !c.isPunct(".")) return null;
    return [{ effect: "scan-library", who: { player: "you" }, operation: "reveal", library: { zone: "library", owner: "your" },
      until: { count: { amount: "fixed", value: 1 }, matching: { nonTypes: ["land"], cls: "card" } } }];
  }
  const verb = c.word("exile", "reveal");
  if (!verb || c.word("the") === null || c.word("top") === null) return null;
  const stated = parseAmount(c);
  const noun = c.word("card", "cards");
  const count: Amount = stated ?? c.mark({ amount: "fixed", value: 1 }, c.pos - 1);
  if (!noun || (noun === "card") !== (count.amount === "fixed" && count.value === 1) || c.isWord("of")) return null;
  const of = c.implicit({ zone: "library", owner: "your" }, "default-zone");
  const what: ObjectRef = { ref: "library-cards", position: "top", count, of };
  return [verb === "exile" ? { effect: "exile", what } : { effect: "reveal", who: c.imperativeController(), what }];
});

const parseLifeGainLoss: StepParser = transactionalStep((c, ctx) => {
  const gained = c.attempt(c => parseActor(c, ctx, "gain", "gains", true));
  const who = gained ?? parseActor(c, ctx, "lose", "loses", true);
  if (!who) return null;
  // CR 106.4: the player's mana pool empties now, as at the end of a step.
  if (!gained && c.words("all", "unspent", "mana")) return [{ effect: "lose-unspent-mana", who }];
  const counters = gained ? null : c.attempt((c): Effect[] | null => {
    if (c.word("all") === null) return null;
    const counter = c.attempt(parseCounterSpec) ?? "any";
    return c.word("counters") !== null ? [{ effect: "lose-counters", who, counter, count: "all" }] : null;
  });
  if (counters) return counters;
  const floor = !gained && !isPluralPlayerRef(who) ? c.attempt(c => {
    if (!c.words("all", "but")) return null;
    const remaining = parseCount(c);
    return remaining?.amount === "fixed" && c.word("life") !== null ? remaining : null;
  }) : null;
  // CR 107.1b, 119.3: a negative result loses zero life. This cannot gain life.
  if (floor) return [{ effect: "lose-life", who,
    amount: { amount: "minus", a: { amount: "life-total", of: who }, b: floor } }];
  const half = c.attempt(parseHalfOwnLife) ?? c.attempt(parseThirdOwnLife);
  if (half) return [{ effect: gained ? "gain-life" : "lose-life", who, amount: half }];
  let amount = c.attempt(parseAmount);
  if (c.word("life") === null) return null;
  if (!amount) {
    amount = gained && who.player === "you" && ctx.triggerScope === "leaves-self"
      && c.words("equal", "to", "the", "life", "you", "lost", "when", "it", "entered")
      ? { amount: "life-lost-on-entry", who, what: { ref: "it" } } : parseEqualTo(c) ?? sharedTrailingAmount(c, ctx);
    if (!amount) return null;
  }
  const effect = gained ? "gain-life" : "lose-life";
  return [{ effect, who, amount }];
});

/** "Gain life and draw cards equal to X": the coordinated draw of the same
 * actor states the one amount both instructions use (CR 608.2c). The amount
 * is read ahead here and consumed by that draw; nothing else may claim it. */
function sharedTrailingAmount(c: Cursor, ctx: EffectContext): Amount | null {
  const word = (offset: number, ...values: string[]) => {
    const token = c.tokens[c.pos + offset];
    return token?.kind === "word" && !token.possessive && values.includes(token.value);
  };
  if (!word(0, "and") || !word(1, "draw", "draws") || !word(2, "cards") || !word(3, "equal")) return null;
  const at = c.pos + 3;
  const ahead = new Cursor(c.tokens.slice(at));
  const amount = parseEqualTo(ahead);
  if (!amount || !(ahead.done() || ahead.isPunct("."))) return null;
  ctx.sharedTrailingAmount = { at, end: at + ahead.pos, amount };
  return c.alias(amount);
}

const parseGainControl: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "gain", "gains");
  if (!who) return null;
  if (!c.words("control", "of")) return null;
  const what = parseObjectRef(c);
  if (!what) return null;
  return [{ effect: "gain-control", who, what }];
});

function parseSignedAmount(c: Cursor): SignedAmount | null {
  return c.attempt((c): SignedAmount | null => {
    const sign = c.punct("+") ? 1 : c.punct("-") ? -1 : null;
    if (sign === null) return null;
    const amount = parseAmount(c);
    if (!amount) return null;
    return { sign: sign as 1 | -1, amount };
  });
}

/** "+1/+1", "-2/-0", "+X/+X" */
export function parsePtModifier(c: Cursor): { power: SignedAmount; toughness: SignedAmount } | null {
  return c.attempt((c) => {
    const power = parseSignedAmount(c);
    if (!power || !c.punct("/")) return null;
    const toughness = parseSignedAmount(c);
    if (!toughness) return null;
    return { power, toughness };
  });
}

/** keyword-or-quoted ability list after gains/has. */
export function parseGainedAbilities(c: Cursor, options: { allowFreshProtectionChoices: boolean; tokenName?: string } = { allowFreshProtectionChoices: true }): GainedAbility[] | null {
  const parseOne = (c: Cursor): GainedAbility | null => c.attempt(c => {
    if (c.punct('"')) {
      const inner: Token[] = [];
      while (!c.done() && !c.isPunct('"')) inner.push(c.next()!);
      if (!c.punct('"') || !lineParser) return null;
      const body = options.tokenName ? ownNameAsThisToken(inner, options.tokenName) : inner;
      // An ability quoted inside this one uses single quotation marks; within
      // the quoted ability's own text they are its ordinary quotation marks.
      const ability = lineParser(body.map((token): Token => token.kind === "punct" && token.value === "'" ? carryPrintedToken(token, { ...token, value: '"' }) : token), []);
      // The successful production attests to the entire printed body even
      // when the token's self-name was rewritten for the inner parse.
      return ability ? { gained: "quoted", ability: c.markTokens(ability, inner) } : null;
    }
    const abilitiesOf = parseAbilitiesOf(c);
    if (abilitiesOf) return abilitiesOf;
    // Resolution-time forms: never part of a copiable token/emblem definition.
    const choice = options.allowFreshProtectionChoices ? parseKeywordChoiceGrant(c) ?? parseProtectionChoiceGrant(c) : null;
    if (choice) return choice;
    const keyword = parseKeyword(c, options);
    if (keyword) return { gained: "keyword", keyword };
    if (!options.allowFreshProtectionChoices) return null;
    return parseBareSuspendGrant(c) ?? parseDeferredCostKeyword(c);
  });
  return c.attempt(c => {
    const first = parseOne(c);
    if (!first) return null;
    const list = [first];
    for (;;) {
      const next = c.attempt(c => {
        if (c.punct(",")) c.word("and");
        else if (c.word("and") === null) return null;
        return parseOne(c);
      });
      if (!next) break;
      list.push(next);
    }
    return list;
  });
}

export function parseBasePt(c: Cursor): { power: Amount; toughness: Amount } | null {
  return c.attempt(c => {
    if (!c.words("base", "power", "and", "toughness")) return null;
    const power = parseAmount(c);
    if (!power || !c.punct("/")) return null;
    const toughness = parseAmount(c);
    return toughness ? { power, toughness } : null;
  });
}

/** CR 613.1f: removing all abilities or specified abilities, not suppressing
 * their effects retroactively. Choices are made by the stated player.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parseAbilityRemoval(c: Cursor): AbilityRemoval | null {
  return c.attempt((c): AbilityRemoval | null => {
    if (c.words("all", "abilities")) return { removal: "all" };
    if (c.words("all", "other", "abilities")) return { removal: "all-other", than: "abilities-granted-by-this-effect" };
    const family = parseKeywordFamilyRemoval(c);
    if (family) return family;
    if (c.words("your", "choice", "of")) {
      const first = parseKeyword(c);
      if (!first) return null;
      const options = [first];
      let final = false;
      while (!final) {
        if (c.punct(",")) final = c.word("or") !== null;
        else if (c.word("or") !== null) final = true;
        else return null;
        const next = parseKeyword(c);
        if (!next) return null;
        options.push(next);
      }
      return { removal: "choice", who: { player: "you" }, count: { amount: "fixed", value: 1 }, options };
    }
    const abilities = parseGainedAbilities(c, { allowFreshProtectionChoices: false });
    return abilities ? { removal: "listed", abilities } : null;
  });
}

/** Player ability grants are distinct from life gain and object modifiers.
 * Require the player to be printed (or the explicit "you may" already read by
 * the sentence parser); an elided plural "gain" may refer to objects. */
const parsePlayerGainAbilities: StepParser = transactionalStep((c, ctx, options) => {
  // Bare "Players gain …" grants to every player, as "Players can't …" binds each.
  const printed = parsePlayerRef(c);
  const bare = !printed && c.word("players") !== null;
  const explicit = printed ?? (bare ? { player: "each-player" as const } : null);
  const verb = c.word("gain", "gains");
  if (bare && verb !== "gain") return null;
  if (!verb || (!explicit && (!options?.optionalConsumed || verb !== "gain"))) return null;
  const who = explicit ?? { player: "you" as const };
  const abilities = parseGainedAbilities(c);
  if (!abilities) return null;
  if (who.player === "they") {
    // A bare pronoun cannot choose a player/object semantic domain. Preserve
    // it for binding; neither the last noun nor parser ordering proves it.
    // CR 109.1, 113.1: players are not objects and both may have abilities.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    delete ctx.lastSubject;
    delete ctx.lastPlayer;
    return [{ effect: "gain-abilities", what: { recipient: "they" }, abilities }];
  }
  ctx.lastPlayer = who;
  return [{ effect: "player-gain-abilities", who, abilities }];
});

/** A coordinated subject list has no single subject for a later elided
 * verb, so it leaves none behind. */
const parseSubjectList: StepParser = transactionalStep((c, ctx) => {
  const effects = parseCoordinatedSubjects(c, { parseObjectRef, parsePlayerRef, parsePtModifier, parseGainedAbilities });
  if (!effects) return null;
  delete ctx.lastSubject;
  delete ctx.lastPlayer;
  return effects;
});

/** Subject-first characteristic modifiers, with a shared elided subject. */
const parsePumpOrGain: StepParser = transactionalStep((c, ctx) => {
  let what = c.attempt(parseObjectRef);
  if (!what) {
    // elided subject: "…and gains flying until end of turn"
    if (!ctx.lastSubject) return null;
    what = c.alias(ctx.lastSubject);
  }
  // A floating "each" after a plural subject only marks that the modifier
  // applies to every member, which a pump/grant over a group already means.
  const distributive = isPluralObjectRef(what) && c.word("each") !== null;
  // Distributive "each" restates that a plural subject's members are
  // modified individually, which every such modifier already means.
  if (c.isWord("each")) {
    const next = c.peek(1);
    if (next?.kind !== "word" || next.possessive || !["get", "gain", "have", "lose"].includes(next.value)) return null;
    c.pos++;
  }
  // "Also" marks an addition to an earlier modification; continuous effects
  // are cumulative regardless (CR 613.7), so it adds no separate operand.
  if (c.isWord("also")) {
    const next = c.peek(1);
    if (next?.kind !== "word" || next.possessive || !["gain", "gains", "has", "have", "get", "gets"].includes(next.value)) return null;
    if (next.value.startsWith("get") && !followsEarlierSentence(c)) return null;
    c.pos++;
  }
  const verb = c.word("get", "gets", "gain", "gains", "has", "have", "lose", "loses");
  if (!verb || (distributive && verb.endsWith("s"))) return null;
  if (verb.startsWith("get")) {
    // Modifiers are cumulative (CR 613.4c): "an additional +1/+1" is another
    // ordinary modification beside the earlier one, never a replacement.
    c.words("an", "additional");
    const pt = parsePtModifier(c);
    if (!pt) return null;
    ctx.lastSubject = what;
    const alternative = c.attempt(c => c.word("or") !== null ? parsePtModifier(c) : null);
    if (alternative) return [{ effect: "choice", who: { player: "you" }, options: [
      { effect: "pump", what, power: pt.power, toughness: pt.toughness },
      { effect: "pump", what, power: alternative.power, toughness: alternative.toughness }] }];
    return [{ effect: "pump", what, power: pt.power, toughness: pt.toughness }];
  }
  if (verb === "has" || verb === "have") {
    const pt = parseBasePt(c);
    if (pt) {
      ctx.lastSubject = what;
      return [{ effect: "set-pt", what, ...pt }];
    }
  }
  const allCreatureTypes = parseAllCreatureTypes(c, verb);
  if (allCreatureTypes) {
    ctx.lastSubject = what;
    return [{ effect: "modify-characteristics", what, modifiers: [{ modifier: "types", change: allCreatureTypes }], snapshot: "effect-created" }];
  }
  if (verb === "lose" || verb === "loses") {
    // "This ability" is the resolving ability of the object that has it.
    const itself = (what.ref === "this" || what.ref === "self") && c.words("this", "ability");
    const removal: AbilityRemoval | null = itself ? { removal: "this-ability" } : parseAbilityRemoval(c);
    if (!removal) return null;
    // Only one static modifier group proves which abilities "other" spares.
    if (removal.removal === "all-other") return c.fail("abilities granted by the same effect");
    ctx.lastSubject = what;
    return [{ effect: "lose-abilities", what, removal }];
  }
  const abilities = parseGainedAbilities(c);
  if (!abilities) return null;
  ctx.lastSubject = what;
  return [{ effect: "gain-abilities", what, abilities }];
});

const parseBecome: StepParser = transactionalStep((c, ctx) => {
  const choice = c.attempt(c => {
    const what = parseObjectRef(c) ?? ctx.lastSubject;
    return what && parseBecomeChoice(c, what, (option, subject) => {
      const effects = parseBecome(option, { ...ctx, lastSubject: subject });
      return effects?.length === 1 ? effects[0] : null;
    });
  });
  if (choice) return [choice];
  const characteristic = parseResolvingCharacteristics(c, ctx.lastSubject, parseGainedAbilities);
  if (characteristic) {
    ctx.lastSubject = characteristic.what;
    return [characteristic];
  }
  const what = parseObjectRef(c) ?? ctx.lastSubject;
  if (!what) return null;
  // "each become a copy" distributes one copy effect over the subjects.
  const eachCopy = c.attempt(c => c.word("each") !== null && c.words("become", "a", "copy", "of") ? true : null);
  if (!eachCopy && c.word("becomes", "become") === null) return null;
  if (!eachCopy) c.word("a", "an");
  if (eachCopy || c.attempt((c) => (c.words("copy", "of") || c.words("copies", "of") ? true : null))) {
    const copyOf = parseObjectRef(c);
    if (!copyOf) return null;
    ctx.lastSubject = what;
    // An exception follows the duration it is printed after (CR 707.9).
    const excepted = c.attempt(c => {
      const duration = parseDuration(c) ?? undefined;
      const copyExceptions = parseBecomeCopyExceptions(c, parseGainedAbilities);
      return copyExceptions && { duration, copyExceptions };
    });
    if (!excepted) return [{ effect: "become", what, spec: { copyOf } }];
    return [{ effect: "become", what, spec: { copyOf, copyExceptions: excepted.copyExceptions }, ...(excepted.duration ? { duration: excepted.duration } : {}) }];
  }
  // "a 4/4 green Bear creature (in addition to its other types)"
  const spec = parseTokenSpecLike(c);
  if (!spec) return null;
  const inAddition = c.attempt((c) => {
    if (!c.words("in", "addition", "to") || c.word("its", "their") === null || c.word("other") === null) return null;
    return c.word("types", "colors") as "types" | "colors" | null;
  });
  if (inAddition === "types" && !spec.types?.length && !spec.subtypes?.length) return null;
  if (inAddition === "colors" && !spec.colors?.length) return null;
  ctx.lastSubject = what;
  return [{ effect: "become", what, spec: { ...spec, ...(inAddition ? { inAddition } : {}) } }];
});

function parseTokenSpecLike(c: Cursor): { types?: string[]; subtypes?: string[]; colors?: SpecifiedTokenSpec["colors"]; power?: Amount; toughness?: Amount } | null {
  return c.attempt((c) => {
    const out: { types: string[]; subtypes: string[]; colors: SpecifiedTokenSpec["colors"]; power?: Amount; toughness?: Amount } = {
      types: [], subtypes: [], colors: [],
    };
    c.attempt((c) => {
      const p = c.number();
      if (p === null || !c.punct("/")) return null;
      const t = c.number();
      if (t === null) return null;
      out.power = c.mark({ amount: "fixed", value: p }, c.pos - 3, c.pos - 2);
      out.toughness = c.mark({ amount: "fixed", value: t }, c.pos - 1);
      return true;
    });
    let consumed = !!out.power;
    for (;;) {
      const t = c.peek();
      if (!t || t.kind !== "word" || t.possessive) break;
      if (COLORS.has(t.value)) { c.pos++; out.colors.push(t.value as SpecifiedTokenSpec["colors"][number]); consumed = true; continue; }
      const singular = singularize(t.value);
      if (CARD_TYPES.has(singular)) { c.pos++; out.types.push(singular); consumed = true; continue; }
      if (c.words("time", "lord")) { out.subtypes.push("Time Lord"); consumed = true; continue; }
      const subtype = canonicalSubtypeName(t.raw);
      if (subtype) { c.pos++; out.subtypes.push(subtype); consumed = true; continue; }
      if (t.value === "and") {
        const next = c.tokens[c.pos + 1];
        if (next?.kind === "word" && (COLORS.has(next.value) || CARD_TYPES.has(singularize(next.value)) || canonicalSubtypeName(next.raw))) { c.pos++; continue; }
      }
      break;
    }
    // "with base power and toughness 4/4"
    c.attempt((c) => {
      if (!c.words("with", "base", "power", "and", "toughness")) return null;
      const p = c.number();
      if (p === null || !c.punct("/")) return null;
      const t = c.number();
      if (t === null) return null;
      out.power = c.mark({ amount: "fixed", value: p }, c.pos - 3, c.pos - 2);
      out.toughness = c.mark({ amount: "fixed", value: t }, c.pos - 1);
      return true;
    });
    if (!consumed) return null;
    // Unmentioned characteristics remain unchanged (CR 205.1, 105.3).
    // Absence of a color change is distinct from explicitly becoming colorless.
    return {
      ...(out.types.length ? { types: out.types } : {}),
      ...(out.subtypes.length ? { subtypes: out.subtypes } : {}),
      ...(out.colors.length ? { colors: out.colors } : {}),
      ...(out.power ? { power: out.power } : {}),
      ...(out.toughness ? { toughness: out.toughness } : {}),
    };
  });
}

const parseReveal: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "reveal", "reveals");
  if (!who) return null;
  const hand = c.attempt(c => {
    const zone = parseZoneRef(c);
    return zone?.zone === "hand" && zone.owner ? zone : null;
  });
  if (hand) return [{ effect: "reveal", who, what: { ref: "all", filter: { cls: "card", zone: hand } } }];
  const what = parseCardExtraction(c);
  if (!what) return null;
  return [{ effect: "reveal", who, what }];
});

const parseLook: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "look", "looks");
  if (!who) return null;
  if (c.word("at") === null) return null;
  const top = c.attempt((c): Effect[] | null => {
    if (!c.words("the", "top")) return null;
    const stated = c.attempt(parseAmount);
    const noun = c.word("card", "cards");
    // A bare plural "cards" prints no count; that node stays unlocated.
    const topN = stated ?? (noun === "card" ? c.mark({ amount: "fixed", value: 1 }, c.pos - 1)
      : { amount: "fixed" as const, value: 1 });
    if (c.word("of") === null) return null;
    const of = parseZoneRef(c);
    if (!of) return null;
    return [{ effect: "look-at", who, what: { top: topN, of } }];
  });
  if (top) return top;
  const what = parseObjectRef(c);
  if (!what) return null;
  return [{ effect: "look-at", who, what }];
});

const parseStackCopyStep: StepParser = transactionalStep((c, ctx) => {
  const effect = parseStackCopy(c, ctx.lastPlayer, ctx.stackCopyInput);
  if (!effect) return null;
  ctx.lastPlayer = effect.who;
  return [effect];
});

const parseChooseNewTargetsStep: StepParser = transactionalStep((c, ctx) => {
  const effect = parseChooseNewTargets(c, ctx.lastPlayer);
  if (!effect) return null;
  ctx.lastPlayer = effect.who;
  return [effect];
});

const parseRemoveCounters: StepParser = transactionalStep((c) => {
  if (c.word("remove", "removes") === null) return null;
  const counted = parseRemoveCountedCounters(c, c.pos - 1, parseCondition, parseObjectRef);
  if (counted) return [counted];
  const count: Amount | "all" | null = c.word("all") !== null ? "all" : parseAmount(c);
  if (!count) return null;
  const counter = parseCounterSpec(c);
  if (!counter) return null;
  if (c.word("counter", "counters") === null) return null;
  if (c.word("from") === null) return null;
  const from = parseDisjointCounterRecipients(c) ?? parseObjectRef(c);
  if (!from) return null;
  return [{ effect: "remove-counters", counter, count, from }];
});

const parseRegenerate: StepParser = transactionalStep((c) => {
  if (c.word("regenerate", "regenerates") === null) return null;
  const what = parseObjectRef(c);
  if (!what) return null;
  return [{ effect: "regenerate", what }];
});

const parseFight: StepParser = transactionalStep((c) => {
  const a = parseObjectRef(c);
  if (!a) return null;
  if (c.word("fight", "fights") === null) return null;
  // CR 701.14a: a plural reference to two identified creatures.
  if (c.words("each", "other"))
    return (a.ref === "that" || a.ref === "choice-result") && isPluralObjectRef(a) ? [{ effect: "fight-each-other", what: a }] : null;
  const b = parseObjectRef(c);
  if (!b) return null;
  return [{ effect: "fight", a, b }];
});

const parseCant: StepParser = transactionalStep((c) => {
  const indefinite = c.isWord("a", "an");
  let what = parseObjectRef(c);
  if (!what) return null;
  // "Creature spells you cast this turn can't be countered": every spell on
  // the stack was cast this turn (CR 500.2), so the period is the duration.
  const thisTurn = what.ref === "each" && what.filter.cls === "spell" && what.filter.cast !== undefined
    && c.attempt(c => c.words("this", "turn") ? true : null) === true;
  if (c.word("can't") === null) return null;
  const action = parseCantAction(c);
  if (!action) return null;
  if (thisTurn) return action === "be-countered" ? [{ effect: "cant", what, action, duration: { duration: "this-turn" } }] : null;
  // A generic restriction applies to every matching object (e.g. each
  // creature damaged this way after redirection), not one resolution choice.
  // Explicit targets and definite event references retain their cardinality.
  if (indefinite && what.ref === "filter" && what.count.amount === "fixed" && what.count.value === 1)
    what = { ref: "each", filter: what.filter };
  return [{ effect: "cant", what, action }];
});

export function parseCantAction(c: Cursor): CantAction | null {
  return c.attempt((c): CantAction | null => {
    if (c.attempt((c) => (c.words("attack", "or", "block") ? true : null))) return "attack-or-block";
    if (c.word("attack") !== null) return "attack";
    if (c.word("block") !== null) return "block";
    if (c.attempt((c) => (c.words("be", "blocked") ? true : null))) return "be-blocked";
    if (c.attempt((c) => (c.words("be", "countered") ? true : null))) return "be-countered";
    if (c.words("be", "copied")) return "be-copied";
    if (c.words("be", "regenerated")) return "be-regenerated";
    if (c.words("be", "sacrificed")) return "be-sacrificed";
    const untargetable = parseUntargetable(c);
    if (untargetable) return untargetable;
    if (c.words("be", "enchanted")) return "be-enchanted";
    if (c.words("be", "equipped")) return "be-equipped";
    if (c.word("untap") !== null) return "untap";
    // "can't become untapped": the same prohibition on its untapping by any
    // means (CR 701.26b), not only during an untap step (502.3).
    if (c.words("become", "untapped")) return "untap";
    if (c.words("phase", "in")) return "phase-in";
    if (c.words("phase", "out")) return "phase-out";
    if (c.word("transform") !== null) return "transform";
    if (c.words("be", "turned", "face", "up")) return "be-turned-face-up";
    if (c.words("become", "suspected")) return "become-suspected";
    return c.fail("can't-action");
  });
}

const parseModal: StepParser = transactionalStep((c, ctx) => {
  const modal = parseModalEffect(c, ctx.modalOptions, body => parseSentences(body, { modalOptions: [] }), tokens => lineParser?.(tokens, []) ?? null);
  return modal ? [modal] : null;
});

const parseGameOutcome: StepParser = transactionalStep((c, ctx) => {
  const wins = c.attempt(c => {
    const who = parseActor(c, ctx, "win", "wins");
    return who && c.words("the", "game") ? who : null;
  });
  if (wins) return [{ effect: "win-game", who: wins }];
  const who = parseActor(c, ctx, "lose", "loses");
  return who && c.words("the", "game") ? [{ effect: "lose-game", who }] : null;
});

const parseRoll: StepParser = transactionalStep((c, ctx) => {
  const effect = parseDiceRoll(c, { parseAmount, parseCount, parsePlayerRef }, { previousActor: ctx.lastPlayer, allowRollAgain: ctx.allowRollAgain });
  if (!effect) return null;
  if ("who" in effect) ctx.lastPlayer = effect.who;
  return [effect];
});

registerRiderSentenceParser(c => parseSentences(c, { modalOptions: [] }));
registerRiderGrantParser(c => parseGainedAbilities(c, { allowFreshProtectionChoices: false }));

// Order matters: subject-first parsers that begin with parseObjectRef go
// after verb-first parsers that could be mistaken for filters.
const STEP_PARSERS: StepParser[] = [
  transactionalStep((c, ctx, options) => parseRandomSelection(c, sub => parseStep(sub, ctx, options))),
  transactionalStep((c, ctx) => parseTemporal(c, {
    actor: (c, imperative, conjugated) => parseActor(c, ctx, imperative, conjugated), amount: parseAmount,
  })),
  transactionalStep(c => {
    const effect = parsePerObjectCounterKind(c) ?? parseLinkedOwnersBottomPlacement(c)
      ?? parseForEach(c, body => parseSentences(body, { modalOptions: [] }));
    return effect ? [effect] : null;
  }),
  transactionalStep(c => parseVillainousChoice(c, parsePlayerRef, option => parseSteps(option, { modalOptions: [] }))),
  transactionalStep(c => parseChooseFriendOrFoe(c)),
  transactionalStep((c, ctx) => parseDelayedPrefix(c, ctx, parseSentences)),
  transactionalStep((c, _ctx, options) => parsePlayInstruction(c, options)),
  transactionalStep((c, _ctx, options) => parseLookPermissionEffect(c, options)),
  transactionalStep((c, _ctx, options) => parseLoyaltyLimitEffect(c, options)),
  transactionalStep(c => parseTargetingEffect(c)),
  transactionalStep((c, ctx) => parseUntapSuppressionEffect(c, ctx.lastSubject)),
  transactionalStep((c, ctx) => parseProhibitionEffect(c, ctx.lastSubject)),
  transactionalStep((c, _ctx, options) => parsePlayerRuleEffect(c, options?.leadingDuration)),
  transactionalStep((c, _ctx, options) => parseLegendRuleEffect(c, options?.leadingDuration)),
  transactionalStep((c, ctx) => parseStatusAction(c, { actor: (c, imperative, conjugated) => parseActor(c, ctx, imperative, conjugated) })),
  transactionalStep((c, ctx) => parseStickerAction(c, {
    actor: (c, imperative, conjugated) => parseActor(c, ctx, imperative, conjugated), objectRef: parseObjectRef,
  })),
  transactionalStep((c, _ctx, options) => parseCostModificationEffect(c, options?.leadingDuration)),
  transactionalStep(c => parseNextSpellModification(c, c => parseGainedAbilities(c, { allowFreshProtectionChoices: false }))),
  transactionalStep((c, ctx) => {
    const effects = parseObjectActions(c, ctx.lastSubject, ctx.lastPlayer);
    const effect = effects?.[0];
    if (effect && "what" in effect && typeof effect.what === "object" && "ref" in effect.what) ctx.lastSubject = effect.what;
    if (effect && "who" in effect && effect.who) ctx.lastPlayer = effect.who;
    return effects;
  }),
  transactionalStep((c, ctx, options) => {
    const effects = parseCombatEffect(c, ctx.lastSubject, options?.leadingDuration !== undefined);
    const first = effects?.[0];
    if (first?.effect === "combat-rule") ctx.lastSubject = first.what;
    return effects;
  }),
  transactionalStep((c, ctx) => parseMiscEffect(c, {
    actor: (c, imperative, conjugated) => parseActor(c, ctx, imperative, conjugated),
  })),
  transactionalStep(c => parseRepeatProcess(c)),
  transactionalStep((c, ctx) => parsePlayerControl(c, {
    actor: (c, imperative, conjugated) => parseActor(c, ctx, imperative, conjugated),
  })),
  parseModal,
  parseGameOutcome,
  parseRoll,
  transactionalStep(c => {
    const effect = parseSetLifeTotal(c, { parsePossessivePlayer, parseAmount });
    return effect ? [effect] : null;
  }),
  transactionalStep((c, ctx) => parseQuantityOp(c, { actor: (c, imperative, conjugated) => parseActor(c, ctx, imperative, conjugated) })),
  transactionalStep((c, ctx) => parsePileStep(c, {
    actor: (c, imperative, conjugated) => parseActor(c, ctx, imperative, conjugated), parseObjectRef,
  })),
  parseChoose,
  transactionalStep((c, ctx) => parseLibraryScan(c, {
    actor: (c, imperative, conjugated) => parseActor(c, ctx, imperative, conjugated),
    count: parseCount, filter: parseFilter, player: parsePlayerRef, zone: parseZoneRef,
  })),
  parseGet,
  parseDraw,
  parseDestroy,
  parseExile,
  parseCounterSpell,
  parseReturn,
  parseCreateToken,
  parseTapUntap,
  parseSacrifice,
  parseDiscard,
  parseMill,
  transactionalStep(parseKeywordActionStep),
  parseScrySurveil,
  parseKeywordAction,
  parsePay,
  transactionalStep((c, ctx) => {
    // After "[player] may", an imperative "put" would be that player's.
    const effect = parseInheritedCounters(c, { parseObjectRef, parsePlayerRef }, ctx.impliedActor);
    return effect ? [effect] : null;
  }),
  parsePut,
  parseRemoveCounters,
  parseAddMana,
  parseSearch,
  parseShuffle,
  parseTopOfShuffledLibrary,
  parseLifeGainLoss,
  parseGainControl,
  parseReveal,
  parseLook,
  parseStackCopyStep,
  transactionalStep((c, ctx) => {
    const effect = parseCardCopy(c, { actor: (c, imperative, conjugated) => parseActor(c, ctx, imperative, conjugated) });
    return effect ? [effect] : null;
  }),
  parseChooseNewTargetsStep,
  transactionalStep(c => { const effect = parseChangeTargets(c); return effect ? [effect] : null; }),
  transactionalStep(c => { const effect = parseChangeText(c); return effect ? [effect] : null; }),
  parseRegenerate,
  transactionalStep(c => parsePrevention(c)),
  parseDamage,
  parseSubjectList,
  parsePlayerGainAbilities,
  parsePumpOrGain,
  transactionalStep((c, ctx) => {
    const effect = parseAbilityProhibitionEffect(c, ctx.lastSubject);
    if (!effect) return null;
    ctx.lastSubject = effect.what;
    return [effect];
  }),
  parseBecome,
  parseFight,
  parseCant,
];
