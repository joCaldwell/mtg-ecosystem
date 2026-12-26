// Shared table lookups, permanent cleanup, pile stacking, card faces, visibility and counter helpers.
import { ServiceError } from "../errors.ts";
import type { Frame, ManualEffect, Opening, Opponent, PlayerState, PlaytestSession } from "./frame.ts";
import {
  COUNTER_LIMIT, counterValue, defaultRow, ownFace, playedCard, PUBLIC_ZONES, ZONES,
  type CardFace, type LogDraft, type TableObject, type Zone,
} from "./object.ts";

/** CR 607, 702.99c. Forgetting exile answers doesn't detach encoded cards. */
export function forgetExile({ links }: TableObject) {
  if (!links) return;
  links.known = false;
  links.rows = links.rows.filter((l) => l.kind !== "exiled");
}

/** The cards a seat owns in one zone, in zone order. The table keeps one list
 * per zone; each player's library, hand, graveyard, exile and command zone are
 * the cards in it they own (CR 400.3). */
export function owned(f: Frame, zone: Zone, seat: number): string[] {
  return f.zones[zone].filter((id) => f.objects[id]!.owner === seat);
}
/** Whether a seat takes turns: you, and each opponent in the game playing a deck. */
export function takesTurns(f: Frame, seat: number): boolean {
  const o = f.opponents[seat - 1];
  return seat === 0 || (!!o?.deck && o.defeated_turn === null);
}
/** A seat's opening hand: yours, or a live opponent's playing a deck. */
export function openingOf(f: Frame, seat: number): Opening | null {
  if (!seat) return f.opening;
  const o = f.opponents[seat - 1];
  return o && o.defeated_turn === null ? o.opening : null;
}
export function topRevealed(f: Frame, seat: number): boolean {
  return seat ? !!f.opponents[seat - 1]?.top_revealed : f.player.top_revealed;
}
/** The timestamp of a permanent given a new one by the action in progress,
 * until `stampNew` orders it. */
export const NEW_TIMESTAMP = 0;
/** Puts the permanents this action gave a new timestamp after all others: the
 * active player's first, then each other player's in turn order (CR 613.7m). */
export function stampNew(f: Frame) {
  const field = f.zones.battlefield.map((id) => f.objects[id]!), seats = f.opponents.length + 1;
  const turnOrder = (obj: TableObject) => (obj.controller - f.active + seats) % seats;
  let last = field.reduce((max, obj) => Math.max(max, obj.timestamp ?? 0), 0);
  for (const obj of field.filter((o) => o.timestamp === NEW_TIMESTAMP).sort((a, b) => turnOrder(a) - turnOrder(b))) obj.timestamp = ++last;
}
export function zoneOf(frame: Frame, id: string): Zone {
  const zone = ZONES.find((z) => frame.zones[z].includes(id));
  if (!zone)
    throw new ServiceError("This object is no longer on the table", 404);
  return zone;
}
export function object(frame: Frame, id: string): TableObject {
  const obj = frame.objects[id];
  if (!obj)
    throw new ServiceError("This object is no longer on the table", 404);
  return obj;
}
/** Whether a card is under another in a merged pile. */
export const isCovered = (f: Frame, id: string) => f.zones.battlefield.some((top) => f.objects[top]!.covered?.includes(id));
/** Takes a permanent's state off a card, which is then only a card and keeps
 * the side it shows. */
export function unfield(obj: TableObject) {
  Object.assign(obj, { tapped: false, counters: {}, power: null, toughness: null });
  delete obj.phased_out;
  delete obj.prepared;
  delete obj.class_level;
  delete obj.locked;
  delete obj.goaded;
  delete obj.monstrous;
  delete obj.remembered;
  delete obj.links;
  delete obj.copied;
  obj.attached_to = null;
  delete obj.attached_player;
  // A new object in its owner's zone (CR 400.3, 400.7); its attack mark
  // clears.
  obj.controller = obj.owner;
  obj.control = [];
  obj.attacking = null;
  delete obj.entered;
  delete obj.control_changed;
  delete obj.timestamp;
}
/** What a card brings to a pile; everything else is the permanent's. */
const CARD_FIELDS = ["id", "oracle_id", "token", "copy", "copied", "role", "owner", "face", "face_down", "face_down_kind", "cast_count"] as const;
/** Makes a permanent these cards, top first, keeping its state (CR 731.2).
 * What named the permanent names its new top card. */
