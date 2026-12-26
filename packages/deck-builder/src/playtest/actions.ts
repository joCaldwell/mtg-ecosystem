// Action union, batch validation, undo/redo, stats, logging and action dispatch.
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import { object, openingOf, playedFace, stampNew, takesTurns } from "./board.ts";
import { attackAction, blockAction, combatActions, commanderDamageAction, damageAction, performCombat, tidyCombat } from "./combat.ts";
import { frameSchema, UNREADABLE, type Frame, type PlaytestSession, type SeatDeck } from "./frame.ts";
import { framesOf, restoreFrame, stepsOf, stepTo } from "./history.ts";
import { libraryActions, performLibrary, topRevealedAction, type NextGame } from "./library.ts";
import { faceDownDestination, moveActions, moveObject, performMove } from "./move.ts";
import { LOG_LIMIT, logSchema, PAST_BOUND, type LogDraft, type TableCard, type TableObject } from "./object.ts";
import {
  attachAction, classLevelAction, copiedAction, counterAction, editAction, monstrousAction,
  permanentActions, performPermanent, phasingAction, preparedAction, removeTokenAction, tapAction, tokenAction,
} from "./permanents.ts";
import {
  controlAction, dayNightAction, designationAction, lifeAction, manaAction, performPlayer,
  playerActions, playerCounterAction, removeEffectAction, stepAction, toggleKeywordAction,
} from "./players.ts";
import { performStack, stackActions, tidyTargets } from "./stack.ts";

/** Several table edits as one undo step, such as a hotkey over a mixed
 * selection, a double-click over cards that go to different zones, or every
 * fix a rules game asks for. None may draw on chance or load a card or deck. */
const batchAction = z.object({
  type: z.literal("batch"),
  actions: z
    // A card put onto another player's board is a move, then control.
    .array(z.discriminatedUnion("type", [tapAction, counterAction, editAction, attachAction, tokenAction, moveObject, controlAction, manaAction,
      removeTokenAction, attackAction, blockAction, damageAction, monstrousAction, preparedAction, classLevelAction, phasingAction,
      removeEffectAction, stepAction, dayNightAction, topRevealedAction, playerCounterAction, toggleKeywordAction,
      designationAction, lifeAction, commanderDamageAction, copiedAction]))
    .min(1)
    .max(1000)
    .refine((a) => a.every((x) => x.type !== "token" || !!x.copy_id), "A batch copies objects; it cannot add cards")
    .refine((a) => a.every((x) => x.type !== "move" || faceDownDestination(x)), "Place cards face down on the battlefield or in exile"),
});
export const actionSchema = z.discriminatedUnion("type", [
  ...libraryActions,
  ...permanentActions,
  ...playerActions,
  ...combatActions,
  ...stackActions,
  ...moveActions,
  z.object({ type: z.literal("undo") }),
  z.object({ type: z.literal("redo") }),
  batchAction,
]);
export type PlaytestAction = z.infer<typeof actionSchema>;
type SingleAction = Exclude<PlaytestAction, { type: "batch" | "undo" | "redo" }>;

/** The seats an action shows to have kept their opening hand: one that draws,
 * plays a card or passes its turn (CR 103.5: play starts once hands are kept). */
