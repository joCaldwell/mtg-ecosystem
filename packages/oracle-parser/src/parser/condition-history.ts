// Turn and game-history conditions: combat, damage, casting, zone changes, life, energy, and search history.

import type { Comparison, Condition, GroupConstraint, ObjectFilter, ObjectRef, PhaseName, PlayerFilter, PlayerRef, ZoneRef } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import { parseGroupConstraint } from "./selection-constraints.ts";
import { parseExcludedOrigin } from "./zone-origins.ts";
import { type ConditionGrammar, negated, one, parseComparison, zero } from "./conditions.ts";
import { hasFilterZone } from "./condition-state.ts";

export function parseSearchHistory(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const who = g.parsePlayerRef(c);
    if (!who || c.word("search", "searched", "searches") === null) return null;
    const zone = g.parseZoneRef(c);
    if (!zone || zone.position || !c.words("this", "way")) return null;
    if (["hand", "library", "graveyard"].includes(zone.zone) && zone.owner === undefined) return null;
    return { condition: "searched-zone", who, zone, scope: "this-way" };
  });
}

function parseHistorySubject(c: Cursor, g: ConditionGrammar): { who: PlayerRef; negate: boolean } | null {
  return c.attempt(c => {
    if (c.word("you've") !== null) return { who: { player: "you" }, negate: false };
    const who = g.parsePlayerRef(c);
    if (!who) return null;
    const negate = c.word("haven't", "hasn't", "didn't") !== null || c.words("have", "not") || c.words("has", "not") || c.words("did", "not");
    if (!negate) c.word("have", "has", "did");
    return { who, negate };
  });
}

function parseHistoryPeriod(c: Cursor): "this-turn" | "this-combat" | null {
  return c.attempt(c => {
    if (c.words("this", "turn")) return "this-turn";
    if (c.words("this", "combat")) return "this-combat";
    return null;
  });
}

/** "Last turn" is the whole turn before the current one, whoever's it was;
 * it is not "your last turn" or "since your last turn". */
function parseLookbackPeriod(c: Cursor): "this-turn" | "this-combat" | "last-turn" | null {
  return c.attempt(c => c.words("last", "turn") && !c.isWord("ended") ? "last-turn" as const : null) ?? parseHistoryPeriod(c);
}

export function parseHistoricalObject(c: Cursor, g: ConditionGrammar): ObjectRef | null {
  return c.attempt(c => {
    const what = g.parseObjectRef(c);
    // Generic quantified nouns belong to event-count predicates. They cannot
    // silently become one particular historical object.
    return what && ["self", "this", "it", "them", "that", "enchanted", "equipped"].includes(what.ref) ? what : null;
  });
}

function parsePastNegation(c: Cursor): boolean {
  if (c.word("didn't", "hasn't", "haven't") !== null) return true;
  c.word("did", "has", "have");
  return c.word("not") !== null;
}

