// Stack objects: abilities, spell copies, targets, modes, X, extra costs and fuse.
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import { isCovered, livePlayer, object, publicName, zoneOf } from "./board.ts";
import { makeObject, type Frame, type PlaytestSession } from "./frame.ts";
import {
  costList, modeList, PUBLIC_ZONES, stackTarget, xValue,
  type LogDraft, type TableCard, type TableObject,
} from "./object.ts";

const abilityAction = z.object({ type: z.literal("ability"), source: z.string().min(1), kind: z.enum(["activated", "triggered"]), text: z.string().trim().min(1).max(500) });
/** A copy of a spell on the stack, with its targets (CR 707.10). */
const copyAction = z.object({ type: z.literal("copy"), id: z.string().min(1) });
const targetsAction = z.object({ type: z.literal("targets"), id: z.string().min(1), targets: z.array(stackTarget).max(100) });
const modesAction = z.object({ type: z.literal("modes"), id: z.string().min(1), modes: modeList });
const xAction = z.object({ type: z.literal("x"), id: z.string().min(1), x: xValue.nullable() });
const costsAction = z.object({ type: z.literal("costs"), id: z.string().min(1), costs: costList });
const fusedAction = z.object({ type: z.literal("fused"), id: z.string().min(1), fused: z.boolean() });

export const stackActions = [abilityAction, copyAction, targetsAction, modesAction, xAction, costsAction, fusedAction] as const;
export type StackAction = z.infer<(typeof stackActions)[number]>;

/** Whether every player can tell which object a target is: in a public
 * zone, and face up unless it is a face-down permanent (CR 708.5). */
function targetable(f: Frame, id: string): boolean {
  if (isCovered(f, id)) return false;
  const zone = zoneOf(f, id);
  return PUBLIC_ZONES.has(zone) && (!f.objects[id]!.face_down || zone === "battlefield");
}
/** The choices recorded for a stack object besides its targets. */
const CHOICES = ["modes", "x", "costs", "fused"] as const;
/** What a copy of a stack object keeps: its targets, modes, X, additional
 * costs and both halves of a fused spell (CR 707.10). */
const announced = (obj: TableObject): Partial<TableObject> =>
  structuredClone(Object.fromEntries((["targets", ...CHOICES] as const).flatMap((key) => obj[key] === undefined ? [] : [[key, obj[key]]])));
/** Records one choice for a stack object, or none with undefined, and logs a
 * change. How many, and which are legal, is the engine's to judge (CR 601.2b). */
function choose<K extends (typeof CHOICES)[number]>(f: Frame, id: string, key: K, value: TableObject[K] | undefined, log: LogDraft[], entry: LogDraft) {
  const obj = object(f, id);
  if (zoneOf(f, id) !== "stack") throw new ServiceError("Only an object on the stack has modes, X, costs or a second half");
  if (JSON.stringify(obj[key]) === JSON.stringify(value)) return;
  if (value === undefined) delete obj[key];
  else obj[key] = value;
  log.push({ ...entry, cards: [obj.oracle_id], count: 1, ...(obj.ability ? { name: obj.ability.kind } : {}), ...(obj.controller ? { seat: obj.controller } : {}) });
}
/** Whether a card is a split card with fuse printed (CR 702.102a). */
const hasFuse = (card: TableCard | undefined) => card?.faces.length === 2 && card.faces.some((face) => /^Fuse\b/m.test(face.oracle_text ?? ""));
/** Recorded targets and choices live on the stack: an object that leaves it
 * keeps none, and a target that left the table, went out of sight or left the game
 * drops out. */
export function tidyTargets(f: Frame) {
  const stack = new Set(f.zones.stack);
  for (const obj of Object.values(f.objects)) {
    if (!stack.has(obj.id)) for (const key of CHOICES) delete obj[key];
    if (!obj.targets) continue;
    if (stack.has(obj.id)) obj.targets = obj.targets.filter((t) => "id" in t
      ? f.objects[t.id] && targetable(f, t.id)
      : t.seat === 0 || (f.opponents[t.seat - 1] && f.opponents[t.seat - 1]!.defeated_turn === null));
    if (!stack.has(obj.id) || !obj.targets.length) delete obj.targets;
  }
}