function keepers(f: Frame, action: SingleAction): number[] {
  const seats = action.type === "draw" ? [action.seat ?? 0]
    : action.type === "next-turn" || (action.type === "phase" && action.draw && !f.fired.draw && takesTurns(f, f.active)) ? [f.active]
    : action.type === "move" && (action.zone === "battlefield" || action.zone === "stack" || action.intent === "foretell")
      ? action.ids.filter((id) => f.zones.hand.includes(id) || f.zones.command.includes(id)).map((id) => object(f, id).owner)
    : [];
  return [...new Set(seats)].filter((seat) => openingOf(f, seat)?.stage === "choosing");
}
/** Performs one action, keeping first each opening hand it plays from. */
function performKept(session: PlaytestSession, action: SingleAction, tokenCard: TableCard | undefined, log: LogDraft[], deck?: SeatDeck, next?: NextGame): void {
  const f = session.frame, keep = () => { for (const seat of seats) perform(session, { type: "keep", seat }, undefined, log); };
  const seats = keepers(f, action), passing = action.type === "next-turn";
  // A card played was not put on the bottom after all.
  if (action.type === "move") for (const seat of seats) openingOf(f, seat)!.bottom = openingOf(f, seat)!.bottom.filter((id) => !action.ids.includes(id));
  if (!passing) keep();
  const from = log.length;
  perform(session, action, tokenCard, log, deck, next);
  // Played from a hand just kept, it is already the first turn's.
  if (seats.length && !passing) for (const entry of log.slice(from)) entry.turn = f.turn;
  // The turn passed first, so the turn count goes up once.
  if (passing) keep();
}
function perform(session: PlaytestSession, action: SingleAction, tokenCard: TableCard | undefined, log: LogDraft[], deck?: SeatDeck, next?: NextGame): void {
  // An imported pair may depend on continuous effects the table cannot
  // see. Only reconsider a printed type when this action changes the face.
  const before = session.frame.objects;
  const changed = new Set<string>();
  if (action.type === "face-down") {
    for (const id of action.ids) if (before[id]?.face_down !== action.face_down) changed.add(id);
  } else if (action.type === "copied") {
    const was = before[action.id];
    if (was?.copied !== (action.oracle_id ?? undefined) || was?.face !== (action.face ?? 0)) changed.add(action.id);
  } else if (action.type === "edit" && action.face !== undefined && action.face !== before[action.id]?.face) {
    changed.add(action.id);
  } else if (action.type === "merge" && action.over) {
    changed.add(action.id);
  }
  switch (action.type) {
    case "move":
    case "board":
      performMove(session, action, log);
      break;
    case "face-down":
    case "phasing":
    case "prepared":
    case "monstrous":
    case "class-level":
    case "door":
    case "tap":
    case "counter":
    case "proliferate":
    case "edit":
    case "attach":
    case "merge":
    case "split":
    case "token":
    case "copied":
    case "remove-token":
      performPermanent(session, action, tokenCard, log);
      break;
    case "ability":
    case "copy":
    case "targets":
    case "modes":
    case "x":
    case "costs":
    case "fused":
      performStack(session, action, log);
      break;
    case "attack":
    case "block":
    case "damage":
    case "clear-damage":
    case "commander-damage":
      performCombat(session, action, log);
      break;
    case "draw":
    case "mill":
    case "reveal":
    case "top-revealed":
    case "arrange-top":
    case "shuffle":
    case "bottom":
    case "keep":
    case "mode":
    case "mulligan":
    case "seat-deck":
    case "new-game":
      performLibrary(session, action, log, deck, next);
      break;
    case "goad":
    case "day-night":
    case "roll":
    case "next-turn":
    case "phase":
    case "untap-all":
    case "life":
    case "player-counter":
    case "mana":
    case "ring-bearer":
    case "temptations":
    case "toggle-keyword":
    case "designation":
    case "opponents":
    case "out":
    case "control":
    case "effect-add":
    case "effect-remove":
    case "effect-clear":
      performPlayer(session, action, log);
      break;
  }
  // Check each move, even when a batch returns the same card to the battlefield.
  const f = session.frame;
  // CR 702.95e, 708.2a. A face-down permanent is a creature whatever
  // its underlying face or copy. A later change back cannot restore a pair.
  const stillCreature = (obj: TableObject) =>
    !changed.has(obj.id) || obj.face_down || /\bCreature\b/.test(playedFace(session, obj).type_line ?? "");
  for (const id of f.zones.battlefield) {
    const obj = f.objects[id]!, links = obj.links;
    if (!links) continue;
    links.rows = links.rows.filter(({ kind, other }) => {
      const partner = f.objects[other];
      return kind !== "paired" || (partner && f.zones.battlefield.includes(other)
        && !partner.phased_out && !obj.phased_out && stillCreature(obj) && stillCreature(partner)
        && partner.controller === links.controller && obj.controller === links.controller);
    });
    if (!links.known && !links.rows.length) delete obj.links;
  }
  for (const holder of [f.player, ...f.opponents])
    if (holder.ring_bearer && !f.zones.battlefield.includes(holder.ring_bearer)) delete holder.ring_bearer;
}

