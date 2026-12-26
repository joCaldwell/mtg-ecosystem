// One table change, as the server saves it and as the browser predicts it
// (the public `./playtest` export): one reducer, so the two never disagree.
// Browser-safe: no server-only import.
import { withoutChance } from "./chance.ts";
import { actionSchema, applyAction, type PlaytestAction } from "./actions.ts";
import { checkSaveRoom, currentRules, view, type PlaytestSession, type PlaytestView, type SeatDeck } from "./frame.ts";
import type { NextGame } from "./library.ts";
import type { TableCard } from "./object.ts";
export { expandView } from "./lean.ts";
export { currentRules, makeOpponent } from "./frame.ts";
export { defaultRow, FACE_DOWN_COPY, MAX_OPPONENTS, ownFace, playedCard } from "./object.ts";
export { heldSinceTurnBegan } from "./players.ts";

/** Counts a save, refused before the version would pass what a stored
 * session reads back (a safe integer). */
export function bump(s: PlaytestSession): void {
  checkSaveRoom(s);
  s.version++;
}

/** Keeps the choices for a rules game that still hold. */
export function setRules(s: PlaytestSession, rules = s.ui.rules): void {
  const held = currentRules(rules, s.frame);
  if (held) s.ui.rules = held;
  else delete s.ui.rules;
}

/** Applies one action as a save does; false when there is nothing to save.
 * The service loads what an action names from the database: a token's card,
 * a seat's deck, the next game's deck. */
export function applyChange(s: PlaytestSession, action: PlaytestAction, tokenCard?: TableCard, deck?: SeatDeck,
  next?: NextGame): boolean {
  // The same count seats no one (the service still remembers the choice).
  if (action.type === "opponents" && action.count === s.frame.opponents.length) return false;
  applyAction(s, action, tokenCard, deck, next);
  // CR 702.95e. A later change back cannot restore the pair.
  for (const id of s.frame.zones.battlefield) {
    const obj = s.frame.objects[id]!, links = obj.links;
    if (!links) continue;
    links.rows = links.rows.filter(({ kind, other }) => {
      const partner = s.frame.objects[other];
      return kind !== "paired" || (partner && s.frame.zones.battlefield.includes(other) && !partner.phased_out && !obj.phased_out
        && partner.controller === links.controller && obj.controller === links.controller);
    });
    if (!links.known && !links.rows.length) delete obj.links;
  }
  const under = new Set(Object.values(s.frame.objects).flatMap((o) => o.covered ?? []));
  s.ui.selected = s.ui.selected.filter((id) => !!s.frame.objects[id] && !under.has(id));
  if (s.ui.pinned && !s.frame.objects[s.ui.pinned]) s.ui.pinned = null;
  // A kept board says itself what its cards remember; one it can't say is asked about again.
  if (action.type === "board" && s.ui.rules)
    s.ui.rules = { ...s.ui.rules, remembered: {}, exile_answers: {}, adventure: Object.fromEntries(Object.entries(s.ui.rules.adventure).filter(([, on]) => !on)) };
  setRules(s);
  bump(s);
  return true;
}

/** The table the server will save for `action`, worked out from a table the
 * browser already holds, or null when only the server can work it out: the
 * action draws on chance, needs data the table lacks (a token's card, a
 * seat's deck), or would be refused. `held` is never changed. */
export function predict(held: PlaytestView, action: PlaytestAction): PlaytestView | null {
  const parsed = actionSchema.safeParse(action);
  if (!parsed.success) return null;
  const s = held.session;
  const copy: PlaytestSession = { ...s, frame: structuredClone(s.frame), past: [...s.past], future: [...s.future],
    log: [...s.log], ui: structuredClone(s.ui) };
  try {
    return withoutChance(() => (applyChange(copy, parsed.data) ? view(copy) : held));
  } catch {
    return null;
  }
}
