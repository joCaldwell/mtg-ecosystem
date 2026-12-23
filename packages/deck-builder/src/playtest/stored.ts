// A stored solo table: reading and checking the saved row.
import { framesOf } from "./history.ts";
import { frameSchema, sessionSchema, uiSchema, type Frame, type PlaytestSession } from "./frame.ts";
import { ZONES } from "./object.ts";

/** Throws when a frame does not hold together: every object in exactly one
 * zone, seats and attachments that exist, cards the session knows. */
export function checkFrame(s: Pick<PlaytestSession, "cards">, f: Frame): void {
  if (!f.objects || !Number.isInteger(f.life) || !Number.isInteger(f.turn) || !f.opening ||
    !["choosing", "playing"].includes(f.opening.stage))
    throw Error();
  const all = ZONES.flatMap((z) => {
    if (!Array.isArray(f.zones[z])) throw Error();
    return f.zones[z];
  });
  // The cards under a pile are in no zone: only its top card is the permanent.
  const covered = new Set(f.zones.battlefield.flatMap((id) => f.objects[id]?.covered ?? []));
  all.push(...covered);
  if (new Set(all).size !== all.length || all.length !== Object.keys(f.objects).length) throw Error();
  const seats = f.opponents.length;
  for (const id of all) {
    const o = f.objects[id];
    const onField = f.zones.battlefield.includes(id);
    if (
      !o ||
      o.id !== id ||
      !s.cards[o.oracle_id] ||
      (o.covered && !onField) ||
      (o.attached_to && !f.zones.battlefield.includes(o.attached_to)) ||
      // A player it is attached to is a live seat, never with a host.
      (o.attached_player !== undefined && (!onField || o.attached_to !== null || o.attached_player > seats ||
        (o.attached_player > 0 && f.opponents[o.attached_player - 1]!.defeated_turn !== null))) ||
      // Seats exist; a board-only seat owns only tokens; another seat's token
      // is on the battlefield, a spell's copy on the stack or an emblem; the controller is
      // the last seat given control, or else the owner, as off the
      // battlefield; a face-down permanent sits with the creatures (CR
      // 708.2a).
      o.owner > seats ||
      o.controller > seats ||
      o.control.some((seat) => seat > seats) ||
      o.controller !== (o.control.at(-1) ?? o.owner) ||
      (o.face_down && onField && o.row !== "creatures") ||
      // Only the battlefield and exile hold a card face down; only a card
      // face down in exile is foretold (CR 702.143a).
      (o.face_down && !onField && !covered.has(id) && !f.zones.exile.includes(id)) ||
      (o.foretold !== undefined && (!o.face_down || !f.zones.exile.includes(id))) ||
      // Only a card face up in exile is on an adventure (CR 716.3d).
      (o.on_adventure && (o.face_down || !f.zones.exile.includes(id))) ||
      // Only a permanent phases out (CR 702.26b).
      (o.phased_out && !onField) ||
      // Only a face-down permanent says how it was turned (CR 708).
      (o.face_down_kind !== undefined && (!o.face_down || !(onField || covered.has(id)))) ||
      ((o.entered !== undefined || o.control_changed !== undefined || o.timestamp !== undefined) && !onField) ||
      (o.damage !== undefined && !onField) ||
      // A blocker is on the battlefield, not attacking, and blocks attackers there.
      (o.blocking !== undefined && (!onField || o.attacking !== null ||
        o.blocking.some((a) => !f.zones.battlefield.includes(a) || f.objects[a]?.attacking == null))) ||
      // Recorded targets sit on a stack object and name objects in sight or live seats.
      (o.targets !== undefined && (!f.zones.stack.includes(id) || o.targets.some((t) => "id" in t
        ? t.id === id || !f.objects[t.id] || f.zones.library.includes(t.id) || f.zones.hand.includes(t.id) ||
          (f.objects[t.id]!.face_down && !f.zones.battlefield.includes(t.id))
        : t.seat > seats || (t.seat > 0 && f.opponents[t.seat - 1]!.defeated_turn !== null)))) ||
      ((o.modes !== undefined || o.x !== undefined || o.costs !== undefined || o.fused) && !f.zones.stack.includes(id)) ||
      // Goads are by players in the game, on a permanent (CR 701.15b); so is the monstrous mark (CR 701.37b).
      ((o.goaded !== undefined || o.monstrous || o.remembered !== undefined || o.exiled_with !== undefined) && !onField) ||
      // A card is a copy only as a permanent or part of one.
      (o.copied !== undefined && (o.token || !s.cards[o.copied] || !(onField || covered.has(id)))) ||
      o.goaded?.some((seat) => seat > seats || (seat > 0 && f.opponents[seat - 1]!.defeated_turn !== null)) ||
      // An ability is on the stack, its controller's; any seat may have one.
      (o.ability && (!f.zones.stack.includes(id) || o.token || o.controller !== o.owner || o.control.length > 0)) ||
      (o.owner !== 0 && !o.ability && (o.token ? !onField && !covered.has(id) && !(o.copy && f.zones.stack.includes(id)) && !(s.cards[o.oracle_id]!.emblem && f.zones.command.includes(id)) : !f.opponents[o.owner - 1]!.deck)) ||
      (!onField && o.controller !== o.owner) ||
      (o.attacking_permanent !== undefined && (o.attacking === null ||
        (o.attacking_permanent.id !== undefined && !f.zones.battlefield.includes(o.attacking_permanent.id)))) ||
      (o.attacking !== null &&
        (!onField || (!o.attacking_permanent && o.attacking === o.controller) || o.attacking > seats ||
          (o.attacking > 0 && f.opponents[o.attacking - 1]!.defeated_turn !== null)))
    )
      throw Error();
  }
  for (const o of [f.player, ...f.opponents]) {
    if (o.ring_bearer && !f.zones.battlefield.includes(o.ring_bearer)) throw Error();
    for (const id of Object.keys(o.commander_damage))
      if (f.objects[id]?.role !== "commander") throw Error();
  }
  // An effect names seats and objects that exist; its source keeps a known card.
  for (const e of f.effects ?? [])
    if (e.controller > seats || e.seats.some((seat) => seat > seats) || e.cards.some((id) => !f.objects[id]) ||
      (e.source && (!s.cards[e.source.oracle_id] || (e.source.id !== null && !f.objects[e.source.id]))))
      throw Error();
}

function checkSession(s: PlaytestSession, deckId: number): void {
  if (s.format !== 1 || s.deck_id !== deckId || !s.id || !Number.isInteger(s.version) || !s.cards || !s.ui ||
    !Array.isArray(s.past) || !Array.isArray(s.future))
    throw Error();
  uiSchema.parse(s.ui);
}

/** A saved table, read as each action reads it: the current frame checked
 * whole, the history steps by shape (undo and redo check each frame they
 * restore), and a history that does not restore dropped. Throws when it does
 * not read. */
export function parseSession(json: string, deckId: number): PlaytestSession {
  const s = sessionSchema.parse(JSON.parse(json)) as PlaytestSession;
  checkSession(s, deckId);
  checkFrame(s, s.frame);
  // A history naming a field the table no longer keeps cannot restore: undo
  // starts afresh from the table as loaded.
  try {
    framesOf(s);
  } catch {
    s.past = [];
    s.future = [];
  }
  return s;
}

/** Throws unless every frame the history restores reads as a current frame
 * would: what a table is checked for before it is replaced. */
export function checkHistory(s: PlaytestSession): void {
  const { past, future } = framesOf(s);
  for (const f of [...past, ...future]) {
    if (!frameSchema.safeParse(f).success) throw Error();
    checkFrame(s, f);
  }
}
