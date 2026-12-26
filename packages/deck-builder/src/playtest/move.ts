// Zone transitions, move logging, spell resolution routing and kept-board import.
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import { enterLoyal, faceOf, known, NEW_TIMESTAMP, object, openingOf, owned, playedFace, takeApart, unfield, vanish, zoneOf } from "./board.ts";
import { boardSchema, type Frame, type PlaytestSession } from "./frame.ts";
import {
  cardSchema, defaultRow, ids, MADE_TOKEN, MOVE_INTENTS, PUBLIC_ZONES, ROWS, SHARED_ZONES, ZONES,
  type CardFace, type LogDraft, type MoveIntent, type PlaytestLogKind, type Row, type Zone,
} from "./object.ts";

export const moveObject = z.object({
  type: z.literal("move"),
  ids,
  zone: z.enum(ZONES),
  row: z.enum(ROWS).optional(),
  index: z.number().int().min(0).max(10000).optional(),
  /** Omitted, the cards are put there. Only a cast counts toward commander
   * tax (CR 903.8) and the spells total. */
  intent: z.enum(MOVE_INTENTS).optional(),
  /** Place face down on the battlefield or in exile. */
  face_down: z.boolean().optional(),
});
export const faceDownDestination = (a: { zone: string; face_down?: boolean }) => !a.face_down || a.zone === "battlefield" || a.zone === "exile";
const moveAction = moveObject.refine(faceDownDestination, "Place cards face down on the battlefield or in exile");
/** The board a rules game ended on, in place of this one. The service checks
 * it and loads the cards it names; `made` are tokens no catalog has. */
const boardAction = z.object({
  type: z.literal("board"),
  frame: boardSchema,
  made: z.array(cardSchema.extend({ oracle_id: z.string().regex(MADE_TOKEN) })).max(300),
});
export const moveActions = [moveAction, boardAction] as const;
export type MoveAction = z.infer<typeof moveAction> | z.infer<typeof boardAction>;

export function move(
  frame: Frame,
  ids: string[],
  zone: Zone,
  index?: number,
  row?: Row,
  cast = false,
  faceDown = false,
  foretold?: { turn: number; seat: number },
) {
  for (const id of ids) {
    const obj = object(frame, id),
      source = zoneOf(frame, id);
    // CR 903.8 (2026-11-06): commander tax counts each cast from the command
    // zone. Putting a commander onto the battlefield is not a cast.
    if (cast && obj.role === "commander" && source === "command" && (zone === "stack" || zone === "battlefield"))
      obj.cast_count++;
    // Exile turns a face-down card up as it leaves; it is foretold and on an
    // adventure no more.
    if (source === "exile" && zone !== "exile") {
      obj.face_down = false;
      delete obj.foretold;
      delete obj.on_adventure;
      // Back in exile it is a new object, which nothing there exiled (CR 400.7).
      for (const { links } of Object.values(frame.objects)) if (links) links.rows = links.rows.filter((l) => l.other !== id);
    }
    // Nobody said what exiled it, so no link is known to be whole. A player foretells their own (CR 702.143a).
    if (zone === "exile" && source !== "exile" && foretold === undefined)
      for (const { links } of Object.values(frame.objects)) if (links) {
        links.known = false;
        links.rows = links.rows.filter((l) => l.kind !== "exiled");
      }
    // A card shows a chosen side only on the battlefield and the stack: in any
    // other zone it is its front, or both halves (CR 709.4, 712.8a).
    if ((source === "battlefield" || source === "stack") && zone !== "battlefield" && zone !== "stack") obj.face = 0;
    if (source === "battlefield" && zone !== "battlefield") {
      // A face-down permanent leaving the battlefield is revealed (CR 708.9).
      obj.face_down = false;
      delete obj.face_down_kind;
      unfield(obj);
      for (const other of Object.values(frame.objects))
        if (other.attached_to === id) other.attached_to = null;
    }
    if (zone === "battlefield" && source !== "battlefield") obj.entered = { turn: frame.turn, seat: frame.active };
    if (zone === "battlefield" && (source !== "battlefield" || (faceDown && !obj.face_down))) obj.timestamp = NEW_TIMESTAMP;
    if (source === "hand" && zone !== "hand") {
      const opening = openingOf(frame, obj.owner);
      if (opening?.bottom.includes(id)) opening.bottom = opening.bottom.filter((picked) => picked !== id);
    }
    if (faceDown) {
      for (const card of [id, ...(obj.covered ?? [])]) frame.objects[card]!.face_down = true;
      delete obj.on_adventure;
    }
    if (foretold !== undefined) obj.foretold = foretold;
    if (row) obj.row = row;
    // A face-down permanent is a 2/2 creature (CR 708.2a): its lane follows.
    if (obj.face_down && zone === "battlefield") obj.row = "creatures";
  }
  for (const z of ZONES)
    frame.zones[z] = frame.zones[z].filter((id) => !ids.includes(id));
  const list = frame.zones[zone];
  if (index === undefined || SHARED_ZONES.has(zone)) list.splice(index === undefined ? list.length : Math.min(index, list.length), 0, ...ids);
  // Each card goes to its owner's zone (CR 400.3), where the index counts
  // that owner's cards: before the owner's card at that position, or after
  // the owner's last.
  else for (const owner of new Set(ids.map((id) => frame.objects[id]!.owner))) {
    let seen = 0, at = list.length;
    for (const [i, id] of list.entries())
      if (frame.objects[id]!.owner === owner && seen++ === index) { at = i; break; }
    list.splice(at, 0, ...ids.filter((id) => frame.objects[id]!.owner === owner));
  }
  // A token anywhere but the battlefield ceases to exist (CR 111.7, 704.5d);
  // an ability off the stack is gone.
  if (zone !== "battlefield") vanish(frame, ids.filter((id) => frame.objects[id].token));
  if (zone !== "stack") vanish(frame, ids.filter((id) => frame.objects[id]?.ability));
}
/** A moving card stays private when nobody else knew it before and nobody
 * sees it after: it moves between hidden zones, or onto the battlefield or
 * into exile face down. A face-down permanent leaving the battlefield
 * face up is revealed (CR 708.9). */
