// Player references, qualifiers, possessives, and chosen players.

import type { Comparison, ObjectRef, PlayerFilter, PlayerRef } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { parseHappenedPlayerQualifier } from "./happened.ts";
import { parseComparativePlayerQualifier } from "./comparatives.ts";
import { parseSuperlative } from "./player-most.ts";
import { parsePrecedingActionQualifier } from "./player-actors.ts";
import { parseEventResultPlayerQualifier } from "./event-outcomes.ts";
import { parseVotedForQualifier } from "./votes.ts";
import { parseCounterSpec, targetSelectionProvenance } from "./refs.ts";
import { parseAmount, parseComparison, parseCount, parsePossessiveObject } from "./ref-amounts.ts";
import { parseFilter } from "./ref-filters.ts";
import { parseObjectRef } from "./ref-objects.ts";
import { CONDITION_GRAMMAR } from "./ref-conditions.ts";

// ---------------------------------------------------------------------------
// Player refs
// ---------------------------------------------------------------------------

/** A filtered target keeps the target selector from its base; eligibility
 * never changes when or by whom that target is chosen (CR 115.1). */
export function isTargetedPlayerRef(ref: PlayerRef): boolean {
  if (ref.player === "group") return ref.members.some(isTargetedPlayerRef);
  return ref.player === "filtered" ? isTargetedPlayerRef(ref.base)
    : ref.player === "target-player" || ref.player === "target-opponent";
}
export function isPluralPlayerRef(ref: PlayerRef): boolean {
  if (ref.player === "group") return true;
  if ((ref.player === "target-player" || ref.player === "target-opponent") && ref.count) return true;
  return ref.player === "filtered" ? isPluralPlayerRef(ref.base)
    : ref.player === "each-player" || ref.player === "each-opponent" || ref.player === "each-opponent-of" || ref.player === "those-players";
}

/** "whose controller was dealt combat damage by this creature this turn":
 * what happened describes the candidate object's controller (CR 108.4). */
export function parseWhoseControllerQualifier(c: Cursor): PlayerFilter | null {
  return c.attempt(c => c.words("whose", "controller") ? parseHappenedPlayerQualifier(c, CONDITION_GRAMMAR, true) : null);
}

/** "who chose war" after a player noun: the named option that player picked. */
function parseChoseOption(c: Cursor): PlayerFilter | null {
  return c.attempt((c): PlayerFilter | null => {
    const start = c.pos;
    if (!c.words("who", "chose")) return null;
    const token = c.peek();
    // A determiner or quantity starts a chosen object or number, not an option word.
    if (token?.kind !== "word" || token.possessive || !/^[a-z]+$/.test(token.raw)
      || ["a", "an", "the", "that", "this", "those", "one", "any", "each", "no", "not", "to", "it", "them"].includes(token.value)) return null;
    c.pos++;
    return { choseOption: c.mark({ option: token.value }, start) };
  });
}

/** "Creatures controlled by players who chose war": each creature's own
 * controller is one of the players the description admits. */
export function parseControlledByChoosers(c: Cursor): PlayerFilter | null {
  return c.attempt((c): PlayerFilter | null => {
    if (!c.words("controlled", "by", "players")) return null;
    return parseChoseOption(c);
  });
}

/** Each candidate supplies the hand/life/control subject, and is the actor
 * of an event outcome ("who didn't discard a card this way"). */
