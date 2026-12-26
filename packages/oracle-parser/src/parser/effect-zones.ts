// Zone-change, board-state, counter, library, reveal, and look step parsers.

import type { Amount, CounterSpec, Effect, ObjectFilter, ObjectRef, PlayerRef, ZoneRef } from "../ast.ts";
import { singularize } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { liftCardExileCounters, parseDefiniteCardExileCounters, parseExileCounters, parseExileUntil } from "./linked-exile.ts";
import { parseBattlefieldEntryDetails, hasExplicitSourceZone } from "./entry.ts";
import { parseDivisionTargets } from "./quantity-ops.ts";
import { parseOnePile } from "./piles.ts";
import { parseSearchZones } from "./search.ts";
import { parseContextualLibraryPlacement, parseLibraryDepth, parseSameLibraryPlacement, parseSplitPairMember } from "./library-placement.ts";
import { parseCounterChoice } from "./counter-choices.ts";
import { disjointPools } from "./filter-lists.ts";
import { parseRemoveCountedCounters } from "./counter-anaphora.ts";
import { parsePlacementChoice } from "./placement-choices.ts";
import { parseExceptFor } from "./filter-exceptions.ts";
import { parseTheOther } from "./quantified-selections.ts";
import { parseInvertedBattlefieldMove } from "./inverted-moves.ts";
import { parseHalfOwnLibrary } from "./half-amounts.ts";
import { parseAmount, parseCondition, parseCounterSpec, parseEqualTo, parseFilter, parseObjectRef, parseCardExtraction, parsePlayerRef, parseZoneRef, parseResumedFilterQualifiers } from "./refs.ts";
import { type StepParser, parseActor, parseObjectRefList, transactionalStep } from "./effect-core.ts";

export const parseDestroy: StepParser = transactionalStep((c) => {
  if (c.word("destroy") === null) return null;
  const refs = parseObjectRefList(c);
  if (!refs) return null;
  return refs.map((what): Effect => ({ effect: "destroy", what }));
});

export const parseExile: StepParser = transactionalStep((c, ctx) => {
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

export const parseCounterSpell: StepParser = transactionalStep((c) => {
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

export const parseReturn: StepParser = transactionalStep((c, ctx) => {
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

export const parseTapUntap: StepParser = transactionalStep((c, ctx) => {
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

export const parseSacrifice: StepParser = transactionalStep((c, ctx) => {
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
  // "a creature and a planeswalker of their choice": one of each.
  const both = !chosenBy && what.ref === "filter" ? c.attempt((c): Effect[] | null => {
    if (c.word("and") === null || !c.isWord("a", "an")) return null;
    const other = parseObjectRef(c);
    if (other?.ref !== "filter" || !c.words("of", "their", "choice")) return null;
    return [what, other].map(what => ({ effect: "sacrifice", who, what, chosenBy: c.alias(who) }));
  }) : null;
  if (both) return both;
  return [{ effect: "sacrifice", who, what, ...(chosenBy ? { chosenBy } : {}) }];
});

export const parseDiscard: StepParser = transactionalStep((c, ctx) => {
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

export const parseMill: StepParser = transactionalStep((c, ctx) => {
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

export const parsePut: StepParser = transactionalStep((c, ctx) => {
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
      const listed = c.punct(",") && c.isWord("one");
      if (c.word("and") === null && !listed) return null;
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

export function parseCounterGroup(c: Cursor): Extract<Effect, { effect: "put-counters" }>[] | null {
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

export const parseSearch: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "search", "searches");
  if (!who) return null;
  const zones = parseSearchZones(c);
  if (!zones) return null;
  if (c.word("for") === null) return null;
  const start = c.pos;
  // "any card" is a card with no quality stated.
  const what = c.words("any", "card") ? c.mark({ ref: "filter" as const, filter: c.mark({ cls: "card" as const }, start), count: { amount: "fixed" as const, value: 1 } }, start)
    : parseCardExtraction(c);
  if (!what) return null;
  return [{ effect: "search", who, zones, for: what }];
});

export const parseShuffle: StepParser = transactionalStep((c, ctx) => {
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
export const parseTopOfShuffledLibrary: StepParser = transactionalStep((c, ctx) => {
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

export const parseReveal: StepParser = transactionalStep((c, ctx) => {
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

export const parseLook: StepParser = transactionalStep((c, ctx) => {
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

export const parseRemoveCounters: StepParser = transactionalStep((c) => {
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