function privateMove(f: Frame, id: string, to: Zone, faceDown: boolean): boolean {
  if (zoneOf(f, id) === "battlefield" && to !== "battlefield" && !faceDown) return false;
  return !known(f, id) && (!PUBLIC_ZONES.has(to) || ((to === "battlefield" || to === "exile") && faceDown));
}
const isLand = (face: CardFace) => /\bLand\b/.test(face.type_line ?? "");
const isInstantOrSorcery = (face: CardFace) => /\b(Instant|Sorcery)\b/.test(face.type_line ?? "");
/** Where a spell showing this face goes as it resolves: an Adventure into
 * exile (CR 716.3d), any other instant or sorcery into its owner's graveyard
 * (CR 608.2n), a permanent spell onto the battlefield (CR 608.3). */
function resolvesTo(face: CardFace): "exile" | "graveyard" | "battlefield" {
  if (!isInstantOrSorcery(face)) return "battlefield";
  return /\bAdventure\b/.test(face.type_line ?? "") ? "exile" : "graveyard";
}
/** Log entries for a move, before it happens. Reordering within a zone other
 * than the library and changing battlefield lanes are not logged. The intent
 * names the kind: a land played from the hand (CR 305.1), a spell cast, a
 * spell resolving off the stack; otherwise the cards are put there. */
