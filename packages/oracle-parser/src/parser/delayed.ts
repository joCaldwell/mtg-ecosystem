// Delayed and reflexive triggered abilities created by a resolving effect.
// CR 603.7a–c and 603.12: creating an ability does not execute its body now;
// a delayed ability normally triggers once, while a reflexive ability checks
// the associated action that happened earlier in the same resolution.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

import type { Duration, Effect, ObjectRef, PlayerRef, Sentence, Trigger } from "../ast.ts";
import { isCardCopyCast } from "./card-copy.ts";
import { Cursor } from "./cursor.ts";
import type { EffectContext } from "./effects.ts";
import { parseTrigger, parseTriggerLimit } from "./triggers.ts";
import { parseActivationRules } from "./restrictions.ts";
import { isPluralPlayerRef, parseAmount, parseComparison, parseCondition, parseCounterSpec, parseFilter, parseObjectRef, parsePlayerRef, parseZoneRef } from "./refs.ts";
import { parseReflexiveOutcome } from "./event-outcomes.ts";
import { parseTurnLinkedTrigger } from "./temporal.ts";
import { foldCopyRetarget, isCopyRetargetContinuation, parseChooseNewTargets, prepareStackCopyInput, type StackCopyInputProof } from "./stack-copy.ts";

type BodyParser = (c: Cursor, ctx: EffectContext) => Sentence[] | null;

/** Unquoted delayed bodies have no universal sentence delimiter. Recognize
 * only explicit dependencies between sentences rather than swallowing every
 * remaining instruction. Time to Feed is the counterexample: its final fight
 * happens immediately, not after the chosen creature dies (CR 603.7a).
 * These productions also cover Teach by Example, Spinal Embrace, The Last
 * Ronin, Consuming Rage, and Waltz of Rage, checked in the Oracle corpus. */
function hasSupportedContinuations(sentences: Sentence[], reflexive = false): boolean {
  for (let i = 1; i < sentences.length; i++) {
    const previous = sentences[i - 1];
    const next = sentences[i];
    // "cards <player> exiled this way" must name an exile the body made by
    // that player, whatever else would continue the body.
    if (!exileActorsMatch(sentences.slice(0, i), next)) return false;
    if (next.condition?.condition === "you-do" || next.condition?.condition === "you-dont") continue;
    // A quoted ability has its own references; it never ties a sentence to
    // the created body, through any shortcut.
    if (reflexive && !hasNode(next.steps, node => node.gained === "quoted") && continuesReflexiveBody(previous, next)) continue;
    if (continuesBodyLocalObject(sentences.slice(0, i), next, reflexive)) continue;
    // "..., then exile … and copy them. You may cast the copies": the cast
    // refers to the copies the sentence's final step made.
    if (!next.condition && !next.otherwise && !previous.otherwise && previous.steps.length > 1 && next.steps.length === 1
      && isCardCopyCast(previous.steps[previous.steps.length - 1], next.steps[0])) continue;
    if (next.condition || next.otherwise || previous.otherwise || previous.steps.length !== 1 || next.steps.length !== 1) return false;
    const before = previous.steps[0];
    const after = next.steps[0];
    if (isCopyRetargetContinuation(before, after)) continue;
    if (isCardCopyCast(before, after)) continue;
    if (before.effect === "exile" && after.effect === "grant-play-permission") {
      const what = after.permission.what;
      if (what.ref === "it" || (what.ref === "that" && what.filter.cls === "card")) continue;
    }
    // "... gain control of that creature until end of turn. Untap it. It gains
    // haste until end of turn.": what is taken is untapped and hasty then.
    const taken = sentences.slice(0, i).filter(sentence => sentence.steps[0].effect !== "untap").at(-1);
    if (taken?.steps[0].effect === "gain-control" && taken.steps[0].duration
      && (after.effect === "untap" && after.what.ref === "it" || after.effect === "gain-abilities" && "ref" in after.what && after.what.ref === "it" && !hasNode(after, node => node.gained === "quoted"))) continue;
    // "You may cast X. If that spell would be put into a graveyard, exile it
    // instead.": the replacement watches the spell the cast instruction makes.
    if (before.effect === "play-card" && before.instruction.action === "cast" && after.effect === "create-replacement"
      && after.replacement.event.event === "move-zone") {
      const what = after.replacement.event.what;
      if (what.ref === "that" && !what.plural && what.filter.cls === "spell" && Object.keys(what.filter).length === 1) continue;
    }
    if (before.effect === "put-counters" && before.on.ref === "it"
      && after.effect === "gain-abilities" && "ref" in after.what && after.what.ref === "it") continue;
    if (before.effect === "pump" && before.what.ref === "it" && after.effect === "create-delayed-trigger"
      && after.targets === "enclosing-ability" && after.trigger.trigger === "phase"
      && after.trigger.phase === "end-of-combat" && after.effects.length === 1) {
      const sentence = after.effects[0];
      const destruction = sentence.steps[0];
      if (!sentence.condition && !sentence.otherwise && sentence.steps.length === 1 && destruction.effect === "destroy"
        && destruction.what.ref === "that" && destruction.what.filter.types?.length === 1
        && destruction.what.filter.types[0] === "creature") continue;
    }
    return false;
  }
  return true;
}

