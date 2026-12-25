// Player references, qualifiers, possessives, and chosen players.

import { parseLabeledPlayers } from "./friend-or-foe.ts";
import type { Comparison, PlayerFilter, PlayerRef } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { parseCandidateZoneHistory } from "./conditions.ts";
import { parseDamageHistoryPredicate } from "./history-filters.ts";
import { parseComparativePlayerQualifier } from "./comparatives.ts";
import { parseDefiniteMostPlayer, parseMostPlayerQualifier } from "./player-most.ts";
import { parseEachOtherPlayer, parseOrThatObjectsController, parseOrThatPlayer, parseRelationalPlayer } from "./player-refs.ts";
import { parsePrecedingActionQualifier } from "./player-actors.ts";
import { parseEventResultPlayerQualifier, parseSearchedPlayerQualifier } from "./event-outcomes.ts";
import { parseVotedForQualifier } from "./votes.ts";
import { parseCounterSpec, parseZoneRef, targetSelectionProvenance } from "./refs.ts";
import { parseAmount, parseComparison, parseCount, parsePossessiveObject } from "./ref-amounts.ts";
import { parseRelationObject } from "./ref-filter-heads.ts";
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
 * the candidate object's controller is the recipient of that damage
 * history (CR 108.4, 120.3). Only the passive recipient reading is a
 * description of the controller; other relatives stay unsupported. */
export function parseWhoseControllerQualifier(c: Cursor): PlayerFilter | null {
  return c.attempt((c): PlayerFilter | null => {
    if (!c.words("whose", "controller")) return null;
    if (c.word("was") === null && !c.words("has", "been")) return null;
    const damageHistory = parseDamageHistoryPredicate(c, { parseRelationObject, parsePlayerRef });
    return damageHistory?.role === "recipient" ? { damageHistory } : null;
  });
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
    const most = parseMostPlayerQualifier(c, { parseFilter }, base);
    if (most) return most;
    const damageHistory = c.attempt(c => {
      const history = parseDamageHistoryPredicate(c, { parseRelationObject, parsePlayerRef });
      return history?.role === "recipient" ? history : null;
    });
    if (damageHistory) return { damageHistory };
    if (c.words("other", "than")) {
      const otherThan = parsePlayerBase(c);
      if (c.isWord("with", "who")) return null;
      return otherThan && { otherThan };
    }
    // "Each opponent attacking that player" (CR 506.2, 508.1b).
    if (c.word("attacking") !== null) {
      const attackingPlayer = parsePlayerBase(c);
      return attackingPlayer && ["you", "that-player", "enchanted-player"].includes(attackingPlayer.player) ? { attackingPlayer } : null;
    }
    const comparative = parseComparativePlayerQualifier(c, { parseAmount, parseCount, parseFilter, parsePlayerRef });
    if (comparative) return comparative;
    const precedingAction = parsePrecedingActionQualifier(c);
    if (precedingAction) return precedingAction;
    const eventResults = parseEventResultPlayerQualifier(c, { parseComparison, parseFilter, parseObjectRef });
    if (eventResults) return eventResults;
    const zoneChangeHistory = parseCandidateZoneHistory(c, CONDITION_GRAMMAR);
    if (zoneChangeHistory) return { zoneChangeHistory };
    const searched = parseSearchedPlayerQualifier(c, parseZoneRef);
    if (searched) return searched;
    const votedFor = parseVotedForQualifier(c, { parsePlayerRef });
    if (votedFor) return votedFor;
    // "Who cast a spell this turn" / "who attacked with a creature this
    // turn": at least one such completed action in the period.
    const castHistory = c.attempt((c): PlayerFilter | null => {
      const start = c.pos;
      if (c.words("who", "cast", "a") || c.words("who", "cast", "an")) {
        const what = parseFilter(c);
        return what?.cls === "spell" && c.words("this", "turn")
          ? { castHistory: c.mark({ what, during: "this-turn" as const }, start) } : null;
      }
      if (!c.words("who", "attacked", "with", "a")) return null;
      const attackers = parseFilter(c);
      return attackers && Object.keys(attackers).length === 1 && attackers.types?.length === 1 && attackers.types[0] === "creature"
        && c.words("this", "turn") ? { attackHistory: c.mark({ with: attackers, during: "this-turn" as const }, start) } : null;
    });
    if (castHistory) return castHistory;
    const chose = parseChoseOption(c);
    if (chose) return chose;
    // CR 119.3: "who lost life this turn" is any life-loss event that turn.
    const lifeChange = c.attempt(c => {
      if (c.word("who") === null) return null;
      const change = c.word("gained", "lost");
      // "who lost 3 or more life this turn": the turn's total against a bound.
      const comparison = change && !c.isWord("life") ? parseComparison(c) : null;
      if (!change || (comparison === null && !c.isWord("life")) || !c.words("life", "this", "turn")) return null;
      return { lifeChange: { change: change as "gained" | "lost", during: "this-turn" as const, ...(comparison ? { comparison } : {}) } };
    });
    if (lifeChange) return lifeChange;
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
    const keys = Object.keys(qualifier) as (keyof PlayerFilter)[];
    if (keys.some(key => filter[key] !== undefined)) (filter.allOf ??= []).push(qualifier);
    else Object.assign(filter, qualifier);
  }
  return Object.keys(filter).length ? filter : null;
}

