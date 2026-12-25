// Turns, phases, seats, players, life, mana, designations, goads, control, rolls and manual effects.
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import {
  addCounter, byVisibility, faceDownLabels, known, liveOpponent, livePlayer, object, pruneEffects,
  takesTurns, vanish, zoneOf,
} from "./board.ts";
import { randomUUID } from "./chance.ts";
import { makeOpponent, type Frame, type ManualEffect, type PlaytestSession } from "./frame.ts";
import { drawCards, playing } from "./library.ts";
import {
  counterValue, DAY_NIGHT, ids, integer, MANA_COLORS, MAX_OPPONENTS, opponentSeat, PHASES,
  PLAYER_COUNTERS, playerKeyword, rollSchema, seat, type LogDraft, type TableObject,
} from "./object.ts";

export const dayNightAction = z.object({ type: z.literal("day-night"), value: z.enum(DAY_NIGHT) });
const rollAction = z.object({ type: z.literal("roll"), roll: rollSchema, seat: seat.optional() });
/** Untaps the new active seat's permanents unless `untap` is false. */
const nextTurnAction = z.object({ type: z.literal("next-turn"), untap: z.boolean().optional() });
/** Moves the turn to a step; `untap` also untaps the active seat's
 * permanents and `draw` draws it one card, as one undo step, each at most
 * once a turn. */
const phaseAction = z.object({ type: z.literal("phase"), phase: z.enum(PHASES), untap: z.boolean().optional(), draw: z.boolean().optional() });
/** A step by itself: a batch neither untaps nor draws. */
export const stepAction = z.object({ type: z.literal("phase"), phase: z.enum(PHASES) }).strict();
const untapAllAction = z.object({ type: z.literal("untap-all"), seat: seat.optional() });
export const playerCounterAction = z.object({ type: z.literal("player-counter"), name: z.enum(PLAYER_COUNTERS), delta: integer, seat: seat.optional() });
// Steps a seat's floating mana per colour, never below zero.
export const manaAction = z.object({ type: z.literal("mana"), delta: z.partialRecord(z.enum(MANA_COLORS), integer), seat: seat.optional() });
export const toggleKeywordAction = z.object({ type: z.literal("toggle-keyword"), name: playerKeyword, seat });
const ringBearerAction = z.object({ type: z.literal("ring-bearer"), seat, id: z.string().min(1).nullable() });
const temptationsAction = z.object({ type: z.literal("temptations"), seat, delta: integer });
export const designationAction = z.object({ type: z.literal("designation"), name: z.enum(["monarch", "citys_blessing", "initiative"]), value: z.boolean(), seat: seat.optional() });
export const lifeAction = z.object({ type: z.literal("life"), value: integer, seat: seat.optional() });
const opponentsAction = z.object({ type: z.literal("opponents"), count: z.number().int().min(0).max(MAX_OPPONENTS) });
// Marks a seat out of the game by hand: the table enforces no losses.
const outAction = z.object({ type: z.literal("out"), seat: opponentSeat });
/** Control of battlefield permanents passes to a player (CR 108.4). */
export const controlAction = z.object({ type: z.literal("control"), ids, seat });
const effectAddAction = z.object({
  type: z.literal("effect-add"),
  text: z.string().trim().min(1).max(60),
  source: z.string().min(1).nullable(),
  cards: z.array(z.string().min(1)).max(1000).refine((a) => new Set(a).size === a.length, "Select each object once"),
  seats: z.array(seat).max(MAX_OPPONENTS + 1).refine((a) => new Set(a).size === a.length, "Select each player once"),
  ends: z.enum(["turn", "ongoing"]),
  tone: z.enum(["good", "bad", "neutral"]),
  seat: seat.optional(),
});
export const removeEffectAction = z.object({ type: z.literal("effect-remove"), ids });
const effectClearAction = z.object({ type: z.literal("effect-clear") });
/** `by`: the player who goaded them. */
const goadAction = z.object({ type: z.literal("goad"), ids, by: seat, goaded: z.boolean() });

export const playerActions = [
  dayNightAction, rollAction, nextTurnAction, phaseAction, untapAllAction,
  playerCounterAction, manaAction, toggleKeywordAction, ringBearerAction, temptationsAction,
  designationAction, lifeAction, opponentsAction, outAction, controlAction,
  effectAddAction, removeEffectAction, effectClearAction, goadAction,
] as const;
export type PlayerAction = z.infer<(typeof playerActions)[number]>;