function hasNode(value: unknown, test: (node: Record<string, unknown>) => boolean): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(item => hasNode(item, test));
  const node = value as Record<string, unknown>;
  return test(node) || Object.values(node).some(item => hasNode(item, test));
}

/** CR 603.12: a reflexive ability's targets are chosen, and its tokens and
 * choices made, only after the enclosing ability has finished resolving. A
 * plain following sentence that names one of them by pronoun or "that …"
 * can therefore only continue the reflexive ability (Inti, Seneschal of the
 * Sun: "… put a +1/+1 counter on target attacking creature. It gains trample
 * until end of turn."). A sentence with a fresh target or a condition, or one
 * after a body sentence that introduced nothing, proves no such dependency. */
function continuesReflexiveBody(previous: Sentence, next: Sentence): boolean {
  if (next.condition || next.otherwise || next.bindings || previous.otherwise) return false;
  // "When you do, if …, A. B.": the leading "if" is the reflexive ability's
  // intervening condition (603.4) and would govern B too; a sentence
  // condition on A alone cannot say that.
  if (previous.condition) return false;
  const introduces = hasTarget(previous.steps) ||
    hasNode(previous.steps, node => node.effect === "create-token" || node.effect === "choose-object");
  const anaphor = hasNode(next.steps, node => node.ref === "it" || node.ref === "them" || node.ref === "that");
  return introduces && anaphor && !hasTarget(next.steps);
}

/** CR 603.7a, 603.12: an object first produced by an earlier instruction of
 * the created ability (a token it creates, a card it exiles, looks at or
 * chooses, or a reflexive ability's own target) does not exist when the
 * enclosing ability resolves. A following plain sentence that refers back to
 * that object by a compatible anaphor can therefore only continue the created
 * body: End-Blaze Epiphany ("… then choose a card exiled this way. Until the
 * end of your next turn, you may play that card."), Dalkovan Encampment
 * ("create two … tokens … Sacrifice them at …"), Codie, Vociferous Codex and
 * Devourer of Destiny. A condition, a fresh target, or an anaphor whose class
 * the body never introduced keeps the scope ambiguous (Time to Feed). */
/** The instructions a body-local continuation may be: exactly the kinds its
 * accepted cards use (End-Blaze Epiphany, Dalkovan Encampment, Grishnákh,
 * Codie, Devourer of Destiny, Doom Reigns Supreme). */
const CONTINUATION_EFFECTS = new Set(["grant-play-permission", "create-delayed-trigger", "untap", "gain-abilities", "move-zone", "exile", "play-card"]);

