// One printed sentence: its leading scopes, its instructions, and which of
// them each test governs (CR 608.2c). "A, then B if X" and "A if X and B if Y"
// are several sentences of the result, each with its own test.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

import type { Condition, Duration, Effect, Sentence } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { parsePreventionSentence } from "./prevention.ts";
import { parseRedirectionSentence } from "./damage-redirection.ts";
import { parseCoordinatedReplacement, parseReplacementSentence } from "./replacement.ts";
import { parseResolutionReplacement } from "./resolution-replacement.ts";
import { parseUnlessPayment } from "./payment-choices.ts";
import { parseUnlessDamage } from "./unless-damage.ts";
import { parseVoteRiderChoice } from "./votes.ts";
import { parseExileReturnReplacement, parsePermanentRepresentatives } from "./compound-results.ts";
import { parseUnit } from "./units.ts";
import { scaleByUnit } from "./unit-scaling.ts";
import { defineChosenDifference, withConditionDifference } from "./condition-differences.ts";
import { parseAmount, parseCondition, parseDuration, parsePlayerRef, isPluralPlayerRef } from "./refs.ts";
import { type EffectContext, parseAnnouncementTime } from "./effect-core.ts";
import { parseCounterGroup } from "./effect-zones.ts";
import { parseFurtherHit } from "./effect-actions.ts";
import { foldRegenerationRider, parseSentences } from "./effects.ts";
import { type Joint, applyVoteRider, hasGroupReference, isCoordinatedModifier, parseConditionClause, parseSteps, setDuration } from "./effect-sentences.ts";

/** A sentence of the result and the token where its words begin. */
export interface PrintedPart { sentence: Sentence; start: number }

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

