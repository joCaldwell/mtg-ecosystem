// Shared reference grammar entry points plus zones, durations, and counters.
// Children: ref-amounts.ts (amounts/comparisons), ref-filter-heads.ts (nominals/relations),
// ref-filters.ts (filter expressions), ref-filter-qualifiers.ts (postfix qualifiers),
// ref-players.ts (player refs), ref-objects.ts (object refs), ref-conditions.ts (conditions).

import type { CounterSpec, Duration, TargetSelection, ZoneRef } from "../ast.ts";
import type { Token } from "../lexer.ts";
import { ZONES, singularize } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parsePossessivePlayer } from "./ref-players.ts";
import { parseObjectRef } from "./ref-objects.ts";
import { parseCondition } from "./ref-conditions.ts";

export { parseCount, parseAmount, parseAmountAdjustment, parsePossessiveObject, parseEqualTo, parseComparison } from "./ref-amounts.ts";
export { canonicalSubtype, hoistSelectionPool, parseAbilityHead, parseObjectRelationPredicate } from "./ref-filter-heads.ts";
export { parseFilter, parseEachFilter, parsePooledEachFilter } from "./ref-filters.ts";
export { isTargetedPlayerRef, isPluralPlayerRef, parsePlayerQualifiers, parsePlayerRef, parsePossessivePlayer } from "./ref-players.ts";
export { parseObjectSelection, parseCardExtraction, parseObjectRef, parseResumedFilterQualifiers } from "./ref-objects.ts";
export { parseCondition } from "./ref-conditions.ts";

/** Mint an identity from the actual target word, or the keyword action that
 * stands for it (CR 701.66a), never the cursor offset of a
 * sliced phrase or the structure of its filter. CR 601.2c distinguishes target
 * occurrences even when their filters are identical.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function targetSelectionProvenance(token: Token | undefined): TargetSelection {
  return token?.kind === "word" && !token.possessive && ["target", "targets", "earthbend"].includes(token.value) && token.provenance
    ? { selectionId: `${token.provenance.sourceId}:${token.provenance.index}` } : {};
}

// ---------------------------------------------------------------------------
// Zones
// ---------------------------------------------------------------------------

export const PLURAL_PERSONAL_ZONES: Record<string, string> = { hand: "hands", graveyard: "graveyards", library: "libraries" };

/** "the battlefield", "your graveyard", "its owner's hand", "a graveyard" … */
export function parseZoneRef(c: Cursor): ZoneRef | null {
  return c.attempt((c): ZoneRef | null => {
    const positioned = c.attempt((c): ZoneRef | null => {
      c.word("the");
      const position = c.word("top", "bottom");
      if (!position || c.word("of") === null) return null;
      const zone = parseZoneRef(c);
      if (zone?.zone !== "library" || zone.position) return null;
      return { ...zone, position: position as "top" | "bottom" };
    });
    if (positioned) return positioned;
    if (c.words("the", "battlefield")) return { zone: "battlefield" };
    if (c.words("the", "command", "zone") || c.words("command", "zone")) return { zone: "command" };
    let owner: ZoneRef["owner"];
    const dependent = c.attempt(c => {
      const who = parsePossessivePlayer(c);
      // Retain the established compact spelling for "its owner's" below.
      if (who?.player === "owner" && who.of.ref === "it") return null;
      return who && ["controller", "owner", "enchanted-player", "chosen-player", "defending-player"].includes(who.player) ? who : null;
    });
    const quantified = dependent ? null : parseQuantifiedPersonalZone(c);
    if (quantified) return quantified;
    if (dependent) owner = dependent;
    else if (c.word("your") !== null) owner = "your";
    else if (c.word("their") !== null || c.word("its") !== null) {
      // "their owner's hand" / "its owner's graveyard"
      if (c.possessive("owner", "owners") !== null) owner = "its-owner";
      else owner = "their";
    } else if (c.attempt((c) => (c.word("an") !== null && c.possessive("opponent") !== null ? true : null)))
      owner = "an-opponent";
    else if (c.attempt((c) => (c.word("each") !== null && c.possessive("opponent") !== null ? true : null)))
      owner = "each-opponent";
    else if (c.attempt((c) => (c.word("each") !== null && c.possessive("player") !== null ? true : null)))
      owner = "each-player";
    else if (c.attempt((c) => (c.word("that") !== null && c.possessive("player") !== null ? true : null)))
      owner = "that-player";
    // "the bottom of that library": the personal zone already named, whose
    // owner is the player referent "that player" would name.
    else if (c.attempt((c) => (c.word("that") !== null && c.isWord("library") ? true : null)))
      owner = "that-player";
    else if (c.attempt((c) => (c.word("the") !== null && c.possessive("player") !== null ? true : null)))
      owner = { player: "the-player" };
    else if (c.isWord("target")) {
      const targeted = parsePossessivePlayer(c);
      if (!targeted || (targeted.player !== "target-player" && targeted.player !== "target-opponent")) return null;
      owner = targeted;
    }
    // "a player's graveyard": whichever player's it is (CR 400.1); a later
    // "that player" is that owner, so the player stays a named participant.
    else if (c.attempt((c) => (c.word("a") !== null && c.possessive("player") !== null ? true : null)))
      owner = { player: "a-player" };
    else if (c.word("a", "an", "any") !== null) owner = "any";
    else if (c.word("the") !== null) owner = undefined;
    const zoneWord = c.anyWord();
    if (!zoneWord) return null;
    const zone = singularize(zoneWord.value);
    if (!ZONES.has(zone)) return c.fail("zone");
    return { zone: zone as ZoneRef["zone"], owner };
  });
}

