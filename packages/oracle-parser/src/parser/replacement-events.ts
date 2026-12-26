// Watched prospective replacement events, recipients, damage sources, and replacement headers.

import type { Amount, Comparison, Duration, ObjectFilter, ObjectRef, PlayerRef, ReplacementEvent, ReplacementInstruction } from "../ast.ts";
import type { Token } from "../lexer.ts";
import { COLORS } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parseActionEvent } from "./replacement-actions.ts";
import { parseCondition, parseCount, parseCounterSpec, parseDuration, parseFilter, parseObjectRef, parsePlayerRef, parseZoneRef } from "./refs.ts";

export const one: Amount = { amount: "fixed", value: 1 };
export const you: PlayerRef = { player: "you" };
export const eventQuantity: Amount = { amount: "replacement-event-quantity" };
export const eventObject = (role: "affected" | "source" | "recipient"): ObjectRef => ({ ref: "replacement-event-object", role });
export const eventPlayer = (role: "actor" | "recipient"): PlayerRef => ({ player: "replacement-event-player", role });

export function same(a: unknown, b: unknown): boolean { return JSON.stringify(a) === JSON.stringify(b); }
export function word(token: Token | undefined, value: string): boolean {
  return token?.kind === "word" && !token.possessive && token.value === value;
}

/** Quantity restrictions apply to the prospective event, not to the number
 * of objects a quantified noun happens to denote. */
function parseQuantity(c: Cursor): Comparison | null {
  return c.attempt(c => {
    const exactly = c.word("exactly") !== null;
    const value = parseCount(c);
    if (!value) return null;
    const op = c.words("or", "more") ? "ge" : "eq";
    if (exactly && op !== "eq") return null;
    return { op, value };
  });
}

function parseEligibleObject(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    const first = parseObjectRef(c);
    if (!first) return null;
    // Card and token are disjoint object classes (Rest in Peace). The shared
    // nominal parser deliberately does not guess conjunction of classes.
    if (first.ref === "filter" && first.filter.cls === "card" && c.words("or", "token")) {
      return { ...first, filter: { anyOf: [{ cls: "card" }, { cls: "token" }] } };
    }
    // "A spell cast this way": the cast instruction or permission printed
    // before this sentence (CR 608.2c), never every spell being cast.
    if (first.ref === "filter" && first.filter.cls === "spell" && !first.filter.relation && c.words("cast", "this", "way")) {
      return { ...first, filter: { ...first.filter, relation: { relation: "event-result", event: "cast", scope: "this-way" } } };
    }
    return first;
  });
}

function parseRecipients(c: Cursor): (ObjectRef | PlayerRef)[] | null {
  return c.attempt(c => {
    const refs: (ObjectRef | PlayerRef)[] = [];
    for (;;) {
      // "… or on yourself" repeats the preposition before the last recipient.
      if (refs.length) c.word("on");
      let ref: ObjectRef | PlayerRef | null = c.word("yourself") !== null ? you : parsePlayerRef(c) ?? parseEligibleObject(c);
      // A bare player after an explicit `or` is the same quantified match.
      if (!ref && refs.length && c.word("player") !== null) ref = { player: "a-player" };
      if (!ref) return null;
      refs.push(ref);
      if (c.word("or") === null) break;
    }
    return refs;
  });
}

function parseDamageSource(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    const source = c.attempt((c): ObjectRef | null => {
      const other = c.word("another") !== null;
      // "Any source" matches each source separately, as "a source" does.
      if (!other && c.word("a", "an", "any") === null) return null;
      const filter: ObjectFilter = {};
      if (other) filter.otherThan = { ref: "self" };
      // CR 609.7: a damage source can have either characteristic, from
      // any zone; the trailing control phrase qualifies both alternatives.
      const either = !other && c.attempt(c => {
        const word = c.peek();
        if (word?.kind !== "word" || word.possessive || !COLORS.has(word.value)) return null;
        c.next();
        return c.words("or", "artifact", "source") ? word.value as NonNullable<ObjectFilter["colors"]>[number] : null;
      });
      if (either) {
        filter.anyOf = [{ colors: [either] }, { types: ["artifact"] }];
        if (c.words("you", "control")) filter.control = "you";
        else if (c.words("an", "opponent", "controls")) filter.control = "opponent";
        return { ref: "filter", filter, count: one };
      }
      while (c.peek()?.kind === "word") {
        const token = c.peek();
        if (token?.kind !== "word" || !COLORS.has(token.value)) break;
        (filter.colors ??= []).push(token.value as NonNullable<ObjectFilter["colors"]>[number]);
        c.next();
      }
      if (c.word("source") === null) return null;
      if (c.words("you", "control")) filter.control = "you";
      else if (c.words("an", "opponent", "controls")) filter.control = "opponent";
      // Source is a semantic role, not a permanent/spell type restriction.
      return { ref: "filter", filter, count: one };
    });
    return source ?? parseEligibleObject(c);
  });
}