export function parseCombatHistory(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    // CR 508.1b: passive "you've been attacked this step" (declared as an attacker's target).
    if (c.words("you've", "been", "attacked", "this", "step")) return { condition: "was-attacked", who: { player: "you" }, during: "this-step" };
    const player = c.attempt((c): Condition | null => {
      const who = c.word("you've") !== null ? { player: "you" as const } : g.parsePlayerRef(c);
      if (!who) return null;
      const negate = parsePastNegation(c);
      if (c.word("attacked", ...(negate ? ["attack"] : [])) === null) return null;
      const defending = negate ? null : c.attempt(c => {
        const defending = g.parsePlayerRef(c);
        const own = who.player === "you" ? "your" : "their";
        return defending && c.words("during", own, "last", "turn") ? defending : null;
      });
      if (defending) return { condition: "attacked-player", who, defending, during: "own-last-turn" };
      let withFilter: ObjectFilter | undefined;
      let groupConstraints: GroupConstraint[] | undefined;
      let attackerCount: Comparison | undefined;
      if (c.word("with") !== null) {
        const article = c.word("a", "an") !== null;
        // "attacked with three or more creatures": a count of the attackers (CR 508.1a).
        const count = article || negate ? null : c.attempt(c => {
          const comparison = parseComparison(c, g);
          return comparison && (comparison.op === "ge" || comparison.op === "gt" || comparison.op === "le") ? comparison : null;
        });
        if (count) attackerCount = count;
        const filter = g.parseFilter(c);
        if (!filter) return null;
        withFilter = filter;
        // "attacked with creatures with total power 6 or greater" (pack
        // tactics): a total over the creatures attacked with, not each one.
        const total = !article && !negate && c.isWord("with") ? parseGroupConstraint(c, c => parseComparison(c, g)) : null;
        if (total?.constraint === "attribute-sum") groupConstraints = [total];
        else if (total) return null;
      }
      const during = parseHistoryPeriod(c);
      return during && negated({ condition: "attacked", who, during, ...(withFilter ? { with: withFilter } : {}),
        ...(attackerCount ? { count: attackerCount } : {}),
        ...(groupConstraints ? { groupConstraints } : {}) }, negate);
    });
    if (player) return player;
    const what = parseHistoricalObject(c, g);
    if (!what) return null;
    const passive = c.attempt((c): Condition | null => {
      const copula = c.word("was", "wasn't");
      if (!copula) return null;
      const negate = copula === "wasn't" || c.word("not") !== null;
      if (c.word("blocked") === null) return null;
      const during = parseHistoryPeriod(c);
      return during && negated({ condition: "combat-action-history", what, action: "was-blocked", during }, negate);
    });
    if (passive) return passive;
    const negate = parsePastNegation(c);
    const verb = c.word("attacked", "blocked", ...(negate ? ["attack", "block"] : []));
    if (!verb) return null;
    const action = verb === "attack" ? "attacked" : verb === "block" ? "blocked" : verb;
    if (action !== "attacked" && action !== "blocked") return null;
    let join: "and" | "or" | undefined;
    let second: "attacked" | "blocked" | undefined;
    if (c.isWord("and", "or")) {
      const parsed = c.attempt((c): { conjunction: "and" | "or"; action: string } | null => {
        const conjunction = c.word("and", "or");
        const other = c.word("attacked", "blocked", ...(negate ? ["attack", "block"] : []));
        if (!other || (conjunction !== "and" && conjunction !== "or")) return null;
        return { conjunction, action: other === "attack" ? "attacked" as const : other === "block" ? "blocked" as const : other };
      });
      if (parsed) {
        if (parsed.action !== "attacked" && parsed.action !== "blocked") return null;
        if (negate && parsed.conjunction === "and") return null;
        join = parsed.conjunction;
        second = parsed.action;
      }
    }
    const during = parseHistoryPeriod(c) ?? c.attempt(c => {
      if (c.word("during") === null) return null;
      const lastTurnOf = parseHistoryOwner(c, g);
      return lastTurnOf && c.words("last", "turn") ? { lastTurnOf } : null;
    });
    if (!during) return null;
    const first: Condition = { condition: "combat-action-history", what, action, during };
    return negated(second ? { condition: join === "and" ? "all-of" : "any-of", conditions: [first,
      { condition: "combat-action-history", what, action: second, during },
    ] } : first, negate);
  });
}

function parseHistoryOwner(c: Cursor, g: ConditionGrammar): PlayerRef | null {
  return c.attempt(c => c.word("your") !== null ? { player: "you" } : g.parsePossessivePlayer?.(c) ?? null);
}

function parseDamageRecipient(c: Cursor, g: ConditionGrammar): PlayerRef | ObjectRef | null {
  return c.attempt(c => {
    const player = g.parsePlayerRef(c);
    if (player) {
      // An existential recipient is one player, not the summed damage of all
      // players matching a collective description.
      return ["each-player", "each-opponent", "all-opponents", "opponents"].includes(player.player) ? null : player;
    }
    const what = g.parseObjectRef(c);
    if (!what || what.ref === "each" || what.ref === "them") return null;
    if (what.ref === "filter" && (what.count?.amount !== "fixed" || what.count.value !== 1)) return null;
    return what;
  });
}

