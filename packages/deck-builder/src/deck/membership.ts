import { fitCopies, validatePicks, type Allocation } from "../printings.ts";
import { checkCopies } from "./quantity.ts";
import { withActivity } from "../activity.ts";
import { requireDeckOwner } from "../actor.ts";
// Membership: the one place the contents of a deck change. Accepted
// proposals, direct edits, imports and undos all arrive here as a list of
// changes, are applied together, bump the revision once, and leave one log
// entry (contract §5.1, §8).
//
// The permission rule of the whole app lives in applyChanges (contract §5.2): an
// agent may change membership directly only on a Theorycrafted deck.

import type { Database } from "../sqlite.ts";
import { ServiceError } from "../errors.ts";
import { withTransaction } from "../db.ts";
import { type Actor, PermissionError, requireUi } from "../actor.ts";
import { requireCardById } from "../cards.ts";
import { formatOf, inDeck, type Format } from "../formats.ts";
import { type LogCardInput, type LogInput, type LogKind, getLogEntry, summaryCards, writeLog } from "./log.ts";
import {
  type DeckCardRow,
  type Role,
  findDeckCard,
  recomputeIdentity,
  requireEditableDeck,
  requireDeck,
  requireDirectCardEdit,
  organizeCard,
  shortlistCard,
  unshortlistCard,
  validateSlotAssignments,
} from "./service.ts";

export type Change =
  | {
      action: "add";
      oracle_id: string;
      quantity?: number;
      /** To the sideboard. */
      side?: boolean;
      slot_id?: number | null;
      secondary_slot_ids?: number[];
      role?: Role;
      item_id?: number;
      reason?: string;
      /** Restored by undo; never set by a caller adding a card fresh. */
      tag_ids?: number[];
    }
  | {
      action: "cut";
      oracle_id: string;
      /** Copies to remove; "all" removes the card. Defaults to 1. */
      quantity?: number | "all";
      /** From the sideboard. */
      side?: boolean;
      /** Move the card to the maybe list instead of out of the deck. */
      park?: boolean;
      /** Undoing a promotion: how the card sat on the maybe list. */
      restore?: MaybeBefore;
      item_id?: number;
      reason?: string;
    }
  /** Copies from one pile to the other: `side` names where they go. Logged as
   * an add and a cut, and keeps the card's tags and slots throughout. */
  | { action: "move"; oracle_id: string; side: boolean; quantity: number; add?: MovedItem; cut?: MovedItem }
  | { action: "role"; oracle_id: string; role: Role };

type MovedItem = { item_id: number; reason: string };
interface PrintingChange { oracle_id: string; side?: boolean; before: Allocation[]; after: Allocation[] }

export interface ChangeEntry {
  printings?: Map<string, Allocation[]>;
  sidePrintings?: Map<string, Allocation[]>;
  restoringGuest?: boolean;
  printingItems?: Map<string, { id: number; reason: string }>;
  kind: Exclude<LogKind, "reject">;
  summary?: string;
  decision_reason?: string;
  proposal_id?: number;
  undo_of?: number;
  /** Cards for the maybe list, as part of the same act. One already held stays as it is. */
  shortlist?: Array<{ oracle_id: string; note: string }>;
  /** Puts the deck in this format first. Every card stays; where there are no
   * commanders, cards in those roles become ordinary ones, and where there is
   * no sideboard, its copies join the deck. */
  format?: Format;
}

// How a promoted card sat on the maybe list. The slots are kept only when the
// promotion filed it anew, so undo leaves later filing alone.
interface MaybeBefore {
  maybe_note?: string;
  slot_id?: number | null;
  secondary_slot_ids?: number[];
}

// What a cut removed, so undo can put it back as it was.
interface CutBefore {
  slot_id: number | null;
  secondary_slot_ids: number[];
  role: Role;
  tag_ids: number[];
  parked: boolean;
}

function tagIdsOf(db: Database, actor: Actor, deckId: number, oracleId: string): number[] {
  return (
    db
      .prepare("SELECT tag_id FROM deck_card_tags WHERE deck_id = ? AND oracle_id = ?")
      .all(deckId, oracleId) as unknown as { tag_id: number }[]
  ).map((t) => t.tag_id);
}