/** Turns pass in seat order among the seats that take them. */
function nextSeat(f: Frame): number {
  let next = f.active;
  do next = (next + 1) % (f.opponents.length + 1);
  while (!takesTurns(f, next));
  return next;
}
/** Whether a permanent untaps in this seat's untap step: its controller's
 * (CR 502.3). Board-only seats take no turns, so theirs untap in yours. */
function untapsFor(f: Frame, controller: number, seat: number): boolean {
  return controller === seat || (seat === 0 && !takesTurns(f, controller));
}
/** Whether a permanent's controller has held it since that player's own last
 * turn began (CR 302.6). A seat with no deck takes no turns: its turn counts
 * as passing in seat order. */
export function heldSinceTurnBegan(f: Frame, id: string): boolean {
  const { controller, control_changed, entered } = object(f, id);
  const began = f.active >= controller ? f.turn : f.turn - 1;
  const since = control_changed ?? entered;
  return began > 0 && (!since || since.turn < began || (since.turn === began && since.seat < controller));
}
/** A seat marked out of the game: the objects it owns go,
 * control it took ends, so your permanents come back to you, attack marks
 * by or on it clear, and its goads end. */
function leave(frame: Frame, seat: number) {
  delete frame.opponents[seat - 1]!.ring_bearer;
  vanish(frame, Object.values(frame.objects).filter((obj) => obj.owner === seat).map((obj) => obj.id));
  for (const obj of Object.values(frame.objects)) {
    obj.control = obj.control.filter((s) => s !== seat);
    if (obj.controller === seat) {
      obj.controller = obj.control.at(-1) ?? obj.owner;
      obj.control_changed = { turn: frame.turn, seat: frame.active };
      obj.attacking = null;
    }
    if (obj.attacking === seat) obj.attacking = null;
    if (obj.attached_player === seat) delete obj.attached_player;
    setGoaded(obj, seat, false);
  }
}
/** Adds or ends one player's goad (CR 701.15c-d); whether that changed it. */
function setGoaded(obj: TableObject, by: number, goaded: boolean): boolean {
  if (!!obj.goaded?.includes(by) === goaded) return false;
  const seats = [...(obj.goaded ?? []).filter((s) => s !== by), ...(goaded ? [by] : [])].sort((a, b) => a - b);
  if (seats.length) obj.goaded = seats;
  else delete obj.goaded;
  return true;
}
/** Effects end, each with its own log line. */
function endEffects(f: Frame, ends: (effect: ManualEffect) => boolean): LogDraft[] {
  const gone = (f.effects ?? []).filter(ends);
  if (f.effects) f.effects = f.effects.filter((e) => !gone.includes(e));
  if (!f.effects?.length) delete f.effects;
  return gone.map((e) => ({ kind: "effect", name: e.text, on: false, ...(e.controller ? { seat: e.controller } : {}) }));
}
/** "Until end of turn" and "this turn" effects end with the turn (CR 514.2). */
const endTurnEffects = (f: Frame): LogDraft[] => endEffects(f, (e) => e.ends === "turn");
/** A player's goads end as their next turn starts (CR 701.15a). */
function endGoads(f: Frame, by: number, isPrivate: (id: string) => boolean): LogDraft[] {
  return byVisibility(f, f.zones.battlefield.filter((id) => setGoaded(f.objects[id]!, by, false)), isPrivate, { kind: "goad", on: false, ...(by ? { seat: by } : {}) });
}
function untapAll(f: Frame, seat: number): void {
  playing(f, seat);
  for (const id of f.zones.battlefield) if (untapsFor(f, f.objects[id]!.controller, seat)) f.objects[id]!.tapped = false;
}