/** Applies one action. The service loads what an action names from the
 * database: a token's card, a seat's deck. */
export function applyAction(
  session: PlaytestSession,
  action: PlaytestAction,
  tokenCard?: TableCard,
  deck?: SeatDeck,
  next?: NextGame,
): void {
  if (action.type === "undo" || action.type === "redo") {
    const from = action.type === "undo" ? session.past : session.future;
    const to = action.type === "undo" ? session.future : session.past;
    const step = from.at(-1);
    if (!step) throw new ServiceError(`Nothing to ${action.type}`);
    let next: Frame;
    try {
      // Read as a current frame is.
      next = frameSchema.parse(restoreFrame(session.frame, step)) as Frame;
    } catch {
      throw new ServiceError(UNREADABLE, 422);
    }
    from.pop();
    to.push(stepTo(next, session.frame));
    session.frame = next;
    if (next.game) ({ deck_revision: session.deck_revision, starting_life: session.starting_life } = next.game);
    return;
  }
  const before = structuredClone(session.frame);
  const entries: LogDraft[] = [];
  if (action.type === "batch")
    for (const one of action.actions) performKept(session, one, undefined, entries);
  else performKept(session, action, tokenCard, entries, deck, next);
  tidyCombat(session.frame);
  tidyTargets(session.frame);
  stampNew(session.frame);
  if (action.type !== "reveal") session.frame.revealed = null;
  const stats = session.frame.stats;
  for (const entry of entries) {
    const n = entry.count ?? entry.cards?.length ?? 0;
    if (entry.kind === "draw") stats.drawn += n;
    else if (entry.kind === "land") {
      stats.lands += n;
      if ((entry.seat ?? 0) === session.frame.active) session.frame.lands_played = (session.frame.lands_played ?? 0) + n;
    }
    else if (entry.kind === "cast") stats.spells += n;
  }
  // Reject the entire action if the resulting session could not be read back.
  // The step is set before the check, so a step past the stored bound is
  // refused like any other value instead of saving a frame that cannot be read.
  session.frame.step = before.step + 1;
  const drafts = entries.map((entry) => ({ step: before.step + 1, turn: before.turn, seat: 0, ...entry }));
  if (!frameSchema.safeParse(session.frame).success || !z.array(logSchema).safeParse(drafts).success) {
    session.frame = before;
    throw new ServiceError(PAST_BOUND);
  }
  if (action.type === "new-game") {
    // The games before it name the revision they were dealt from.
    let past: Frame[];
    try {
      past = framesOf({ frame: before, past: session.past, future: [] }).past;
    } catch {
      throw new ServiceError(UNREADABLE, 422);
    }
    for (const old of [before, ...past]) old.game ??= { step: 0, deck_revision: session.deck_revision, starting_life: session.starting_life };
    session.past = stepsOf(before, past);
    ({ deck_revision: session.deck_revision, starting_life: session.starting_life } = session.frame.game!);
  }
  session.past.push(stepTo(session.frame, before));
  if (session.past.length > 100) session.past.shift();
  session.future = [];
  // The log is keyed to steps instead of stored in each frame or rebuilt from
  // the history: history steps are table changes, not actions, and only the
  // last 100 stay, so a derived log would lose early turns. Undo and redo
  // only swap frames; the current log is the entries up to the frame's step.
  // Totals live in the frame (stats), so trimming the log never changes them.
  // A new action after undo replaces the undone steps, so their
  // entries go exactly as the redo frames do.
  session.log = session.log.filter((entry) => entry.step <= before.step);
  session.log.push(...drafts);
  if (session.log.length > LOG_LIMIT) session.log.splice(0, session.log.length - LOG_LIMIT);
}