export function parsePlayerRef(c: Cursor): PlayerRef | null {
  return c.attempt(c => {
    const labeled = parseLabeledPlayers(c);
    if (labeled) return labeled;
    const other = parseEachOtherPlayer(c);
    const base = other?.base ?? parsePlayerBase(c);
    if (!base) return null;
    const filter = parsePlayerQualifiers(c, base);
    if (other) return { player: "filtered", base, filter: { ...other.filter, ...filter } };
    return filter ? { player: "filtered", base, filter } : base;
  });
}

/** "target opponent chosen at random": the game picks the target (CR 601.2c). */
function randomTarget(c: Cursor): { random?: true } {
  return c.words("chosen", "at", "random") ? { random: true } : {};
}

function parsePlayerBase(c: Cursor): PlayerRef | null {
  return c.attempt((c): PlayerRef | null => {
    const target = c.peek();
    const chosen = parseChosenPlayer(c);
    if (chosen) return chosen;
    // CR 101.4: "the next player in the chosen direction", "the nearest
    // opponent in the last chosen direction".
    const inDirection = c.attempt((c): PlayerRef | null => {
      if (c.word("the") === null) return null;
      const seat = c.words("next", "player") ? "next-player" : c.words("nearest", "opponent") ? "nearest-opponent" : null;
      if (!seat || !c.words("in", "the")) return null;
      const direction = c.word("last") !== null ? "last-chosen" : "chosen";
      return c.words("chosen", "direction") ? { player: "in-direction", seat, direction } : null;
    });
    if (inDirection) return inDirection;
    if (c.words("a", "player")) return { player: "a-player" };
    if (c.words("your", "team")) return { player: "your-team" };
    if (c.words("each", "player")) return { player: "each-player" };
    if (c.words("each", "opponent")) return { player: "each-opponent" };
    // "each of your opponents" / "one of your opponents": the same players as
    // "each opponent" / "an opponent" (CR 102.2-3).
    if (c.words("each", "of", "your", "opponents")) return { player: "each-opponent" };
    if (c.attempt(c => c.words("each", "of", "that") && c.possessive("player") !== null
      && c.word("opponents") !== null ? true : null))
      return { player: "each-opponent-of", of: { player: "that-player" } };
    // "each of its controller's opponents" (Bounty Board).
    const opponentsOf = c.attempt((c): PlayerRef | null => {
      if (!c.words("each", "of")) return null;
      const of = parsePossessivePlayer(c);
      return of && of.player === "controller" && c.word("opponents") !== null ? { player: "each-opponent-of", of } : null;
    });
    if (opponentsOf) return opponentsOf;
    if (c.words("one", "of", "your", "opponents")) return { player: "an-opponent" };
    if (c.words("target", "player")) return { player: "target-player", ...randomTarget(c), ...targetSelectionProvenance(target) };
    if (c.words("target", "opponent")) return { player: "target-opponent", ...randomTarget(c), ...targetSelectionProvenance(target) };
    // "another target player": one more target word whose player differs from
    // a contrasted one (an earlier target, the trigger's player). The contrast
    // stays unresolved, exactly as PlayerFilter.other. A bare "another player"
    // keeps the readings of its own contexts (see parseTriggerPlayer).
    if (c.isWord("another") && c.peek(1)?.kind === "word" && (c.peek(1) as { value: string }).value === "target") {
      c.pos++;
      const targetWord = c.peek();
      c.pos++;
      const noun = c.word("player", "opponent");
      if (!noun) return null;
      return { player: "filtered", base: { player: noun === "player" ? "target-player" : "target-opponent", ...targetSelectionProvenance(targetWord) }, filter: { other: true } };
    }
    if (c.words("an", "opponent")) return { player: "an-opponent" };
    if (c.words("that", "player")) return parseOrThatObjectsController(c, parsePossessiveObject) ?? { player: "that-player" };
    // "that opponent" is the same contextual reference as "that player"; its
    // antecedent was introduced as an opponent (CR 102.2–3), nothing more.
    if (c.words("that", "opponent")) return { player: "that-player" };
    const definite = parseDefiniteMostPlayer(c, { parseFilter });
    if (definite) return definite;
    if (c.words("those", "players")) return { player: "those-players" };
    if (c.words("the", "player", "who", "has", "the", "initiative"))
      return { player: "the-initiative-holder" };
    if (c.words("the", "player")) {
      // Definite descriptions such as "the player with the most life" are
      // not this bare contextual reference and must retain their qualifier.
      if (c.isWord("who", "whose", "with", "to")) return null;
      return { player: "the-player" };
    }
    // CR 726.1: the player who is the monarch.
    if (c.words("the", "monarch")) return { player: "the-monarch" };
    if (c.word("they") !== null) return { player: "they" };
    if (c.words("defending", "player")) return { player: "defending-player" };
    // CR 506.2: the active player during the combat phase.
    if (c.words("the", "attacking", "player") || c.words("that", "attacking", "player") || c.words("attacking", "player"))
      return { player: "attacking-player" };
    // CR 303.4b,e: an enchanted player is not this Aura's controller.
    // "Enchant opponent" (a separate line) already restricts what the Aura can
    // enchant, so "enchanted opponent" is the same player as "enchanted player".
    if (c.words("enchanted", "player") || c.words("enchanted", "opponent")) return { player: "enchanted-player" };
    if (c.word("you") !== null) return c.mark({ player: "you" }, c.pos - 1);
    const relational = parseRelationalPlayer(c, parseObjectRef);
    if (relational) return relational;
    const of = parsePossessiveObject(c);
    if (of) {
      const relation = c.word("controller", "owner");
      if (relation === "controller") {
        const dependent = parseOrThatPlayer(c, of);
        if (dependent) return dependent;
      }
      if (relation) return { player: relation as "controller" | "owner", of };
    }
    return c.fail("player");
  });
}

