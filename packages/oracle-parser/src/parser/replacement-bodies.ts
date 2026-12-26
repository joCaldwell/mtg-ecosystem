// Quantity/token replacement bodies, event-reference matching, and replacement-body anaphor binding.

import type { Amount, CounterSpec, Effect, ObjectFilter, ObjectRef, PlayerRef, ReplacementEvent, ReplacementInstruction, Sentence, TokenSpec } from "../ast.ts";
import type { Token } from "../lexer.ts";
import { carryPrintedPlace } from "../printed/capture.ts";
import { Cursor } from "./cursor.ts";
import type { EffectContext } from "./effects.ts";
import { parseAmount, parseCount, parseCounterSpec, parseObjectRef, parsePlayerRef } from "./refs.ts";
import { predefinedToken } from "./token-spec.ts";
import { type ReplacementBodyParser } from "./replacement.ts";
import { eventObject, eventPlayer, eventQuantity, same, word } from "./replacement-events.ts";

type Change = Extract<ReplacementInstruction["replace"], { replacement: "modify-quantity" }>["change"];
function parseChangedQuantity(c: Cursor): Change | null {
  return c.attempt(c => {
    const times = c.attempt((c): Change | null => {
      const factor = parseCount(c);
      if (factor?.amount !== "fixed" || factor.value < 1 || c.word("times") === null
        || (!c.words("that", "many") && !c.words("that", "much"))) return null;
      return { operation: "multiply", factor: factor.value };
    });
    if (times) return times;
    if (c.word("half") !== null) {
      if (!c.words("that", "many") && !c.words("that", "much") && !c.words("that", "damage")) return null;
      // The explicit rounding phrase is parsed after the repeated unit and
      // recipient. A half change is rejected without that phrase below.
      return { operation: "half", round: "down" };
    }
    const multiplier = c.word("twice", "double", "triple");
    if (multiplier) {
      if (!c.words("that", "much") && !c.words("that", "many") && !c.words("that", "damage")) return null;
      return { operation: "multiply", factor: multiplier === "triple" ? 3 : 2 };
    }
    if (c.words("that", "much") || c.words("that", "many")) {
      if (c.word("plus") === null) return { operation: "set", amount: eventQuantity };
      const amount = parseAmount(c);
      return amount && { operation: "add", amount };
    }
    const amount = c.word("no") !== null ? { amount: "fixed", value: 0 } as const : parseAmount(c);
    return amount && { operation: "set", amount };
  });
}

export function isEventPlayer(ref: PlayerRef, event: ReplacementEvent): boolean {
  const who = "who" in event ? event.who : event.event === "create-token" ? event.under : undefined;
  return Boolean(who && (same(ref, who) || ref.player === "that-player" || ref.player === "the-player" || ref.player === "they"));
}

function isEventObject(ref: ObjectRef, event: ReplacementEvent): boolean {
  if (ref.ref === "it") return true;
  const watched = event.event === "move-zone" || event.event === "destroy" || event.event === "discard" ? event.what : event.event === "damage" ? event.source : undefined;
  if (ref.ref === "that") {
    // Whatever would deal the watched damage is its source (CR 609.7).
    if (event.event === "damage" && watched && ref.filter.cls === "source" && Object.keys(ref.filter).length === 1) return true;
    return Boolean(watched && matchesDefiniteFilter(ref.filter, watched));
  }
  return same(ref, watched);
}