function slotExists(db: Database, actor: Actor, deckId: number, slotId: number): boolean {
  return !!db.prepare("SELECT 1 FROM slots WHERE id = ? AND deck_id = ?").get(slotId, deckId);
}

/** A card's earlier slots, without any deleted since. */
function liveSlots(db: Database, actor: Actor, deckId: number, before: Pick<MaybeBefore, "slot_id" | "secondary_slot_ids">) {
  const live = (id: number) => slotExists(db, actor, deckId, id);
  return {
    slotId: before.slot_id != null && live(before.slot_id) ? before.slot_id : null,
    secondarySlotIds: (before.secondary_slot_ids ?? []).filter(id => live(id) && id !== before.slot_id),
  };
}

function assertRoleCapacity(db: Database, actor: Actor, deckId: number, role: "commander" | "companion") {
  const format = formatOf(requireDeck(db, actor, deckId).format);
  if (!format.commanders) throw new ServiceError(`A ${format.name} deck has no ${role}.`);
  const { n } = db
    .prepare("SELECT COUNT(*) n FROM deck_cards WHERE deck_id = ? AND role = ? AND maybe = 0")
    .get(deckId, role) as { n: number };
  const cap = role === "commander" ? format.commanders.max : 1;
  if (n >= cap)
    throw new ServiceError(
      role === "commander"
        ? "A deck supports at most two command-zone cards (commander plus partner or background). " +
          "Change the current commander's role first."
        : "A deck supports at most one companion",
    );
}

function setRole(db: Database, actor: Actor, deckId: number, oracleId: string, role: Role) {
  if (role !== "card") assertRoleCapacity(db, actor, deckId, role);
  // Zone and purpose are independent; becoming a commander keeps its roles.
  db.prepare("UPDATE deck_cards SET role = ? WHERE deck_id = ? AND oracle_id = ?")
    .run(role, deckId, oracleId);
}

function applyAdd(
  db: Database, actor: Actor,
  deckId: number,
  c: Extract<Change, { action: "add" }>,
): LogCardInput {
  const card = requireCardById(db, c.oracle_id);
  const quantity = c.quantity ?? 1;
  checkCopies(quantity);
  const pile = c.side ? "side" : "quantity", format = formatOf(requireDeck(db, actor, deckId).format);
  if (c.side && !format.sideboard) throw new ServiceError(`A ${format.name} deck has no sideboard.`);
  if (c.side && c.role && c.role !== "card") throw new ServiceError(`A ${c.role} is in the deck, not the sideboard.`);
  if (c.slot_id != null && !slotExists(db, actor, deckId, c.slot_id))
    throw new ServiceError(`Slot ${c.slot_id} not found in deck ${deckId}`, 404);

  const existing = findDeckCard(db, actor, deckId, c.oracle_id);
  const primary = c.slot_id !== undefined ? c.slot_id : existing?.slot_id ?? null;
  const secondary = c.secondary_slot_ids !== undefined ? c.secondary_slot_ids : (existing?.secondary_slot_ids ?? []).filter(id => id !== primary);
  validateSlotAssignments(db, actor, deckId, primary, secondary);
  if (existing?.maybe) {
    // Promoting a shortlisted card keeps the slot and tags it was parked with.
    db.prepare(
      "UPDATE deck_cards SET maybe = 0, maybe_note = '', quantity = ?, side = ? WHERE deck_id = ? AND oracle_id = ?",
    ).run(c.side ? 0 : quantity, c.side ? quantity : 0, deckId, c.oracle_id);
    organizeCard(db, actor, deckId, c.oracle_id, { slotId: primary, secondarySlotIds: secondary });
    if (c.role && c.role !== "card") setRole(db, actor, deckId, c.oracle_id, c.role);
  } else if (existing) {
    checkCopies(existing.quantity + existing.side + quantity);
    // A second add is another copy (basics need it). Whether the count is
    // legal is a check's job, not a gate here.
    db.prepare(
      `UPDATE deck_cards SET ${pile} = ${pile} + ? WHERE deck_id = ? AND oracle_id = ?`,
    ).run(quantity, deckId, c.oracle_id);
  } else {
    const role = c.role ?? "card";
    if (role !== "card") assertRoleCapacity(db, actor, deckId, role);
    db.prepare(
      `INSERT INTO deck_cards (deck_id, oracle_id, slot_id, role, quantity, side)
       VALUES (?, ?, ?, ?, ?, ?)`,
    ).run(
      deckId,
      c.oracle_id,
      primary,
      role,
      c.side ? 0 : quantity,
      c.side ? quantity : 0,
    );
    organizeCard(db, actor, deckId, c.oracle_id, { secondarySlotIds: secondary });
    if (c.tag_ids?.length) {
      const live = new Set(
        (db.prepare("SELECT id FROM tags WHERE deck_id = ?").all(deckId) as unknown as {
          id: number;
        }[]).map((t) => t.id),
      );
      const ins = db.prepare(
        "INSERT OR IGNORE INTO deck_card_tags (deck_id, oracle_id, tag_id) VALUES (?, ?, ?)",
      );
      for (const id of c.tag_ids) if (live.has(id)) ins.run(deckId, c.oracle_id, id);
    }
  }
  return {
    oracle_id: c.oracle_id,
    card_name: card.name,
    action: "add",
    quantity,
    side: c.side,
    item_id: c.item_id ?? null,
    reason: c.reason ?? "",
    before: existing?.maybe ? { was_maybe: true, maybe_note: existing.maybe_note,
      ...(c.slot_id === undefined && c.secondary_slot_ids === undefined ? {}
        : { slot_id: existing.slot_id, secondary_slot_ids: existing.secondary_slot_ids }) } : { was_maybe: false },
  };
}