function continuesBodyLocalObject(body: Sentence[], next: Sentence, reflexive: boolean): boolean {
  if (next.condition || next.otherwise || next.bindings || hasTarget(next.steps)) return false;
  if (!next.steps.every(step => CONTINUATION_EFFECTS.has(step.effect))) return false;
  if (body.some(sentence => sentence.otherwise)) return false;
  // A reflexive ability's intervening condition (603.4) is recorded on its
  // first sentence only; it cannot also govern a continuation.
  if (reflexive && body.some(sentence => sentence.condition)) return false;
  const produced = producedObjects(body, reflexive);
  // Each card anaphor needs the production that can be its antecedent:
  // "exiled this way" / "the exiled cards" an exile, "those cards" / "the
  // rest" a look, and a singular "that card" a chosen or found card.
  const exilers = bodyExilers(body);
  // Not accepted as producers: a look (its only witness, Devourer of
  // Destiny, sits under a "your first upkeep" header that is tied to your
  // first turn although CR 500.11 skips to the first upkeep that occurs),
  // and the card a library scan finds (Codie, Vociferous Codex: the exported
  // resolution would name the whole exile pool for that one card).
  const looked = false;
  const chosen = hasOwnNode(body, node => node.effect === "choose-object" && isCardRef(node.what));
  const cardAnaphor = (node: Record<string, unknown>): boolean => {
    const kind = cardAnaphorKind(node);
    if (kind !== "exiled") return kind === "looked" ? looked : kind === "chosen" ? chosen : false;
    return exileActorMatches(body, exilers, node);
  };
  // A quoted ability has its own references; nothing inside a quotation is
  // evidence of a dependency on this body.
  if (hasNode(next.steps, node => node.gained === "quoted")) return false;
  // A card anaphor with no matching production names something else.
  if (hasNode(next.steps, node => cardAnaphorKind(node) !== null && !cardAnaphor(node))) return false;
  // Every other anaphor must name a produced object of a matching type and
  // number: "Untap that creature" after a reflexive target creature, "It
  // gains haste" after one such target, "Sacrifice them" after two tokens.
  // "Untap that artifact" after creating a Rat has no such antecedent.
  const anaphors: Record<string, unknown>[] = [];
  hasNode(next.steps, node => {
    if ((node.ref === "it" || node.ref === "them" || (node.ref === "that" && !isCardRef(node))) && cardAnaphorKind(node) === null) anaphors.push(node);
    return false;
  });
  // With a card anaphor, nothing else may need an antecedent.
  if (hasNode(next.steps, cardAnaphor)) return anaphors.length === 0;
  return anaphors.length > 0 && anaphors.every(node => {
    if (node.ref === "it") return produced.length === 1 && !produced[0].plural;
    if (node.ref === "them") return produced.length === 1 && produced[0].plural;
    const types = ((node.filter as { types?: unknown } | undefined)?.types ?? []) as string[];
    const filterKeys = Object.keys((node.filter ?? {}) as object);
    return !node.plural && types.length === 1 && filterKeys.length === 1 &&
      produced.filter(object => object.types.includes(types[0])).length === 1 &&
      produced.some(object => !object.plural && object.types.includes(types[0]));
  });
}

/** The objects a body produces at its own level: created tokens and, for a
 * reflexive ability, its targets (CR 603.12), with their card types. */
function producedObjects(body: Sentence[], reflexive: boolean): { types: string[]; plural: boolean }[] {
  const produced: { types: string[]; plural: boolean }[] = [];
  hasOwnNode(body, node => {
    if (node.effect === "create-token") {
      const token = node.token as { types?: string[] } | undefined;
      produced.push({ types: token?.types ?? [], plural: JSON.stringify(node.count) !== '{"amount":"fixed","value":1}' });
    }
    if (reflexive && node.ref === "target") {
      const filter = node.filter as { types?: string[] } | undefined;
      produced.push({ types: filter?.types ?? [], plural: JSON.stringify(node.count) !== '{"amount":"fixed","value":1}' });
    }
    return false;
  });
  return produced;
}

/** Who made each of the body's library exiles (an elided actor is you). */
function bodyExilers(body: Sentence[]): string[] {
  const exilers: string[] = [];
  hasOwnNode(body, node => {
    if ((node.effect === "exile" && isLibraryCards(node.what)) || (node.effect === "scan-library" && node.operation === "exile"))
      exilers.push(JSON.stringify(node.who ?? { player: "you" }));
    return false;
  });
  return exilers;
}

/** An "exiled this way" anaphor's stated actor resolved against the body:
 * "that player" is the body's one other named player ("target opponent
 * exiles … cards that player exiled this way"); with no stated actor any
 * body exile qualifies. */