export function parsePossessivePlayer(c: Cursor): PlayerRef | null {
  return c.attempt(c => {
    const chosen = parseChosenPlayer(c, true);
    if (chosen) return chosen;
    const dependent = c.attempt(c => {
      const of = parsePossessiveObject(c);
      if (!of) return null;
      const relation = c.possessive("controller", "owner");
      return relation ? { player: relation as "controller" | "owner", of } : null;
    });
    if (dependent) return dependent;
    if (c.attempt(c => c.word("enchanted") !== null && c.possessive("player", "opponent") !== null ? true : null))
      return { player: "enchanted-player" };
    if (c.attempt(c => c.word("defending") !== null && c.possessive("player") !== null ? true : null))
      return { player: "defending-player" };
    if (c.word("your") !== null) return c.mark({ player: "you" }, c.pos - 1);
    if (c.word("their") !== null) return { player: "they" };
    const target = c.peek();
    if (c.word("target") !== null) {
      if (c.possessive("player") !== null) return { player: "target-player", ...targetSelectionProvenance(target) };
      if (c.possessive("opponent") !== null) return { player: "target-opponent", ...targetSelectionProvenance(target) };
      return null;
    }
    if (c.word("that") !== null && c.possessive("player", "opponent") !== null) return { player: "that-player" };
    // CR 725.1: the monarch is a designation one player holds at a time.
    if (c.attempt(c => c.word("the") !== null && c.possessive("monarch") !== null ? true : null)) return { player: "the-monarch" };
    if (c.word("the") !== null && c.possessive("player") !== null) return { player: "the-player" };
    if (c.word("an") !== null && c.possessive("opponent") !== null) return { player: "an-opponent" };
    if (c.word("each") !== null) {
      if (c.possessive("player") !== null) return { player: "each-player" };
      if (c.possessive("opponent") !== null) return { player: "each-opponent" };
    }
    return null;
  });
}

/** CR607.1c/607.2d includes both self-linked and separate printed choices.
 * Preserve the choice kind and recency; neither supplies its origin link.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
function parseChosenPlayer(c: Cursor, possessive = false): PlayerRef | null {
  return c.attempt(c => {
    if (c.word("the") === null) return null;
    const last = c.word("last") !== null;
    if (c.word("chosen") === null || (possessive ? c.possessive("player") : c.word("player")) === null) return null;
    return { player: "chosen-player", choice: { choice: "chosen-value", category: "player", which: last ? "last-chosen" : "chosen" } };
  });
}