function parsePlayerQualifier(c: Cursor, base?: PlayerRef): PlayerFilter | null {
  return c.attempt(c => {
    const most = parseSuperlative(c, { parseFilter }, base);
    if (most) return most;
    // "Opponents being attacked", "opponents you're attacking": right now.
    if (c.words("being", "attacked")) return { beingAttacked: {} };
    if (c.words("you're", "attacking")) return { beingAttacked: { by: c.mark({ player: "you" }, c.pos - 2, c.pos - 1) } };
    if (c.words("other", "than")) {
      const otherThan = readPlayer(c);
      if (c.isWord("with", "who")) return null;
      return otherThan && { otherThan };
    }
    // "Each opponent attacking that player" (CR 506.2, 508.1b).
    if (c.word("attacking") !== null) {
      const attackingPlayer = readPlayer(c);
      return attackingPlayer && ["you", "that-player", "enchanted-player"].includes(attackingPlayer.player) ? { attackingPlayer } : null;
    }
    const comparative = parseComparativePlayerQualifier(c, { parseAmount, parseCount, parseFilter, parsePlayerRef });
    if (comparative) return comparative;
    const precedingAction = parsePrecedingActionQualifier(c);
    if (precedingAction) return precedingAction;
    const eventResults = parseEventResultPlayerQualifier(c, { parseComparison, parseFilter, parseObjectRef });
    if (eventResults) return eventResults;
    const happened = parseHappenedPlayerQualifier(c, CONDITION_GRAMMAR);
    if (happened) return happened;
    const votedFor = parseVotedForQualifier(c, { parsePlayerRef });
    if (votedFor) return votedFor;
    const chose = parseChoseOption(c);
    if (chose) return chose;
    // "who doesn't control an Elf" is "who controls no Elves".
    const controlsNone = c.attempt(c => {
      if (c.word("who") === null || c.word("doesn't", "don't") === null || c.word("control") === null || c.word("a", "an") === null) return null;
      const filter = parseFilter(c);
      return filter && { controls: { filter, comparison: { op: "eq" as const, value: { amount: "fixed" as const, value: 0 } } } };
    });
    if (controlsNone) return controlsNone;
    const controls = c.attempt(c => {
      if (c.word("who") === null || c.word("control", "controls") === null) return null;
      let comparison: Comparison | null;
      if (c.word("no") !== null) comparison = { op: "eq", value: { amount: "fixed", value: 0 } };
      else if (c.word("a", "an") !== null) comparison = { op: "ge", value: { amount: "fixed", value: 1 } };
      else {
        const exact = c.isWord("exactly");
        comparison = parseComparison(c);
        // A bare plural count has context-sensitive English scope. Support
        // only an explicit bound or "exactly" until that grammar is modeled.
        if (comparison?.op === "eq" && !exact) return null;
      }
      const filter = comparison && parseFilter(c);
      return filter && comparison ? { controls: { filter, comparison } } : null;
    });
    if (controls) return controls;
    // "whose life total is less than half their starting life total" (CR 119.1).
    const lifeTotal = c.attempt(c => {
      if (!c.words("whose", "life", "total", "is")) return null;
      const comparison = parseComparison(c);
      return comparison && { lifeTotal: comparison };
    });
    if (lifeTotal) return lifeTotal;
    if (c.word("with") === null && !(c.word("who") !== null && c.word("has", "have") !== null)) return null;
    const comparison: Comparison | null = c.word("no") !== null
      ? { op: "eq", value: { amount: "fixed", value: 0 } } : parseComparison(c);
    if (!comparison) return null;
    if (c.word("life") !== null) return { lifeTotal: comparison };
    if (c.word("card", "cards") !== null && c.words("in", "hand")) return { handSize: comparison };
    const counter = c.isWord("counter", "counters") ? "any" : parseCounterSpec(c);
    if (counter && c.word("counter", "counters") !== null) return { counterConstraints: [{ counter, comparison }] };
    return null;
  });
}

/** Every eligibility clause after a player noun; null when there is none. */
export function parsePlayerQualifiers(c: Cursor, base?: PlayerRef): PlayerFilter | null {
  const filter: PlayerFilter = {};
  for (;;) {
    const qualifier = c.attempt(c => {
      c.word("and");
      return parsePlayerQualifier(c, base);
    });
    if (!qualifier) break;
    if (filter.happened && qualifier.happened) {
      filter.happened.push(...qualifier.happened);
      continue;
    }
    const keys = Object.keys(qualifier) as (keyof PlayerFilter)[];
    if (keys.some(key => filter[key] !== undefined)) (filter.allOf ??= []).push(qualifier);
    else Object.assign(filter, qualifier);
  }
  return Object.keys(filter).length ? filter : null;
}