function parseDamageQuantity(c: Cursor, g: ConditionGrammar): {
  comparison: Comparison; quantity: "positive-event" | "total"; damage?: "combat" | "noncombat"; excess?: true;
} | null {
  return c.attempt(c => {
    const comparison = parseComparison(c, g);
    // CR 120.10: "excess damage" is a property of a damage event to a
    // creature, planeswalker or battle; only the bare existential form.
    const excess = !comparison && c.word("excess") !== null;
    const damage = c.word("combat", "noncombat") as "combat" | "noncombat" | null;
    if (c.word("damage") === null) return null;
    return { comparison: comparison ?? { op: "gt", value: zero }, quantity: comparison ? "total" : "positive-event",
      ...(damage ? { damage } : {}), ...(excess ? { excess: true as const } : {}) };
  });
}

/** CR 120.3–4, 120.8, 608.2i: damage history does not test life totals or
 * marked damage. Prefix amounts sum damage to/from one matched referent. */
export function parseDamageHistory(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    type History = Extract<Condition, { condition: "damage-history" }>;
    let source: ObjectRef | undefined;
    let to: ObjectRef | PlayerRef | undefined;
    let negate = false;
    let quantity: ReturnType<typeof parseDamageQuantity>;
    const front = c.attempt(c => {
      const amount = parseDamageQuantity(c, g);
      if (!amount || c.word("was") === null || !c.words("dealt", "to")) return null;
      const recipient = parseDamageRecipient(c, g);
      return recipient && { amount, recipient };
    });
    if (front) { quantity = front.amount; to = front.recipient; }
    else {
      const active = c.attempt(c => {
        const what = parseHistoricalObject(c, g);
        if (!what || what.ref === "them") return null;
        const negative = parsePastNegation(c);
        if (c.word("dealt", ...(negative ? ["deal"] : [])) === null) return null;
        return { what, negative };
      });
      if (active) { source = active.what; negate = active.negative; }
      else {
        if (c.word("you've") !== null) {
          to = { player: "you" };
          if (c.word("been") === null) return null;
        } else {
          const recipient = parseDamageRecipient(c, g);
          if (!recipient) return null;
          to = recipient;
          if (c.word("wasn't", "weren't") !== null) negate = true;
          else if (c.word("was", "were") !== null) negate = c.word("not") !== null;
          else if (c.word("hasn't", "haven't") !== null) { negate = true; if (c.word("been") === null) return null; }
          else if (c.word("has", "have") !== null) { negate = c.word("not") !== null; if (c.word("been") === null) return null; }
          else return null;
        }
        if (c.word("dealt") === null) return null;
      }
      quantity = parseDamageQuantity(c, g);
      if (!quantity) return null;
      if (source && c.word("to") !== null) {
        const recipient = parseDamageRecipient(c, g);
        if (!recipient) return null;
        to = recipient;
      }
    }
    let during: History["during"] | null = null;
    // "Hasn't dealt damage yet": no period, the source's whole existence as
    // this object (CR 400.7). Only the printed negative active form.
    if (source && negate && quantity.quantity === "positive-event" && !quantity.damage && !to && c.word("yet") !== null) during = "object-lifetime";
    for (let part = 0; part < 2 && during !== "object-lifetime"; part++) {
      if (!during && c.isWord("this", "last")) during = parseLookbackPeriod(c);
      else if (!source && c.word("by") !== null) {
        const object = g.parseObjectRef(c);
        if (!object || object.ref === "each" || object.ref === "them" ||
          (object.ref === "filter" && (object.count?.amount !== "fixed" || object.count.value !== 1))) return null;
        source = object;
      } else break;
    }
    if (!during || (quantity.excess && (!to || "player" in to))) return null;
    return negated({ condition: "damage-history", ...quantity, ...(source ? { source } : {}), ...(to ? { to } : {}), during }, negate);
  });
}