function exileActorMatches(body: Sentence[], exilers: string[], node: Record<string, unknown>): boolean {
  const actor = (node.relation as { who?: unknown } | undefined)?.who;
  if (actor === undefined) return exilers.length > 0;
  let resolved = JSON.stringify(actor);
  if (resolved === '{"player":"that-player"}') {
    // Exactly one other player named at the body's own level (not inside an
    // ability it grants or creates), and that player is one player.
    const players = new Set<string>();
    let group = false;
    hasOwnNode(body, candidate => {
      if (typeof candidate.player === "string" && candidate.player !== "you" && candidate.player !== "that-player") {
        players.add(JSON.stringify(candidate));
        if (isPluralPlayerRef(candidate as PlayerRef)) group = true;
      }
      return false;
    });
    if (group || players.size !== 1) return false;
    resolved = [...players][0];
  }
  return exilers.includes(resolved);
}

/** No exile anaphor in `next` names an actor whose exile the body lacks. */
function exileActorsMatch(body: Sentence[], next: Sentence): boolean {
  const exilers = bodyExilers(body);
  return !hasNode(next.steps, node => cardAnaphorKind(node) === "exiled" &&
    (node.relation as { who?: unknown } | undefined)?.who !== undefined && !exileActorMatches(body, exilers, node));
}

/** Like hasNode, but never inside an ability the body grants or creates. */
function hasOwnNode(value: unknown, test: (node: Record<string, unknown>) => boolean): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(item => hasOwnNode(item, test));
  const node = value as Record<string, unknown>;
  if (test(node)) return true;
  if (node.effect === "create-delayed-trigger" || node.effect === "create-reflexive-trigger" || node.gained === "quoted") return false;
  return Object.values(node).some(item => hasOwnNode(item, test));
}

function isLibraryCards(value: unknown): boolean {
  return !!value && typeof value === "object" && (value as { ref?: unknown }).ref === "library-cards";
}

function isCardRef(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  const filter = (value as { filter?: unknown }).filter;
  return !!filter && typeof filter === "object" && (filter as { cls?: unknown }).cls === "card";
}

/** "that card" (chosen), "those cards" and "the rest" (looked at), "each
 * other card exiled this way" and "the exiled cards" (exiled): references
 * to the cards a body produced, by the production that can introduce them. */
function cardAnaphorKind(node: Record<string, unknown>): "exiled" | "looked" | "chosen" | null {
  if (node.ref === "rest") return "looked";
  if (node.ref === "that" && isCardRef(node)) return node.plural ? "looked" : "chosen";
  const relation = node.relation as { relation?: unknown; event?: unknown; scope?: unknown } | undefined;
  return (node.cls === "card" || (node.ref === "related" && isCardRef(node))) &&
    relation?.relation === "event-result" && relation.event === "exile" &&
    (relation.scope === "this-way" || relation.scope === "contextual") ? "exiled" : null;
}

function hasTarget(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(hasTarget);
  const node = value as Record<string, unknown>;
  if (node.ref === "target" || node.ref === "any-target" || node.player === "target-player" || node.player === "target-opponent") return true;
  return Object.values(node).some(hasTarget);
}

/** CR 603.4, 603.12: the "if" right after "When you do" governs the whole
 * ability, so what goes on about its target stands under the same test:
 * Earthbender Ascension, "... put a +1/+1 counter on target creature you
 * control. It gains trample until end of turn." */
function underOneCondition(effects: Sentence[]): void {
  const [first] = effects;
  if (!first.condition || first.conditionKind !== "if" || first.conditionPosition || first.otherwise) return;
  const { condition: _condition, conditionKind: _kind, ...plain } = first;
  while (effects.length > 1 && continuesReflexiveBody({ ...plain, steps: first.steps }, effects[1])) first.steps.push(...effects.splice(1, 1)[0].steps);
}

