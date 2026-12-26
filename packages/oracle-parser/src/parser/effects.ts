// Effect sentence parsing: the imperative text of spells, trigger bodies,
// and activated-ability bodies.
// Children: effect-core.ts (context/actor/object lists), effect-sentences.ts (sentences/steps/riders/durations),
// effect-actions.ts (draw/life/damage/tokens/choices/mana/dice), effect-zones.ts (zones/counters/library/reveal/look),
// effect-modifiers.ts (P/T, gained abilities, become, control, fight, cant).

import type { Amount, Condition, Effect, ObjectRef, PlayerRef, Sentence } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { parseDelayedPrefix } from "./delayed.ts";
import { parsePlayInstruction, parsePermissionSpellAbilities } from "./permissions.ts";
import { parseGrantRider, registerRiderGrantParser, registerRiderSentenceParser } from "./permission-riders.ts";
import { parseLoyaltyLimitEffect } from "./activation-rules.ts";
import { parseTargetingEffect } from "./targeting-rules.ts";
import { parseLookPermissionEffect } from "./persistent-rules.ts";
import { parseUntapSuppressionEffect } from "./untap.ts";
import { parseRepeatedHandExile } from "./linked-exile.ts";
import { parseManaRetention, parseManaSpendingRules } from "./mana.ts";
import { parsePrevention } from "./prevention.ts";
import { parseCombatEffect } from "./combat.ts";
import { parseTokenStatsSentence } from "./token-spec.ts";
import { parseObjectActions } from "./object-actions.ts";
import { foldFaceDownCharacteristics, followsFaceInstruction, matchesDestroyedThisWay, parseStatusAction } from "./status-actions.ts";
import { parseStickerAction } from "./stickers.ts";
import { parseOfferedDamageFallback } from "./unless-damage.ts";
import { parseSelfReplacement, sentenceEnd, withSelfReplacement } from "./self-replacement.ts";
import { replaceSearchQuantity } from "./paragraph-replacement.ts";
import { foldCounterDestination } from "./counter-destination.ts";
import { parseModalEffect } from "./modal.ts";
import { SentenceRecorder, recordWhole } from "./sentence-spans.ts";
import { parseProhibitionEffect } from "./prohibitions.ts";
import { parsePlayerRuleEffect } from "./player-rules.ts";
import { parseLegendRuleEffect } from "./legend-rule.ts";
import { parseEndEffectAction } from "./effect-endings.ts";
import { parseCostModificationEffect } from "./cost-modifiers.ts";
import { foldCopyRetarget, parseOpponentCopyBonus } from "./stack-copy.ts";
import { castCopiesAreCreated, parseCardCopy, parseEachCardCopyCast } from "./card-copy.ts";
import { foldCounterTotalLimit } from "./counter-limits.ts";
import { foldCoinFlipOutcome, parseQuantityOp, parseRandomSelection } from "./quantity-ops.ts";
import { clashOutcomeHasClash, parseKeywordActionStep } from "./keyword-actions.ts";
import { voteReferencesResolved } from "./votes.ts";
import { parsePileStep, pileReferencesResolved } from "./piles.ts";
import { parseLibraryScan } from "./library-scan.ts";
import { parseLibraryTopMana } from "./library-top-mana.ts";
import { foldMillRepetition, parseExileAndSearchPlacement, parseRestSacrifice, parseDistinctFights, parsePerObjectCounterKind, parseLinkedOwnersBottomPlacement, parseGroupedSearchPlacement, parseGroupedRevealPlacements } from "./compound-results.ts";
import { forEachContinuationsScoped, parseForEach, parseGoadedCombatTrigger } from "./for-each.ts";
import { parseTemporal, parseUpkeepInsertion } from "./temporal.ts";
import { foldRetainedTypeSentence } from "./resolving-characteristics.ts";
import { performedBy } from "./player-actors.ts";
import { anyOneOfAnswered } from "./any-player.ts";
import { parseVillainousChoice } from "./villainous-choice.ts";
import { labelsChosenFirst, parseChooseFriendOrFoe } from "./friend-or-foe.ts";
import { parseDoesTheSame } from "./same-instruction.ts";
import { parseExistingCounterKind } from "./counter-choices.ts";
import { parseInheritedCounters } from "./counter-inheritance.ts";
import { foldExtremumTieRule } from "./extremum-ties.ts";
import { parseRepeatProcess } from "./repeat-process.ts";
import { parsePlayerControl } from "./player-control.ts";
import { parseMiscEffect } from "./misc-effects.ts";
import { parseSetLifeTotal } from "./life-totals.ts";
import { parseChangeTargets, parseRandomReselectionOfSingleTarget, parseRandomReselectionOfSpellAndCopy, parseEnteredPermanentExchange, parsePairedPlayerAttackRule } from "./target-changes.ts";
import { parseChangeText } from "./text-changes.ts";
import { parseNextSpellModification } from "./next-spell.ts";
import { foldUnpreventableSentence } from "./damage-riders.ts";
import { foldExcessDamageSentence } from "./excess-damage.ts";
import { foldEntrySentence } from "./entry-sentences.ts";
import { carriesFreshChoice, parseCopyPairFollowup } from "./subject-lists.ts";
import { parseWithSentenceRounding, resolveDeferredRounding, roundingFollowsSentence, withDeferredRounding } from "./half-amounts.ts";
import { attachKeywordCostDefinition, grantsSuspendAfterCounterFilter, parseAbilityProhibitionEffect, parseKeywordCostDefinition } from "./ability-grants.ts";
import { parseAmount, parseCount, parseFilter, parseObjectRef, parsePlayerRef, parsePossessiveObject, parseZoneRef, isPluralPlayerRef, parsePossessivePlayer } from "./refs.ts";
import { type EffectContext, type StepOptions, type StepParser, lineParser, parseActor, transactionalStep } from "./effect-core.ts";
import { parseBecome, parseCant, parseFight, parseGainControl, parseGainedAbilities, parsePlayerGainAbilities, parsePtModifier, parsePumpOrGain, parseRegenerate, parseSubjectList } from "./effect-modifiers.ts";
import { parseCounterSpell, parseDestroy, parseDiscard, parseExile, parseLook, parseMill, parsePut, parseRemoveCounters, parseReturn, parseReveal, parseSacrifice, parseSearch, parseShuffle, parseTapUntap, parseTopOfShuffledLibrary } from "./effect-zones.ts";
import { parseAddMana, parseChoose, parseChooseNewTargetsStep, parseCreateToken, parseDamage, parseDraw, parseGameOutcome, parseGet, parseKeywordAction, parseLifeGainLoss, parsePay, parseRoll, parseScrySurveil, parseStackCopyStep } from "./effect-actions.ts";
import { parseSteps } from "./effect-sentences.ts";
import { type PrintedPart, parsePrinted } from "./printed-sentence.ts";