export function parseCastObjectHistory(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const active = c.attempt(c => {
      const contractedPerfect = c.word("you've") !== null;
      const who = contractedPerfect ? { player: "you" as const } : g.parsePlayerRef(c);
      if (!who) return null;
      const hasPastAuxiliary = contractedPerfect || c.isWord("didn't", "hasn't", "haven't", "did", "has", "have");
      const negate = parsePastNegation(c);
      if (c.word("cast") === null) return null;
      const what = parseHistoricalObject(c, g);
      if (what && g.purpose === "unless" && !hasPastAuxiliary)
        return c.fail("represented optional casting action");
      return what && { what, by: who, negate };
    });
    let what: ObjectRef;
    let by: PlayerRef | undefined;
    let negate: boolean;
    if (active) ({ what, by, negate } = active);
    else {
      const object = parseHistoricalObject(c, g);
      if (!object) return null;
      what = object;
      if (c.word("wasn't", "weren't") !== null) negate = true;
      else if (c.word("was", "were") !== null) negate = c.word("not") !== null;
      else return null;
      if (c.word("cast") === null) return null;
      if (c.word("by") !== null) {
        const actor = g.parsePlayerRef(c);
        if (!actor) return null;
        by = actor;
      }
    }
    let from: ZoneRef | undefined;
    const notFrom = parseExcludedOrigin(c, g.parseZoneRef);
    if (!notFrom && c.word("from") !== null) {
      const origin = g.parseZoneRef(c);
      if (!origin) return null;
      from = origin;
    }
    let when: { phase: PhaseName; whose: PlayerRef } | undefined;
    if (c.word("during") !== null) {
      const whose = parseHistoryOwner(c, g);
      if (!whose) return null;
      const phase = c.words("main", "phase") ? "main"
        : c.words("precombat", "main", "phase") || c.words("first", "main", "phase") ? "precombat-main"
        : c.words("second", "main", "phase") ? "second-main"
        : c.words("postcombat", "main", "phase") ? "postcombat-main"
        : c.word("turn") !== null ? "turn" : null;
      if (!phase) return null;
      when = { phase, whose };
    }
    return negated({ condition: "was-cast", what, ...(by ? { by } : {}), ...(from ? { from } : {}), ...(notFrom ? { notFrom } : {}), ...(when ? { when } : {}) }, negate);
  });
}

type ZoneHistory = Extract<Condition, { condition: "zone-change-history" }>;

/** "who had two or more lands enter the battlefield under their control this
 * turn": the candidate player of a player filter is the controller at each
 * move, so the history keeps no `controllerAtMove`. */
export function parseCandidateZoneHistory(c: Cursor, g: ConditionGrammar): NonNullable<PlayerFilter["zoneChangeHistory"]> | null {
  return c.attempt(c => {
    if (c.word("who") === null) return null;
    const history = parseZoneHistory(c, g, true);
    if (history?.condition !== "zone-change-history") return null;
    const { condition: _, controllerAtMove: __, ...rest } = history;
    return rest;
  });
}