export function parsePrinted(c: Cursor, ctx: EffectContext): PrintedPart[] | null {
  const previousSubject = ctx.lastSubject;
  const previousPlayer = ctx.lastPlayer;
  const result = c.attempt((c): PrintedPart[] | null => {
    const start = c.pos;
    // Elided subjects are local to a coordinated instruction, not a later
    // sentence that happens to have a compatible verb.
    ctx.lastSubject = undefined;
    ctx.lastPlayer = undefined;
    if (c.word("then") !== null) c.punct(",");
    const sentence: Sentence = { steps: [] };

    // Leading duration: "Until end of turn, target creature gains flying."
    let durationStart = c.pos;
    const readDuration = () => c.attempt(c => {
      const duration = parseDuration(c);
      return duration && c.punct(",") ? duration : null;
    });
    let leadingDuration = readDuration();
    let durationEnd = c.pos;
    const prevention = parsePreventionSentence(c, ctx, parseSentences, { leadingDuration: leadingDuration ?? undefined });
    if (prevention) return [{ sentence: prevention, start }];
    const redirection = parseRedirectionSentence(c, { leadingDuration: leadingDuration ?? undefined });
    if (redirection) return [{ sentence: redirection, start }];
    const representatives = !leadingDuration ? parsePermanentRepresentatives(c) : null;
    if (representatives) return [{ sentence: representatives, start }];
    const replacement = !leadingDuration ? parseExileReturnReplacement(c, parseSentences) : null;
    const resolvingReplacement = replacement ?? parseReplacementSentence(c, ctx, parseSentences, { leadingDuration: leadingDuration ?? undefined });
    if (resolvingReplacement) return [{ sentence: resolvingReplacement, start }];
    const resolving = leadingDuration ? null : parseResolutionReplacement(c, ctx, parseSentences);
    if (resolving) return [{ sentence: resolving, start }];

    if (c.attempt((c) => (c.word("if") !== null ? true : null))) {
      const condition = parseConditionClause(c);
      if (!condition) return null;
      if (!c.punct(",")) return null;
      sentence.condition = condition;
      sentence.conditionKind = "if";
      // "If you do, until end of turn, creatures you control …"
      if (!leadingDuration) {
        durationStart = c.pos;
        leadingDuration = readDuration();
        durationEnd = c.pos;
      }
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
    // "For each flip you won, create …", "For each spell you've cast this turn,
    // create …": a leading unit scales the instruction's quantity within one
    // event, as the trailing rider does (CR 608.2i). Players and distinct
    // values are iterated instead: the instruction may speak of each one.
    const leadingScale = leadingVote ? null : c.attempt(c => {
      const unit = c.words("for", "each") ? parseUnit(c) : null;
      return unit && ["event-quantity", "happened", "party-size"].includes(unit.amount) && c.punct(",") ? unit : null;
    });
    const stepsStart = c.pos;
    const joints: Joint[] = [];
    const steps = withConditionDifference(sentence.condition, () => parseSteps(c, ctx, leadingDuration ?? undefined, joints), true)
      ?? (leadingDuration || leadingVote || leadingScale ? null : parseStartingWith(c, () => withConditionDifference(sentence.condition, () => parseSteps(c, ctx), true)));
    if (!steps) return null;
    if (steps.length === 1 && !sentence.condition) defineChosenDifference(steps[0]);
    if (leadingScale) {
      if (leadingScale.amount === "happened" && (steps.length !== 1 || steps[0].effect !== "create-token")) return c.fail("one token creation scaled by the leading count");
      if (steps.some(step => step.forEach || step.forEachVote || step.optional) || !scaleByUnit(steps, leadingScale)) return c.fail("a quantity scaled by the leading unit");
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
      const later = c.attempt(c => (c.punct(",") && (c.word("then", "and") !== null || searched) ? parseSteps(c, ctx) : null));
      if (later) sentence.steps = [...sentence.steps, ...later];
    }

    const at = c.pos;
    const tail = c.word("unless", "if") as "unless" | "if" | null;
    const parts: PrintedPart[] = [{ sentence, start }];
    if (tail) {
      if (leadingUnless) return c.fail("one payment clause scope");
      // "For each 1 life you lost, sacrifice a permanent unless you discard a
      // card" offers the payment once for each.
      if (leadingScale && sentence.conditionKind !== "unless" && tail === "unless") return c.fail("one payment for each repeated instruction");
      if (sentence.conditionKind === "unless") return c.fail("one condition for a leading unless");
      c.pos = at;
      const test = parseTrailingTest(c, ctx, tail);
      if (!test) return null;
      const later: (PrintedPart & { then: boolean })[] = [];
      for (;;) {
        const part = c.attempt(c => parseTestedPart(c, ctx, (later.at(-1)?.sentence ?? sentence).steps.at(-1)!, leadingDuration ?? undefined));
        if (!part) break;
        later.push(part);
      }
      const plain = !sentence.condition && !leadingVote && !leadingScale && !sentence.bindings && sentence.steps === steps;
      const from = steps.length === 1 ? 0 : plain ? governedFrom(steps, joints, later.length > 0 && !later[0].then) : null;
      if (from === null || later.length && !plain) return c.fail("unambiguous conditional instruction scope");
      if (steps.length > 1 && hasGroupReference(steps) && namesAnother(test.condition)) return c.fail("a test that does not ask about each member of a group");
      // "... unless its controller pays {X}, where X is ...": the definition
      // follows the clause that uses it and still belongs to this instruction.
      const defined = sentence.bindings || later.length ? null : c.attempt(c =>
        c.punct(",") && c.words("where", "x", "is") ? parseAmount(c) : null);
      // After a split the definition could serve either half.
      if (defined && from) return c.fail("one instruction for a trailing X definition");
      if (sentence.condition) {
        sentence.condition = { condition: "all-of", conditions: [sentence.condition, tail === "unless" ? { condition: "not", of: test.condition } : test.condition] };
        sentence.conditionKind = "if";
      } else if (from) {
        sentence.steps = steps.slice(0, from);
        parts.push({ sentence: { ...test, steps: steps.slice(from) }, start: joints[from].at });
      } else Object.assign(sentence, test);
      if (defined) sentence.bindings = [{ variable: "x", value: defined }];
      parts.push(...later.map(({ sentence, start }) => ({ sentence, start })));
      if (parts.length > 1 && !durationsStated(parts)) return c.fail("a duration for each lasting change");
    }
    if (!c.punct(".") && !c.done()) return null;
    if (parts.length > 1) parts.forEach((part, i) => c.mark(part.sentence, part.start, parts[i + 1]?.start ?? c.pos));
    return parts;
  });
  if (result === null) { ctx.lastSubject = previousSubject; ctx.lastPlayer = previousPlayer; }
  return result;
}

type Test = Pick<Sentence, "conditionKind" | "conditionPosition"> & { condition: Condition };

/** The "if" or "unless" clause after an instruction. */
function parseTrailingTest(c: Cursor, ctx: EffectContext, kind: "if" | "unless"): Test | null {
  return c.attempt((c): Test | null => {
    if (c.word(kind) === null) return null;
    const condition = kind === "unless" ? parseUnlessPayment(c) ?? parseUnlessDamage(c) ?? parseCondition(c, { purpose: "unless" })
      : parseCondition(c, { outcomes: true, declaredAttackers: ctx.triggerScope === "declared-attackers" || undefined });
    return condition && { condition, conditionKind: kind, ...(kind === "if" ? { conditionPosition: "after" as const } : {}) };
  });
}

/** "… if X and B if Y": one more instruction of the sentence with a test of
 * its own (CR 608.2c). It may leave out the verb or the subject of `previous`. */
function parseTestedPart(c: Cursor, ctx: EffectContext, previous: Effect, leadingDuration?: Duration): PrintedPart & { then: boolean } | null {
  const start = c.pos;
  const comma = c.punct(",");
  const joint = c.word("then", "and");
  if (!comma && !joint) return null;
  if (joint === "and" && c.word("then") !== null) return null;
  const joints: Joint[] = [];
  const steps = parseElidedVerb(c, previous) ?? parseSteps(c, ctx, leadingDuration, joints);
  if (!steps || !c.isWord("if", "unless")) return null;
  const test = parseTrailingTest(c, ctx, c.isWord("if") ? "if" : "unless");
  if (!test || steps.length > 1 && governedFrom(steps, joints, false) !== 0) return null;
  if (hasGroupReference(steps) && namesAnother(test.condition)) return c.fail("a test that does not ask about each member of a group");
  if (leadingDuration) for (const step of steps) {
    if (!setDuration(step, c.alias(leadingDuration))) return c.fail("duration on a continuous effect or permission");
    c.hull(step);
  }
  return { sentence: { ...test, steps }, start, then: joint === "then" };
}

/** "… and a loyalty counter on it", "… and 3 damage to each creature with
 * flying": the verb, and a source, are those of the instruction before. */
function parseElidedVerb(c: Cursor, previous: Effect): Effect[] | null {
  if (previous.effect === "put-counters") return parseCounterGroup(c);
  const hit = previous.effect === "damage" ? parseFurtherHit(c, c.alias(previous.source)) : null;
  return hit && [hit];
}

/** The first of the instructions that a test after the last one governs
 * (CR 608.2c). "A, then B if X" tests X for B alone. Lasting changes joined
 * under one subject are one instruction, tested together. When every item of a
 * comma list has its own test (`listed`), the test is the last item's. Two
 * independent instructions joined by "and" leave the scope open: null. */
function governedFrom(steps: Effect[], joints: Joint[], listed: boolean): number | null {
  let first = steps.length - 1;
  if (listed) return joints[first].joint === "list" ? first : null;
  while (first > 0 && joints[first].joint !== "then" && joints[first].shared && isCoordinatedModifier(steps[first - 1])) first--;
  return first === 0 || joints[first].joint === "then" ? first : null;
}

/** Whether a test asks about anything but you and described groups: a
 * pronoun, another player, or a relation to one of them. */
function namesAnother(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(namesAnother);
  const node = value as Record<string, unknown>;
  if (typeof node.player === "string" && node.player !== "you" || typeof node.ref === "string" && !["filter", "this", "self"].includes(node.ref)) return true;
  if (["owner", "control", "controller"].some(key => typeof node[key] === "string" && node[key] !== "your" && node[key] !== "you")) return true;
  return Object.values(node).some(namesAnother);
}

/** No part leaves out a duration that another part prints (CR 611.2a). */
function durationsStated(parts: PrintedPart[]): boolean {
  const lasting = parts.flatMap(part => part.sentence.steps).filter(isCoordinatedModifier);
  return lasting.every(step => !!step.duration === !!lasting[0].duration);
}
