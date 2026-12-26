import type { Allocation } from "../printings.ts";
import type { Database } from "../sqlite.ts";
import type { Actor } from "../actor.ts";
import { requireCardById } from "../cards.ts";
import { ServiceError } from "../errors.ts";
import { type Change, applyChanges, setCopies } from "./membership.ts";
import { findDeckCard, organizeCard, shortlistCard, unshortlistCard, type Role } from "./service.ts";

export interface ExpectedCard {
  quantity: number;
  side: number;
  maybe?: boolean;
}

interface CardEdit {
  expected?: ExpectedCard;
  printings?: Allocation[];
  side_printings?: Allocation[];
  slot_id?: number | null;
  secondary_slot_ids?: number[];
  tag_ids?: number[];
  maybe?: boolean;
  maybe_note?: string;
  quantity?: number;
  /** Copies in the sideboard. Changing both counts moves copies between them. */
  side?: number;
  role?: Role;
}

function checkExpected(db: Database, actor: Actor, deckId: number, oid: string, expected?: ExpectedCard): void {
  if (expected === undefined) return;
  if (!expected || typeof expected !== "object" || Array.isArray(expected)
    || !Number.isSafeInteger(expected.quantity) || expected.quantity < 0
    || !Number.isSafeInteger(expected.side) || expected.side < 0
    || (expected.maybe !== undefined && typeof expected.maybe !== "boolean"))
    throw new ServiceError("expected must give nonnegative integer quantity and side counts");
  const row = findDeckCard(db, actor, deckId, oid);
  const actual = row && !row.maybe
    ? { quantity: row.quantity, side: row.side, maybe: false }
    : { quantity: 0, side: 0, maybe: !!row?.maybe };
  if (actual.quantity !== expected.quantity || actual.side !== expected.side || actual.maybe !== (expected.maybe ?? false))
    throw new ServiceError(`${requireCardById(db, oid).name} changed since you opened it. Reload and try again.`, 409);
}

export function addCard(db: Database, actor: Actor, deckId: number, oracleId: string, body: CardEdit) {
  if (body.maybe) {
    shortlistCard(db, actor, deckId, oracleId, String(body.maybe_note ?? ""));
    organizeCard(db, actor, deckId, oracleId, { slotId: body.slot_id, secondarySlotIds: body.secondary_slot_ids });
  }
  else {
    const filed = { action: "add" as const, oracle_id: oracleId, slot_id: body.slot_id ?? undefined, secondary_slot_ids: body.secondary_slot_ids };
    // Naming only the sideboard's count adds nothing to the deck.
    const changes: Change[] = [];
    if (body.quantity || !body.side) changes.push({ ...filed, role: body.role, quantity: body.quantity });
    if (body.side) changes.push({ ...filed, side: true, quantity: body.side });
    applyChanges(db, actor, deckId, changes, { kind: "edit", printings: body.printings && new Map([[oracleId, body.printings]]),
      sidePrintings: body.side_printings && new Map([[oracleId, body.side_printings]]) });
  }
}

export function patchCard(db: Database, actor: Actor, deckId: number, oid: string, body: CardEdit) {
  checkExpected(db, actor, deckId, oid, body.expected);
  if (body.maybe !== undefined) {
    const row = findDeckCard(db, actor, deckId, oid);
    if (!row) throw new ServiceError(`${requireCardById(db, oid).name} is not in this deck`, 404);
    if (body.maybe && !row.maybe)
      applyChanges(db, actor, deckId, [{ action: "cut", oracle_id: oid, park: true, side: !row.quantity }], { kind: "edit" });
    if (!body.maybe && row.maybe)
      applyChanges(db, actor, deckId, [{ action: "add", oracle_id: oid }], { kind: "edit" });
  }
  if (body.maybe_note !== undefined) shortlistCard(db, actor, deckId, oid, String(body.maybe_note));
  if (body.role !== undefined)
    applyChanges(db, actor, deckId, [{ action: "role", oracle_id: oid, role: body.role }], { kind: "edit" });
  if (body.quantity !== undefined || body.side !== undefined || body.printings !== undefined || body.side_printings !== undefined)
    setCopies(db, actor, deckId, oid, body, { main: body.printings, side: body.side_printings });
  if (body.slot_id !== undefined || body.secondary_slot_ids !== undefined || body.tag_ids !== undefined)
    organizeCard(db, actor, deckId, oid, { slotId: body.slot_id, secondarySlotIds: body.secondary_slot_ids, tagIds: body.tag_ids });
}

export function removeCard(db: Database, actor: Actor, deckId: number, oid: string, expected?: ExpectedCard) {
  checkExpected(db, actor, deckId, oid, expected);
  const row = findDeckCard(db, actor, deckId, oid);
  if (row?.maybe) unshortlistCard(db, actor, deckId, oid);
  else {
    const piles = !row || row.quantity ? row?.side ? [false, true] : [false] : [true];
    applyChanges(db, actor, deckId, piles.map((side) => ({ action: "cut", oracle_id: oid, quantity: "all", side })), { kind: "edit" });
  }
}