function applyCut(
  db: Database, actor: Actor,
  deckId: number,
  c: Extract<Change, { action: "cut" }>,
): LogCardInput {
  const card = requireCardById(db, c.oracle_id);
  const row = findDeckCard(db, actor, deckId, c.oracle_id);
  const pile = c.side ? "side" : "quantity", held = row && !row.maybe ? row[pile] : 0;
  if (!row || !held)
    throw new ServiceError(`${card.name} is not in the ${c.side ? "sideboard" : "deck"}, so it cannot be cut`);
  const elsewhere = row[c.side ? "quantity" : "side"];
  if (c.park && elsewhere)
    throw new ServiceError(`${card.name} also has ${elsewhere === 1 ? "a copy" : `${elsewhere} copies`} in the ${c.side ? "deck" : "sideboard"}, so it cannot go to the maybe list. Cut or move ${elsewhere === 1 ? "that" : "those"} first.`);

  const requested = c.quantity === "all" || c.park ? held : (c.quantity ?? 1);
  if (!Number.isInteger(requested) || requested < 1)
    throw new ServiceError(`Cannot cut ${requested} copies of ${card.name}`);
  const quantity = Math.min(requested, held);

  const before: CutBefore = {
    slot_id: row.slot_id,
    secondary_slot_ids: row.secondary_slot_ids,
    role: row.role,
    tag_ids: tagIdsOf(db, actor, deckId, c.oracle_id),
    parked: !!c.park,
  };

  if (c.park) {
    db.prepare(
      `UPDATE deck_cards SET maybe = 1, quantity = 1, side = 0, role = 'card', maybe_note = ?
       WHERE deck_id = ? AND oracle_id = ?`,
    ).run(c.restore?.maybe_note ?? "", deckId, c.oracle_id);
    if (c.restore?.slot_id !== undefined)
      organizeCard(db, actor, deckId, c.oracle_id, liveSlots(db, actor, deckId, c.restore));
  } else if (quantity >= held && !elsewhere) {
    db.prepare("DELETE FROM deck_cards WHERE deck_id = ? AND oracle_id = ?").run(
      deckId,
      c.oracle_id,
    );
  } else {
    db.prepare(
      `UPDATE deck_cards SET ${pile} = ${pile} - ? WHERE deck_id = ? AND oracle_id = ?`,
    ).run(quantity, deckId, c.oracle_id);
  }
  return {
    oracle_id: c.oracle_id,
    card_name: card.name,
    action: "cut",
    quantity,
    side: c.side,
    item_id: c.item_id ?? null,
    reason: c.reason ?? "",
    before,
  };
}