export function performStack(session: PlaytestSession, action: StackAction, log: LogDraft[]): void {
  const f = session.frame;
  switch (action.type) {
    case "ability": {
      // The player puts any ability on the stack; the table checks only
      // that its source can be shown: a card nobody's library hides, and no
      // face-down permanent, which has no abilities (CR 708.2a).
      const source = object(f, action.source), from = zoneOf(f, source.id);
      if (from === "library" || (source.face_down && !source.ability)) throw new ServiceError("Choose a face-up card outside the library");
      const obj: TableObject = { ...makeObject(session.cards[source.oracle_id]!), oracle_id: source.oracle_id, printing: source.printing, face: source.face,
        owner: source.controller, controller: source.controller, ability: { kind: action.kind, text: action.text, ...(source.ability ? { copy: true as const } : {}) }, ...(source.ability ? announced(source) : {}) };
      f.objects[obj.id] = obj;
      f.zones.stack.push(obj.id);
      log.push({ kind: "ability", cards: [obj.oracle_id], count: 1, name: action.kind, on: true, ...(source.ability ? { from: "stack" as const } : {}), ...(obj.controller ? { seat: obj.controller } : {}) });
      break;
    }
    case "copy": {
      // Any spell on the stack is copied; the player records what the copy
      // then does (new targets, its resolution) by hand.
      const source = object(f, action.id);
      if (zoneOf(f, source.id) !== "stack" || source.ability) throw new ServiceError("Copy a spell on the stack");
      const obj: TableObject = { ...makeObject(session.cards[source.oracle_id]!), oracle_id: source.oracle_id, printing: source.printing, face: source.face,
        owner: source.controller, controller: source.controller, token: true, copy: true, ...announced(source) };
      f.objects[obj.id] = obj;
      f.zones.stack.push(obj.id);
      log.push({ kind: "copy", cards: [obj.oracle_id], count: 1, ...(obj.controller ? { seat: obj.controller } : {}) });
      break;
    }
    case "targets": {
      // The player records what a stack object targets; the table checks only
      // that each is a public object or a player still in the game. Which
      // targets are legal is the engine's to judge (CR 115.1, 601.2c).
      const obj = object(f, action.id);
      if (zoneOf(f, obj.id) !== "stack") throw new ServiceError("Only an object on the stack has targets");
      for (const t of action.targets) {
        if ("seat" in t) livePlayer(f, t.seat);
        else if (t.id === obj.id || !targetable(f, t.id)) throw new ServiceError("Choose a card on the table or a player");
      }
      const keys = action.targets.map((t) => "id" in t ? t.id : `seat:${t.seat}`);
      if (new Set(keys).size !== keys.length) throw new ServiceError("Choose each target once");
      if (JSON.stringify(obj.targets ?? []) === JSON.stringify(action.targets)) break;
      if (action.targets.length) obj.targets = action.targets.map((t) => ({ ...t }));
      else delete obj.targets;
      const labels = action.targets.map((t) => "seat" in t ? (t.seat ? f.opponents[t.seat - 1]!.name : "you") : publicName(session, object(f, t.id)));
      log.push({ kind: "target", cards: [obj.oracle_id], count: 1, ...(labels.length ? { labels } : { on: false }),
        ...(obj.ability ? { name: obj.ability.kind } : {}), ...(obj.controller ? { seat: obj.controller } : {}) });
      break;
    }
    case "modes":
      choose(f, action.id, "modes", action.modes.length ? [...action.modes] : undefined, log, { kind: "mode", ...(action.modes.length ? { labels: [...action.modes] } : { on: false }) });
      break;
    case "x":
      choose(f, action.id, "x", action.x ?? undefined, log, { kind: "x", ...(action.x === null ? { on: false } : { value: action.x }) });
      break;
    case "costs":
      choose(f, action.id, "costs", action.costs.length ? [...action.costs] : undefined, log, { kind: "cost", ...(action.costs.length ? { labels: [...action.costs] } : { on: false }) });
      break;
    case "fused": {
      const obj = object(f, action.id);
      if (action.fused && (obj.ability || !hasFuse(session.cards[obj.oracle_id]))) throw new ServiceError("Only a split card with fuse is cast as both halves");
      choose(f, action.id, "fused", action.fused || undefined, log, { kind: "fuse", on: action.fused });
      break;
    }
  }
}