function parseTokenFilter(c: Cursor): ObjectFilter | null {
  return c.attempt(c => {
    const start = c.pos;
    // The token noun is mandatory; a type/subtype alone is not creation.
    const filter = parseFilter(c);
    if (!filter || !c.tokens.slice(start, c.pos).some(token => word(token, "token") || word(token, "tokens"))) return null;
    return filter;
  });
}

function parsePlayerReplacementEvent(c: Cursor): ReplacementEvent | null {
  return c.attempt((c): ReplacementEvent | null => {
    const who = parsePlayerRef(c);
    if (!who || c.word("would") === null) return null;
    const action = parseActionEvent(c, who);
    if (action) return action;
    const life = c.word("gain", "lose");
    if (life && c.word("life") !== null) return { event: life === "gain" ? "gain-life" : "lose-life", who };
    if (life === "lose" && c.words("the", "game")) return { event: "lose-game", who };
    if (life === "lose" && c.words("unspent", "mana")) return { event: "lose-unspent-mana", who };
    if (c.word("begin") !== null) {
      if (c.words("an", "extra", "turn")) return { event: "begin-time", who, what: { kind: "turn" }, extra: true };
      // The possessive names the same player whose turn or step it is.
      if (who.player !== "you" || c.word("your") === null) return null;
      if (c.word("turn") !== null) return { event: "begin-time", who, what: { kind: "turn" } };
      const step = c.word("untap", "upkeep", "draw");
      return step && c.word("step") !== null ? { event: "begin-time", who, what: { kind: "step", step: step as "untap" | "upkeep" | "draw" } } : null;
    }
    if (c.word("draw") !== null) {
      const quantity = parseQuantity(c);
      if (!quantity || c.word("card", "cards") === null) return null;
      const event: Extract<ReplacementEvent, { event: "draw" }> = { event: "draw", who, quantity };
      if (c.word("except") !== null) {
        if (!c.words("the", "first", "one")) return null;
        const subject = c.word("you", "they");
        if (!subject || (subject === "you") !== (who.player === "you") || !c.words("draw", "in", "each", "of")) return null;
        if (!c.word(subject === "you" ? "your" : "their") || !c.words("draw", "steps")) return null;
        event.except = "first-in-each-draw-step";
      }
      return event;
    }
    if (c.word("create") !== null) {
      const match = c.isWord("a", "an") ? "each-token" : "creation-event";
      const quantity = parseQuantity(c);
      const tokens = quantity && parseTokenFilter(c);
      return tokens && quantity && { event: "create-token", under: who, tokens, cause: "any", quantity, match };
    }
    if (c.word("put") !== null) {
      const quantity = parseQuantity(c);
      const counter = c.isWord("counter", "counters") ? "any" : parseCounterSpec(c);
      if (!quantity || !counter || c.word("counter", "counters") === null || c.word("on") === null) return null;
      const on = parseRecipients(c);
      return on && { event: "put-counters", by: who, on, counter, cause: "any", quantity };
    }
    if (c.word("get") !== null) {
      const quantity = parseQuantity(c);
      // CR 107.14: each {E} is one energy counter given to the player.
      if (quantity && c.attempt(c => c.symbol() === "E" ? true : null)) return { event: "put-counters", on: [who], counter: { type: "energy" }, cause: "any", quantity };
      const counter = c.isWord("counter", "counters") ? "any" : parseCounterSpec(c);
      if (!quantity || !counter || c.word("counter", "counters") === null) return null;
      return { event: "put-counters", on: [who], counter, cause: "any", quantity };
    }
    return null;
  });
}