function applyRole(
  db: Database, actor: Actor,
  deckId: number,
  c: Extract<Change, { action: "role" }>,
): LogCardInput | null {
  const card = requireCardById(db, c.oracle_id);
  const row = findDeckCard(db, actor, deckId, c.oracle_id);
  if (!row || !inDeck(row))
    throw new ServiceError(`${card.name} is not in the deck, so its role cannot change`);
  if (row.role === c.role) return null;
  setRole(db, actor, deckId, c.oracle_id, c.role);
  return {
    oracle_id: c.oracle_id,
    card_name: card.name,
    action: "role",
    quantity: row.quantity,
    reason: `${row.role} → ${c.role}`,
    before: { from: row.role, slot_id: row.slot_id },
  };
}

/** Add first, so the row and what hangs off it never go. */
function applyMove(db: Database, actor: Actor, deckId: number, { oracle_id, side, quantity, add, cut }: Extract<Change, { action: "move" }>): LogCardInput[] {
  const row = findDeckCard(db, actor, deckId, oracle_id), held = row && !row.maybe ? row[side ? "quantity" : "side"] : 0;
  if (!Number.isInteger(quantity) || quantity < 1 || quantity > held)
    throw new ServiceError(`The ${side ? "deck" : "sideboard"} has ${held} ${held === 1 ? "copy" : "copies"} of ${requireCardById(db, oracle_id).name}, so ${quantity} cannot be moved`);
  if (side && row!.role !== "card") throw new ServiceError(`A ${row!.role} is in the deck, not the sideboard.`);
  return [
    applyAdd(db, actor, deckId, { action: "add", oracle_id, quantity, side, ...add }),
    applyCut(db, actor, deckId, { action: "cut", oracle_id, quantity, side: !side, ...cut }),
  ];
}

/** `count` copies leave `from`, which holds `held`, for the end of `to`: a
 * pile's chosen printings come first and its other copies last. */
function movePicks(from: Allocation[], held: number, count: number, to: Allocation[]): [Allocation[], Allocation[]] {
  const stay = fitCopies(from, held - count), result = to.map(p => ({ ...p }));
  from.forEach((p, i) => {
    const quantity = p.quantity - (stay[i]?.quantity ?? 0), same = result.find(x => x.id === p.id && x.finish === p.finish);
    if (same) same.quantity += quantity;
    else if (quantity) result.push({ ...p, quantity });
  });
  return [stay, result];
}

/**
 * Apply a set of membership changes as one act. All of them land or none do.
 * Returns the id of the log entry, or null if nothing actually changed.
 */