export function performPlayer(session: PlaytestSession, action: PlayerAction, log: LogDraft[]): void {
  const f = session.frame;
  const unknown = (id: string) => !known(f, id);
  switch (action.type) {
    case "goad": {
      if (action.goaded) livePlayer(f, action.by);
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only battlefield permanents are goaded");
      const changed = action.ids.filter((id) => setGoaded(object(f, id), action.by, action.goaded));
      log.push(...byVisibility(f, changed, unknown, { kind: "goad", on: action.goaded, ...(action.by ? { seat: action.by } : {}) }));
      break;
    }
    case "day-night":
      if (f.day_night !== action.value) log.push({ kind: "day-night", state: action.value });
      f.day_night = action.value;
      break;
    case "roll": {
      // The tray's result, recorded as the player rolled it (CR 705, 706).
      const seat = action.seat ?? 0;
      livePlayer(f, seat);
      log.push({ kind: "roll", roll: action.roll, ...(seat ? { seat } : {}) });
      break;
    }
    case "next-turn": {
      // The turn passes to the next seat that takes turns; the count is yours.
      const next = nextSeat(f);
      if (next === 0) f.turn++;
      f.active = next;
      f.phase = "untap";
      f.fired = { untap: action.untap !== false, draw: false };
      delete f.lands_played;
      log.push(...endTurnEffects(f), ...endGoads(f, next, unknown));
      // Combat ends with the turn (CR 511.3); the new active player's
      // permanents untap (CR 502.3).
      for (const id of f.zones.battlefield) {
        const obj = f.objects[id]!;
        obj.attacking = null;
        if (action.untap !== false && untapsFor(f, obj.controller, next)) obj.tapped = false;
      }
      break;
    }
    case "phase": {
      f.phase = action.phase;
      // Creatures leave combat as it ends (CR 511.3); tidyCombat drops the blocks.
      if (f.phase === "main2" || f.phase === "end") for (const id of f.zones.battlefield) f.objects[id]!.attacking = null;
      // A seat that left during its turn keeps the turn without acting
      // (CR 800.4j), so the step moves and nothing untaps or draws.
      if (!takesTurns(f, f.active)) break;
      if (action.untap && !f.fired.untap) {
        f.fired.untap = true;
        untapAll(f, f.active);
      }
      if (action.draw && !f.fired.draw) {
        f.fired.draw = true;
        drawCards(f, f.active, 1, false, log);
      }
      break;
    }
    case "untap-all":
      untapAll(f, action.seat ?? 0);
      break;
    case "life": {
      const seat = action.seat ?? 0;
      const holder = seat ? liveOpponent(f, seat) : f;
      if (action.value !== holder.life)
        log.push({ kind: "life", value: action.value, delta: action.value - holder.life, ...(seat ? { target: seat } : {}) });
      holder.life = action.value;
      break;
    }
    case "player-counter": {
      const seat = action.seat ?? 0, counters = livePlayer(f, seat).counters;
      const was = counterValue(counters, action.name);
      addCounter(counters, action.name, action.delta);
      const delta = counterValue(counters, action.name) - was;
      if (delta) log.push({ kind: "player-counter", name: action.name, delta, ...(seat ? { target: seat } : {}) });
      break;
    }
    case "mana": {
      const holder = livePlayer(f, action.seat ?? 0), pool: Record<string, number> = { ...holder.mana };
      for (const color of MANA_COLORS) if (action.delta[color]) addCounter(pool, color, action.delta[color]);
      if (Object.keys(pool).length) holder.mana = pool;
      else delete holder.mana;
      break;
    }
    case "ring-bearer": {
      const holder = livePlayer(f, action.seat);
      const previous = holder.ring_bearer ?? null;
      if (previous === action.id) break;
      if (action.id === null) delete holder.ring_bearer;
      else {
        if (zoneOf(f, action.id) !== "battlefield") throw new ServiceError("Choose a permanent");
        holder.ring_bearer = action.id;
      }
      const marked = action.id ?? previous;
      if (marked) log.push(...byVisibility(f, [marked], unknown, { kind: "ring-bearer", seat: action.seat, on: action.id !== null }));
      break;
    }
    case "temptations": {
      const holder = livePlayer(f, action.seat), was = holder.temptations ?? 0;
      const now = Math.max(0, was + action.delta);
      if (now) holder.temptations = now;
      else delete holder.temptations;
      if (now !== was) log.push({ kind: "player-counter", name: "temptations", delta: now - was, ...(action.seat ? { target: action.seat } : {}) });
      break;
    }
    case "toggle-keyword": {
      const holder = livePlayer(f, action.seat);
      const keywords = new Set(holder.keywords);
      if (!keywords.delete(action.name)) keywords.add(action.name);
      if (keywords.size) holder.keywords = [...keywords];
      else delete holder.keywords;
      break;
    }
    case "designation": {
      const seat = action.seat ?? 0, holder = livePlayer(f, seat);
      if (!!holder[action.name] !== action.value)
        log.push({ kind: "designation", name: action.name, on: action.value, ...(seat ? { target: seat } : {}) });
      // CR 702.131c. This marker is independent for each seat.
      if (action.name === "citys_blessing") {
        if (action.value) holder.citys_blessing = true;
        else delete holder.citys_blessing;
        break;
      }
      // Only one player is the monarch or has the initiative (CR 726.3, 727.3).
      if (action.value) for (const other of [f.player, ...f.opponents]) other[action.name] = false;
      holder[action.name] = action.value;
      break;
    }
    case "opponents": {
      const had = f.opponents.length;
      if (action.count === had) break;
      // Removed seats leave the game from the highest down; added seats join
      // at the starting life.
      // Your permanents never leave with a removed seat: take them back first.
      for (let seat = had; seat > action.count; seat--)
        if (f.zones.battlefield.some((id) => f.objects[id]!.owner === 0 && f.objects[id]!.controller === seat))
          throw new ServiceError(`${f.opponents[seat - 1]!.name} controls a permanent you own; take it back first`);
      for (let seat = had; seat > action.count; seat--) if (f.opponents[seat - 1]!.defeated_turn === null) leave(f, seat);
      f.opponents.length = Math.min(had, action.count);
      // A removed seat's effects and the marks naming it go with it.
      if (f.effects) f.effects = f.effects.filter((e) => e.controller <= action.count);
      pruneEffects(f, (e) => { e.seats = e.seats.filter((s) => s <= action.count); });
      // A removed seat's turn passes back to you, as your next one.
      if (f.active > action.count) {
        f.active = 0;
        if (f.turn) f.turn++;
        delete f.lands_played;
        log.push(...endTurnEffects(f), ...endGoads(f, 0, unknown));
      }
      for (let seat = had + 1; seat <= action.count; seat++) f.opponents.push(makeOpponent(seat, session.starting_life));
      log.push({ kind: "opponents", value: action.count });
      break;
    }
    case "out": {
      const o = liveOpponent(f, action.seat);
      o.defeated_turn = f.turn;
      log.push({ kind: "defeat", target: action.seat });
      leave(f, action.seat);
      break;
    }
    case "control": {
      // A player who left the game takes control of nothing (CR 800.4b).
      livePlayer(f, action.seat);
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only permanents on the battlefield change control");
      const changed = action.ids.filter((id) => object(f, id).controller !== action.seat);
      // Control changes never change the owner (CR 108.3), and the
      // permanent's attack mark clears.
      for (const id of changed) {
        const obj = object(f, id);
        Object.assign(obj, { controller: action.seat, attacking: null, control: [...obj.control.filter((s) => s !== action.seat), action.seat],
          control_changed: { turn: f.turn, seat: f.active } });
      }
      if (changed.length) log.push(...byVisibility(f, changed, unknown, { kind: "control", ...(action.seat ? { target: action.seat } : {}) }));
      break;
    }
    case "effect-add": {
      // Recorded as the player states it: the table checks only that what it
      // names is there.
      const source = action.source === null ? null : object(f, action.source);
      if (source && !["stack", "battlefield"].includes(zoneOf(f, source.id))) throw new ServiceError("An effect's source is on the stack or battlefield");
      for (const id of action.cards)
        if (zoneOf(f, object(f, id).id) !== "battlefield") throw new ServiceError("Effects apply to permanents on the battlefield");
      for (const s of action.seats) livePlayer(f, s);
      const controller = source?.controller ?? action.seat ?? 0;
      livePlayer(f, controller);
      (f.effects ??= []).push({
        id: randomUUID(), text: action.text, controller, cards: [...action.cards], seats: [...action.seats], ends: action.ends, tone: action.tone,
        source: source && action.source ? { oracle_id: source.oracle_id, id: action.source } : null,
      });
      // A face-down source is logged by its public label alone (CR 708.5).
      const labels = source?.face_down ? faceDownLabels(f, [source.id]) : undefined;
      log.push({ kind: "effect", name: action.text, on: true, ...(controller ? { seat: controller } : {}),
        ...(labels ? { labels, private: true } : source ? { cards: [source.oracle_id] } : {}) });
      break;
    }
    case "effect-remove": {
      const gone = endEffects(f, (e) => action.ids.includes(e.id));
      if (gone.length !== action.ids.length) throw new ServiceError("That effect has already ended");
      log.push(...gone);
      break;
    }
    case "effect-clear":
      log.push(...endTurnEffects(f));
      break;
  }
}