/** A player and everything said of them: "each other player who lost life". */
export function parsePlayerRef(c: Cursor): PlayerRef | null {
  return c.attempt(c => {
    const player = readPlayer(c);
    if (!player) return null;
    const base = player.player === "filtered" ? player.base : player;
    const filter = parsePlayerQualifiers(c, base);
    if (!filter) return player;
    return { player: "filtered", base, filter: player.player === "filtered" ? { ...player.filter, ...filter } : filter };
  });
}

/** "Your", "that player's", "its controller's": the same phrase as an owner. */
export function parsePossessivePlayer(c: Cursor): PlayerRef | null {
  return readPlayer(c, true);
}

/** Determiner, noun, player. Monarch: CR 726.1; attacking player: 506.2;
 * "that opponent" is that player, whose antecedent was introduced as an
 * opponent (102.2-3); an enchanted player is not the Aura's controller
 * (303.4b, e), and "enchant opponent" already restricts who that can be. */
const PLAYERS = {
  a: { player: "a-player" }, an: { opponent: "an-opponent" }, each: { player: "each-player", opponent: "each-opponent" },
  that: { player: "that-player", opponent: "that-player" }, those: { players: "those-players" },
  the: { monarch: "the-monarch", player: "the-player" }, your: { team: "your-team" },
  defending: { player: "defending-player" }, enchanted: { player: "enchanted-player", opponent: "enchanted-player" },
  attacking: { player: "attacking-player" }, "the attacking": { player: "attacking-player" }, "that attacking": { player: "attacking-player" },
  "the active": { player: "active-player" },
} as const;

/** Determiner and noun, or pronoun; `possessive` reads the phrase as an owner. */
function readPlayer(c: Cursor, possessive = false): PlayerRef | null {
  const noun = <N extends string>(c: Cursor, ...nouns: N[]): N | null => (possessive ? c.possessive(...nouns) : c.word(...nouns)) as N | null;
  return c.attempt((c): PlayerRef | null => readTargetPlayer(c, noun, possessive) ?? readEachPlayer(c, noun) ?? readThePlayer(c, noun, possessive)
    ?? c.attempt((c): PlayerRef | null => {
      for (const [lead, nouns] of Object.entries(PLAYERS)) {
        const named = c.attempt(c => c.words(...lead.split(" ")) ? noun(c, ...Object.keys(nouns)) : null);
        if (!named) continue;
        // "The player with the most life" must keep its qualifier.
        if (named === "player" && lead === "the" && !possessive && c.isWord("who", "whose", "with", "to")) return null;
        const player = { player: (nouns as Record<string, string>)[named] } as PlayerRef;
        // CR 608.2d: "an opponent" is already the controller's choice.
        if (lead === "an" && !possessive) c.words("of", "your", "choice");
        return lead === "that" && named === "player" && !possessive ? readEither(c, player) : player;
      }
      return null;
    })
    ?? (c.word(possessive ? "your" : "you") !== null ? c.mark({ player: "you" }, c.pos - 1) : null)
    ?? (c.word(possessive ? "their" : "they") !== null ? { player: "they" } : null)
    ?? c.attempt((c): PlayerRef | null => {
      const of = parsePossessiveObject(c);
      const relation = of && noun(c, "controller", "owner");
      return !relation ? null : possessive ? { player: relation, of } : readEither(c, { player: relation, of });
    })
    ?? c.fail("player"));
}

type Nouns = <N extends string>(c: Cursor, ...nouns: N[]) => N | null;

/** "Target player", "another target opponent": one more target word whose
 * player differs from a contrasted one (an earlier target, the trigger's
 * player); the contrast stays unresolved, as PlayerFilter.other. "Chosen at
 * random": the game picks the target (CR 601.2c). */
function readTargetPlayer(c: Cursor, noun: Nouns, possessive: boolean): PlayerRef | null {
  return c.attempt((c): PlayerRef | null => {
    const another = c.word("another") !== null;
    const target = c.peek();
    const named = c.word("target") !== null ? noun(c, "player", "opponent") : null;
    if (!named) return null;
    const random = !possessive && !another && c.words("chosen", "at", "random");
    const base: PlayerRef = { player: `target-${named}`, ...(random ? { random } : {}), ...targetSelectionProvenance(target) };
    return another ? { player: "filtered", base, filter: { other: true } } : base;
  });
}