export function applyChanges(
  db: Database,
  actor: Actor,
  deckId: number,
  asked: Change[],
  entry: ChangeEntry,
): number | null {
  let { summary } = entry;
  return withActivity(db, actor, "applyChanges", () => {
    requireDirectCardEdit(db, actor, deckId);
    if (actor.via === "agent" && entry.kind !== "edit")
      throw new PermissionError("Only the owner can decide proposals, import over a deck, or undo.");

    return withTransaction(db, () => {
      const was = formatOf(requireDeck(db, actor, deckId).format).id;
      const format = entry.format && entry.format.id !== was ? { before: was, after: entry.format.id } : undefined;
      if (format) db.prepare("UPDATE decks SET format = ? WHERE id = ?").run(format.after, deckId);
      const led = !format || entry.format!.commanders ? [] : db.prepare("SELECT oracle_id FROM deck_cards WHERE deck_id = ? AND maybe = 0 AND role <> 'card'")
        .all(deckId) as { oracle_id: string }[];
      const beside = !format || entry.format!.sideboard ? [] : db.prepare("SELECT oracle_id, side FROM deck_cards WHERE deck_id = ? AND side > 0")
        .all(deckId) as { oracle_id: string; side: number }[];
      const changes: Change[] = [
        ...led.map(c => ({ action: "role" as const, oracle_id: c.oracle_id, role: "card" as const })),
        ...beside.map(c => ({ action: "move" as const, oracle_id: c.oracle_id, side: false, quantity: c.side })),
        ...asked,
      ];
      const read = db.prepare("SELECT quantity, side, printings, side_printings FROM deck_cards WHERE deck_id=? AND oracle_id=?");
      const held = (id: string) => read.get(deckId, id) as { quantity: number; side: number; printings: string; side_printings: string } | undefined;
      const touched = new Set([...changes.map(c => c.oracle_id), ...(entry.printings?.keys() ?? []), ...(entry.sidePrintings?.keys() ?? [])]);
      const saved = new Map([...touched].map(id => {
        const row = held(id), main = row?.printings ?? "[]", side = row?.side_printings ?? "[]";
        return [id, { main, side, picks: [JSON.parse(main), JSON.parse(side)] as [Allocation[], Allocation[]] }];
      }));
      const logged: LogCardInput[] = [];
      for (const c of changes) {
        if (c.action === "move") {
          const was = saved.get(c.oracle_id)!, row = held(c.oracle_id);
          logged.push(...applyMove(db, actor, deckId, c));
          const [main, side] = was.picks;
          if (c.side) was.picks = movePicks(main, row!.quantity, c.quantity, side);
          else was.picks = movePicks(side, row!.side, c.quantity, main).reverse() as typeof was.picks;
          continue;
        }
        const row =
          c.action === "add"
            ? applyAdd(db, actor, deckId, c)
            : c.action === "cut"
              ? applyCut(db, actor, deckId, c)
              : applyRole(db, actor, deckId, c);
        if (row) logged.push(row);
      }
      const shortlisted = (entry.shortlist ?? []).filter(c => !findDeckCard(db, actor, deckId, c.oracle_id));
      for (const c of shortlisted) shortlistCard(db, actor, deckId, c.oracle_id, c.note);
      const edits: PrintingChange[] = [];
      for (const [id, was] of saved) for (const side of [false, true]) {
        const json = side ? was.side : was.main, carried = was.picks[Number(side)]!;
        const picks = (side ? entry.sidePrintings : entry.printings)?.get(id);
        if (picks === undefined && json === "[]" && !carried.length) continue;
        const row = held(id);
        const before = JSON.parse(json) as Allocation[];
        const quantity = row?.[side ? "side" : "quantity"] ?? 0;
        const item = !side && entry.printingItems?.has(id);
        const requested = item && picks ? fitCopies(picks, quantity) : picks;
        const after = requested === undefined || entry.kind === "undo"
          ? fitCopies(requested ?? carried, quantity)
          : validatePicks(db, id, requested, quantity, entry.restoringGuest ? requested : [...before, ...carried]);
        const value = JSON.stringify(after);
        const column = side ? "side_printings" : "printings";
        if (row && row[column] !== value)
          db.prepare(`UPDATE deck_cards SET ${column}=? WHERE deck_id=? AND oracle_id=?`).run(value, deckId, id);
        if (json !== value || item) edits.push({ oracle_id: id, side, before, after });
      }
      if (!logged.length && !shortlisted.length && !edits.length && !format) return null;

      // The maybe list is outside the deck, so it alone makes no new revision.
      if (logged.length || edits.length || format) {
        if (logged.length || format) recomputeIdentity(db, actor, deckId);
        db.prepare("UPDATE decks SET revision = revision + 1 WHERE id = ?").run(deckId);
      }
      for (const edit of edits) {
        const item = edit.side ? undefined : entry.printingItems?.get(edit.oracle_id);
        logged.push({ action: "printing", oracle_id: edit.oracle_id, side: edit.side,
          card_name: requireCardById(db, edit.oracle_id).name, before: edit, item_id: item?.id, reason: item?.reason });
      }
      const automatic = led.length + 2 * beside.length;
      summary ??= [
        format && `Changed the format from ${formatOf(format.before).name} to ${formatOf(format.after).name}`,
        logged.length > automatic || !format ? summarize(summaryCards(logged.slice(automatic))) : null,
      ].filter(Boolean).join("; ");
      return writeLog(
        db,
        actor,
        {
          deck_id: deckId,
          kind: entry.kind,
          summary,
          format,
          decision_reason: entry.decision_reason,
          proposal_id: entry.proposal_id,
          undo_of: entry.undo_of,
          shortlisted: shortlisted.map(c => c.oracle_id),
        },
        logged,
      );

    });

  }, result => result === null ? null : ({ deckId, summary: entry.summary ?? (entry.format && summary) ?? "Changed deck cards" }));
}

