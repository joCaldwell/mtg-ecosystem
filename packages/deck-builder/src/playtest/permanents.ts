// Battlefield permanent marks, faces, counters, proliferate, attachments, merged piles, tokens and copies.
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import {
  addCounter, byVisibility, enterLoyal, faceDownLabels, forget, forgetExile, isCovered, isWalker, known, livePlayer,
  NEW_TIMESTAMP, object, playedFace, publicName, stack, takeApart, turned, vanish, zoneOf,
} from "./board.ts";
import { makeObject, type PlaytestSession } from "./frame.ts";
import {
  counterKey, counterName, counterValue, defaultRow, DOORS, FACE_DOWN_COPY, faceDownKind, ids, integer,
  MAX_OPPONENTS, playedCard, PLAYER_COUNTERS, seat, type LogDraft, type TableCard, type TableObject,
} from "./object.ts";

export const tapAction = z.object({ type: z.literal("tap"), ids, tapped: z.boolean() });
/** Morph/manifest style: a battlefield permanent turned face down or up (CR 708).
 * `kind` says how, also for a card already face down, one in a pile included. */
const faceDownAction = z.object({ type: z.literal("face-down"), ids, face_down: z.boolean(), kind: faceDownKind.optional() })
  .refine((a) => a.face_down || !a.kind, "A card turned face up has no kind");
/** Battlefield permanents phase out or in by hand (CR 702.26); nothing phases
 * them in on its own. */
export const phasingAction = z.object({ type: z.literal("phasing"), ids, phased_out: z.boolean() });
/** Record-only battlefield marks: prepared (CR 723.3a) and a Class's level (CR 717.2b). */
export const preparedAction = z.object({ type: z.literal("prepared"), ids, prepared: z.boolean() });
export const classLevelAction = z.object({ type: z.literal("class-level"), id: z.string().min(1), level: z.number().int().min(1).max(3) });
const doorAction = z.object({ type: z.literal("door"), id: z.string().min(1), half: z.enum(DOORS), locked: z.boolean() });
export const counterAction = z
  .object({
    type: z.literal("counter"),
    id: z.string().optional(),
    ids: ids.optional(),
    name: counterName,
    delta: integer,
  })
  .refine((a) => !!a.id !== !!a.ids, "Choose the objects for this counter");
// CR 701.34a: choose permanents and/or players: you (`player`) and any
// opponents by seat.
const proliferateAction = z.object({
  type: z.literal("proliferate"),
  ids: z.array(z.string()).max(1000).refine((a) => new Set(a).size === a.length, "Choose each permanent once"),
  player: z.boolean(),
  seats: z.array(z.number().int().min(1).max(MAX_OPPONENTS)).max(MAX_OPPONENTS).refine((a) => new Set(a).size === a.length, "Choose each player once").optional(),
});
export const editAction = z.object({
  type: z.literal("edit"),
  id: z.string(),
  power: z.string().max(20).nullable().optional(),
  toughness: z.string().max(20).nullable().optional(),
  face: z.number().int().min(0).max(20).optional(),
  cast_count: z.number().int().min(0).max(10000).optional(),
});
export const attachAction = z.object({
  type: z.literal("attach"),
  id: z.string(),
  host: z.string().nullable(),
  /** A player to attach to instead of a host. */
  player: z.number().int().min(0).max(MAX_OPPONENTS).optional(),
});
/** Merges a permanent with another, over or under it (CR 731.2); a pile
 * comes apart again with `split`. */
const mergeAction = z.object({ type: z.literal("merge"), id: z.string().min(1), into: z.string().min(1), over: z.boolean() });
const splitAction = z.object({ type: z.literal("split"), id: z.string().min(1) });
export const tokenAction = z
  .object({
    type: z.literal("token"),
    oracle_id: z.string().optional(),
    copy_id: z.string().optional(),
    /** The player who creates the token: its owner and controller (CR 111.2). */
    for: seat.optional(),
    /** How many to create in one step; 1 when omitted. */
    count: z.number().int().min(1).max(20).optional(),
  })
  .refine(
    (a) => !!a.oracle_id !== !!a.copy_id,
    "Choose a card or an object to copy",
  );
/** Records which card on the table a permanent is a copy of, and that card's
 * face; null: none, and it shows its own front. */