function matchesDefiniteFilter(definite: ObjectFilter, watched: ObjectRef): boolean {
  if (Object.keys(definite).length !== 1) return false;
  const filter: ObjectFilter | undefined = "filter" in watched ? watched.filter : watched.ref === "this" || watched.ref === "enchanted" || watched.ref === "equipped"
    ? ["card", "permanent", "spell", "token"].includes(watched.noun) ? { cls: watched.noun as ObjectFilter["cls"] } : { types: [watched.noun] }
    : undefined;
  if (!filter) return false;
  if (definite.cls) {
    if (filter.cls === definite.cls) return true;
    if (definite.cls === "card") return "nonToken" in filter && filter.nonToken === true;
    if (definite.cls === "permanent") {
      const permanentTypes = ["creature", "artifact", "enchantment", "land", "planeswalker", "battle"];
      if (filter.types?.some(type => permanentTypes.includes(type))) return true;
      // "An artifact or creature you control": only permanents are controlled
      // objects with these types or subtypes (CR 110.1, 110.2).
      const alternatives = filter.allOf?.length === 1 ? filter.allOf[0].anyOf : undefined;
      return Boolean(filter.control && alternatives?.every(alternative => Object.keys(alternative).every(key => key === "types" || key === "subtypes")
        && (alternative.types ?? []).every(type => permanentTypes.includes(type))));
    }
    return false;
  }
  return Boolean(definite.types?.length && definite.types.every(type => filter.types?.includes(type)));
}

export function parseQuantityReplacement(c: Cursor, event: ReplacementEvent): ReplacementInstruction["replace"] | null {
  return c.attempt(c => {
    if (event.event === "gain-life" || event.event === "lose-life") {
      const who = parsePlayerRef(c);
      if (!who || !isEventPlayer(who, event) || c.word(event.event === "gain-life" ? "gain" : "lose", event.event === "gain-life" ? "gains" : "loses") === null) return null;
      // "that much life plus N" puts the unit before the addend.
      const plus = c.attempt((c): Change | null => {
        if (!c.words("that", "much", "life", "plus")) return null;
        const amount = parseAmount(c);
        return amount && { operation: "add", amount };
      });
      const change = plus ?? parseChangedQuantity(c);
      if (!change || change.operation === "half" || (!plus && c.word("life") === null) || !c.done()) return null;
      return { replacement: "modify-quantity", change };
    }
    if (event.event === "draw") {
      const who = parsePlayerRef(c);
      if (who && !isEventPlayer(who, event)) return null;
      if (!who && event.who.player !== "you") return null;
      if (c.word("draw", "draws") === null) return null;
      const change = parseChangedQuantity(c);
      if (!change || change.operation === "half" || c.word("card", "cards") === null || !c.done()) return null;
      return { replacement: "modify-quantity", change };
    }
    if (event.event === "damage") {
      const source = parseObjectRef(c);
      if (!source || !isEventObject(source, event) || c.word("deal", "deals") === null) return null;
      let change = parseChangedQuantity(c);
      if (!change) return null;
      // "double/triple/half that damage" already consumed the damage noun.
      const previous = c.tokens[c.pos - 1];
      if (!word(previous, "damage") && c.word("damage") === null) return null;
      if (change.operation === "half") {
        // CR 107.1a: halving states its rounding ("…, rounded down, to …").
        if (!c.punct(",") || c.word("rounded") === null) return null;
        const round = c.word("up", "down");
        if (round !== "up" && round !== "down") return null;
        change = { operation: "half", round };
        c.punct(",");
      }
      const adjust = c.word("plus", "minus");
      if (adjust) {
        if (change.operation !== "set" || change.amount.amount !== "replacement-event-quantity") return null;
        const amount = parseAmount(c);
        // "minus A plus B" would subtract A only; no such amount is printed.
        if (!amount || (adjust === "minus" && (amount.amount === "plus" || amount.amount === "minus"))) return null;
        change = { operation: adjust === "plus" ? "add" : "subtract", amount };
      }
      if (c.word("to") !== null) {
        // An explicitly repeated recipient must match the watched recipient;
        // redirection is a different operation and is not a quantity change.
        if (!parseRepeatedRecipients(c, event.to)) return null;
      }
      if (!c.done()) return null;
      return { replacement: "modify-quantity", change };
    }
    if (event.event === "put-counters") {
      const actor = parsePlayerRef(c);
      let active = false;
      if (actor) {
        const get = c.word("get", "gets") !== null;
        if (get) {
          if (event.by || event.on.length !== 1 || !same(event.on[0], actor)) return null;
        } else if (!event.by || !(same(actor, event.by) || actor.player === "they") || c.word("put", "puts") === null) return null;
        active = true;
      } else if (c.words("it", "puts")) { if (event.cause !== "effect") return null; active = true; }
      else if (c.word("put") !== null) { if (event.by?.player !== "you") return null; active = true; }
      let change = parseChangedQuantity(c);
      if (!change || !parseRepeatedCounter(c, event.counter)) return null;
      if (c.word("minus") !== null) {
        if (change.operation !== "set" || change.amount.amount !== "replacement-event-quantity") return null;
        const amount = parseAmount(c);
        if (!amount) return null;
        change = { operation: "subtract", amount };
      }
      if (!active && !c.words("are", "put")) return null;
      if (c.word("on") !== null) { if (!parseRepeatedRecipients(c, event.on)) return null; }
      else if (!(event.on.length === 1 && "player" in event.on[0] && actor && same(actor, event.on[0]))) return null;
      if (change.operation === "half") {
        if (!c.punct(",") || c.word("rounded") === null) return null;
        const round = c.word("up", "down");
        if (round !== "up" && round !== "down") return null;
        change = { operation: "half", round };
      }
      if (!c.done()) return null;
      return { replacement: "modify-quantity", change };
    }
    if (event.event === "create-token") {
      let active = false;
      const actor = parsePlayerRef(c);
      if (actor) { if (!isEventPlayer(actor, event) || c.word("create", "creates") === null) return null; active = true; }
      else if (c.words("it", "creates")) { if (event.cause !== "effect") return null; active = true; }
      else if (c.word("create") !== null) { if (event.under?.player !== "you") return null; active = true; }
      const change = parseChangedQuantity(c);
      // Scaling all original tokens preserves each token specification. A
      // flat added number would not identify WHICH tokens to add.
      if (!change || (change.operation !== "multiply" && change.operation !== "half")) return null;
      if (!c.words("of", "those", "tokens") && !c.words("of", "each", "of", "those", "kinds", "of", "tokens")) return null;
      if (!active && !c.words("are", "created")) return null;
      if (change.operation === "half") {
        if (!c.punct(",") || c.word("rounded") === null || c.word(change.round) === null) return null;
      }
      if (!c.done()) return null;
      return { replacement: "modify-quantity", change };
    }
    return null;
  });
}