export function parseZoneHistory(c: Cursor, g: ConditionGrammar, candidate = false): Condition | null {
  return c.attempt(c => {
    type History = ZoneHistory;
    let subject: History["subject"];
    let controllerAtMove: PlayerRef | undefined;
    let negate = false;
    // "You had a land enter the battlefield under your control" is the same
    // event as "a land entered the battlefield under your control".
    const possessor = candidate ? (c.word("had") !== null ? { player: "that-player" } as PlayerRef : null) : c.attempt(c => {
      const who = g.parsePlayerRef(c);
      return who && c.word("had") !== null ? who : null;
    });
    if (candidate && !possessor) return null;
    const what = possessor ? null : parseHistoricalObject(c, g);
    if (what) subject = { match: "object", what };
    else {
      const article = c.word("a", "an") !== null;
      const anotherAt = c.pos;
      const another = !article && c.word("another") !== null;
      const exact = c.isWord("no", "exactly");
      let comparison: Comparison | null = article || another ? { op: "ge", value: one } : parseComparison(c, g);
      if (!comparison) return null;
      if (!article && !another && !exact && comparison.op === "eq") comparison = { op: "ge", value: comparison.value };
      const filter = g.parseFilter(c);
      if (!filter) return null;
      if (another) {
        if (filter.other) return null;
        filter.other = true;
        c.fold(filter, anotherAt, anotherAt + 1);
      }
      // Past-tense control belongs to the movement, not the object's present.
      if (!possessor && c.words("you", "controlled")) controllerAtMove = { player: "you" };
      subject = { match: "filter", filter, comparison };
    }
    let event: History["event"];
    let from: History["from"];
    let to: ZoneRef | undefined;
    if (what && c.word("didn't") !== null) negate = true;
    else if (!possessor) c.word("has", "have");
    if (possessor) {
      if (!c.words("enter", "the", "battlefield", "under") ||
          c.word(possessor.player === "you" ? "your" : "their") === null || c.word("control") === null) return null;
      event = "enters";
      to = { zone: "battlefield" };
      controllerAtMove = possessor;
    } else if (negate) {
      if (c.word("die") !== null) { event = "dies"; from = { zone: "battlefield" }; to = { zone: "graveyard" }; }
      else if (c.words("enter", "the", "battlefield")) { event = "enters"; to = { zone: "battlefield" }; }
      else if (c.words("leave", "the", "battlefield")) { event = "leaves-battlefield"; from = { zone: "battlefield" }; }
      else return null;
    } else if (c.word("died") !== null) {
      event = "dies";
      from = { zone: "battlefield" }; to = { zone: "graveyard" };
    } else if (c.word("entered") !== null) {
      event = "enters";
      c.words("the", "battlefield") || c.word("battlefield");
      to = { zone: "battlefield" };
    } else if (c.word("left") !== null) {
      if (c.words("the", "battlefield")) {
        event = "leaves-battlefield";
        from = { zone: "battlefield" };
      } else {
        // CR 603.10a: leaving a graveyard is its own looked-back event.
        const origin = g.parseZoneRef(c);
        if (!origin || origin.position || origin.zone === "battlefield" ||
            (["hand", "library", "graveyard"].includes(origin.zone) && origin.owner === undefined)) return null;
        event = "leaves-zone";
        from = origin;
      }
    } else if (c.word("was", "were") !== null && c.words("put", "into")) {
      event = "put-into-zone";
      const destination = g.parseZoneRef(c);
      if (!destination) return null;
      to = destination;
    } else return null;
    if (c.word("from") !== null) {
      if (from) return null;
      const origin = c.word("anywhere") !== null ? "anywhere" : g.parseZoneRef(c);
      if (!origin) return null;
      from = origin;
    }
    if (!possessor && c.word("under") !== null) {
      const controller = parseHistoryOwner(c, g);
      if (controllerAtMove || !controller || c.word("control") === null) return null;
      controllerAtMove = controller;
    }
    const during = parseLookbackPeriod(c);
    return during && negated({ condition: "zone-change-history", event, subject, ...(from ? { from } : {}), ...(to ? { to } : {}),
      ...(controllerAtMove ? { controllerAtMove } : {}), during }, negate);
  });
}

/** CR 700.11: a player descended if a permanent card was put into that
 * player's graveyard from anywhere this turn; it need not still be there. */
