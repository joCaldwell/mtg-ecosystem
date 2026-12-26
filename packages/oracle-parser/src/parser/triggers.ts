// Trigger condition parsing: the clause between "When/Whenever/At" and the
// comma that starts the effect text. Events are read by events.ts; the
// beginnings of phases and state triggers (CR 603.6d, 603.8) here.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Condition, Happened, HappenedAct, PhaseName, PlayerRef, Trigger, TriggerLimit, TurnOwner } from "../ast.ts";
import type { Cursor } from "./cursor.ts";
import { parseEvents } from "./events.ts";
import { parseCondition, parsePlayerRef, parsePossessivePlayer } from "./refs.ts";
import { hasTarget } from "./targets.ts";

export function parsePhase(c: Cursor): PhaseName | null {
  return c.attempt((c): PhaseName | null => {
    if (c.words("upkeep")) return "upkeep";
    if (c.words("draw", "step")) return "draw-step";
    if (c.words("untap", "step")) return "untap-step";
    if (c.words("end", "step")) return "end-step";
    if (c.words("end", "of", "combat")) return "end-of-combat";
    if (c.words("combat", "damage", "step")) return "combat-damage";
    if (c.words("declare", "attackers", "step")) return "declare-attackers";
    if (c.words("declare", "blockers", "step")) return "declare-blockers";
    if (c.words("cleanup", "step")) return "cleanup";
    if (c.words("first", "main", "phase") || c.words("precombat", "main", "phase"))
      return "precombat-main";
    // CR505.1b distinguishes the second main phase from additional
    // postcombat main phases granted by effects (505.1a).
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    if (c.words("second", "main", "phase")) return "second-main";
    if (c.words("postcombat", "main", "phase")) return "postcombat-main";
    if (c.words("main", "phase")) return "main";
    if (c.words("combat")) return "combat";
    // "Next" is a delayed-event restriction (CR 603.7b), not a synonym for
    // every occurrence. delayed.ts represents it in its separate context.
    if (c.words("turn")) return "turn";
    return c.fail("phase");
  });
}

function parsePluralPhase(c: Cursor): PhaseName | null {
  return c.attempt((c): PhaseName | null => {
    if (c.words("upkeeps")) return "upkeep";
    if (c.words("draw", "steps")) return "draw-step";
    if (c.words("end", "steps")) return "end-step";
    if (c.words("postcombat", "main", "phases")) return "postcombat-main";
    if (c.words("main", "phases")) return "main";
    return c.fail("plural phase");
  });
}

/** "on your turn", "during each opponent's turn". */
function parseTurns(c: Cursor): TurnOwner | PlayerRef | null {
  return c.attempt((c): TurnOwner | PlayerRef | null => {
    if (c.word("on", "during") === null) return null;
    const owner: TurnOwner | PlayerRef | null = c.word("your") !== null ? "your"
      : c.word("each") !== null ? c.possessive("player") !== null ? "each-player" : c.possessive("opponent") !== null ? "each-opponent" : null
      : c.word("an") !== null ? c.possessive("opponent") !== null ? "opponent" : null
      // "on enchanted opponent's turn": the turn of the player this Aura enchants.
      : c.word("enchanted") !== null && c.possessive("player", "opponent") !== null ? { player: "enchanted-player" } : null;
    return owner && c.word("turn") !== null ? owner : null;
  });
}