/** CR 400.1: each player has their own library, hand and graveyard, so a
 * quantified zone phrase quantifies over those players. Pooled ("all
 * graveyards"), distributive ("each graveyard") and same-zone ("a single
 * graveyard") readings stay distinct; grammatical number must agree.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
function parseQuantifiedPersonalZone(c: Cursor): ZoneRef | null {
  return c.attempt((c): ZoneRef | null => {
    let owner: ZoneRef["owner"];
    let plural: boolean;
    if (c.word("all") !== null) { owner = c.possessive("opponents") !== null ? "all-opponents" : (c.possessive("players"), "all-players"); plural = true; }
    else if (c.word("each") !== null) { owner = "each-player"; plural = false; }
    else if (c.words("a", "single")) { owner = "any-single"; plural = false; }
    else if (c.word("your") !== null && c.possessive("opponents") !== null) { owner = "all-opponents"; plural = true; }
    else return null;
    const zone = c.word(...(plural ? ["graveyards", "libraries", "hands"] : ["graveyard", "library", "hand"]));
    return zone ? { zone: singularize(zone) as ZoneRef["zone"], owner } : null;
  });
}

// ---------------------------------------------------------------------------
// Durations
// ---------------------------------------------------------------------------

/** "during its controller's next turn" / "during your next combat phase":
 * the rule applies only while that player's next turn or combat phase is
 * taking place. */
export function parseNextPeriodOf(c: Cursor): Duration | null {
  return c.attempt((c): Duration | null => {
    if (c.word("during") === null) return null;
    const who = parsePossessivePlayer(c);
    if (!who || c.word("next") === null) return null;
    if (c.word("turn") !== null) return { duration: "during-next-turn-of", who };
    if (c.word("combat") === null) return null;
    c.word("phase");
    return { duration: "during-next-combat-of", who };
  });
}

export function parseDuration(c: Cursor): Duration | null {
  return c.attempt((c): Duration | null => {
    const nextOf = parseNextPeriodOf(c);
    if (nextOf) return nextOf;
    // CR 611.2a and 511.2 distinguish beginning an end step, ending combat,
    // and cleanup of the next turn; these boundaries must not be collapsed.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    if (c.words("until", "the", "end", "of", "your", "next", "turn") || c.words("until", "end", "of", "your", "next", "turn"))
      return { duration: "end-of-your-next-turn" };
    if (c.words("until", "your", "next", "end", "step") || c.words("until", "the", "beginning", "of", "your", "next", "end", "step"))
      return { duration: "your-next-end-step" };
    if (c.words("until", "your", "next", "upkeep") || c.words("until", "the", "beginning", "of", "your", "next", "upkeep")) return { duration: "your-next-upkeep" };
    const untilEvent = c.attempt((c): Duration | null => {
      if (c.word("until") === null) return null;
      if (c.words("you", "exile", "another", "card", "with")) {
        const source = parseObjectRef(c);
        return source && (source.ref === "self" || source.ref === "this")
          ? { duration: "until-next-linked-exile", who: { player: "you" }, source } : null;
      }
      const what = parseObjectRef(c);
      if ((what?.ref === "self" || what?.ref === "this") && c.words("leaves", "the", "battlefield"))
        return { duration: "until-leaves-battlefield", what };
      if (!what || (what.ref !== "self" && what.ref !== "this") || !c.words("is", "cast", "from")) return null;
      const from = parseZoneRef(c);
      return from && { duration: "until-cast", what, from };
    });
    if (untilEvent) return untilEvent;
    if (c.words("until", "end", "of", "combat")) return { duration: "end-of-combat" };
    if (c.words("until", "end", "of", "turn")) return { duration: "end-of-turn" };
    if (c.words("until", "your", "next", "turn")) return { duration: "your-next-turn" };
    if (c.words("this", "turn")) return { duration: "this-turn" };
    if (c.words("this", "combat")) return { duration: "this-combat" };
    if (c.words("for", "the", "rest", "of", "the", "game")) return { duration: "rest-of-game" };
    if (c.words("for", "as", "long", "as") || c.words("as", "long", "as")) {
      const condition = parseCondition(c);
      if (!condition) return null;
      return { duration: "as-long-as", condition };
    }
    return c.fail("duration");
  });
}

// ---------------------------------------------------------------------------
// Counters
// ---------------------------------------------------------------------------

/** "+1/+1", "-1/-1", "charge", "first strike" … (the words before "counter"). */
export function parseCounterSpec(c: Cursor): CounterSpec | null {
  return c.attempt((c): CounterSpec | null => {
    const pt = c.attempt((c): string | null => {
      const s1 = c.punct("+") ? "+" : c.punct("-") ? "-" : null;
      if (!s1) return null;
      const n1 = c.number();
      if (n1 === null || !c.punct("/")) return null;
      const s2 = c.punct("+") ? "+" : c.punct("-") ? "-" : null;
      if (!s2) return null;
      const n2 = c.number();
      if (n2 === null) return null;
      return `${s1}${n1}/${s2}${n2}`;
    });
    if (pt) return { type: pt };

    // Named counter: words until "counter(s)". Allow up to three words.
    const words: string[] = [];
    for (let i = 0; i < 3; i++) {
      if (c.isWord("counter", "counters")) break;
      const w = c.anyWord();
      if (!w) return null;
      // A counter kind is a name, never a function word: "two of its
      // counters" and "those counters" refer to counters, they do not name one.
      if (["and", "or", "a", "an", "any", "no", "different", "more", "fewer", "of", "its", "their", "his", "her", "your",
        "the", "this", "that", "these", "those", "each", "all", "other", "another", "on", "from", "with", "to", "target"].includes(w.value)) return null;
      words.push(w.value);
    }
    if (words.length === 0 || !c.isWord("counter", "counters")) return c.fail("counter type");
    return { type: words.join(" ") };
  });
}