function parseRepeatedCounter(c: Cursor, counter: CounterSpec | "any"): boolean {
  if (counter !== "any" && counter.type === "energy" && c.attempt(c => c.symbol() === "E" ? true : null)) return true;
  if (c.words("of", "those", "counters") || c.words("of", "each", "of", "those", "kinds", "of", "counters")) return true;
  const repeated = parseCounterSpec(c);
  return repeated !== null && same(repeated, counter) && c.word("counter", "counters") !== null;
}

function parseRepeatedRecipients(c: Cursor, watched: (ObjectRef | PlayerRef)[] | undefined): boolean {
  if (!watched?.length) return false;
  // These definite phrases identify the single affected recipient of the
  // prospective event, even if its eligible set contains different classes.
  if (c.words("that", "permanent", "or", "player") || c.words("that", "player", "or", "permanent"))
    return watched.some(ref => "player" in ref) && watched.some(ref => "ref" in ref);
  const player = parsePlayerRef(c);
  if (player) return watched.every(ref => "player" in ref) && (player.player === "that-player" || player.player === "they" || watched.some(ref => same(ref, player)));
  const object = parseObjectRef(c);
  return Boolean(object && watched.every(ref => "ref" in ref) && (object.ref === "it"
    || (object.ref === "that" && watched.every(ref => "ref" in ref && matchesDefiniteFilter(object.filter, ref)))
    || watched.some(ref => same(ref, object))));
}

/** The predefined tokens "one of each" names: every alternative of the
 * watched token ("a Clue, Food, or Treasure token"), CR 111.10. */