function summarize(cards: LogCardInput[]): string {
  const [to, from] = cards;
  if (cards.length === 2 && to!.oracle_id === from!.oracle_id && to!.action === "add" && from!.action === "cut" && !!to!.side !== !!from!.side && to!.quantity === from!.quantity)
    return `Moved ${to!.quantity! > 1 ? `${to!.quantity}× ` : ""}${to!.card_name} to the ${to!.side ? "sideboard" : "deck"}`;
  if (cards.length === 1) {
    const c = cards[0];
    if (c.action === "printing") return `Changed printing for ${c.card_name}`;
    if (c.action === "role") return `${c.card_name}: ${c.reason}`;
    const copies = (c.quantity ?? 1) > 1 ? `${c.quantity}× ` : "";
    return `${c.action === "add" ? "Added" : "Cut"} ${copies}${c.card_name}${c.side ? c.action === "add" ? " to the sideboard" : " from the sideboard" : ""}`;
  }
  const count = (a: string) =>
    cards.filter((c) => c.action === a).reduce((n, c) => n + (c.quantity ?? 1), 0);
  const parts = [];
  const adds = count("add"), cuts = count("cut");
  const moved = [adds && `+${adds}`, cuts && `−${cuts}`].filter(Boolean);
  if (moved.length) parts.push(`${moved.join(", ")} card${adds + cuts === 1 ? "" : "s"}`);
  const prints = cards.filter(c => c.action === "printing").length;
  if (prints) parts.push(`${prints} printing change${prints === 1 ? "" : "s"}`);
  const roles = cards.filter((c) => c.action === "role").length;
  if (roles) parts.push(`${roles} role change${roles > 1 ? "s" : ""}`);
  return parts.join(", ");
}

// ---------- undo (contract §8: the reversal of a log entry) ----------

export interface UndoResult {
  log_id: number;
  /** Parts of the entry that could not be reversed because the deck has moved on. */
  skipped: string[];
}

/** `partial`: a review's undo still records itself when none of an
 * acceptance's cards can be reversed, so its other decisions can reopen. */