export function parseCoordinatedEntryHistory(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    if (!c.isWord("this")) return null;
    const what = g.parseObjectRef(c);
    if (what?.ref !== "this" || !c.word("or") || !c.isWord("another")) return null;
    const other = parseZoneHistory(c, g);
    if (other?.condition !== "zone-change-history" || other.event !== "enters" || other.subject.match !== "filter") return null;
    const { filter } = other.subject;
    // CR 603.6a: the coordinated subjects share the same move and moving
    // controller; source identity remains distinct from a type match.
    if (!filter.other || filter.types?.length !== 1 || filter.types[0] !== what.noun || Object.keys(filter).length !== 2) return null;
    return { condition: "any-of", conditions: [
      { ...other, subject: { match: "object", what } },
      other,
    ] };
  });
}

export function parseDescended(c: Cursor): Condition | null {
  return c.attempt((c): Condition | null => {
    let negate = false;
    if (c.word("you've") === null) {
      if (c.word("you") === null) return null;
      negate = c.word("haven't") !== null;
    }
    if (c.word("descended") === null || !c.words("this", "turn")) return null;
    return negated({ condition: "zone-change-history", event: "put-into-zone",
      subject: { match: "filter", filter: { cls: "card", permanent: true }, comparison: { op: "ge", value: one } },
      from: "anywhere", to: { zone: "graveyard", owner: "your" }, during: "this-turn" }, negate);
  });
}

/** "No creatures attacked" counts declared attackers of every player in
 * the window (CR 508.1); see combat-history-count for what is counted. */
export function parseNoAttackers(c: Cursor): Condition | null {
  return c.attempt((c): Condition | null => {
    if (!c.words("no", "creatures", "attacked")) return null;
    const during = parseHistoryPeriod(c);
    return during && { condition: "compare", value: { amount: "combat-history-count", action: "attacked", during,
      distinct: "object-incarnations" }, comparison: { op: "eq", value: zero } };
  });
}

export function parseLifeHistory(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const subject = parseHistorySubject(c, g);
    if (!subject) return null;
    const verb = c.word("gained", "lost", ...(subject.negate ? ["gain", "lose"] : []));
    const change = verb === "gain" ? "gained" : verb === "lose" ? "lost" : verb;
    if (change !== "gained" && change !== "lost") return null;
    let alternative: "gained" | "lost" | undefined;
    const join = c.word("or", "and");
    if (join !== null) {
      const other = c.word("gained", "lost");
      if ((other !== "gained" && other !== "lost") || other === change) return null;
      // "Didn't gain and lose" has no single reading; only positive "and".
      if (join === "and" && subject.negate) return null;
      alternative = other;
    }
    const comparison = c.isWord("life") ? { op: "gt" as const, value: zero } : parseComparison(c, g);
    if (!comparison || c.word("life") === null) return null;
    const during = c.words("this", "turn") ? "this-turn" as const : c.words("last", "turn") ? "last-turn" as const : null;
    if (!during) return null;
    const condition: Condition = { condition: "life-change", who: subject.who, change, comparison, during };
    return negated(alternative ? { condition: join === "and" ? "all-of" : "any-of", conditions: [condition,
      { condition: "life-change", who: subject.who, change: alternative, comparison, during },
    ] } : condition, subject.negate);
  });
}

/** "You've paid or lost four or more {E} this turn" (CR 107.14): the energy
 * counters paid or lost, compared as a number. */
export function parseEnergyHistory(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    if (!c.words("you've", "paid", "or", "lost")) return null;
    const comparison = parseComparison(c, g);
    const symbol = c.peek();
    if (!comparison || symbol?.kind !== "symbol" || symbol.value !== "E") return null;
    c.pos++;
    if (!c.words("this", "turn")) return null;
    return { condition: "compare", value: { amount: "energy-paid-or-lost", who: { player: "you" }, during: "this-turn" }, comparison };
  });
}