function watchedAlternatives(event: Extract<ReplacementEvent, { event: "create-token" }>): TokenSpec[] | null {
  const { cls, allOf, ...rest } = event.tokens ?? {};
  const alternatives = allOf?.length === 1 && !Object.keys(rest).length && cls === "token" ? allOf[0].anyOf : undefined;
  if (event.match !== "each-token" || !alternatives || Object.keys(allOf![0]).length !== 1) return null;
  const named: TokenSpec[] = [];
  for (const { subtypes, ...other } of alternatives) {
    const token = subtypes?.length === 1 && !Object.keys(other).length ? predefinedToken(subtypes[0]) : undefined;
    if (!token) return null;
    named.push({ predefined: token });
  }
  return named;
}

export function parseTokenReplacement(tokens: Token[], event: ReplacementEvent, ctx: EffectContext, parseBody: ReplacementBodyParser): ReplacementInstruction["replace"] | null {
  if (event.event !== "create-token") return null;
  const c = new Cursor(tokens);
  const actor = parsePlayerRef(c);
  let active = c.word("create", "creates") !== null;
  if (active && !(actor ? isEventPlayer(actor, event) : event.under?.player === "you")) return null;
  if (actor && !active) return null;
  if (active && c.words("one", "of", "each")) {
    const named = c.done() ? watchedAlternatives(event) : null;
    return named && { replacement: "replace-token-specs", tokens: named };
  }
  const augment = c.words("those", "tokens", "plus");
  let payload = tokens.slice(c.pos);
  if (!active) {
    if (!word(payload[payload.length - 2], "are") || !word(payload[payload.length - 1], "created")) return null;
    payload = payload.slice(0, -2);
  }
  if (augment && (word(payload[0], "a") || word(payload[0], "an")) && word(payload[1], "additional"))
    payload = payload.filter((_, index) => index !== 1);
  const create: Token = { kind: "word", value: "create", raw: "create", possessive: false };
  const body = new Cursor([create, ...payload]);
  const parsed = parseBody(body, { modalOptions: ctx.modalOptions });
  if (!body.done() || parsed?.length !== 1 || parsed[0].condition) return null;
  // One matching token becomes one of each named token.
  const [together] = parsed[0].steps;
  if (!augment && parsed[0].steps.length === 1 && together.effect === "simultaneous" && !together.optional && event.match === "each-token") {
    const each: TokenSpec[] = [];
    for (const step of together.steps) {
      if (step.effect !== "create-token" || step.optional || step.duration || step.forEach || step.who || "copyOf" in step.token
        || step.count.amount !== "fixed" || step.count.value !== 1) return null;
      each.push(step.token);
    }
    return { replacement: "replace-token-specs", tokens: each };
  }
  if (parsed[0].steps.length !== 1) return null;
  const step = parsed[0].steps[0];
  if (step.effect !== "create-token" || step.optional || step.duration || step.forEach || "copyOf" in step.token) return null;
  // The total event quantity is used only for the additional/replacement
  // token count; it does not multiply an unspecified original token kind.
  const count = step.count.amount === "that-much" ? eventQuantity : step.count;
  if (count.amount !== "fixed" && count.amount !== "replacement-event-quantity") return null;
  return augment ? { replacement: "augment-tokens", count, token: step.token }
    : { replacement: "replace-token-spec", count, token: step.token };
}

const ANAPHORIC_REFS = new Set(["it", "them", "that", "rest", "related", "copy-result", "choice-result", "trigger-event-object", "from-pool"]);
const ANAPHORIC_PLAYERS = new Set(["that-player", "they", "the-player", "chosen-player", "that-player-or-controller"]);
const ANAPHORIC_AMOUNTS = new Set(["that-much", "that-number", "event-quantity", "dice-result", "vote-count"]);
const ANAPHORIC_WORDS = new Set(["their", "its-owner", "that-player"]);
/** Any reference whose antecedent lies outside the instruction itself,
 * wherever it occurs (including inside granted or delayed abilities). */
