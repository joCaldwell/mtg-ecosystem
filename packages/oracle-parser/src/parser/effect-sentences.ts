// Instructions joined within a sentence, their riders and durations. printed-sentence.ts reads the sentence.

import type { Duration, Effect, PlayerRef } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { parseDelayedSuffix } from "./delayed.ts";
import { carryClonedGrants, carryPrintedOrigin } from "../printed/capture.ts";
import { quantityOpAcceptsDuration } from "./quantity-ops.ts";
import { parseClashOutcomeCondition } from "./keyword-actions.ts";
import { parseBeheldCondition } from "./behold.ts";
import { parseVoteResultCondition, parseVoteRiderChoice } from "./votes.ts";
import { parseOtherPlayerMay, performedBy } from "./player-actors.ts";
import { parseAnyOnePlayerMay } from "./any-player.ts";
import { parseOtherPlayerCausative } from "./causatives.ts";
import { looksBackAtCombat } from "./happened.ts";
import { parseUnit } from "./units.ts";
import { addByUnit, scaleByUnit } from "./unit-scaling.ts";
import { foldUnpreventableClause } from "./damage-riders.ts";
import { parseElidedCounterRemoval } from "./counter-alternatives.ts";
import { parseCondition, parseDuration, parseCounted, parseObjectRef, parsePlayerRef, isPluralPlayerRef } from "./refs.ts";
import { type EffectContext } from "./effect-core.ts";
import { containsEffect, foldRegenerationRider, parseStep } from "./effects.ts";

/** Any player group, or an object reference that may denote several objects
 * (a fixed count of exactly one, such as "the top card of your library", is
 * not a group). */
export function hasGroupReference(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(hasGroupReference);
  const node = value as Record<string, unknown>;
  if (typeof node.player === "string" && isPluralPlayerRef(node as PlayerRef)) return true;
  if (node.ref === "each" || node.ref === "all" || node.ref === "them" || node.ref === "rest" ||
    (node.ref !== undefined && (node.plural === true || node.number === "plural")) ||
    (node.ref !== undefined && node.count !== undefined && JSON.stringify(node.count) !== '{"amount":"fixed","value":1}')) return true;
  return Object.values(node).some(hasGroupReference);
}

export function parseConditionClause(c: Cursor) {
  return parseClashOutcomeCondition(c) ?? parseVoteResultCondition(c) ?? parseBeheldCondition(c) ?? parseCondition(c, { outcomes: true });
}

const ELIDED_MODIFIER_VERBS = ["gain", "gains", "get", "gets", "has", "have", "lose", "loses", "become", "becomes"];
/** A lasting change that can share its subject or duration with the changes
 * it is joined to (CR 611.2a). */
export const isCoordinatedModifier = (effect: Effect): boolean => ["pump", "gain-abilities", "player-gain-abilities", "lose-abilities",
  "set-pt", "become", "modify-characteristics", "combat-rule", "cant", "untap-step-suppression"].includes(effect.effect);

/** How an instruction is joined to the one before it, from the token `at`:
 * by "then", by "and", or as an item of a comma list; `shared` when it goes
 * on with the lasting changes of the same subject. */
export interface Joint { at: number; joint: "then" | "and" | "list"; shared: boolean }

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

/** `joints` receives how each instruction is joined to the one before. */
export function parseSteps(c: Cursor, ctx: EffectContext, leadingDuration?: Duration, joints: Joint[] = []): Effect[] | null {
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
      if (bareAnd && !optional && parsed.every(isCoordinatedModifier)) sharedModifiers = true;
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
            if (!isCoordinatedModifier(previous)) break;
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
      const between = c.tokens.slice(from, prefix).flatMap(token => token.kind === "word" ? [token.value] : []);
      const joint = between.includes("then") ? "then" : between.includes("and") ? "and" : "list";
      joints.push(...parsed.map(() => ({ at: from, joint, shared: sharedModifiers } as const)));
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
      joints.splice(group.start + 1, group.end - group.start - 1);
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

/** A per-vote repeat scales an amount where one event can carry it (the
 * "for each" convention above) and otherwise repeats the instruction. */
export function applyVoteRider(effects: Effect[], choice: string): void {
  if (!scaleByUnit(effects, { amount: "vote-count", choice })) effects.forEach(effect => { effect.forEachVote = { choice }; });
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
    if (!scaled && !e.forEach && !e.forEachVote) {
      const unit = c.attempt(c => {
        const unit = c.words("for", "each") ? parseUnit(c) : null;
        return unit && scaleByUnit(effects, unit) ? unit : null;
      });
      if (unit) {
        scaled = true;
        fold();
        continue;
      }
    }
    if (!scaled && !e.forEach && !e.forEachVote && effects.length === 1 && c.attempt(c => addByUnit(c, e))) {
      scaled = true;
      fold();
      continue;
    }
    if (!scaled && !e.forEach && e.effect !== "choice" && e.effect !== "put-counters-of") {
      const forEach = c.attempt((c) => {
        if (!c.words("for", "each")) return null;
        const filter = parseCounted(c);
        if (!filter || looksBackAtCombat(filter)) return null;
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
export function setDuration(effect: Effect, duration: Duration): boolean {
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
