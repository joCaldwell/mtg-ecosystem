// Player-resource, damage, token, choice, mana, keyword-action, copy, and dice step parsers.

import type { Amount, DamageTarget, Effect, ObjectRef, PlayerRef, TokenSpec } from "../ast.ts";
import { canonicalSubtypeName } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parseCostList, parseEnergyPayment } from "./costs.ts";
import { parseStatedPayment } from "./amount-payments.ts";
import { parseAddManaEffect } from "./mana.ts";
import { parseAttackedRecipient } from "./combat.ts";
import { parseTokenSpec } from "./token-spec.ts";
import { parseNamedOptions, parseValueChoice } from "./choices.ts";
import { parseStackCopy, parseChooseNewTargets } from "./stack-copy.ts";
import { parseDiceRoll } from "./dice.ts";
import { parseDivisionTargets } from "./quantity-ops.ts";
import { disjointPools } from "./pooled-counts.ts";
import { parseDistributiveDamage } from "./quantified-selections.ts";
import { parseKickCount } from "./history-units.ts";
import { withinEmblem } from "./emblem-scope.ts";
import { deferredHalf, parseHalfOwnLife, parseThirdOwnLife, resolveRoundingHere } from "./half-amounts.ts";
import { splitsSharedScope } from "./shared-scope.ts";
import { parseAmount, parseAmountAdjustment, parseCount, parseCounterSpec, parseEqualTo, parseFilter, parseObjectRef, parseObjectSelection, parsePlayerRef, isTargetedPlayerRef, isPluralPlayerRef, targetSelectionProvenance } from "./refs.ts";
import { parsePaidCosts } from "./paid-costs.ts";
import { type EffectContext, type StepParser, followsEarlierSentence, parseActor, parseAnnouncementTime, parseObjectRefList, transactionalStep } from "./effect-core.ts";
import { parseGainedAbilities, parseTokenSpecLike } from "./effect-modifiers.ts";

export const parseDraw: StepParser = transactionalStep((c, ctx) => {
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
      return { amount: "happened", of: { act: "deal-damage", other: { role: "recipient", thing: { match: "object", what: to } }, under: { player: "they" },
        measure: "amount", during: "this-turn" } } satisfies Amount;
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
export const parseGet: StepParser = transactionalStep((c, ctx) => {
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

export const parseChoose: StepParser = transactionalStep((c, ctx, options) => {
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

export const parseDamage: StepParser = transactionalStep((c, ctx) => {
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

export const parseCreateToken: StepParser = transactionalStep((c, ctx) => {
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

export const parseScrySurveil: StepParser = transactionalStep((c, ctx) => {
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
export const parseKeywordAction: StepParser = transactionalStep((c, ctx) => {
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

export const parsePay: StepParser = transactionalStep((c, ctx) => {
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

export const parseAddMana: StepParser = transactionalStep((c, ctx) => {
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

export const parseLifeGainLoss: StepParser = transactionalStep((c, ctx) => {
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
      ? { amount: "happened", of: { act: "lose-life", who, measure: "amount", during: { entryOf: { ref: "it" } } } } : parseEqualTo(c) ?? sharedTrailingAmount(c, ctx);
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

export const parseStackCopyStep: StepParser = transactionalStep((c, ctx) => {
  const effect = parseStackCopy(c, ctx.lastPlayer, ctx.stackCopyInput);
  if (!effect) return null;
  ctx.lastPlayer = effect.who;
  return [effect];
});

export const parseChooseNewTargetsStep: StepParser = transactionalStep((c, ctx) => {
  const effect = parseChooseNewTargets(c, ctx.lastPlayer);
  if (!effect) return null;
  ctx.lastPlayer = effect.who;
  return [effect];
});

export const parseGameOutcome: StepParser = transactionalStep((c, ctx) => {
  const wins = c.attempt(c => {
    const who = parseActor(c, ctx, "win", "wins");
    return who && c.words("the", "game") ? who : null;
  });
  if (wins) return [{ effect: "win-game", who: wins }];
  const who = parseActor(c, ctx, "lose", "loses");
  return who && c.words("the", "game") ? [{ effect: "lose-game", who }] : null;
});

export const parseRoll: StepParser = transactionalStep((c, ctx) => {
  const effect = parseDiceRoll(c, { parseAmount, parseCount, parsePlayerRef }, { previousActor: ctx.lastPlayer, allowRollAgain: ctx.allowRollAgain });
  if (!effect) return null;
  if ("who" in effect) ctx.lastPlayer = effect.who;
  return [effect];
});
