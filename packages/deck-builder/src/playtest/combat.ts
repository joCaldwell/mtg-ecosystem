// Combat marks: attackers, blockers, marked damage, commander damage and combat cleanup.
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import { byVisibility, faceDownLabels, faceOf, known, livePlayer, object, zoneOf } from "./board.ts";
import type { Frame, PlaytestSession } from "./frame.ts";
import { COUNTER_LIMIT, ids, integer, seat, type LogDraft } from "./object.ts";

/** A mark, optionally paired with a tap at the player's request. */
export const attackAction = z.object({ type: z.literal("attack"), ids, defender: seat.nullable(), permanent: z.string().optional(), tap: z.boolean().optional() });
export const blockAction = z.object({ type: z.literal("block"), ids, attackers: ids.nullable() });
export const damageAction = z.object({ type: z.literal("damage"), ids, delta: integer });
const clearDamageAction = z.object({ type: z.literal("clear-damage") });
export const commanderDamageAction = z.object({ type: z.literal("commander-damage"), seat, id: z.string().min(1), delta: integer });

export const combatActions = [attackAction, blockAction, damageAction, clearDamageAction, commanderDamageAction] as const;
export type CombatAction = z.infer<(typeof combatActions)[number]>;

/** The seats controlling these objects, you first, then in seat order. */
function controllers(f: Frame, ids: readonly string[]): number[] {
  return [...new Set(ids.map((id) => object(f, id).controller))].sort((a, b) => a - b);
}
/** Block marks and marked damage live on the battlefield: a permanent that
 * leaves loses both (CR 400.7), a block on an attacker that left or stopped
 * attacking goes, and an attacker blocks nothing. A permanent no longer
 * attacking has no target either. */
export function tidyCombat(f: Frame) {
  const field = new Set(f.zones.battlefield);
  for (const obj of Object.values(f.objects)) {
    if (!field.has(obj.id)) {
      delete obj.damage;
      delete obj.blocking;
    }
    if (obj.attacking === null) delete obj.attacking_permanent;
    else if (obj.attacking_permanent?.id && !field.has(obj.attacking_permanent.id)) delete obj.attacking_permanent.id;
    if (field.has(obj.id) && obj.blocking) {
      const left = obj.attacking === null ? obj.blocking.filter((id) => field.has(id) && f.objects[id]!.attacking !== null) : [];
      if (left.length) obj.blocking = left;
      else delete obj.blocking;
    }
  }
}

export function performCombat(session: PlaytestSession, action: CombatAction, log: LogDraft[]): void {
  const f = session.frame;
  const unknown = (id: string) => !known(f, id);
  switch (action.type) {
    case "attack": {
      if (action.defender !== null) livePlayer(f, action.defender);
      const at = action.permanent === undefined ? undefined : object(f, action.permanent);
      if (at && (action.defender === null || zoneOf(f, at.id) !== "battlefield" || action.ids.includes(at.id)))
        throw new ServiceError("Choose another permanent on the battlefield");
      const target = at && { id: at.id, name: at.face_down ? faceDownLabels(f, [at.id])![0] : faceOf(session, at).name };
      const changed: string[] = [];
      for (const id of action.ids) {
        const obj = object(f, id);
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only permanents on the battlefield attack");
        if (action.defender === null) {
          if (obj.attacking !== null) changed.push(id);
          continue;
        }
        if (!at && obj.controller === action.defender) throw new ServiceError("A permanent cannot attack its own controller");
        if (obj.attacking !== action.defender || !obj.attacking_permanent !== !target || obj.attacking_permanent?.id !== target?.id) changed.push(id);
      }
      for (const id of changed) {
        const obj = object(f, id);
        obj.attacking = action.defender;
        if (action.defender !== null && action.tap) obj.tapped = true;
        if (target) obj.attacking_permanent = { ...target };
        else delete obj.attacking_permanent;
      }
      // Each attacking player's declaration is logged as theirs.
      const entry: LogDraft = action.defender === null ? { kind: "attack", on: false }
        : { kind: "attack", ...(action.defender ? { target: action.defender } : {}), ...(target ? { name: target.name.slice(0, 60) } : {}) };
      for (const by of controllers(f, changed))
        log.push(...byVisibility(f, changed.filter((id) => object(f, id).controller === by), unknown, { ...entry, ...(by ? { seat: by } : {}) }));
      break;
    }
    case "block": {
      // A block mark is the player's, like an attack mark: any permanent on
      // the battlefield not itself attacking, on any attackers. Which may
      // block is the engine's to judge (CR 509.1a).
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield" || object(f, id).attacking !== null) throw new ServiceError("Only a permanent on the battlefield that is not attacking blocks");
      for (const id of action.attackers ?? [])
        if (zoneOf(f, id) !== "battlefield" || object(f, id).attacking === null) throw new ServiceError("Only an attacking creature is blocked");
      const changed = action.ids.filter((id) => (object(f, id).blocking ?? []).join() !== (action.attackers ?? []).join());
      for (const id of changed) {
        if (action.attackers) object(f, id).blocking = [...action.attackers];
        else delete object(f, id).blocking;
      }
      const entry: LogDraft = action.attackers ? { kind: "block" } : { kind: "block", on: false };
      for (const by of controllers(f, changed))
        log.push(...byVisibility(f, changed.filter((id) => object(f, id).controller === by), unknown, { ...entry, ...(by ? { seat: by } : {}) }));
      break;
    }
    case "damage": {
      // Marked damage stays until the player clears it (CR 120.6, 514.2).
      const changes = new Map<number, string[]>();
      for (const id of action.ids) {
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Damage is marked on permanents on the battlefield");
        const obj = object(f, id), was = obj.damage ?? 0, now = Math.min(COUNTER_LIMIT, Math.max(0, was + action.delta));
        if (now) obj.damage = now;
        else delete obj.damage;
        if (now !== was) changes.set(now - was, [...(changes.get(now - was) ?? []), id]);
      }
      for (const [delta, ids] of changes) log.push(...byVisibility(f, ids, unknown, { kind: "damage", delta }));
      break;
    }
    case "clear-damage": {
      // Cleanup removes all marked damage at once (CR 514.2); the player presses it.
      const marked = f.zones.battlefield.filter((id) => f.objects[id]!.damage);
      if (!marked.length) throw new ServiceError("No permanent has damage marked");
      for (const id of marked) delete f.objects[id]!.damage;
      log.push({ kind: "damage", on: false, count: marked.length });
      break;
    }
    case "commander-damage": {
      const o = livePlayer(f, action.seat), obj = object(f, action.id);
      if (obj.role !== "commander") throw new ServiceError("Commander damage comes from a commander");
      const was = o.commander_damage[action.id] ?? 0, now = Math.max(0, was + action.delta);
      if (now > COUNTER_LIMIT) throw new ServiceError("Commander damage is too large");
      if (now) o.commander_damage[action.id] = now;
      else delete o.commander_damage[action.id];
      // A face-down commander stays unnamed to the others.
      if (now !== was) log.push(...byVisibility(f, [action.id], unknown, { kind: "commander-damage", ...(action.seat ? { target: action.seat } : {}), delta: now - was }));
      break;
    }
  }
}