function parseBodyBeforeActivationRules(c: Cursor, ctx: EffectContext, parseBody: BodyParser, stackCopyInput?: StackCopyInputProof, reflexive = false): Sentence[] | null {
  // An enclosing proof is never inherited: a delayed header may establish a
  // fresh local occurrence, while a reflexive body has no such event input.
  const from = c.pos;
  let effects = parseBody(c, { modalOptions: ctx.modalOptions, stackCopyInput });
  if (!effects) return null;
  // Time to Feed: a sentence whose subject is a new target is not about what
  // the delayed ability did, so it is an instruction of its own.
  const own = reflexive || hasSupportedContinuations(effects) ? -1 : c.tokens.findIndex((token, at) => at > from && token.kind === "word" && !token.possessive
    && token.value === "target" && c.tokens[at - 1].kind === "punct" && (c.tokens[at - 1] as { value: string }).value === ".");
  if (own > 0) {
    const bounded = new Cursor(c.tokens.slice(0, own));
    bounded.pos = from;
    effects = parseBody(bounded, { modalOptions: ctx.modalOptions, stackCopyInput });
    if (!effects || !bounded.done() || !hasSupportedContinuations(effects)) return null;
    c.pos = own - 1;
    return effects;
  }
  if (reflexive) underOneCondition(effects);
  if (!hasSupportedContinuations(effects, reflexive)) return c.fail("explicit dependency between delayed-body sentences");
  if (c.done()) return effects;
  const tailStart = c.pos;
  const rules = parseActivationRules(c) ?? parseTriggerLimit(c);
  c.pos = tailStart;
  if (!rules) return null;
  // The remaining activation rules govern the enclosing ability, not the
  // newly created triggered ability. Let the enclosing sentence consume its
  // period before index.ts parses those rules.
  const last = c.tokens[tailStart - 1];
  if (last?.kind !== "punct" || last.value !== ".") return null;
  c.pos--;
  return effects;
}

/** Parse a trigger in the context of an ability being created now. The sole
 * normalization removes a represented "next" from an exact phase/event header.
 * Ordinary printed triggers continue to reject this delayed-only syntax. */
type DelayedHeader = { trigger: Trigger; duration?: Duration; occurrence: "next" | "each"; nextOnly?: true };

function parseDelayedTrigger(c: Cursor): DelayedHeader | null {
  return c.attempt(c => {
    const scoped = parseTurnLinkedTrigger(c);
    if (scoped) return { trigger: scoped, occurrence: "next", nextOnly: true };
    const start = c.pos;
    const tokens = c.tokens.slice(start);
    const word = (index: number, value: string): boolean => {
      const token = tokens[index];
      return token?.kind === "word" && !token.possessive && token.value === value;
    };
    let nextIndex = -1;
    let nextWords = 1;
    if (word(0, "at") && word(1, "the") && word(2, "beginning") && word(3, "of")) {
      if (word(4, "next")) nextIndex = 4;
      // "their next upkeep": that player's (symbolic "they") next one.
      else if ((word(4, "the") || word(4, "your") || word(4, "their")) && word(5, "next")) nextIndex = 5;
    }
    if (word(0, "when") || word(0, "whenever")) {
      // Explicit "next" qualifies the represented event, never the object's
      // identity. Restrict this production to an immediate known event verb.
      const verbs = new Set(["cast", "casts", "activate", "activates", "attack", "attacks", "draw", "draws", "die", "dies", "leave", "leaves", "enter", "enters", "becomes", "become"]);
      for (let i = 1; i < tokens.length; i++) {
        const token = tokens[i];
        if (token.kind === "punct" && token.value === ",") break;
        const next = tokens[i + 1];
        if (word(i, "next") && next?.kind === "word" && verbs.has(next.value)) { nextIndex = i; break; }
        // "when you cast your next instant or sorcery spell this turn".
        if ((word(i, "cast") || word(i, "activate")) && word(i - 1, "you") && word(i + 1, "your") && word(i + 2, "next")) { nextIndex = i + 1; nextWords = 2; break; }
      }
    }

    // The supported turn-qualified headers above have explicit TurnRefs.
    // All other possessives remain intact, so an unrepresented turn scope
    // cannot silently become an unrestricted next phase/step.
    let trigger: Trigger | null;
    if (nextIndex < 0) trigger = parseTrigger(c);
    else {
      // "... and you skip your next draw step" is another instruction.
      const joined = tokens.findIndex((_, index) => word(index, "and") && word(index + 1, "you"));
      const header = joined < 0 ? tokens : tokens.slice(0, joined);
      const withoutNext = header.filter((_, index) => index < nextIndex || index >= nextIndex + nextWords);
      const eventCursor = new Cursor(withoutNext);
      trigger = parseTrigger(eventCursor);
      if (!trigger || eventCursor.pos <= nextIndex || (word(0, "at") && trigger.trigger !== "phase"))
        return c.fail("explicit next delayed trigger");
      c.pos = start + eventCursor.pos + nextWords;
    }
    if (!trigger) return null;
    const duration: Duration | undefined = c.words("this", "turn") ? { duration: "this-turn" }
      : c.words("this", "combat") ? { duration: "this-combat" } : undefined;
    return { trigger, occurrence: duration && nextIndex < 0 ? "each" : "next",
      ...(duration ? { duration } : {}), ...(nextIndex >= 0 ? { nextOnly: true } : {}) };
  });
}