function parseEvent(c: Cursor): ReplacementEvent | null {
  return c.attempt(c => {
    const mana = c.attempt((c): ReplacementEvent | null => {
      const by = c.attempt(c => { const who = parsePlayerRef(c); return who && c.word("tap", "taps") !== null ? who : null; });
      const what = parseEligibleObject(c);
      if (!what || (!by && !c.words("is", "tapped")) || c.word("for") === null) return null;
      const quantity = c.isWord("mana") ? null : parseQuantity(c);
      if ((!quantity && !c.isWord("mana")) || c.word("mana") === null) return null;
      return { event: "tap-for-mana", what, ...(by ? { by } : {}), ...(quantity ? { quantity } : {}) };
    });
    if (mana) return mana;
    const playerEvent = parsePlayerReplacementEvent(c);
    if (playerEvent) return playerEvent;

    const discard = c.attempt((c): ReplacementEvent | null => {
      const cause = parseObjectRef(c);
      if (!cause || c.word("causes") === null) return null;
      const who = parsePlayerRef(c);
      if (!who || !c.words("to", "discard")) return null;
      const what = parseEligibleObject(c);
      return what && { event: "discard", who, what, cause };
    });
    if (discard) return discard;

    const generated = c.attempt((c): ReplacementEvent | null => {
      let effect = false;
      if (c.words("an", "effect", "would")) effect = true;
      const verb = effect ? c.word("create", "put") : null;
      const match = c.isWord("a", "an") ? "each-token" : "creation-event";
      const quantity = parseQuantity(c);
      if (!quantity || (effect && !verb)) return null;
      if (verb === "create" || (!effect && !c.isWord("counter", "counters") && c.peek()?.kind !== "punct")) {
        const tokenEvent = c.attempt((c): ReplacementEvent | null => {
          const tokens = parseTokenFilter(c);
          if (!tokens || (!effect && !c.words("would", "be", "created"))) return null;
          const under = c.words("under", "your", "control") ? you : undefined;
          return { event: "create-token", tokens, cause: effect ? "effect" : "any", quantity, match, ...(under ? { under } : {}) };
        });
        if (tokenEvent) return tokenEvent;
      }
      if (effect && verb !== "put") return null;
      const counter = c.isWord("counter", "counters") ? "any" : parseCounterSpec(c);
      if (!counter || c.word("counter", "counters") === null) return null;
      if (!effect && !c.words("would", "be", "put")) return null;
      if (c.word("on") === null) return null;
      const on = parseRecipients(c);
      return on && { event: "put-counters", on, counter, cause: effect ? "effect" : "any", quantity };
    });
    if (generated) return generated;

    const damage = c.attempt((c): ReplacementEvent | null => {
      const passive = c.isWord("damage", "combat", "noncombat");
      const source = passive ? undefined : parseDamageSource(c);
      if (!passive && (!source || !c.words("would", "deal"))) return null;
      const quantity = passive ? undefined : parseQuantity(c) ?? undefined;
      const kind = (c.word("combat", "noncombat") ?? "all") as "all" | "combat" | "noncombat";
      if (c.word("damage") === null) return null;
      if (passive && !c.words("would", "be", "dealt")) return null;
      const event: Extract<ReplacementEvent, { event: "damage" }> = { event: "damage", kind,
        ...(source ? { source } : {}), ...(quantity ? { quantity } : {}) };
      if (c.word("to") !== null) {
        const to = parseRecipients(c);
        if (!to) return null;
        event.to = to;
      }
      return event;
    });
    if (damage) return damage;

    const what = parseEligibleObject(c);
    if (!what) return null;
    // CR 109.4 and 614.1: this exclusion applies to the pre-move object,
    // including an uncontrolled card. Graveyard ownership is independent.
    const excludedController = what.ref === "filter" && what.filter.cls === "card" &&
      c.words("you", "didn't", "control") ? you : undefined;
    if (c.word("would") === null) return null;
    if (excludedController) {
      if (!c.words("be", "put", "into")) return null;
      const to = parseZoneRef(c);
      if (!to || to.zone !== "graveyard" || !to.owner || !c.words("from", "anywhere")) return null;
      return { event: "move-zone", what, from: "anywhere", to, notControlledByBefore: excludedController };
    }
    if (c.word("die") !== null) return { event: "move-zone", what, from: { zone: "battlefield" }, to: { zone: "graveyard" } };
    if (c.words("leave", "the", "battlefield")) return { event: "move-zone", what, from: { zone: "battlefield" } };
    if (c.words("be", "destroyed")) return { event: "destroy", what };
    // CR 608.3, 614.12: entering is being put onto the battlefield, by a
    // resolving permanent spell or otherwise.
    if (c.word("enter") !== null) { c.words("the", "battlefield"); return { event: "move-zone", what, to: { zone: "battlefield" } }; }
    if (!c.words("be", "put", "into") && !c.words("be", "put", "onto")) return null;
    const to = parseZoneRef(c);
    if (!to) return null;
    const event: Extract<ReplacementEvent, { event: "move-zone" }> = { event: "move-zone", what, to };
    if (c.word("from") !== null) {
      const from = c.word("anywhere") !== null ? "anywhere" : parseZoneRef(c);
      if (!from) return null;
      event.from = from;
    }
    return event;
  });
}