export function undo(db: Database, actor: Actor, logId: number, options: { partial?: boolean } = {}): UndoResult {
  const entry = getLogEntry(db, actor, logId);
  requireUi(actor, "undo a change");
  if (!entry || entry.deck_id == null) throw new ServiceError(`Log entry ${logId} not found`, 404);
  requireEditableDeck(db, actor, entry.deck_id);
  if (entry.kind === "reject")
    throw new ServiceError("A rejection changed nothing, so there is nothing to undo");
  if (entry.kind === "undo") throw new ServiceError("An undo cannot itself be undone");
  if (entry.undone_by != null) throw new ServiceError("This change has already been undone");
  const deckId = entry.deck_id;

  const rows = db
    .prepare(
      "SELECT oracle_id, card_name, action, quantity, side, before_json FROM log_cards WHERE log_id = ? ORDER BY id DESC",
    )
    .all(logId) as unknown as Array<{
    oracle_id: string;
    card_name: string;
    action: "add" | "cut" | "role" | "printing";
    quantity: number;
    side: number;
    before_json: string | null;
  }>;
  const { shortlisted, format_json } = db.prepare("SELECT shortlisted, format_json FROM log WHERE id = ?").get(logId) as { shortlisted: string; format_json: string | null };
  const change = JSON.parse(format_json ?? "null") as LogInput["format"] | null;
  const edits: PrintingChange[] = [];
  const added = JSON.parse(shortlisted) as string[];
  if (!rows.length && !added.length && !change) throw new ServiceError("This entry changed no cards, so there is nothing to undo");

  const now = requireDeck(db, actor, deckId).format;
  const restored = formatOf(change?.after === now ? change.before : now);
  const inverse: Change[] = [];
  const skipped: string[] = [];
  // Role reversals wait until the adds and cuts are planned: restoring a
  // commander needs the command zone to have room, which the reversal of a
  // later role change may be what frees. Rows run latest first, so a card's
  // last word here is the role it had before the act.
  const roles = new Map<string, Role>();
  const moved = new Set<(typeof rows)[number]>();
  const remaining = new Map<string, { quantity: number; side: number }>();

  for (let i = 0; i < rows.length; i++) {
    const r = rows[i];
    const before = r.before_json ? JSON.parse(r.before_json) : {};
    if (r.action === "printing") { edits.push(before); continue; }
    const current = findDeckCard(db, actor, deckId, r.oracle_id), side = !!r.side;
    let held = remaining.get(r.oracle_id);
    if (!held) remaining.set(r.oracle_id, held = current && !current.maybe ? { quantity: current.quantity, side: current.side } : { quantity: 0, side: 0 });
    if (r.action === "add") {
      if (moved.has(r)) continue;
      const pile = side ? "side" : "quantity";
      if (!current || current.maybe || !held[pile]) {
        skipped.push(`${r.card_name} is no longer in the ${side ? "sideboard" : "deck"}`);
        continue;
      }
      // The other pile once its own part of the act is reversed too.
      const beside = rows.reduce((n, o) => o.oracle_id !== r.oracle_id || !!o.side === side ? n : o.action === "add" ? n - o.quantity : o.action === "cut" ? n + o.quantity : n, current[side ? "quantity" : "side"]);
      if (before.was_maybe && beside <= 0) {
        held.quantity = 0; held.side = 0;
        inverse.push({ action: "cut", oracle_id: r.oracle_id, side, park: true, restore: before });
      } else {
        held[pile] = Math.max(0, held[pile] - r.quantity);
        inverse.push({ action: "cut", oracle_id: r.oracle_id, side, quantity: r.quantity });
      }
    } else if (r.action === "cut") {
      const b = before as Partial<CutBefore>;
      // A move logs its add before its cut, so in reverse id order its add lies ahead.
      const arrived = rows.slice(i + 1).find(o => !moved.has(o) && o.action === "add" && o.oracle_id === r.oracle_id && !!o.side !== side && o.quantity === r.quantity);
      if (side && !restored.sideboard) {
        skipped.push(`A ${restored.name} deck has no sideboard for ${r.card_name}`);
        if (arrived) moved.add(arrived);
        continue;
      }
      // An add to the other pile beside this cut was a move, and goes back as one.
      if (arrived) {
        moved.add(arrived);
        const from = side ? "quantity" : "side", to = side ? "side" : "quantity";
        const quantity = Math.min(r.quantity, held[from]);
        if (quantity) {
          held[from] -= quantity; held[to] += quantity;
          inverse.push({ action: "move", oracle_id: r.oracle_id, side, quantity });
        } else skipped.push(`${r.card_name} is no longer in the ${side ? "deck" : "sideboard"}`);
        continue;
      }
      if (current && !current.maybe) {
        if (b.parked) {
          skipped.push(`${r.card_name} is already back in the deck`);
          continue;
        }
        held[side ? "side" : "quantity"] += r.quantity;
        inverse.push({ action: "add", oracle_id: r.oracle_id, side, quantity: r.quantity });
      } else if (current?.maybe) {
        held[side ? "side" : "quantity"] += r.quantity;
        inverse.push({ action: "add", oracle_id: r.oracle_id, side, quantity: r.quantity });
        if (b.role && b.role !== "card")
          roles.set(r.oracle_id, b.role);
      } else {
        const slots = liveSlots(db, actor, deckId, b);
        held[side ? "side" : "quantity"] += r.quantity;
        inverse.push({
          action: "add",
          oracle_id: r.oracle_id,
          side,
          quantity: r.quantity,
          slot_id: slots.slotId,
          secondary_slot_ids: slots.secondarySlotIds,
          tag_ids: b.tag_ids ?? [],
        });
        if (b.role && b.role !== "card")
          roles.set(r.oracle_id, b.role);
      }
    } else {
      roles.set(r.oracle_id, before.from ?? "card");
    }
  }

  const unlist = added.filter((id) => {
    const current = findDeckCard(db, actor, deckId, id);
    if (current?.maybe) return true;
    skipped.push(`${requireCardById(db, id).name} is ${current ? "now in the deck" : "no longer on the maybe list"}`);
    return false;
  });

  if (change && change.after !== now) skipped.push(`The deck is now in ${formatOf(now).name}`);
  const format = restored;
  // Only a card the deck holds once the adds and cuts are reversed takes its
  // role back, and only where the format has commanders.
  const seated: Extract<Change, { action: "role" }>[] = [];
  for (const [oracle_id, role] of roles) {
    const row = findDeckCard(db, actor, deckId, oracle_id), turned = inverse.filter(c => c.oracle_id === oracle_id && (c.action === "move" || !("side" in c && c.side)));
    const held = turned.reduce((n, c) => c.action === "add" ? n + (c.quantity ?? 1) : c.action === "cut" ? c.park ? 0 : n - Number(c.quantity ?? 1)
      : c.action === "move" ? n + (c.side ? -c.quantity : c.quantity) : n,
      row && inDeck(row) ? row.quantity : 0);
    if (held > 0 && (role === "card" || format.commanders)) seated.push({ action: "role", oracle_id, role });
    else if (held > 0) skipped.push(`A ${format.name} deck has no ${role} for ${requireCardById(db, oracle_id).name} to be`);
    else if (!turned.length && !rows.some(r => r.oracle_id === oracle_id && r.action === "add")) skipped.push(`${requireCardById(db, oracle_id).name} is no longer in the deck`);
  }
  // Demotions before promotions, so a swapped commander frees its seat first.
  seated.sort((a, b) => Number(a.role !== "card") - Number(b.role !== "card"));

  return withTransaction(db, () => {
    const log = { deck_id: deckId, kind: "undo" as const, summary: `Undo of #${logId}: ${entry.summary}`, undo_of: logId };
    for (const id of unlist) unshortlistCard(db, actor, deckId, id);
    const printings = new Map<string, Allocation[]>(), sidePrintings = new Map<string, Allocation[]>();
    for (const e of edits) {
      const current = db.prepare(`SELECT ${e.side ? "side_printings" : "printings"} AS picks FROM deck_cards WHERE deck_id=? AND oracle_id=?`).get(deckId, e.oracle_id);
      if ((current?.picks ?? "[]") === JSON.stringify(e.after)) (e.side ? sidePrintings : printings).set(e.oracle_id, e.before);
      else skipped.push(`${requireCardById(db, e.oracle_id).name} has newer printing choices`);
    }
    const undoId = applyChanges(db, actor, deckId, [...inverse, ...seated], { ...log, printings, sidePrintings, format })
      ?? (options.partial || unlist.length ? writeLog(db, actor, log) : null);
    if (undoId == null)
      throw new ServiceError(
        `Nothing left to undo: ${skipped.join("; ") || "the deck already matches"}`,
      );
    db.prepare("UPDATE log SET undone_by = ? WHERE id = ?").run(undoId, logId);
    return { log_id: undoId, skipped };
  });
}