export const copiedAction = z.object({ type: z.literal("copied"), id: z.string().min(1), oracle_id: z.string().min(1).nullable(), face: z.number().int().min(0).optional() });
export const removeTokenAction = z.object({ type: z.literal("remove-token"), ids });
export const monstrousAction = z.object({ type: z.literal("monstrous"), ids, monstrous: z.boolean() });

export const permanentActions = [
  faceDownAction, phasingAction, preparedAction, doorAction, classLevelAction,
  tapAction, counterAction, proliferateAction, editAction, attachAction,
  mergeAction, splitAction, tokenAction, copiedAction, removeTokenAction, monstrousAction,
] as const;
export type PermanentAction = z.infer<(typeof permanentActions)[number]>;

export function performPermanent(session: PlaytestSession, action: PermanentAction, tokenCard: TableCard | undefined, log: LogDraft[]): void {
  const f = session.frame;
  const named = (ids: readonly string[]) => ids.map((id) => object(f, id).oracle_id);
  const unknown = (id: string) => !known(f, id);
  switch (action.type) {
    case "face-down": {
      for (const id of action.ids)
        if (!(action.kind && isCovered(f, id) && object(f, id).face_down) && zoneOf(f, id) !== "battlefield")
          throw new ServiceError("Only battlefield permanents turn face down");
      const changed = action.ids.filter((id) => object(f, id).face_down !== action.face_down);
      // Turned up, a permanent is public; turned down, the entry names it
      // only for its owner, with the label everyone else now uses.
      // A pile turns over as one (CR 731.2).
      const cards = changed.flatMap((id) => [id, ...(object(f, id).covered ?? [])]).filter((id) => object(f, id).face_down !== action.face_down);
      if (changed.length && !action.face_down)
        log.push({ kind: "face-up", cards: named(cards), count: cards.length });
      for (const id of cards) {
        object(f, id).face_down = action.face_down;
        delete object(f, id).face_down_kind;
      }
      if (action.kind) for (const id of action.ids) object(f, id).face_down_kind = action.kind;
      for (const id of changed) {
        const obj = object(f, id);
        obj.timestamp = NEW_TIMESTAMP;
        // Turned down, a Room forgets which doors were unlocked by hand.
        if (action.face_down) delete obj.locked;
        // A face-down permanent is a 2/2 creature (CR 708.2a) and sits with
        // the creatures; turned up, it takes its face's lane again.
        obj.row = action.face_down ? "creatures" : defaultRow(playedFace(session, obj));
      }
      if (changed.length && action.face_down) {
        const labels = faceDownLabels(f, changed);
        log.push({ kind: "face-down", ...(labels ? { labels } : { cards: named(changed) }), count: changed.length, private: true });
      }
      break;
    }
    case "phasing": {
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield")
          throw new ServiceError("Only battlefield permanents phase out");
      const changed = action.ids.filter((id) => !!object(f, id).phased_out !== action.phased_out);
      for (const id of changed) {
        const obj = object(f, id);
        // CR 506.4: a permanent that phases out is removed from combat.
        if (action.phased_out) Object.assign(obj, { phased_out: true, attacking: null });
        else delete obj.phased_out;
      }
      if (changed.length) log.push(...byVisibility(f, changed, unknown, { kind: action.phased_out ? "phase-out" : "phase-in" }));
      break;
    }
    case "prepared": {
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only battlefield permanents are prepared");
      const changed = action.ids.filter((id) => !!object(f, id).prepared !== action.prepared);
      for (const id of changed) {
        const obj = object(f, id);
        if (action.prepared) obj.prepared = true;
        else delete obj.prepared;
      }
      if (changed.length) log.push(...byVisibility(f, changed, unknown, { kind: "prepared", on: action.prepared }));
      break;
    }
    case "monstrous": {
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only battlefield permanents are monstrous");
      const changed = action.ids.filter((id) => !!object(f, id).monstrous !== action.monstrous);
      for (const id of changed) {
        if (action.monstrous) object(f, id).monstrous = true;
        else delete object(f, id).monstrous;
      }
      log.push(...byVisibility(f, changed, unknown, { kind: "monstrous", on: action.monstrous }));
      break;
    }
    case "class-level": {
      if (zoneOf(f, action.id) !== "battlefield") throw new ServiceError("Only battlefield permanents have a level");
      const obj = object(f, action.id);
      if ((obj.class_level ?? 1) === action.level) break;
      if (action.level === 1) delete obj.class_level;
      else obj.class_level = action.level as 2 | 3;
      log.push(...byVisibility(f, [action.id], unknown, { kind: "class-level", value: action.level }));
      break;
    }
    case "door": {
      const obj = object(f, action.id);
      const card = playedCard(session.cards, obj);
      if (zoneOf(f, action.id) !== "battlefield" || obj.face_down || card?.faces.length !== 2 || !/\bRoom\b/.test(card.faces[0]!.type_line ?? ""))
        throw new ServiceError("Only a face-up Room has doors");
      const locked = DOORS.filter((half) => half === action.half ? action.locked : obj.locked?.includes(half));
      if (locked.length === (obj.locked?.length ?? 0)) break;
      if (locked.length) obj.locked = locked;
      else delete obj.locked;
      // The half as its face's index: the client names the door.
      log.push({ kind: "door", cards: [obj.copied ?? obj.oracle_id], count: 1, value: DOORS.indexOf(action.half), on: !action.locked });
      break;
    }
    case "tap":
      for (const id of action.ids) {
        if (zoneOf(f, id) !== "battlefield")
          throw new ServiceError("Only battlefield objects can be tapped");
        object(f, id).tapped = action.tapped;
      }
      break;
    case "counter": {
      const key = counterKey(action.name), targets = action.ids ?? [action.id!];
      // Counters stop at zero, so each object logs the change it really got.
      const changes = new Map<number, string[]>();
      for (const id of targets) {
        const obj = object(f, id), was = counterValue(obj.counters, key);
        addCounter(obj.counters, key, action.delta);
        const delta = counterValue(obj.counters, key) - was;
        if (delta) changes.set(delta, [...(changes.get(delta) ?? []), id]);
      }
      for (const [delta, ids] of changes)
        log.push(...byVisibility(f, ids, unknown, { kind: "counter", name: key, delta }));
      break;
    }
    case "proliferate": {
      // CR 701.34a (2026-11-06): choose any number of permanents and/or
      // players; each chosen one gets one more counter of each kind it
      // already has. https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
      const hit: string[] = [];
      for (const id of action.ids) {
        if (zoneOf(f, id) !== "battlefield")
          throw new ServiceError("Proliferate chooses battlefield permanents");
        const obj = object(f, id), keys = Object.keys(obj.counters);
        for (const key of keys) addCounter(obj.counters, key, 1);
        if (keys.length) hit.push(id);
      }
      let player = false;
      if (action.player)
        for (const name of PLAYER_COUNTERS)
          if (counterValue(f.player.counters, name) > 0) {
            addCounter(f.player.counters, name, 1);
            player = true;
          }
      // The entry names what actually got counters: permanents, the player, or nothing.
      // A chosen opponent's counters, each kind it has, as its own entries.
      const theirs: LogDraft[] = [];
      for (const s of action.seats ?? []) {
        const counters = livePlayer(f, s).counters;
        for (const name of PLAYER_COUNTERS)
          if (counterValue(counters, name) > 0) {
            addCounter(counters, name, 1);
            theirs.push({ kind: "player-counter", name, delta: 1, target: s });
          }
      }
      const entries = byVisibility(f, hit, unknown, { kind: "proliferate" });
      if (!entries.length && (player || !theirs.length)) entries.push({ kind: "proliferate", count: 0 });
      if (entries.length) entries[0]!.on = player;
      log.push(...entries, ...theirs);
      break;
    }
    case "edit": {
      const obj = object(f, action.id), played = playedCard(session.cards, obj), walked = isWalker(playedFace(session, obj));
      if (
        action.face !== undefined &&
        action.face >= Math.max(1, played.faces.length)
      )
        throw new ServiceError("That card face does not exist");
      // Only a double-faced permanent transforms (CR 613.7g): the faces of any
      // other card share its front image.
      if (action.face !== undefined && action.face !== obj.face && !obj.face_down && played.image_back !== null &&
        zoneOf(f, obj.id) === "battlefield") {
        obj.timestamp = NEW_TIMESTAMP;
        log.push({ kind: "transform", cards: [obj.oracle_id], count: 1, value: action.face, ...(obj.controller ? { seat: obj.controller } : {}) });
      }
      for (const key of ["power", "toughness", "face", "cast_count"] as const)
        if (action[key] !== undefined)
          Object.assign(obj, { [key]: action[key] });
      // No card transforms in place into or out of a planeswalker: each is exiled
      // and returns transformed, or enters by that face, so turned over here it entered.
      if (zoneOf(f, obj.id) === "battlefield") turned(session, obj, walked);
      break;
    }
    case "attach": {
      const obj = object(f, action.id);
      if (zoneOf(f, action.id) !== "battlefield")
        throw new ServiceError("Move an attachment onto the battlefield first");
      const from = obj.attached_player ?? obj.attached_to;
      // Attached again to what it is on, nothing happened.
      const attached = (to: number | string | null, name?: string) => {
        if (to === from) return;
        const labels = [...(obj.face_down ? [publicName(session, obj)] : []), ...(name ? [name] : [])];
        log.push({ kind: "attach", count: 1, on: to !== null, ...(obj.face_down ? { private: true } : { cards: [obj.oracle_id] }),
          ...(labels.length ? { labels } : {}), ...(obj.controller ? { seat: obj.controller } : {}) });
      };
      if (action.player !== undefined) {
        if (action.host) throw new ServiceError("Attach to a permanent or a player, not both");
        livePlayer(f, action.player);
        attached(action.player, action.player ? f.opponents[action.player - 1]!.name : "you");
        if (obj.attached_player !== action.player) obj.timestamp = NEW_TIMESTAMP;
        obj.attached_to = null;
        obj.attached_player = action.player;
        break;
      }
      if (action.host) {
        object(f, action.host);
        if (zoneOf(f, action.host) !== "battlefield")
          throw new ServiceError("Choose a battlefield host");
        const visited = new Set([action.id]);
        let host: string | null = action.host;
        while (host) {
          if (visited.has(host))
            throw new ServiceError("Attachments cannot form a cycle");
          visited.add(host);
          host = object(f, host).attached_to;
        }
      }
      attached(action.host, action.host ? publicName(session, object(f, action.host)) : undefined);
      // Attached again to the same host, it keeps its timestamp (CR 701.3b).
      if (action.host && obj.attached_to !== action.host) obj.timestamp = NEW_TIMESTAMP;
      obj.attached_to = action.host;
      delete obj.attached_player;
      break;
    }
    case "merge": {
      const obj = object(f, action.id), host = object(f, action.into);
      if (zoneOf(f, obj.id) !== "battlefield" || zoneOf(f, host.id) !== "battlefield") throw new ServiceError("Only battlefield permanents merge");
      if (obj === host) throw new ServiceError("Choose another permanent to merge with");
      // Named as they were before the merge, a face-down one by its label.
      const into = publicName(session, host);
      log.push({ kind: "merge", ...(obj.face_down ? { labels: [publicName(session, obj), into], private: true } : { cards: [obj.oracle_id], labels: [into] }),
        count: 1, on: action.over, ...(obj.controller ? { seat: obj.controller } : {}) });
      const cards = [obj.id, ...(obj.covered ?? [])], under = [host.id, ...(host.covered ?? [])];
      // The merging permanent is gone as one of its own, so nothing names it: only its cards stay.
      forget(f, [obj.id]);
      for (const other of Object.values(f.objects)) {
        if (other.links) other.links.rows = other.links.rows.filter((l) => l.other !== obj.id);
        if (other.blocking) other.blocking = other.blocking.filter((id) => id !== obj.id);
        if (other.targets) other.targets = other.targets.filter((t) => !("id" in t && t.id === obj.id));
        if (other.attacking_permanent?.id === obj.id) delete other.attacking_permanent.id;
      }
      for (const holder of [f.player, ...f.opponents]) if (holder.ring_bearer === obj.id) delete holder.ring_bearer;
      f.zones.battlefield = f.zones.battlefield.filter((id) => id !== obj.id);
      stack(f, host, action.over ? [...cards, ...under] : [...under, ...cards]);
      break;
    }
    case "split": {
      const pile = object(f, action.id);
      if (zoneOf(f, pile.id) !== "battlefield" || !pile.covered) throw new ServiceError("Only a merged pile splits");
      const count = pile.covered.length + 1;
      log.push(...byVisibility(f, [pile.id], unknown, { kind: "split", ...(pile.controller ? { seat: pile.controller } : {}) }).map((entry) => ({ ...entry, value: count })));
      takeApart(session, pile.id);
      break;
    }
    case "token": {
      // The creating player owns and controls the token (CR 111.2); none is
      // created for a player who left the game (CR 800.4b).
      const seat = action.for ?? 0;
      livePlayer(f, seat);
      for (let made = 0; made < (action.count ?? 1); made++) {
        let obj: TableObject;
        if (action.copy_id) {
          const original = object(f, action.copy_id);
          if (original.ability) throw new ServiceError("An ability is copied onto the stack, not the battlefield");
          // Only what it is: status, counters, damage, combat and every other
          // mark stay with the original (CR 707.2).
          const { face, row, power, toughness } = original;
          obj = { ...makeObject(playedCard(session.cards, original)), token: true, face, row, power, toughness };
          // A copy of a face-down permanent copies its face-down values: a
          // face-up nameless 2/2 that cannot be turned face up (CR 707.2, 708.2a).
          if (original.face_down) {
            session.cards[FACE_DOWN_COPY.oracle_id] ??= structuredClone(FACE_DOWN_COPY);
            Object.assign(obj, { oracle_id: FACE_DOWN_COPY.oracle_id, face: 0, power: null, toughness: null, row: "creatures" });
          }
        } else {
          if (!tokenCard)
            throw new ServiceError("Choose a card from the database");
          session.cards[tokenCard.oracle_id] = tokenCard;
          obj = { ...makeObject(tokenCard), token: true };
        }
        obj.owner = obj.controller = seat;
        f.objects[obj.id] = obj;
        const to = session.cards[obj.oracle_id].emblem ? "command" : "battlefield";
        if (to === "battlefield") {
          Object.assign(obj, { entered: { turn: f.turn, seat: f.active }, timestamp: NEW_TIMESTAMP });
          enterLoyal(session, obj);
        }
        f.zones[to].push(obj.id);
        // Like tokens made in one step share a line: "Created Warrior ×3".
        const last = log.at(-1);
        if (last?.kind === "token" && last.cards?.[0] === obj.oracle_id && last.to === to && last.target === (seat || undefined)) last.count = (last.count ?? 1) + 1;
        else log.push({ kind: "token", cards: [obj.oracle_id], count: 1, to, ...(seat ? { target: seat } : {}) });
      }
      break;
    }
    case "copied": {
      const obj = object(f, action.id), { oracle_id } = action, card = oracle_id === null ? null : session.cards[oracle_id];
      if (zoneOf(f, obj.id) !== "battlefield") throw new ServiceError("Only a permanent is a copy");
      if (card === undefined || (action.face ?? 0) >= Math.max(1, card?.faces.length ?? 0)) throw new ServiceError("Choose a card on the table to copy");
      if (card && (obj.token || obj.face_down)) throw new ServiceError("Only a card that is face up can be a copy");
      if (!card && obj.copied === undefined) break;
      const walked = isWalker(playedFace(session, obj));
      // What it chose, exiled or unlocked belongs to what it was.
      forgetExile(obj);
      for (const mark of ["copied", "remembered", "locked", "class_level"] as const) delete obj[mark];
      Object.assign(obj, { ...(card ? { copied: card.oracle_id } : {}), face: action.face ?? 0, power: null, toughness: null });
      if (!obj.face_down) {
        obj.row = defaultRow(playedFace(session, obj));
        turned(session, obj, walked);
      }
      const of = playedFace(session, obj);
      log.push(...byVisibility(f, [obj.id], unknown, { kind: "copied", on: !!card, ...(card ? { labels: [of.name.slice(0, 60)] } : {}), ...(obj.controller ? { seat: obj.controller } : {}) }));
      break;
    }
    case "remove-token": {
      for (const id of action.ids)
        if (!object(f, id).token)
          throw new ServiceError("Only tokens can be removed from the table");
      vanish(f, action.ids);
      break;
    }
  }
}