export function parseCastHistory(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const passive = c.attempt((c): Condition | null => {
      const exact = c.isWord("no", "exactly");
      // "a spell was warped this turn": at least one such spell (CR 702.185c).
      const comparison = c.word("a") !== null ? { op: "ge" as const, value: one } : parseComparison(c, g);
      if (comparison?.op === "eq" && !exact) return null;
      const what = comparison && g.parseFilter(c);
      if (!comparison || !what || what.cls !== "spell" || hasFilterZone(what) || c.word("was", "were") === null) return null;
      // CR 702.185c: "a spell was warped this turn" — cast for its warp cost.
      const verb = c.word("cast", "warped");
      if (!verb) return null;
      const during = c.words("this", "turn") ? "this-turn" : c.words("last", "turn") ? "last-turn" : null;
      return during && { condition: "cast-count", who: "all-players-combined",
        what: verb === "warped" ? { ...what, castForKeywordCost: "warp" } : what, comparison, during };
    });
    if (passive) return passive;
    const subject = parseHistorySubject(c, g);
    if (!subject || c.word("cast") === null) return null;
    const explicit = c.isWord("no", "exactly", "at", "more", "fewer");
    let comparison = parseComparison(c, g);
    if (!comparison) comparison = { op: "ge", value: one };
    else if (comparison.op === "eq" && !explicit && !(comparison.value.amount === "fixed" && comparison.value.value === 0))
      comparison = { op: "ge", value: comparison.value };
    const filterStart = c.pos;
    const filter = g.parseFilter(c);
    if (!filter || filter.cls !== "spell") return null;
    // A spell cast "from your hand" has a historical origin, not a current
    // zone requirement. Preserve it separately from spell characteristics.
    let what = filter;
    let from: ZoneRef | undefined;
    if (hasFilterZone(filter)) {
      if (!filter.zone || filter.anyOf?.some(hasFilterZone) || filter.allOf?.some(hasFilterZone)) return null;
      // As with cast-event headers, only one complete trailing origin is
      // lifted out. Two source clauses must not become one historical origin
      // plus a current-zone predicate on the spell already on the stack.
      const tokens = c.tokens.slice(filterStart, c.pos);
      const origins = tokens.flatMap((token, index) => token.kind === "word" && !token.possessive && token.value === "from" ? [index] : []);
      if (origins.length !== 1) return null;
      const source = new Cursor(tokens.slice(origins[0] + 1));
      const origin = g.parseZoneRef(source);
      if (!origin || !source.done() || JSON.stringify(origin) !== JSON.stringify(filter.zone)) return null;
      const { zone, ...rest } = filter;
      from = zone;
      what = rest;
    }
    const during = c.words("this", "turn") ? "this-turn" : c.words("last", "turn") ? "last-turn" : null;
    const period = during ?? (c.words("this", "game") ? "this-game" : null);
    if (!period) return null;
    return negated({ condition: "cast-count", who: subject.who, what, comparison, during: period, ...(from ? { from } : {}) }, subject.negate);
  });
}

/** "You've cast both a creature spell and a noncreature spell this turn":
 * one spell of each kind. Only kinds that no single spell can both match
 * (a card type and its negation) make two independent counts exact. */
export function parseCastPair(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    if (c.word("you've") === null || c.word("cast") === null) return null;
    c.word("both");
    const kinds: ObjectFilter[] = [];
    for (const join of [null, "and"] as const) {
      if (join && c.word(join) === null) return null;
      if (c.word("a", "an") === null) return null;
      const what = g.parseFilter(c);
      if (!what || what.cls !== "spell" || hasFilterZone(what)) return null;
      kinds.push(what);
    }
    const [first, second] = kinds;
    const disjoint = first.types?.some(type => second.nonTypes?.includes(type)) || second.types?.some(type => first.nonTypes?.includes(type));
    if (!disjoint || !c.words("this", "turn")) return null;
    return { condition: "all-of", conditions: kinds.map(what =>
      ({ condition: "cast-count", who: { player: "you" }, what, comparison: { op: "ge", value: one }, during: "this-turn" })) };
  });
}