function moveEntries(
  session: PlaytestSession,
  ids: readonly string[],
  zone: Zone,
  index: number | undefined,
  intent: MoveIntent,
  faceDown: boolean,
): LogDraft[] {
  const f = session.frame, out: LogDraft[] = [];
  // The position the cards actually take: the index is clamped to the
  // library left once they are lifted out of it.
  // Each card's own position: they go in as one run, so the nth card of the
  // run lands n - 1 places below the first.
  // Each owner's cards go into that owner's library as their own run.
  const run = new Map<number, number>();
  const positionOf = (owner: number) => {
    const i = run.get(owner) ?? 0;
    run.set(owner, i + 1);
    if (zone !== "library") return undefined;
    if (index === undefined) return "bottom" as const;
    return Math.min(index, owned(f, "library", owner).filter((id) => !ids.includes(id)).length) + 1 + i;
  };
  const kind: PlaytestLogKind = intent === "place" ? "move" : intent;
  for (const id of ids) {
    const obj = object(f, id), from = zoneOf(f, id), face = faceOf(session, obj);
    // An ability resolves or is removed, whatever the zone named: it leaves the stack and is gone.
    if (obj.ability) {
      if (intent !== "place" && intent !== "resolve") throw new ServiceError("An ability only resolves or leaves the stack");
      if (zone !== "stack")
        out.push({ kind: intent === "resolve" ? "resolve" : "ability", cards: [obj.oracle_id], count: 1, name: obj.ability.kind,
          ...(intent === "resolve" ? {} : { on: false }), ...(obj.controller ? { seat: obj.controller } : {}) });
      continue;
    }
    const position = positionOf(obj.owner);
    if (intent === "land" && (from !== "hand" || zone !== "battlefield" || !isLand(face)))
      throw new ServiceError("Only a land card from the hand is played onto the battlefield");
    if (intent === "cast" && (zone !== "stack" && zone !== "battlefield" || from === zone))
      throw new ServiceError("A spell is cast onto the stack");
    if (intent === "cast" && zone === "battlefield" && !faceDown && (isLand(face) || isInstantOrSorcery(face)))
      throw new ServiceError("Instants and sorceries are cast onto the stack");
    // A land is played, never cast, even with another card type or face down
    // (CR 305.1, 305.9).
    if (intent === "cast" && isLand(face))
      throw new ServiceError("A land is played, not cast");
    if (intent === "foretell" && (from !== "hand" || zone !== "exile"))
      throw new ServiceError("A card is foretold from the hand into exile");
    if (intent === "resolve" && from !== "stack")
      throw new ServiceError("Only a spell on the stack resolves");
    if (intent === "resolve" && zone !== resolvesTo(face))
      throw new ServiceError({
        exile: "An Adventure resolves into exile",
        graveyard: "An instant or sorcery resolves into the graveyard",
        battlefield: "A permanent spell resolves onto the battlefield",
      }[resolvesTo(face)]);
    if (from === zone && zone !== "library") continue;
    const hidden = privateMove(f, id, zone, faceDown);
    // The move is its controller's, who knows a private card: off the
    // battlefield, its owner.
    const by = obj.controller, last = out.at(-1);
    // Consecutive cards with the same route, player and visibility share an
    // entry, unless each takes its own numbered library position.
    if (last && last.from === from && (last.seat ?? 0) === by && !!last.private === hidden && typeof position !== "number") {
      last.cards!.push(obj.oracle_id);
      last.count = last.cards!.length;
      continue;
    }
    out.push({
      kind, cards: [obj.oracle_id], count: 1, from, to: zone,
      ...(by ? { seat: by } : {}),
      ...(position !== undefined ? { position } : {}),
      ...(hidden ? { private: true } : {}),
    });
  }
  return out;
}

export function performMove(session: PlaytestSession, action: MoveAction, log: LogDraft[]): void {
  const f = session.frame;
  switch (action.type) {
    case "move": {
      const intent = action.intent ?? "place";
      const foretell = intent === "foretell";
      const faceDown = !!action.face_down || foretell;
      // Each card of a pile that leaves goes to its own owner's zone (CR 731.3).
      for (const id of action.ids) zoneOf(f, id);
      const parts = action.zone === "battlefield" ? [action.ids] : action.ids.map((id) => takeApart(session, id));
      // Of a commander's pile, the command zone takes the commander alone (CR 903.9c).
      const isCommander = (id: string) => f.objects[id]!.role === "commander";
      const rest = action.zone === "command" ? parts.flatMap((pile) => (pile.some(isCommander) ? pile.filter((id) => !isCommander(id)) : [])) : [];
      const ids = parts.flat().filter((id) => !rest.includes(id));
      if (rest.length) {
        log.push(...moveEntries(session, rest, "graveyard", undefined, intent, false));
        move(f, rest, "graveyard");
      }
      log.push(...moveEntries(session, ids, action.zone, action.index, intent, faceDown));
      const entering = action.zone === "battlefield" ? ids.filter((id) => !f.zones.battlefield.includes(id)) : [];
      move(f, ids, action.zone, action.index, action.row, intent === "cast", faceDown, foretell ? { turn: f.turn, seat: f.active } : undefined);
      // An ability is gone by now.
      for (const id of entering) if (f.objects[id]) enterLoyal(session, f.objects[id]);
      // A resolved Adventure is its card again (CR 716.4), and on an
      // adventure; a copy has ceased to exist.
      if (intent === "resolve" && action.zone === "exile")
        for (const id of action.ids) if (f.objects[id]) Object.assign(f.objects[id], { face: 0, ...(faceDown ? {} : { on_adventure: true }) });
      break;
    }
    case "board": {
      for (const card of action.made) session.cards[card.oracle_id] = card;
      // A card new to the table, or turned over, takes the row its face has.
      for (const obj of Object.values(action.frame.objects)) {
        const was = f.objects[obj.id];
        if (!obj.face_down && (!was || was.face_down || was.face !== obj.face || was.copied !== obj.copied)) obj.row = defaultRow(playedFace(session, obj));
      }
      delete f.lands_played;
      delete f.effects;
      // A game runs from a kept hand.
      Object.assign(f, action.frame, { fired: { untap: true, draw: true }, opening: { ...f.opening, stage: "playing", bottom: [] } });
      log.push({ kind: "board" });
      break;
    }
  }
}