export function stack(f: Frame, was: TableObject, ids: readonly string[]) {
  const [first, ...covered] = ids, top = f.objects[first!]!;
  const cardOf = (obj: TableObject) => Object.fromEntries(CARD_FIELDS.flatMap((key) => obj[key] === undefined ? [] : [[key, obj[key]]]));
  const { copy: _copy, copied: _copied, covered: _covered, face_down_kind: _kind, ...state } = was;
  const now = { ...state, ...cardOf(top), ...(covered.length ? { covered } : {}) } as TableObject;
  if ((now.control.at(-1) ?? now.owner) !== now.controller) now.control = [...now.control, now.controller];
  if (now.face_down) now.row = "creatures";
  for (const id of [was.id, ...covered]) {
    const obj = f.objects[id];
    if (!obj || id === now.id) continue;
    const { copied } = obj;
    unfield(obj);
    if (copied !== undefined) obj.copied = copied;
    delete obj.covered;
  }
  f.objects[now.id] = now;
  if (now.id === was.id) return;
  const named = (id: string) => (id === was.id ? now.id : id);
  f.zones.battlefield = f.zones.battlefield.map(named);
  for (const obj of Object.values(f.objects)) {
    for (const link of obj.links?.rows ?? []) if (link.kind === "paired") link.other = named(link.other);
    if (obj.attached_to === was.id) obj.attached_to = now.id;
    if (obj.blocking) obj.blocking = obj.blocking.map(named);
    if (obj.attacking_permanent?.id === was.id) obj.attacking_permanent.id = now.id;
    if (obj.targets) obj.targets = obj.targets.map((t) => ("id" in t ? { id: named(t.id) } : t));
  }
  for (const holder of [f.player, ...f.opponents]) if (holder.ring_bearer === was.id) holder.ring_bearer = now.id;
  for (const e of f.effects ?? []) {
    e.cards = e.cards.map(named);
    if (e.source?.id === was.id) e.source.id = now.id;
  }
}
export const isWalker = (face: { type_line?: string | null }) => /\bPlaneswalker\b/.test(face.type_line ?? "");
/** A planeswalker enters with its printed loyalty (CR 306.5b), unless it has
 * some, is face down or prints no plain number. */
export function enterLoyal(session: PlaytestSession, obj: TableObject) {
  const face = playedFace(session, obj), printed = face.loyalty ?? playedCard(session.cards, obj).loyalty;
  if (!obj.face_down && !obj.counters.loyalty && isWalker(face) && /^[1-9]\d*$/.test(printed ?? "")) obj.counters.loyalty = Number(printed);
}
/** A permanent that became a planeswalker in place entered as one; one that is
 * a planeswalker no more has no loyalty. */
export function turned(session: PlaytestSession, obj: TableObject, walked: boolean) {
  if (isWalker(playedFace(session, obj)) === walked) return;
  if (walked) delete obj.counters.loyalty;
  else enterLoyal(session, obj);
}
/** Takes a pile apart: the top card stays the permanent, and each card under
 * it lies beside it under the same controller, with nothing on it. Returns
 * every card, top first. */
export function takeApart(session: PlaytestSession, id: string): string[] {
  const f = session.frame, pile = object(f, id), covered = pile.covered ?? [];
  if (!covered.length) return [id];
  delete pile.covered;
  for (const under of covered) {
    const obj = f.objects[under]!;
    Object.assign(obj, { controller: pile.controller, control: pile.controller === obj.owner ? [] : [pile.controller], timestamp: NEW_TIMESTAMP,
      row: obj.face_down ? "creatures" : defaultRow(playedFace(session, obj)), ...(pile.entered ? { entered: { ...pile.entered } } : {}) });
  }
  f.zones.battlefield.splice(f.zones.battlefield.indexOf(id) + 1, 0, ...covered);
  return [id, ...covered];
}
/** Lets go of permanents that are gone: nothing stays attached to them and
 * no effect names them. */
export function forget(frame: Frame, ids: readonly string[]) {
  for (const other of Object.values(frame.objects))
    if (other.attached_to && ids.includes(other.attached_to)) other.attached_to = null;
  pruneEffects(frame, (e) => { e.cards = e.cards.filter((id) => !ids.includes(id)); });
}
/** Objects that leave the table. A pile keeps its other cards. */
export function vanish(frame: Frame, ids: readonly string[]) {
  if (!ids.length) return;
  for (const id of [...frame.zones.battlefield]) {
    const pile = frame.objects[id]!, cards = [id, ...(pile.covered ?? [])], left = cards.filter((card) => !ids.includes(card));
    if (left.length && left.length < cards.length) stack(frame, pile, left);
  }
  for (const z of ZONES) frame.zones[z] = frame.zones[z].filter((id) => !ids.includes(id));
  for (const id of ids) delete frame.objects[id];
  forget(frame, ids);
  // Nothing else names a gone object: a commander's damage tally and a
  // chosen bottom card go with it.
  for (const p of [frame.player, ...frame.opponents])
    for (const id of ids) delete p.commander_damage[id];
  for (const o of [frame.opening, ...frame.opponents.map((p) => p.opening)])
    if (o) o.bottom = o.bottom.filter((id) => !ids.includes(id));
  for (const e of frame.effects ?? []) if (e.source?.id && ids.includes(e.source.id)) e.source.id = null;
}
/** Takes gone cards or seats out of each effect. One left naming nothing
 * ends with them; one that named nothing applies to the table and stays. */