/** CR 603.7b, 608.3, 614.1c: a cast creates a replacement for the
 * watched spell's own move onto the battlefield. The "this turn" window
 * restricts the cast, even if that spell resolves next turn. */
function parseFollowingCastEntryReplacement(c: Cursor, header: DelayedHeader): Effect | null {
  return c.attempt(c => {
    const { trigger } = header;
    if (trigger.trigger !== "cast" || trigger.who.player !== "you" || "ref" in trigger.what ||
      trigger.what.cls !== "spell" || !trigger.what.types?.includes("creature") ||
      trigger.what.anyOf || trigger.what.allOf || header.occurrence !== "next" || !header.nextOnly ||
      header.duration?.duration !== "this-turn" ||
      !(c.words("that", "creature", "enters", "with") || c.words("it", "enters", "with"))) return null;
    const count = c.word("an") !== null ? { amount: "fixed" as const, value: 1 } : parseAmount(c);
    if (count?.amount !== "fixed" || c.word("additional") === null) return null;
    const counter = parseCounterSpec(c);
    if (!counter || c.word("counter", "counters") === null || !c.words("on", "it")) return null;
    c.punct(".");
    if (!c.done()) return null;
    return { effect: "create-delayed-trigger", ...header, targets: "delayed-ability",
      effects: [{ steps: [{ effect: "create-replacement", replacement: {
        event: { event: "move-zone", from: { zone: "stack" }, to: { zone: "battlefield" }, resolving: true,
          what: { ref: "trigger-event-object", event: "cast" } },
        occurrence: "next",
        replace: { replacement: "entry-modifiers", modifiers: {
          counters: [{ count, counter, additional: true }],
        } },
      } }] }],
    };
  });
}

/** CR 603.7: "copy the next spell you cast this turn when you cast it" is
 * "when you next cast a spell this turn, copy that spell". */
function parseCopyOfNext(c: Cursor): Effect | null {
  return c.attempt(c => {
    if (!c.words("copy", "the", "next")) return null;
    const filter = parseFilter(c);
    if (!filter) return null;
    const { cast, ...what } = filter;
    const verb = cast ? "cast" : c.words("you", "activate") ? "activate" : null;
    if (cast && (cast.from || cast.by.player !== "you") || what.cls !== (cast ? "spell" : "ability") || !verb
      || !c.words("this", "turn", "when", "you", verb, "it")) return null;
    const you = { player: "you" } as const;
    const copied: Effect = { effect: "copy-stack-object", what: { ref: "that", filter: { cls: what.cls } }, who: you, count: { amount: "fixed", value: 1 } };
    const retargeted = c.attempt(c => {
      const after = c.punct(".") ? parseChooseNewTargets(c) : null;
      return after && foldCopyRetarget(copied, after);
    });
    return { effect: "create-delayed-trigger", trigger: { trigger: verb, who: you, what }, occurrence: "next", duration: { duration: "this-turn" },
      nextOnly: true, effects: [{ steps: [retargeted ?? copied] }], targets: "delayed-ability" };
  });
}

