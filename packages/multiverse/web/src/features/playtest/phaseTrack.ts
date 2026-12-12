// The bar's phase track: which step of the turn the table is in, and what
// stepping does. The playtester enforces no rules: a step is a record and a
// convenience, never a gate on any other action.
import type { Phase, PlaytestAction } from "../../api/client.ts";

export const STEPS: readonly { id: Phase; label: string; key?: string }[] = [
  { id: "untap", label: "Untap", key: "U" },
  { id: "upkeep", label: "Upkeep" },
  { id: "draw", label: "Draw", key: "D" },
  { id: "main", label: "Main" },
  { id: "combat", label: "Combat" },
  { id: "main2", label: "Main 2" },
  { id: "end", label: "End" },
];

/** The track's right-click toggles, kept per browser. */
export interface TrackToggles {
  /** Next turn, and moving to Untap, untap the active seat's permanents. */
  untap: boolean;
  /** Tap permanents when marking an attack. */
  tapAttackers: boolean;
  /** Stepping forward into Draw draws a card. */
  draw: boolean;
  /** Stepping passes over Upkeep and End. */
  skip: boolean;
}
export const DEFAULT_TOGGLES: TrackToggles = { untap: true, tapAttackers: true, draw: true, skip: false };

export function decodeToggles(raw: string | null): TrackToggles {
  try {
    const v = raw ? JSON.parse(raw) as Partial<TrackToggles> : {};
    return { untap: v.untap !== false, tapAttackers: v.tapAttackers !== false, draw: v.draw !== false, skip: v.skip === true };
  } catch {
    return DEFAULT_TOGGLES;
  }
}

const order = (phase: Phase) => STEPS.findIndex((s) => s.id === phase);
const skipped = (phase: Phase, t: TrackToggles) => t.skip && (phase === "upkeep" || phase === "end");

/** Next turn: the turn passes and the track lands on Untap. */
export function nextTurn(t: TrackToggles): PlaytestAction {
  return t.untap ? { type: "next-turn" } : { type: "next-turn", untap: false };
}

/** Moving to a step. Moving to Untap untaps, and moving forward into or past
 * Draw draws, while those toggles are on. */
export function stepTo(from: Phase, to: Phase, t: TrackToggles): PlaytestAction | null {
  if (from === to) return null;
  const draw = t.draw && order(from) < order("draw") && order(to) >= order("draw");
  return { type: "phase", phase: to, ...(t.untap && to === "untap" ? { untap: true } : {}), ...(draw ? { draw: true } : {}) };
}

/** Space: the next step, or the next turn after the last one. */
export function stepForward(from: Phase, t: TrackToggles): PlaytestAction {
  const next = STEPS.slice(order(from) + 1).find((s) => !skipped(s.id, t));
  return next ? stepTo(from, next.id, t)! : nextTurn(t);
}

/** Shift+Space: the previous step; nothing before Untap. */
export function stepBack(from: Phase, t: TrackToggles): PlaytestAction | null {
  const previous = STEPS.slice(0, order(from)).reverse().find((s) => !skipped(s.id, t));
  return previous ? stepTo(from, previous.id, t) : null;
}

/** Whether a step is behind the current one this turn. */
export const passed = (step: Phase, current: Phase) => order(step) < order(current);