/** "At the beginning of <owner> <phase>" / "of <phase> on <owner> turn" */
function parsePhaseTrigger(c: Cursor): Trigger | null {
  return c.attempt((c): Trigger | null => {
    if (c.words("end", "of", "combat")) return { trigger: "phase", phase: "end-of-combat", whose: parseTurns(c) ?? "each-player" };
    if (!c.words("the", "beginning", "of")) return null;

    // CR 500.11, 503.1: the first actual upkeep in each turn.
    // https://magic.wizards.com/en/news/feature/edge-of-eternities-release-notes
    const firstUpkeep = c.attempt((c): Trigger | null => {
      if (!c.word("enchanted") || c.possessive("player") === null || !c.words("first", "upkeep", "each", "turn")) return null;
      return { trigger: "phase", phase: "upkeep", whose: { player: "enchanted-player" }, firstEachTurn: true };
    });
    if (firstUpkeep) return firstUpkeep;

    // "each of your postcombat main phases": every such phase of that one
    // player's turns, the occurrences the singular possessive form denotes
    // (CR 500.8, 505.1a: a turn can have several of one phase).
    const eachOf = c.attempt((c): Trigger | null => {
      if (!c.words("each", "of")) return null;
      const owner: TurnOwner | PlayerRef | null = c.word("your") !== null ? "your"
        : c.attempt(c => c.word("that") !== null && c.possessive("player") !== null ? "that-player" as const : null)
          ?? parsePossessivePlayer(c);
      if (owner && typeof owner !== "string" && (owner.player === "each-player" || owner.player === "each-opponent")) return null;
      const phase = owner && parsePluralPhase(c);
      return phase && owner ? { trigger: "phase", phase, whose: owner } : null;
    });
    if (eachOf) return eachOf;

    // "of your upkeep" / "of each player's upkeep" / "of each opponent's upkeep"
    let whose: TurnOwner | PlayerRef | undefined;
    if (c.word("your") !== null) whose = "your";
    else if (c.attempt((c) => (c.word("each") !== null && c.possessive("player") !== null ? true : null)))
      whose = "each-player";
    else if (c.attempt((c) => (c.word("each") !== null && c.possessive("opponent") !== null ? true : null)))
      whose = "each-opponent";
    // "each other player's draw step": every turn but yours (CR 102.1).
    else if (c.attempt((c) => (c.words("each", "other") && c.possessive("player") !== null ? true : null)))
      whose = { player: "filtered", base: { player: "each-player" }, filter: { other: true } };
    else if (c.attempt((c) => (c.word("that") !== null && c.possessive("player") !== null ? true : null)))
      whose = "that-player";
    else if (c.attempt((c) => (c.word("an") !== null && c.possessive("opponent") !== null ? true : null)))
      whose = "opponent";
    else {
      const owner = c.attempt(parsePossessivePlayer);
      if (owner) whose = owner;
      else if (c.word("each") !== null) whose = "each-player"; // "each upkeep", "each end step"
      else c.word("the");
    }

    // CR 507: the beginning of combat step, the same event as "beginning of combat".
    const phase = c.words("combat", "step") ? "combat" as const : parsePhase(c);
    if (!phase) return null;

    // The possessive can follow the phase as an explicit player relation:
    // "the upkeep of enchanted creature's controller" (Takklemaggot).
    if (!whose && c.word("of") !== null) {
      const owner = parsePlayerRef(c);
      if (!owner) return null;
      whose = owner;
    }

    if (!whose) {
      whose = parseTurns(c) ?? undefined;
    }
    return { trigger: "phase", phase, whose: whose ?? "each-player" };
  });
}

/** Only present-state predicates can be state triggers; history conditions
 * and action outcomes describe events and stay with the event grammar. */
function isStatePredicate(condition: Condition): boolean {
  switch (condition.condition) {
    case "control": case "count": case "life-total": case "has-keyword":
      return true;
    case "compare":
      return condition.value.amount === "count" && !!condition.value.who;
    case "not":
      return condition.of.condition === "control";
    case "is-filter":
      // "has no ice counters on it": a counter-count state of one object.
      return !condition.time && Object.keys(condition.filter).length === 1 && !!condition.filter.counterConstraints;
    default:
      return false;
  }
}

/** CR 603.8: "When you control no Swamps", "When there are no creatures on
 * the battlefield". The clause is the complete trigger condition. */
export function parseStateTrigger(c: Cursor): Trigger | null {
  return c.attempt((c): Trigger | null => {
    const condition = parseCondition(c);
    if (!condition || !isStatePredicate(condition) || hasTarget(condition)) return null;
    return c.isPunct(",") ? { trigger: "state", condition } : null;
  });
}

function asTrigger(c: Cursor, of: Happened): Trigger {
  const trigger: Trigger = { trigger: "event", of };
  c.foldOrigin(trigger, of);
  return trigger;
}

/** One introduced clause: "when ..., whenever ..., at ...". */
function parseIntroduced(c: Cursor): Trigger[] | null {
  return c.attempt((c): Trigger[] | null => {
    const start = c.pos;
    const opener = c.word("when", "whenever", "at");
    if (opener === null) return null;
    if (opener === "at") {
      const phase = parsePhaseTrigger(c);
      return phase && [phase];
    }
    const events = parseEvents(c);
    if (events) return events.length === 1 ? [c.mark({ trigger: "event", of: events[0] }, start)] : events.map(of => asTrigger(c, of));
    const state = parseStateTrigger(c);
    return state && [state];
  });
}

/** Clauses introduced apart are alternatives, each with its own qualifiers:
 * "When this enters and whenever you cast ..." (CR 603.1). */
export function parseTrigger(c: Cursor): Trigger | null {
  return c.attempt((c): Trigger | null => {
    const events = parseIntroduced(c);
    if (!events) return null;
    while (c.word("and") !== null) {
      const next = parseIntroduced(c);
      if (!next) return null;
      events.push(...next);
    }
    return events.length === 1 ? events[0] : { trigger: "any-of", events };
  });
}

/** The one event watched for, if it is one of these. */
export function watchedEvent(trigger: Trigger, ...acts: HappenedAct[]): Happened | undefined {
  return trigger.trigger === "event" && acts.includes(trigger.of.act) ? trigger.of : undefined;
}

/** Instructions on the ability, not resolution actions or event ordinals.
 * "Do this only once" uses the different action-history rule in CR 603.2h.
 * CR 603.1: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parseTriggerLimit(c: Cursor): TriggerLimit | null {
  return c.attempt(c => {
    if (!c.words("this", "ability", "triggers", "only")) return null;
    const number = c.word("once", "twice");
    if (!number) return null;
    const maximum = number === "once" ? 1 : 2;
    const period = c.words("each", "turn") ? "turn" : "ability-instance";
    c.punct(".");
    return c.done() ? { maximum, period } : null;
  });
}