/** Prefixes own their body and explicitly dependent subsequent sentences.
 * Ambiguous remaining scope is rejected. A callback keeps this module free of a
 * runtime cycle with effects.ts; only the nested body's context is mutable. */
export function parseDelayedPrefix(c: Cursor, ctx: EffectContext, parseBody: BodyParser): Effect[] | null {
  return c.attempt(c => {
    const copy = parseCopyOfNext(c);
    if (copy) return [copy];
    const reflexive = c.words("when", "you", "do") ? true
      : c.words("when", "you", "don't") ? false : null;
    if (reflexive !== null) {
      if (!c.punct(",")) return null;
      const effects = parseBodyBeforeActivationRules(c, ctx, parseBody, undefined, true);
      if (!effects) return null;
      return [{ effect: "create-reflexive-trigger",
        event: { event: "preceding-action", who: { player: "you" }, performed: reflexive }, effects }];
    }

    // CR 603.12: the repeated payment of the preceding instruction was made.
    if (c.words("when", "you", "pay", "this", "cost", "one", "or", "more", "times")) {
      if (!c.punct(",")) return null;
      const effects = parseBodyBeforeActivationRules(c, ctx, parseBody, undefined, true);
      return effects && [{ effect: "create-reflexive-trigger", event: { event: "repeated-payment", who: { player: "you" } }, effects }];
    }

    const outcome = c.attempt(c => c.word("when") !== null
      ? parseReflexiveOutcome(c, { parseComparison, parseFilter, parseObjectRef, parsePlayerRef, parseZoneRef }) : null);
    if (outcome) {
      if (!c.punct(",")) return null;
      const effects = parseBodyBeforeActivationRules(c, ctx, parseBody);
      return effects && [{ effect: "create-reflexive-trigger", event: { event: "event-result", ...outcome }, effects }];
    }

    const connived = c.attempt((c): { event: "connived" | "regenerated"; what: ObjectRef } | null => {
      if (c.word("when") === null) return null;
      const what = parseObjectRef(c);
      const single = what && (what.ref === "it" || what.ref === "this" || what.ref === "self" || (what.ref === "that" && !what.plural));
      // CR 701.19a, 603.12: the regeneration shield this ability created is applied.
      const verb = single && c.word("connives", "regenerates");
      return verb && c.words("this", "way") ? { event: verb === "connives" ? "connived" : "regenerated", what } : null;
    });
    if (connived) {
      if (!c.punct(",")) return null;
      const effects = parseBodyBeforeActivationRules(c, ctx, parseBody);
      return effects && [{ effect: "create-reflexive-trigger", event: connived, effects }];
    }

    const header = parseDelayedTrigger(c);
    if (!header || !c.punct(",")) return null;
    const entry = parseFollowingCastEntryReplacement(c, header);
    if (entry) return [entry];
    // An intervening if has trigger-time and resolution-time semantics
    // (CR 603.4), unlike an ordinary conditional instruction in the body.
    const condition = c.attempt(c => {
      if (c.word("if") === null) return null;
      const condition = parseCondition(c);
      return condition && c.punct(",") ? condition : null;
    });
    if (c.isWord("if")) return c.fail("complete delayed intervening-if clause");
    // A target inside an intervening condition has its own announcement/
    // capture scope; neither body targets nor trigger-header targets records
    // that scope. Reject until a condition-target policy exists (CR 603.4).
    if (condition && hasTarget(condition)) return c.fail("represented delayed-condition target scope");
    const effects = parseBodyBeforeActivationRules(c, ctx, parseBody, condition ? undefined : prepareStackCopyInput(c, header.trigger));
    if (!effects) return null;
    return [{ effect: "create-delayed-trigger", ...header, effects,
      ...(hasTarget(header.trigger) ? { triggerTargets: "enclosing-ability" as const } : {}),
      ...(condition ? { condition } : {}), targets: "delayed-ability" }];
  });
}

/** A line beginning with When/Whenever may itself be a spell instruction
 * creating a bounded delayed ability (e.g. Ondu Rising). An explicitly
 * stated lifetime, a specified turn/phase occurrence, or an explicit "next"
 * (Pact of Negation: one trigger at the next such upkeep, CR 603.7b) permits
 * this fallback; malformed ordinary trigger clauses cannot silently become
 * spell effects. */