export { type EffectContext, registerLineParser } from "./effect-core.ts";
export { parseAbilityRemoval, parseBasePt, parseCantAction, parseGainedAbilities, parsePtModifier } from "./effect-modifiers.ts";

export function containsEffect(value: unknown, kind: Effect["effect"]): boolean {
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

/** "Count the number of permanents you control. Your life total becomes that
 * number.": the second sentence's one number is what the first counts. */
function parseCountedNumber(c: Cursor, ctx: EffectContext): Sentence[] | null {
  if (!c.isWord("count")) return null;
  return c.attempt(c => {
    const start = c.pos;
    c.next();
    const amount = parseAmount(c);
    if (amount?.amount !== "count" || !c.punct(".")) return null;
    const rest = parseSentences(c, ctx);
    const step = rest?.length === 1 && rest[0].steps.length === 1 && !rest[0].condition ? rest[0].steps[0] : undefined;
    if (!step || !("amount" in step) || (step.amount as Amount | undefined)?.amount !== "that-number") return null;
    (step as { amount: Amount }).amount = amount;
    c.fold(step, start);
    return rest;
  });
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
    const counted = parseCountedNumber(c, ctx);
    if (counted) return counted;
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
        // "Search your library for two basic land cards instead of one."
        const end = sentenceEnd(c);
        const quantity = end < 0 ? null : replaceSearchQuantity(lastSentence, c.tokens.slice(c.pos, end), body => parseSentences(body, { modalOptions: ctx.modalOptions }));
        if (quantity) {
          c.pos = Math.min(end + 1, c.tokens.length);
          c.fold(quantity.steps[0], recorder.lastStart());
          sentences[sentences.length - 1] = quantity;
          continue;
        }
        if (foldCounterDestination(c, lastSentence)) continue;
        if (sentences.length === 1 && foldMillRepetition(c, lastSentence)) continue;
        const continuation = parseExileAndSearchPlacement(c, lastSentence, parseShuffle)
          ?? parseGroupedSearchPlacement(c, lastSentence, sentences.at(-2)) ?? parseGroupedRevealPlacements(c, lastSentence)
          ?? parseDistinctFights(c, lastSentence) ?? parseRestSacrifice(c, lastSentence) ?? parseRandomReselectionOfSpellAndCopy(c, lastSentence)
          ?? (sentences.length === 1 ? parsePairedPlayerAttackRule(c, lastSentence) : null);
        if (continuation) { sentences.push(continuation); continue; }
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
      if (sentences.length > 0 && (c.attempt((c) => (c.word("otherwise") !== null ? true : null)) || parseNegatedTest(c))) {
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
        const otherwise = otherwiseBranch(previous, steps);
        if (!otherwise) return c.fail("unambiguous otherwise condition or action outcome");
        previous.otherwise = otherwise;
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
      const offered = parseOfferedDamageFallback(c, c => {
        const parts = parsePrinted(c, ctx);
        return parts?.length === 1 ? parts[0].sentence : null;
      });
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
      const followup = (): PrintedPart[] | null => {
        const sentence = previousSentence && sentences.length === 1 ? parseCopyPairFollowup(c, previousSentence, { parseObjectRef, parsePtModifier }) : null;
        return sentence && [{ sentence, start: from }];
      };
      const parts = (roundingFollowsSentence(c) ? parseWithSentenceRounding(c, () => parsePrinted(c, ctx)) : parsePrinted(c, ctx)) ?? followup();
      if (!parts) break; // leave the cursor at the failed sentence; caller decides
      // Each part must have what it refers to before it, parts of its own
      // sentence included.
      for (const [i, { sentence }] of parts.entries()) {
        const earlier = [...sentences, ...parts.slice(0, i).map(part => part.sentence)];
        if (!clashOutcomeHasClash(earlier, sentence, containsEffect)) return c.fail("clash before its result is tested");
        if (!voteReferencesResolved(earlier, sentence)) return c.fail("vote offering the choice that its result names");
        if (!pileReferencesResolved(earlier, sentence)) return c.fail("separation into piles (and a pile choice) before a pile is used");
      }
      if (parts.length > 1) {
        if (tokenDefinition) return c.fail("complete copiable token definition");
        recorder.began(parts.map(part => part.start));
        sentences.push(...parts.map(part => part.sentence));
        continue;
      }
      const s = parts[0].sentence;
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
        // "Creatures destroyed this way" names its instruction: the one
        // destruction of that sentence, whatever is done after it.
        const destroys = regeneration.what.ref === "related" ? previousSentence?.steps.filter(step => step.effect === "destroy") : undefined;
        const destroyed = destroys?.length === 1 ? destroys[0] : previous;
        if (!regeneration.duration) {
          if (previousSentence?.otherwise || s.steps.length !== 1 || s.condition || s.otherwise || s.bindings ||
              regeneration.optional || regeneration.forEach || !foldRegenerationRider(c, destroyed, regeneration.what, from))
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
    return { condition: "happened", of: { act: "cast", what: { match: "object", what: { ref: "this", noun: "spell" } }, from: { zone: "graveyard", owner: "any" }, during: "own-cast" } } as const;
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

/** "Draw a card if that creature has a counter on it. If it doesn't, …": the
 * bare auxiliary denies the test the sentence before printed last, so this is
 * its other branch (CR 608.2c). A player who doesn't pay or act is asked about
 * an action instead. */
function parseNegatedTest(c: Cursor): boolean {
  const DENIED: Record<string, string> = { has: "doesn't", is: "isn't", "it's": "isn't", was: "wasn't" };
  return c.attempt(c => {
    const words = c.tokens.slice(0, c.pos).map(token => token.kind === "word" && !token.possessive ? token.value : token.kind === "punct" && token.value === "." ? "." : "");
    const test = words.lastIndexOf("if"), stop = words.lastIndexOf(".", words.length - 2);
    if (test <= stop || !c.words("if", "it")) return null;
    const verb = words.slice(test + 1).find(word => word in DENIED);
    return verb && c.word(DENIED[verb]) !== null && c.isPunct(",") ? true : null;
  }) === true;
}

/** Oracle's optional battlefield placement followed by another placement
 * tests whether the first action actually happened, not merely its condition.
 * Matter Reshaper explicitly covers failure for ANY reason; Aid from the
 * Cowl and Treasure Chest also cover declining an eligible placement.
 * https://magic.wizards.com/en/news/feature/oath-gatewatch-release-notes-2016-01-13
 * https://magic.wizards.com/en/news/feature/aether-revolt-release-notes-2017-01-06
 * https://magic.wizards.com/en/news/feature/adventures-forgotten-realms-release-notes-2021-07-09
 * No rule or ruling says so for a card offered another place, so that fails.
 * After anything else "otherwise" means only that the test failed. */
function otherwiseBranch(previous: Sentence, steps: Effect[]): NonNullable<Sentence["otherwise"]> | null {
  const cardAnaphor = (ref: ObjectRef) => ref.ref === "it" ||
    (ref.ref === "that" && !ref.plural && ref.filter.cls === "card" && Object.keys(ref.filter).length === 1);
  const moves = (step: Effect) => (step.effect === "optional-group" ? step.steps : [step])
    .flatMap(step => step.effect === "move-zone" && cardAnaphor(step.what) ? [step] : []);
  const offered = previous.steps.filter(step => step.optional || step.effect === "optional-group").flatMap(moves);
  if (previous.conditionKind === "if" && offered.length > 0 && steps.some(step => moves(step).length > 0)) {
    const [move] = offered;
    if (previous.steps.length !== 1 || steps.length !== 1 || !move.optional || move.forEach || move.to.zone !== "battlefield" ||
        moves(steps[0])[0].forEach) return null;
    return { on: "action-not-performed", steps };
  }
  return { on: previous.conditionKind === "unless" ? "condition-true" : "condition-false", steps };
}

/** CR 608.2c explicitly names this look-ahead interpretation. The ban applies
 * to the destruction event itself; it is not a later continuous effect.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function foldRegenerationRider(c: Cursor, previous: Effect | undefined, what: ObjectRef, clause: number | Effect): boolean {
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

// ---------------------------------------------------------------------------
// Individual effects
// ---------------------------------------------------------------------------

export function parseStep(c: Cursor, ctx: EffectContext, options?: StepOptions): Effect[] | null {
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

const parseModal: StepParser = transactionalStep((c, ctx) => {
  const modal = parseModalEffect(c, ctx.modalOptions, body => parseSentences(body, { modalOptions: [] }), tokens => lineParser?.(tokens, []) ?? null);
  return modal ? [modal] : null;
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
    const effect = parsePerObjectCounterKind(c) ?? parseExistingCounterKind(c, parseObjectRef) ?? parseLinkedOwnersBottomPlacement(c)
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
