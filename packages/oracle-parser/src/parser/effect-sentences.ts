// Single-sentence parsing, conditional split guards, step coordination, riders, and durations.

import type { Amount, Condition, Duration, Effect, PlayerRef, Sentence } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { parseDelayedSuffix } from "./delayed.ts";
import { parsePreventionSentence } from "./prevention.ts";
import { parseRedirectionSentence } from "./damage-redirection.ts";
import { parseCoordinatedReplacement, parseReplacementSentence } from "./replacement.ts";
import { parseResolutionReplacement } from "./resolution-replacement.ts";
import { parseUnlessPayment } from "./payment-choices.ts";
import { parseUnlessDamage } from "./unless-damage.ts";
import { carryClonedGrants, carryPrintedOrigin } from "../printed/capture.ts";
import { quantityOpAcceptsDuration } from "./quantity-ops.ts";
import { parseClashOutcomeCondition } from "./keyword-actions.ts";
import { parseBeheldCondition } from "./behold.ts";
import { parseVoteResultCondition, parseVoteRiderChoice } from "./votes.ts";
import { parseExileReturnReplacement, parsePermanentRepresentatives } from "./compound-results.ts";
import { parseCommanderCastUnit, parseHistoryUnit } from "./history-amounts.ts";
import { parseOtherPlayerMay, performedBy } from "./player-actors.ts";
import { parseAnyOnePlayerMay } from "./any-player.ts";
import { parseManaSpentUnit } from "./mana-spent-units.ts";
import { parseOtherPlayerCausative } from "./causatives.ts";
import { hasCombatHistory, parseAggregateCount } from "./aggregates.ts";
import { parseUnitQuantity } from "./quantities.ts";
import { parseAttackedPlayerUnit, parseOpponentUnit } from "./player-counts.ts";
import { parseCounterUnit, scaleByUnit } from "./counter-quantities.ts";
import { parseKickCount } from "./history-units.ts";
import { foldUnpreventableClause } from "./damage-riders.ts";
import { parseElidedCounterRemoval } from "./counter-alternatives.ts";
import { defineChosenDifference, withConditionDifference } from "./condition-differences.ts";
import { parseAmount, parseCondition, parseCounterSpec, parseDuration, parsePooledEachFilter, parseObjectRef, parsePlayerRef, isPluralPlayerRef, parsePossessivePlayer } from "./refs.ts";
import { type EffectContext, parseAnnouncementTime } from "./effect-core.ts";
import { parseCounterGroup } from "./effect-zones.ts";
import { containsEffect, foldRegenerationRider, parseSentences, parseStep } from "./effects.ts";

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

export function parseSentence(c: Cursor, ctx: EffectContext): Sentence | null {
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
export const thenPrefixes = new WeakMap<Sentence, Sentence>();
/** A second conditional instruction sharing the sentence's elided verb. */
export const conditionalSuffixes = new WeakMap<Sentence, Sentence>();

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
export function singleEarlierChoice(sentences: Sentence[]): boolean {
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

export function parseSteps(c: Cursor, ctx: EffectContext, leadingDuration?: Duration): Effect[] | null {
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