export function containsAnaphor(value: unknown): boolean {
  if (typeof value === "string") return ANAPHORIC_WORDS.has(value);
  if (Array.isArray(value)) return value.some(containsAnaphor);
  if (!value || typeof value !== "object") return false;
  const node = value as Record<string, unknown>;
  if (typeof node.ref === "string" && ANAPHORIC_REFS.has(node.ref)) return true;
  if (typeof node.player === "string" && ANAPHORIC_PLAYERS.has(node.player)) return true;
  if (typeof node.amount === "string" && ANAPHORIC_AMOUNTS.has(node.amount)) return true;
  if (node.recipient === "they" || node.other === true) return true;
  return Object.values(node).some(containsAnaphor);
}

/** Only known direct instructions are rebound here. Traversing arbitrary
 * JSON would incorrectly capture pronouns inside quoted or delayed abilities. */
export function bindBody(body: Sentence[], event: ReplacementEvent): Sentence[] | null {
  const bindObject = (ref: ObjectRef): ObjectRef | null => {
    if ((event.event === "move-zone" || event.event === "destroy" || event.event === "discard") && isEventObject(ref, event)) return eventObject("affected");
    if (event.event === "damage" && event.to?.length === 1 && "ref" in event.to[0]) {
      const recipient = event.to[0];
      if (same(ref, recipient) || (ref.ref === "it" && !event.source)
        || (ref.ref === "that" && matchesDefiniteFilter(ref.filter, recipient))) return eventObject("recipient");
    }
    if (ref.ref === "it" || ref.ref === "them" || ref.ref === "that") return null;
    return ref;
  };
  const bindPlayer = (ref: PlayerRef): PlayerRef | null => {
    if (ref.player === "group") {
      const members: PlayerRef[] = [];
      for (const member of ref.members) {
        const bound = bindPlayer(member);
        if (!bound) return null;
        members.push(bound);
      }
      return { ...ref, members };
    }
    // "each other player": the contrasted player may be the event's own.
    if (ref.player === "filtered" && ref.filter.other) return null;
    if (ref.player === "controller" || ref.player === "owner") {
      const of = bindObject(ref.of);
      return of && { ...ref, of };
    }
    if (ref.player === "that-player" || ref.player === "the-player" || ref.player === "they") {
      if (isEventPlayer(ref, event)) return carryPrintedPlace(ref, eventPlayer("actor"));
      if (event.event === "damage" && event.to?.length === 1 && "player" in event.to[0]) return carryPrintedPlace(ref, eventPlayer("recipient"));
      return null;
    }
    return ref;
  };
  let quantityStillUnambiguous = event.event !== "move-zone" && event.event !== "lose-game" && event.event !== "discard";
  const bindAmount = (amount: Amount): Amount | null => {
    if (amount.amount === "that-much") return quantityStillUnambiguous ? eventQuantity : null;
    if (amount.amount === "that-number") return null;
    // The general amount grammar historically supplies a default rounding
    // direction. Replacement bodies accept halves only through the explicit
    // quantity grammar above, which requires the printed rounding clause.
    if (amount.amount === "half") return null;
    if (amount.amount === "twice") {
      const of = bindAmount(amount.of);
      return of && { ...amount, of };
    }
    if (amount.amount === "plus" || amount.amount === "minus") {
      const a = bindAmount(amount.a), b = bindAmount(amount.b);
      return a && b && { ...amount, a, b };
    }
    if (amount.amount === "attribute" || amount.amount === "counter-count") {
      const ref = amount.amount === "attribute" ? amount.of : amount.on;
      const bound = "ref" in ref ? bindObject(ref) : bindPlayer(ref);
      if (!bound) return null;
      if (amount.amount === "attribute") return "ref" in bound ? { ...amount, of: bound } : null;
      return { ...amount, on: bound };
    }
    return amount;
  };
  // "Sacrifice that many permanents", "exiles that many cards from the top of
  // their library": only how many, and the acting player's own library, come
  // from the event.
  const bindCounted = (ref: ObjectRef): ObjectRef | null => {
    if (ref.ref !== "filter") return null;
    const { zone, ...filter } = ref.filter;
    const own = zone && !Array.isArray(zone) && "owner" in zone && zone.owner === "their" ? { ...zone, owner: undefined } : zone;
    const count = bindAmount(ref.count);
    return count && !containsAnaphor(filter) && !containsAnaphor(own) ? { ...ref, count } : null;
  };
  const output: Sentence[] = [];
  for (const sentence of body) {
    if (sentence.condition || sentence.otherwise || sentence.bindings) return null;
    const steps: Effect[] = [];
    for (const step of sentence.steps) {
      // A printed duration limits a continuous effect of the replacement.
      if (step.optional || step.forEach || (step.duration && step.effect !== "gain-abilities" && step.effect !== "pump")) return null;
      // An instruction that refers to nothing of the watched event is
      // complete as printed and needs no binding.
      // Tokens created in place of tokens stay with the dedicated production.
      const free = !containsAnaphor(step) && !(event.event === "create-token" && JSON.stringify(step).includes('"effect":"create-token"'));
      switch (step.effect) {
        case "regenerate": case "gain-abilities": case "pump": {
          if (event.event !== "destroy") { if (!free) return null; steps.push(step); quantityStillUnambiguous = false; break; }
          if (!("ref" in step.what)) return null;
          const what = bindObject(step.what);
          if (!what) return null;
          steps.push({ ...step, what }); break;
        }
        case "exile": case "return-to-hand": case "move-zone": case "reveal": {
          if (event.event === "damage" && step.effect === "exile" && !free) {
            const what = bindCounted(step.what), who = step.who && bindPlayer(step.who);
            if (!what || step.who && !who) return null;
            steps.push({ ...step, what, ...(who && { who }) }); quantityStillUnambiguous = false; break;
          }
          if (event.event !== "move-zone" && event.event !== "destroy" && event.event !== "discard") { if (!free) return null; steps.push(step); quantityStillUnambiguous = false; break; }
          const what = bindObject(step.what);
          if (!what) return null;
          steps.push({ ...step, what }); break;
        }
        // "Reveal ~ and shuffle it into its owner's library instead" (CR 614.1a, 701.24c).
        case "shuffle-into-library": {
          if (event.event !== "move-zone") { if (!free) return null; steps.push(step); quantityStillUnambiguous = false; break; }
          const what: ObjectRef[] = [];
          for (const ref of step.what) { const bound = bindObject(ref); if (!bound) return null; what.push(bound); }
          steps.push({ ...step, what }); break;
        }
        case "sacrifice": {
          if (free) { steps.push(step); quantityStillUnambiguous = false; break; }
          const what = bindCounted(step.what), who = bindPlayer(step.who);
          if (!what || !who) return null;
          steps.push({ ...step, who, what }); quantityStillUnambiguous = false; break;
        }
        case "create-token":
          // Replacing a token's characteristics must retain the originating
          // creation modifiers. The dedicated token production owns it.
          if (event.event === "create-token") return null;
          if ("copyOf" in step.token) return null;
          { const count = bindAmount(step.count); if (!count) return null;
            const who = step.who && bindPlayer(step.who); if (step.who && !who) return null;
            steps.push({ ...step, count, ...(who && { who }) }); quantityStillUnambiguous = false; } break;
        case "draw": case "gain-life": case "lose-life": case "mill":
          { const amount = bindAmount(step.amount); if (!amount) return null;
            const who = bindPlayer(step.who); if (!who) return null;
            steps.push({ ...step, who, amount }); quantityStillUnambiguous &&= amount === eventQuantity; } break;
        case "put-counters":
          if (event.event !== "move-zone" && event.event !== "draw" && event.event !== "damage") { if (!free) return null; steps.push(step); quantityStillUnambiguous = false; break; }
          { const on = bindObject(step.on); if (!on) return null;
            const count = bindAmount(step.count); if (!count) return null;
            const who = step.who && bindPlayer(step.who); if (step.who && !who) return null;
            steps.push({ ...step, on, count, ...(who && { who }) }); quantityStillUnambiguous &&= count === eventQuantity; } break;
        default:
          if (!free) return null;
          steps.push(step); quantityStillUnambiguous = false;
      }
    }
    output.push({ steps });
  }
  return output;
}