export function parseDelayedSpellPrefix(c: Cursor, ctx: EffectContext, parseBody: BodyParser): Effect[] | null {
  return c.attempt(c => {
    const effects = parseDelayedPrefix(c, ctx, parseBody);
    if (!effects || effects.length !== 1 || effects[0].effect !== "create-delayed-trigger") return null;
    const effect = effects[0];
    // A bare "next turn" header stays unsupported: turn-scoped occurrences
    // use the explicit TurnRef forms of parseTurnLinkedTrigger.
    const explicitNext = effect.nextOnly && !(effect.trigger.trigger === "phase" && effect.trigger.phase === "turn");
    if (!effect.duration && !explicitNext && effect.trigger.trigger !== "phase-in-turn" && effect.trigger.trigger !== "phase-instance") return null;
    return effects;
  });
}

/** Call after an individual instruction has its optional/duration riders,
 * before appending it to the enclosing sentence. Thus "Draw a card, then
 * sacrifice it at ..." schedules only the sacrifice. Suffix targets belong
 * to the enclosing spell/ability; they are not chosen anew when it triggers.
 * See CR 603.7c and 603.3d and Silent Assassin's Oracle wording. */
export function parseDelayedSuffix(c: Cursor, effects: Effect[]): Effect[] | null {
  return c.attempt(c => {
    if (effects.length === 0) return null;
    const header = parseDelayedTrigger(c);
    if (!header) return null;
    // "Sacrifice it at the beginning of the next end step if it has mana
    // value 3 or less": the later instruction is tested as it is carried out
    // (CR 603.7c), not as the trigger is made.
    const test = c.attempt((c): Pick<Sentence, "condition" | "conditionKind"> | null => {
      const condition = c.word("if") === null ? null : parseCondition(c);
      return condition && { condition, conditionKind: "if" };
    });
    // Other qualifiers must not be partially accepted as an unconditional
    // next-occurrence trigger.
    if (c.isWord("if", "unless", "this", "during", "until"))
      return c.fail("unqualified delayed trigger");
    // "... at the beginning of the next end step and you skip your next draw
    // step": a clause with a subject of its own, done now.
    const next = c.peek(1);
    const joined = c.isWord("and") && next?.kind === "word" && !next.possessive && next.value === "you";
    if (!c.done() && !c.isPunct(".") && !joined) return c.fail("end of delayed instruction");
    const following = c.peek(1);
    // "If X would …, … instead." is a replacement effect of its own (CR
    // 614.1a); it cannot be a condition or continuation of this instruction.
    const clause = c.tokens.slice(c.pos + 2);
    const comma = clause.findIndex(token => token.kind === "punct" && (token.value === "," || token.value === "."));
    const prospective = following?.kind === "word" && following.value === "if"
      && clause.slice(0, comma < 0 ? 0 : comma).some(token => token.kind === "word" && !token.possessive && token.value === "would");
    // "Flip a coin at the beginning of the next end step. If you lose the
    // flip, ...": the flip is made when the delayed ability resolves, so its
    // outcome clauses belong to that flip (CR 705.2, 603.7); the sentence
    // parser folds them into the delayed body.
    const startsWith = (...words: string[]): boolean =>
      words.every((word, k) => clause[k]?.kind === "word" && clause[k].value === word);
    const flipOutcome = effects.at(-1)?.effect === "flip-coin" && (startsWith("you", "win", "the", "flip")
      || startsWith("you", "lose", "the", "flip") || startsWith("it", "comes", "up"));
    if (c.isPunct(".") && following?.kind === "word" && ["if", "when", "then", "otherwise"].includes(following.value) && !prospective
        && !(following.value === "if" && (flipOutcome || startsWith("this", "spell", "was"))))
      return c.fail("unambiguous delayed instruction scope");
    return [{ effect: "create-delayed-trigger", ...header,
      ...(hasTarget(header.trigger) ? { triggerTargets: "enclosing-ability" as const } : {}),
      effects: [{ ...test, steps: effects }], targets: "enclosing-ability" }];
  });
}