export function pruneEffects(frame: Frame, prune: (effect: ManualEffect) => void) {
  if (!frame.effects) return;
  frame.effects = frame.effects.filter((e) => {
    const named = e.cards.length + e.seats.length;
    prune(e);
    return !named || e.cards.length + e.seats.length > 0;
  });
  if (!frame.effects.length) delete frame.effects;
}
/** An opponent still in the game, by seat. */
export function liveOpponent(frame: Frame, seat: number): Opponent {
  const o = frame.opponents[seat - 1];
  if (!o) throw new ServiceError("That opponent is not at this table");
  if (o.defeated_turn !== null) throw new ServiceError(`${o.name} has left the game`);
  return o;
}
/** A player still in the game: you (0) or a live opponent. */
export function livePlayer(frame: Frame, seat: number): PlayerState | Opponent {
  return seat === 0 ? frame.player : liveOpponent(frame, seat);
}
/** Counters never go below zero; a kind at zero is gone. */
export function addCounter(counters: Record<string, number>, key: string, delta: number) {
  if (key === "__proto__") throw new ServiceError("Choose another counter name");
  const n = Math.max(0, counterValue(counters, key) + delta);
  if (n > COUNTER_LIMIT) throw new ServiceError("Counter value is too large");
  if (n) counters[key] = n;
  else delete counters[key];
}
export function faceOf(session: PlaytestSession, obj: TableObject): CardFace {
  const card = session.cards[obj.oracle_id];
  return card.faces[ownFace(obj)] ?? card;
}
export function playedFace(session: PlaytestSession, obj: TableObject): CardFace {
  const card = playedCard(session.cards, obj);
  return card.faces[obj.face] ?? card;
}
/** The name it shows: both halves' for a fused spell (CR 702.102b). */
const shownName = (session: PlaytestSession, obj: TableObject) =>
  obj.fused ? session.cards[obj.oracle_id]!.faces.map((face) => face.name).join(" // ") : faceOf(session, obj).name;
/** A card's name for the log: a face-down permanent goes by its label. */
export const publicName = (session: PlaytestSession, obj: TableObject) =>
  obj.face_down && session.frame.zones.battlefield.includes(obj.id) ? faceDownLabels(session.frame, [obj.id])![0]! : shownName(session, obj).slice(0, 60);
/** Whether every player knows which card this is right now: it is in a
 * public zone and face up, or it is the library's revealed top card. */
export function known(f: Frame, id: string): boolean {
  if (isCovered(f, id)) return !object(f, id).face_down;
  const zone = zoneOf(f, id);
  if (zone === "library") {
    const owner = object(f, id).owner;
    return id === f.revealed || (topRevealed(f, owner) && owned(f, "library", owner)[0] === id);
  }
  return PUBLIC_ZONES.has(zone) && !object(f, id).face_down;
}
/** Entries for the same event over several objects, split so each card is
 * private or public by what other players knew of it at that moment. */
export function byVisibility(f: Frame, ids: readonly string[], isPrivate: (id: string) => boolean, entry: LogDraft): LogDraft[] {
  const groups = [ids.filter((id) => !isPrivate(id)), ids.filter(isPrivate)];
  return groups.flatMap((group, hidden) => {
    if (!group.length) return [];
    // Face-down permanents are written by their public labels alone: the
    // entry never holds what they are (CR 708.5).
    const labels = hidden ? faceDownLabels(f, group) : undefined;
    return [{ ...entry, ...(labels ? { labels } : { cards: group.map((id) => object(f, id).oracle_id) }), count: group.length,
      ...(hidden ? { private: true } : {}) }];
  });
}
/** The public names of face-down permanents: "Face-down 1", "Face-down 2"…
 * in battlefield order, as the table shows them (CR 708.5–6). Undefined
 * unless every one of `ids` is a face-down permanent. */
export function faceDownLabels(f: Frame, ids: readonly string[]): string[] | undefined {
  const order = f.zones.battlefield.filter((id) => object(f, id).face_down);
  const labels = ids.map((id) => order.indexOf(id));
  return labels.every((n) => n >= 0) ? labels.map((n) => `Face-down ${n + 1}`) : undefined;
}