export interface ParsedHeader { event: ReplacementEvent; duration?: Duration; condition?: ReplacementInstruction["condition"] }
export function parseHeader(tokens: Token[]): ParsedHeader | null {
  const c = new Cursor(tokens);
  const parsedEvent = parseEvent(c);
  if (!parsedEvent) return null;
  const duration = parseDuration(c) ?? undefined;
  // "would deal damage this turn to …": the recipients follow the duration.
  const recipientAt = c.pos;
  if (duration && parsedEvent.event === "damage" && !parsedEvent.to && c.word("to") !== null) {
    const to = parseRecipients(c);
    if (!to) return null;
    parsedEvent.to = to;
    c.fold(parsedEvent, recipientAt);
  }
  const event = bindWatchedExclusions(parsedEvent);
  if (!event) return null;
  let condition: ReplacementInstruction["condition"];
  // CR 400.7d: the entering permanent's own casting history.
  if (event.event === "move-zone" && event.to?.zone === "battlefield" && !event.from && c.words("and", "it", "wasn't", "cast"))
    condition = { condition: "not", of: { condition: "happened", of: { act: "casts", what: { match: "object", what: eventObject("affected") }, during: "own-cast" } } };
  else if (c.word("while") !== null) {
    // "Your library has no cards in it" is "there are no cards in your library".
    const empty = c.attempt(c => {
      const zone = parseZoneRef(c);
      return zone?.zone === "library" && !zone.position && c.words("has", "no", "cards", "in", "it") ? zone : null;
    });
    const parsed: ReplacementInstruction["condition"] | null = empty
      ? { condition: "count", of: { cls: "card", zone: empty }, comparison: { op: "eq", value: { amount: "fixed", value: 0 } } }
      : parseCondition(c);
    if (!parsed) return null;
    condition = parsed;
  }
  else if (c.words("during", "your", "turn")) condition = { condition: "turn", who: { player: "you" } };
  if (!c.done()) return null;
  return { event, ...(duration ? { duration } : {}), ...(condition ? { condition } : {}) };
}

function bindWatchedExclusions(event: ReplacementEvent): ReplacementEvent | null {
  const bind = (ref: ObjectRef, otherThan: ObjectRef): ObjectRef => {
    if (!("filter" in ref) || !ref.filter.other) return ref;
    const { other: _, ...filter } = ref.filter;
    return { ...ref, filter: { ...filter, otherThan } };
  };
  if (event.event === "move-zone") return { ...event, what: bind(event.what, { ref: "self" }) };
  if (event.event === "put-counters") return { ...event, on: event.on.map(ref => "ref" in ref ? bind(ref, { ref: "self" }) : ref) };
  if (event.event === "damage" && event.source && "filter" in event.source && event.source.filter.other) {
    let otherThan: ObjectRef = { ref: "self" };
    const recipient = event.to?.length === 1 ? event.to[0] : undefined;
    if (recipient && "ref" in recipient) {
      const nominal = event.source.filter.types;
      if ((recipient.ref === "equipped" || recipient.ref === "enchanted")
        && nominal?.length === 1 && nominal[0] === recipient.noun) otherThan = eventObject("recipient");
      else if ("filter" in recipient && nominal?.some(type => recipient.filter.types?.includes(type))) return null;
    }
    return { ...event, source: bind(event.source, otherThan) };
  }
  return event;
}