// ---------- conveniences for the owner's direct edits ----------

/** Set how many copies are in the deck and in the sideboard as one logged act.
 * When one count rises as the other falls, those copies move. */
export function setCopies(
  db: Database,
  actor: Actor,
  deckId: number,
  oracleId: string,
  counts: { quantity?: number; side?: number },
  picks: { main?: Allocation[]; side?: Allocation[] } = {},
): number | null {
  const entry: ChangeEntry = { kind: "edit", printings: picks.main && new Map([[oracleId, picks.main]]), sidePrintings: picks.side && new Map([[oracleId, picks.side]]) };
  requireDeckOwner(db, actor, deckId);
  const row = findDeckCard(db, actor, deckId, oracleId) as DeckCardRow | undefined;
  if (!row || row.maybe)
    throw new ServiceError(`${requireCardById(db, oracleId).name} is not in the deck`);
  const { quantity = row.quantity, side = row.side } = counts;
  for (const count of [quantity, side]) if (count !== 0) checkCopies(count);
  checkCopies(quantity + side);
  let main = quantity - row.quantity, beside = side - row.side;
  const changes: Change[] = [], moved = main * beside < 0 ? Math.min(Math.abs(main), Math.abs(beside)) : 0;
  if (moved) {
    changes.push({ action: "move", oracle_id: oracleId, side: beside > 0, quantity: moved });
    main -= Math.sign(main) * moved;
    beside -= Math.sign(beside) * moved;
  }
  // Adds first: the last copy leaving would take the card's tags with it.
  for (const [by, side] of [[main, false], [beside, true]] as const)
    if (by) changes.push(by > 0 ? { action: "add", oracle_id: oracleId, side, quantity: by } : { action: "cut", oracle_id: oracleId, side, quantity: -by });
  return changes.length || picks.main || picks.side ? applyChanges(db, actor, deckId, changes, entry) : null;
}
