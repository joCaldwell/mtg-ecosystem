import type { Allocation } from "../printings.ts";
import type { Database } from "../sqlite.ts";
import type { Actor } from "../actor.ts";
import { requireCardById } from "../cards.ts";
import { ServiceError } from "../errors.ts";
import { applyChanges, setQuantity } from "./membership.ts";
import { findDeckCard, organizeCard, shortlistCard, unshortlistCard, type Role } from "./service.ts";

interface CardEdit {
  printings?: Allocation[];
  slot_id?: number | null;
  secondary_slot_ids?: number[];
  tag_ids?: number[];
  maybe?: boolean;
  maybe_note?: string;
  quantity?: number;
  role?: Role;
}

export function addCard(db: Database, actor: Actor, deckId: number, oracleId: string, body: CardEdit) {
  if (body.maybe) {
    shortlistCard(db, actor, deckId, oracleId, String(body.maybe_note ?? ""));
    organizeCard(db, actor, deckId, oracleId, { slotId: body.slot_id, secondarySlotIds: body.secondary_slot_ids });
  }
  else
    applyChanges(
      db,
      actor,
      deckId,
      [{ action: "add", oracle_id: oracleId, slot_id: body.slot_id ?? undefined, secondary_slot_ids: body.secondary_slot_ids, role: body.role, quantity: body.quantity }],
      { kind: "edit", printings: body.printings && new Map([[oracleId, body.printings]]) },
    );
}

export function patchCard(db: Database, actor: Actor, deckId: number, oid: string, body: CardEdit) {
  if (body.maybe !== undefined) {
    const row = findDeckCard(db, actor, deckId, oid);
    if (!row) throw new ServiceError(`${requireCardById(db, oid).name} is not in this deck`, 404);
    if (body.maybe && !row.maybe)
      applyChanges(db, actor, deckId, [{ action: "cut", oracle_id: oid, park: true }], { kind: "edit" });
    if (!body.maybe && row.maybe)
      applyChanges(db, actor, deckId, [{ action: "add", oracle_id: oid }], { kind: "edit" });
  }
  if (body.maybe_note !== undefined) shortlistCard(db, actor, deckId, oid, String(body.maybe_note));
  if (body.role !== undefined)
    applyChanges(db, actor, deckId, [{ action: "role", oracle_id: oid, role: body.role }], { kind: "edit" });
  if (body.quantity !== undefined) setQuantity(db, actor, deckId, oid, body.quantity, body.printings);
  else if (body.printings !== undefined)
    applyChanges(db, actor, deckId, [], { kind: "edit", printings: new Map([[oid, body.printings]]) });
  if (body.slot_id !== undefined || body.secondary_slot_ids !== undefined || body.tag_ids !== undefined)
    organizeCard(db, actor, deckId, oid, { slotId: body.slot_id, secondarySlotIds: body.secondary_slot_ids, tagIds: body.tag_ids });
}

export function removeCard(db: Database, actor: Actor, deckId: number, oid: string) {
  const row = findDeckCard(db, actor, deckId, oid);
  if (row?.maybe) unshortlistCard(db, actor, deckId, oid);
  else applyChanges(db, actor, deckId, [{ action: "cut", oracle_id: oid, quantity: "all" }], { kind: "edit" });
}