/** "Each other player", "each friend", "each of its controller's opponents",
 * "one of your opponents" (the same players as "an opponent", CR 102.2-3). */
function readEachPlayer(c: Cursor, noun: Nouns): PlayerRef | null {
  return c.attempt((c): PlayerRef | null => {
    const one = c.word("one") !== null;
    if (!one && c.word("each") === null) return null;
    if (c.word("of") !== null) {
      const of = readPlayer(c, true);
      if (!of || noun(c, "opponents") === null) return null;
      return of.player === "you" ? { player: one ? "an-opponent" : "each-opponent" }
        : !one && (of.player === "controller" || of.player === "that-player") ? { player: "each-opponent-of", of } : null;
    }
    if (one) return null;
    const other = c.word("other") !== null;
    const named = other ? noun(c, "player", "opponent") : noun(c, "friend", "foe");
    return named && { player: "filtered", base: { player: named === "opponent" ? "each-opponent" : "each-player" },
      filter: named === "friend" || named === "foe" ? { friendOrFoe: named } : { other: true } };
  });
}

/** One player the words single out. */
function readThePlayer(c: Cursor, noun: Nouns, possessive: boolean): PlayerRef | null {
  return c.attempt((c): PlayerRef | null => {
    // CR 607.1c, 607.2d: a self-linked or separately printed choice. Its kind
    // and recency are kept; neither supplies its origin link.
    const chosen = c.attempt((c): PlayerRef | null => {
      if (c.word("the") === null) return null;
      const which = c.word("last") !== null ? "last-chosen" : "chosen";
      return c.word("chosen") !== null && noun(c, "player") !== null ? { player: "chosen-player", choice: { choice: "chosen-value", category: "player", which } } : null;
    });
    if (chosen || possessive || c.word("the") === null) return chosen;
    // CR 101.4: "the nearest opponent in the last chosen direction".
    const seat = c.words("next", "player") ? "next-player" : c.words("nearest", "opponent") ? "nearest-opponent" : null;
    if (seat) {
      if (!c.words("in", "the")) return null;
      const direction = c.word("last") !== null ? "last-chosen" : "chosen";
      return c.words("chosen", "direction") ? { player: "in-direction", seat, direction } : null;
    }
    // "The owner of target creature" (CR 108.3-4) names one player only if one
    // object is meant: "the owner of each card" would name several.
    const relation = c.word("owner", "controller") as "owner" | "controller" | null;
    if (relation) {
      const of = c.word("of") !== null ? parseObjectRef(c) : null;
      return of && singleObject(of) ? { player: relation, of } : null;
    }
    if (c.word("player") === null) return null;
    if (c.words("who", "has", "the", "initiative")) return { player: "the-initiative-holder" };
    if (c.words("whose", "turn", "it", "is")) return { player: "active-player" };
    const filter = parseSuperlative(c, { parseFilter }, { player: "the-player" });
    return filter && { player: "definite", filter };
  });
}

/** "That player or that planeswalker's controller", or the reverse: the one
 * player implied by a single player-or-object antecedent (Blightning), not a
 * second participant. */
function readEither(c: Cursor, player: PlayerRef): PlayerRef {
  return c.attempt((c): PlayerRef | null => {
    if (c.word("or") === null || !c.isWord("that")) return null;
    const of = player.player === "that-player" ? parsePossessiveObject(c) : player.player === "controller" && c.words("that", "player") ? player.of : null;
    if (of?.ref !== "that" || of.plural || player.player === "that-player" && c.word("controller") === null) return null;
    return { player: "that-player-or-controller", of };
  }) ?? player;
}

function singleObject(of: ObjectRef): boolean {
  switch (of.ref) {
    case "it": case "self": case "this": case "equipped": case "enchanted": return true;
    case "that": return !of.plural;
    case "related": case "choice-result": return of.number === "singular";
    case "target": return of.count.amount === "fixed" && of.count.value === 1;
    default: return false;
  }
}
