// A stored solo table: reading and checking the saved row, and converting a
// row saved before history steps (schema 20) to them (schema 21).
import { z } from "zod";
import { framesOf, stepsOf } from "./history.ts";
import { frameSchema, sessionSchema, uiSchema, ZONES } from "./model.ts";
import type { Frame, PlaytestSession } from "./model.ts";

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
  if (new Set(all).size !== all.length || all.length !== Object.keys(f.objects).length) throw Error();
  const seats = f.opponents.length;
  for (const id of all) {
    const o = f.objects[id];
    const onField = f.zones.battlefield.includes(id);
    if (
      !o ||
      o.id !== id ||
      !s.cards[o.oracle_id] ||
      (o.attached_to && !f.zones.battlefield.includes(o.attached_to)) ||
      // Seats exist; a board-only seat owns only tokens; off the
      // battlefield the owner controls; a creature attacks a live player other than its
      // controller (CR 508.1b).
      o.owner > seats ||
      o.controller > seats ||
      o.control.some((seat) => seat > seats) ||
      (o.control.length > 0 && o.control.at(-1) !== o.controller) ||
      (o.owner !== 0 && (o.token ? !onField : !f.opponents[o.owner - 1]!.deck)) ||
      (!onField && o.controller !== o.owner) ||
      (o.attacking !== null &&
        (!onField || o.attacking === o.controller || o.attacking > seats ||
          (o.attacking > 0 && f.opponents[o.attacking - 1]!.defeated_turn !== null)))
    )
      throw Error();
  }
  for (const o of [f.player, ...f.opponents])
    for (const id of Object.keys(o.commander_damage))
      if (f.objects[id]?.role !== "commander") throw Error();
}

function checkSession(s: PlaytestSession, deckId: number): void {
  if (s.format !== 1 || s.deck_id !== deckId || !s.id || !Number.isInteger(s.version) || !s.cards || !s.ui ||
    !Array.isArray(s.past) || !Array.isArray(s.future))
    throw Error();
  uiSchema.parse(s.ui);
}

/** A saved table, read as each action reads it: the current frame checked
 * whole, the history steps by shape (undo and redo check each frame they
 * restore). Throws when it does not read. */
export function parseSession(json: string, deckId: number): PlaytestSession {
  // The parsed copy carries defaults for fields added within format 1.
  const s = sessionSchema.parse(JSON.parse(json)) as PlaytestSession;
  checkSession(s, deckId);
  checkFrame(s, s.frame);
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

const framedSchema = sessionSchema.extend({ past: z.array(frameSchema).max(100), future: z.array(frameSchema).max(100) });
/** A table saved with whole frames as its history (schema 20 and before),
 * read as that build read it, then saved with history steps: undo and redo
 * restore exactly the frames that build restored. Throws when that build
 * could not read it either. */
export function convertFramed(json: string, deckId: number): string {
  const s = framedSchema.parse(JSON.parse(json)) as unknown as Omit<PlaytestSession, "past" | "future"> & { past: Frame[]; future: Frame[] };
  const converted = { ...s, past: stepsOf(s.frame, s.past), future: stepsOf(s.frame, s.future) } as PlaytestSession;
  checkSession(converted, deckId);
  for (const f of [s.frame, ...s.past, ...s.future]) checkFrame(s, f);
  // The steps restore exactly these frames, or the conversion stops.
  if (JSON.stringify(framesOf(converted)) !== JSON.stringify({ past: s.past, future: s.future }))
    throw new Error("History steps do not restore the saved frames");
  return JSON.stringify(converted);
}
