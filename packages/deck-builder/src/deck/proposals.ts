import { validatePicks, type Allocation } from "../printings.ts";
import { priceResolver, type ResolvedPrice } from "../prices.ts";
import { displayAuthor, requireActor } from "../actor.ts";
import { requireDeckOwner } from "../actor.ts";
// Proposals and decisions (contract §8). On a Paper deck an agent changes
// membership only by proposing; the owner rules per item, per group, or on
// the whole proposal, with an optional free-text reason. There are no reason
// types and no cap on items.

import type { Database } from "../sqlite.ts";
import { ServiceError } from "../errors.ts";
import { withTransaction } from "../db.ts";
import { type Actor, authorOf, isAuthor, requireUi, PermissionError } from "../actor.ts";
import { type CardRow, lintProse, requireCardById } from "../cards.ts";
import { copyLimit, formatOf, legalityIn } from "../formats.ts";
import { recordActivity, withActivity } from "../activity.ts";
import { type LogCardInput, decisionReason, getLogEntry, writeLog } from "./log.ts";
import { type Change, applyChanges, undo } from "./membership.ts";
import { findDeckCard, requireDeck, requireEditableDeck, requireRevision, requireViewableDeck, listSlots, validateSlotAssignments } from "./service.ts";
import { requireWritable, spendAction } from "../safety.ts";
import { requireSuggester } from "../playgroups.ts";

export interface ProposalItemInput {
  action: "add" | "cut" | "printing";
  printings?: Omit<Allocation, "id">[];
  oracle_id: string;
  /** An add to, or a cut from, the sideboard. A cut in one pile and an add in
   * the other move a copy: name one group, so they are decided together. */
  side?: boolean;
  /** For an add: the slot to file the card in. Optional; slots never are required. */
  slot_id?: number | null;
  /** Additional purposes for an add. Omit to retain a maybe card's purposes. */
  secondary_slot_ids?: number[];
  /** For a cut: if accepted, the card goes to the maybe list instead of out of the deck. */
  to_maybe?: boolean;
  reason: string;
  /** Items sharing a group are ruled on as a unit (a swap with one argument). */
  group?: string | null;
}

// ---------- creation ----------

export function createProposal(
  db: Database,
  actor: Actor,
  deckId: number,
  input: { summary?: string; items: ProposalItemInput[]; expected_revision?: number },
): number {
  return withActivity(db, actor, "createProposal", () => {
    requireEditableDeck(db, actor, deckId);
    requireRevision(db, actor, deckId, input.expected_revision);
    return insertProposal(db, actor, actor, authorOf(actor), deckId, input, true)!;
  }, result => ({ deckId: deckId, summary: `Created proposal #${result}` }));
}

/** Check and store a proposal. `reader` reads the deck as its owner; `author`
 * is who it is attributed to, the owner's agent or a suggester (§19.1). */
function insertProposal(
  db: Database,
  reader: Actor,
  author: Actor,
  compactAuthor: string,
  deckId: number,
  input: { summary?: string; items: ProposalItemInput[] },
  reasons: boolean,
): number | null {
  const actor = reader;
  const items: ProposalItemInput[] = [];
  if (!input.items?.length) throw new ServiceError("A proposal needs at least one item");

  const format = formatOf(requireDeck(db, actor, deckId).format);
  const limit = (card: CardRow) => copyLimit(card, format, legalityIn(format, card.legalities));
  const seen = new Set<string>();
  const added = new Map<string, number>();
  for (const item of input.items) {
    const card = requireCardById(db, item.oracle_id);
    if (item.action !== "add" && item.action !== "cut" && item.action !== "printing")
      throw new ServiceError(`An item's action is 'add', 'cut' or 'printing' (got '${item.action}')`);
    if (reasons && !item.reason?.trim())
      throw new ServiceError(`The ${item.action} of ${card.name} needs a reason`);
    if (item.reason?.trim()) lintProse(db, item.reason);

    const key = `${item.action}:${item.side ? "side" : "deck"}:${item.oracle_id}`, pile = item.side ? "sideboard" : "deck";
    if (seen.has(key))
      throw new ServiceError(`${card.name} appears twice as '${item.action}'${item.side ? " in the sideboard" : ""} in this proposal`);
    seen.add(key);

    const row = findDeckCard(db, actor, deckId, item.oracle_id);
    const held = row && !row.maybe ? row : null, there = held?.[item.side ? "side" : "quantity"] ?? 0;
    if (item.side && !format.sideboard) throw new ServiceError(`A ${format.name} deck has no sideboard.`);
    const moves = item.action === "add" ? input.items.find(other => other.oracle_id === item.oracle_id && other.action === "cut" && !!other.side !== !!item.side) : undefined;
    if (moves && (!item.group?.trim() || item.group.trim() !== moves.group?.trim()))
      throw new ServiceError(`Moving ${card.name} is a cut and an add decided together: give both the same group`);
    if (item.action === "printing") {
      if (item.side || !there || !item.printings) throw new ServiceError("Choose printings for a card in the deck.");
      item.printings = validatePicks(db, item.oracle_id, item.printings, there);
    } else if (item.printings) throw new ServiceError("Use a printing item to set printings.");
    if (item.action === "cut" && !there)
      throw new ServiceError(`${card.name} is not in the ${pile}, so it cannot be proposed as a cut`);
    if (item.action === "add" && !moves) {
      const prior = added.get(item.oracle_id) ?? 0, cap = limit(card);
      if ((held ? held.quantity + held.side : 0) + prior >= cap)
        throw new ServiceError(
          held
            ? `${card.name} is already in the deck, and a ${format.name} deck holds ${cap === 1 ? "one copy" : `${cap} copies`} of it`
            : `A ${format.name} deck holds ${cap === 1 ? "one copy" : `${cap} copies`} of ${card.name}`,
        );
      added.set(item.oracle_id, prior + 1);
    }
    if (item.to_maybe) {
      if (item.action !== "cut")
        throw new ServiceError(
          `Only a cut can move a card to the maybe list; to shortlist ${card.name} without adding it, use the maybe list directly`,
        );
      // The maybe list holds a card once, so parking takes every copy out.
      const copies = held!.quantity + held!.side;
      if (copies > 1)
        throw new ServiceError(
          `${card.name} has ${copies} copies in the deck${held!.side ? " and sideboard" : ""}, and moving it to the maybe list would take all of them out. ` +
            `Propose the cut without to_maybe.`,
        );
    }
    if (item.slot_id != null) {
      if (item.action !== "add")
        throw new ServiceError("Only an add can name a slot; a cut leaves the card's slot as it is");
      if (!db.prepare("SELECT 1 FROM slots WHERE id = ? AND deck_id = ?").get(item.slot_id, deckId))
        throw new ServiceError(`Slot ${item.slot_id} not found in deck ${deckId}`, 404);
    }
    if (item.secondary_slot_ids !== undefined && item.action !== "add")
      throw new ServiceError("Only an add can name secondary slots; a cut keeps the card's purposes");
    if (item.action === "add") {
      const primary = item.slot_id ?? (row?.maybe ? row.slot_id : null);
      validateSlotAssignments(db, actor, deckId, primary, item.secondary_slot_ids !== undefined ? item.secondary_slot_ids : (row?.maybe ? row.secondary_slot_ids.filter(id => id !== primary) : []));
    }

    const pending = db
      .prepare(
        `SELECT p.id FROM proposal_items pi JOIN proposals p ON p.id = pi.proposal_id
         WHERE p.deck_id = ? AND pi.oracle_id = ? AND pi.action = ? AND pi.side = ? AND pi.status = 'pending' AND p.status = 'open'`,
      )
      .get(deckId, item.oracle_id, item.action, Number(!!item.side)) as { id: number } | undefined;
    // Validate the entire suggestion before dropping pending items. Otherwise
    // a duplicated card or invalid reason could reveal a private proposal.
    if (!pending) items.push(item);
    else if (reader.user_id === author.user_id)
      throw new ServiceError(
        `Proposal #${pending.id} already has a pending ${item.action} of ${card.name}. ` +
          `Wait for the owner's decision on it.`,
      );
  }
  if (input.summary) lintProse(db, input.summary);
  if (!items.length) return null;

  return withTransaction(db, () => {
    const r = db
      .prepare("INSERT INTO proposals (deck_id, summary, author, base_revision, author_user_id, author_via, author_label, author_token_id, author_oauth_client_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
      .run(deckId, (input.summary ?? "").trim(), compactAuthor, requireDeck(db, actor, deckId).revision, author.user_id, author.via, author.label, author.token_id ?? null, author.oauth_client_id ?? null);
    const proposalId = Number(r.lastInsertRowid);
    const ins = db.prepare(
      `INSERT INTO proposal_items (proposal_id, action, oracle_id, slot_id, secondary_slot_ids_json, to_maybe, reason, group_id, printings, side)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    );
    for (const item of items)
      ins.run(
        proposalId,
        item.action,
        item.oracle_id,
        item.slot_id ?? null,
        item.secondary_slot_ids === undefined ? null : JSON.stringify([...new Set(item.secondary_slot_ids)]),
        item.to_maybe ? 1 : 0,
        (item.reason ?? "").trim(),
        item.group?.trim() || null,
        item.printings ? JSON.stringify(item.printings) : null,
        Number(!!item.side),
      );
    return proposalId;
  });
}

/** "Suggest changes" (§19.1): a fellow playgroup member proposes changes to
 * someone else's deck: adds, cuts, or a cut paired with an add (one swap,
 * decided as one), each with an optional reason, plus an optional note. It
 * lands in the owner's Review and Inbox as a proposal by the suggester; only
 * the app sends one. */
export function suggestChanges(db: Database, actor: Actor, slug: string, input: { note?: unknown; changes?: unknown }): { id: number | null; owner: number; deck_id: number } {
  requireUi(actor, "suggest changes");
  requireWritable(db, actor);
  const deck = requireViewableDeck(db, actor, slug);
  requireSuggester(db, actor, deck.id);
  if (deck.category === "archived") throw new ServiceError(`"${deck.name}" is archived, so it takes no suggestions`, 409);
  const changes = Array.isArray(input.changes) ? input.changes : [];
  const asked: ProposalItemInput[] = [];
  changes.forEach((raw: unknown, index: number) => {
    const c = (raw ?? {}) as { add?: unknown; cut?: unknown; reason?: unknown };
    const reason = String(c.reason ?? "").trim();
    if (reason.length > SUGGESTION_REASON) throw new ServiceError(`Keep each reason to ${SUGGESTION_REASON} characters`);
    const add = typeof c.add === "string" && c.add ? c.add : null, cut = typeof c.cut === "string" && c.cut ? c.cut : null;
    if (!add && !cut) throw new ServiceError("Each change adds a card, cuts one, or both");
    const group = add && cut ? `swap-${index + 1}` : null;
    if (cut) asked.push({ action: "cut", oracle_id: cut, reason, group });
    if (add) asked.push({ action: "add", oracle_id: add, reason, group });
  });
  if (!asked.length) throw new ServiceError("Suggest at least one card to add or cut");
  const note = String(input.note ?? "").trim();
  if (note.length > SUGGESTION_NOTE) throw new ServiceError(`Keep the note to ${SUGGESTION_NOTE} characters`);
  if (asked.length > SUGGESTION_ITEMS) throw new ServiceError(`Suggest at most ${SUGGESTION_ITEMS} cards at once`);
  // Adds stay within the deck's colour identity (§5.1, §19.1).
  if (deck.ci_mask != null) for (const a of asked.filter(i => i.action === "add")) {
    const card = db.prepare("SELECT name, ci_mask FROM cards WHERE oracle_id = ?").get(a.oracle_id) as { name: string; ci_mask: number } | undefined;
    if (card && (card.ci_mask & ~deck.ci_mask)) throw new ServiceError(`${card.name} is outside the deck's colour identity`);
  }
  spendAction(db, actor, "suggestion");
  const owner: Actor = { user_id: deck.user_id, via: "ui", label: "ui" };
  const handle = (db.prepare("SELECT handle FROM users WHERE id = ?").get(actor.user_id) as { handle: string }).handle;
  const id = withTransaction(db, () => insertProposal(db, owner, actor, `@${handle}`, deck.id, { summary: note, items: asked }, false));
  return { id, owner: deck.user_id, deck_id: deck.id };
}
export const SUGGESTION_NOTE = 1000;
const SUGGESTION_ITEMS = 30;
const SUGGESTION_REASON = 500;

// ---------- reading ----------

export interface ProposalItemView extends ResolvedPrice {
  id: number;
  proposal_id: number;
  action: "add" | "cut" | "printing";
  printings?: Allocation[];
  oracle_id: string;
  card_name: string;
  mana_cost: string | null;
  type_line: string;
  oracle_text: string;
  power: string | null;
  toughness: string | null;
  loyalty: string | null;
  image_small: string | null;
  image_normal: string | null;
  image_art_crop: string | null;
  slot_id: number | null;
  slot_name: string | null;
  secondary_slot_ids: number[];
  secondary_slot_names: string[];
  /** 1: an add to, or a cut from, the sideboard. */
  side: number;
  /** 1 on a cut that, if accepted, moves the card to the maybe list. */
  to_maybe: number;
  reason: string;
  group_id: string | null;
  status: "pending" | "accepted" | "rejected";
}

export interface ProposalView {
  id: number;
  deck_id: number;
  deck_name: string;
  summary: string;
  author: string;
  author_user_id: number;
  author_via: "ui" | "agent";
  author_label: string;
  author_display?: string;
  author_token_id: number | null;
  author_oauth_client_id: string | null;
  status: "open" | "resolved";
  created_at: string;
  items: ProposalItemView[];
  base_revision: number | null;
  current_revision: number;
  /** The deck changed since the proposal was made by something other than a
   * decision on a proposal: an edit, an import, or the undo of one. The
   * owner's own decisions during a review never make the rest stale. */
  stale: boolean;
  /** The cards those changes touched, newest first. */
  changed_since: Array<{ oracle_id: string; card_name: string; action: "add" | "cut" | "role" | "printing" }>;
  disposition: "current" | "withdrawn" | "superseded";
  superseded_by: number | null;
  supersedes: number[];
  is_current: boolean;
}

const ITEM_SELECT = `SELECT pi.id, pi.proposal_id, pi.printings AS picks, pi.action, pi.oracle_id, c.name AS card_name,
       c.mana_cost, c.type_line, c.oracle_text, c.power, c.toughness, c.loyalty, c.image_small, c.image_normal, c.image_art_crop,
       pi.slot_id, s.name AS slot_name, pi.secondary_slot_ids_json, pi.side, pi.to_maybe, pi.reason, pi.group_id, pi.status
  FROM proposal_items pi JOIN cards c ON c.oracle_id = pi.oracle_id
  LEFT JOIN slots s ON s.id = pi.slot_id
  WHERE pi.proposal_id = ? ORDER BY pi.id`;

const PROPOSAL_SELECT = `SELECT p.id, p.deck_id, d.name AS deck_name, p.summary, p.author, p.author_user_id, p.author_via, p.author_label, p.author_token_id, p.author_oauth_client_id, p.status, p.created_at, p.base_revision, p.disposition, p.superseded_by
  FROM proposals p JOIN decks d ON d.id = p.deck_id`;

// A change outside the review: an edit, an import, the undo of one, or the
// undo of an acceptance the proposal was made after.
const OUTSIDE = `l.deck_id = ? AND l.revision > ? AND (l.kind IN ('edit', 'import')
  OR (l.kind = 'undo' AND EXISTS (SELECT 1 FROM log u WHERE u.id = l.undo_of
    AND (u.kind IN ('edit', 'import') OR (u.kind = 'accept' AND u.revision <= ?)))))`;

function changedSince(db: Database, deckId: number, base: number): ProposalView["changed_since"] {
  return db.prepare(`SELECT lc.oracle_id, lc.card_name, lc.action FROM log_cards lc JOIN log l ON l.id = lc.log_id
    WHERE ${OUTSIDE} ORDER BY lc.id DESC LIMIT 20`).all(deckId, base, base) as unknown as ProposalView["changed_since"];
}

function outsideChange(db: Database, deckId: number, base: number): boolean {
  return !!db.prepare(`SELECT 1 FROM log l WHERE ${OUTSIDE} LIMIT 1`).get(deckId, base, base);
}

function withItems(db: Database, actor: Actor, rows: Array<Omit<ProposalView, "items">>): ProposalView[] {
  const stmt = db.prepare(ITEM_SELECT);
  return rows.map(p => {
    const slots = new Map(listSlots(db, actor, p.deck_id).map(s => [s.id, s.name]));
    const items = priceResolver(db, actor).resolve(stmt.all(p.id) as unknown as (ProposalItemView & { picks: string | null; secondary_slot_ids_json: string | null })[]).map(raw => {
      const { secondary_slot_ids_json: json, picks, ...item } = raw;
      if (picks) item.printings = JSON.parse(picks);
      const current = findDeckCard(db, actor, p.deck_id, item.oracle_id);
      const proposedPrimary = item.slot_id != null && slots.has(item.slot_id) ? item.slot_id : null;
      const primary = item.action === "add" && item.status === "pending"
        ? (current && !current.maybe ? current.slot_id : proposedPrimary ?? (current?.maybe ? current.slot_id : null))
        : proposedPrimary;
      const ids: number[] = json == null ? (item.action === "add" && current?.maybe ? current.secondary_slot_ids : []) : JSON.parse(json);
      const secondary_slot_ids = ids.filter(id => slots.has(id) && id !== primary);
      return { ...item, slot_id: primary, slot_name: primary == null ? null : slots.get(primary)!, secondary_slot_ids, secondary_slot_names: secondary_slot_ids.map(id => slots.get(id)!) };
    });
    const currentRevision = requireDeck(db, actor, p.deck_id).revision;
    const changed = p.base_revision == null ? [] : changedSince(db, p.deck_id, p.base_revision);
    return { ...p, author_display: displayAuthor(db, p), items, current_revision: currentRevision,
      stale: p.base_revision == null ? currentRevision > 0 : changed.length > 0 || outsideChange(db, p.deck_id, p.base_revision), changed_since: changed,
      is_current: p.status === "open" && p.disposition === "current",
      supersedes: (db.prepare("SELECT p.id FROM proposals p JOIN decks d ON d.id = p.deck_id WHERE p.superseded_by = ? AND d.user_id = ? ORDER BY p.id").all(p.id, actor.user_id) as unknown as { id: number }[]).map(r => r.id) };
  });
}

/** Proposals for one deck, or across every deck when deckId is omitted (the inbox). */
export function listProposals(
  db: Database, actor: Actor,
  opts: { deckId?: number; status?: "open" | "resolved" } = {},
): ProposalView[] {
  if (opts.deckId !== undefined) requireDeck(db, actor, opts.deckId);
  const where: string[] = ["d.user_id = ?"];
  const params: Array<string | number> = [actor.user_id];
  if (opts.deckId !== undefined) {
    where.push("p.deck_id = ?");
    params.push(opts.deckId);
  }
  if (opts.status) {
    where.push("p.status = ?");
    params.push(opts.status);
  }
  const rows = db
    .prepare(
      `${PROPOSAL_SELECT} ${where.length ? `WHERE ${where.join(" AND ")}` : ""} ORDER BY p.id DESC LIMIT 200`,
    )
    .all(...params) as unknown as Array<Omit<ProposalView, "items">>;
  return withItems(db, actor, rows);
}

export function getProposal(db: Database, actor: Actor, proposalId: number, forWrite = false): ProposalView | null {
  requireActor(actor);
  const row = db.prepare(`${PROPOSAL_SELECT} WHERE p.id = ? AND d.user_id = ?`).get(proposalId, actor.user_id) as
    | Omit<ProposalView, "items">
    | undefined;
  if (!row) throw new ServiceError(`Proposal ${proposalId} not found`, 404);
  if (forWrite) requireDeckOwner(db, actor, row.deck_id);
  return withItems(db, actor, [row])[0];
}

// ---------- decision ----------

interface ItemRow {
  picks: string | null;
  id: number;
  proposal_id: number;
  deck_id: number;
  action: "add" | "cut" | "printing";
  oracle_id: string;
  slot_id: number | null;
  secondary_slot_ids_json: string | null;
  side: number;
  to_maybe: number;
  reason: string;
  group_id: string | null;
  status: string;
}

const ITEM_ROW = `SELECT pi.id, pi.proposal_id, p.deck_id, pi.printings AS picks, pi.action, pi.oracle_id, pi.slot_id,
       pi.secondary_slot_ids_json, pi.side, pi.to_maybe, pi.reason, pi.group_id, pi.status
  FROM proposal_items pi JOIN proposals p ON p.id = pi.proposal_id`;

// The items a decision covers: the ones named, widened to whole groups — a
// group is ruled on as a unit so a swap cannot be half-accepted (contract §8).
function itemsToRule(db: Database, actor: Actor, itemIds: number[]): ItemRow[] {
  if (!itemIds.length) throw new ServiceError("Name at least one item to decide");
  const byId = new Map<number, ItemRow>();
  for (const id of itemIds) {
    const item = db.prepare(`${ITEM_ROW} WHERE pi.id = ?`).get(id) as ItemRow | undefined;
    if (!item) throw new ServiceError(`Proposal item ${id} not found`, 404);
    requireDeckOwner(db, actor, item.deck_id, "decide this proposal");
    const proposal = getProposal(db, actor, item.proposal_id)!;
    if (!proposal.is_current) throw new ServiceError(`Proposal #${proposal.id} is ${proposal.disposition === "current" ? proposal.status : proposal.disposition}`);
    const group = item.group_id
      ? (db
          .prepare(`${ITEM_ROW} WHERE pi.proposal_id = ? AND pi.group_id = ?`)
          .all(item.proposal_id, item.group_id) as unknown as ItemRow[])
      : [item];
    for (const g of group) byId.set(g.id, g);
  }
  const items = [...byId.values()].sort((a, b) => a.id - b.id);
  if (new Set(items.map((i) => i.proposal_id)).size > 1)
    throw new ServiceError("Decide one proposal at a time");
  for (const i of items)
    if (i.status !== "pending")
      throw new ServiceError(
        `Item ${i.id} is already ${i.status}` +
          (i.group_id ? "; its group must be decided as a unit" : ""),
      );
  return items;
}

function resolveProposalIfDone(db: Database, actor: Actor, proposalId: number) {
  const { n } = db
    .prepare("SELECT COUNT(*) n FROM proposal_items WHERE proposal_id = ? AND status = 'pending'")
    .get(proposalId) as { n: number };
  if (n === 0)
    db.prepare("UPDATE proposals SET status = 'resolved' WHERE id = ?").run(proposalId);
}

function markItems(db: Database, actor: Actor, items: ItemRow[], status: "accepted" | "rejected") {
  const stmt = db.prepare(
    "UPDATE proposal_items SET status = ?, resolved_at = datetime('now') WHERE id = ? AND proposal_id = ?",
  );
  for (const i of items) stmt.run(status, i.id, i.proposal_id);
}

/** Accept items: the changes are applied and logged as one act. Returns the log id. */
export function acceptItems(
  db: Database,
  actor: Actor,
  itemIds: number[],
  reason = "",
  options: { expected_revision?: number; acknowledge_stale?: boolean } = {},
): number {
  reason = decisionReason(reason);
  const items = itemsToRule(db, actor, itemIds);
  requireUi(actor, "decide a proposal");
  const deckId = items[0].deck_id;
  requireEditableDeck(db, actor, deckId);
  requireRevision(db, actor, deckId, options.expected_revision);
  if (getProposal(db, actor, items[0].proposal_id)!.stale && (options.acknowledge_stale !== true || options.expected_revision === undefined))
    throw new ServiceError("Proposal is stale; review changes and acknowledge_stale with expected_revision, or amend it", 409);

  return withTransaction(db, () => {
    // Cuts first: a swap that replaces a commander needs the seat free.
    const printing = items.filter(i => i.action === "printing");
    // A cut in one pile and an add in the other move the copy, tags and all.
    const moves = items.filter(i => i.action === "add").flatMap(add => {
      const cut = items.find(i => i.action === "cut" && i.oracle_id === add.oracle_id && i.side !== add.side);
      return cut ? [{ add, cut }] : [];
    });
    const paired = new Set(moves.flatMap(({ add, cut }) => [add, cut]));
    const item = (i: ItemRow) => ({ item_id: i.id, reason: i.reason });
    const changes: Change[] = items.filter(i => i.action !== "printing" && !paired.has(i))
      .sort((a, b) => Number(a.action === "add") - Number(b.action === "add"))
      .map((i) =>
        i.action === "add"
          ? {
              action: "add" as const,
              oracle_id: i.oracle_id,
              side: !!i.side,
              // A slot deleted since the proposal was made must not fail the accept.
              slot_id:
                i.slot_id != null &&
                db.prepare("SELECT 1 FROM slots WHERE id = ? AND deck_id = ?").get(i.slot_id, deckId)
                  ? i.slot_id
                  : undefined,
              secondary_slot_ids: i.secondary_slot_ids_json == null ? undefined : (JSON.parse(i.secondary_slot_ids_json) as number[])
                .filter(id => id !== i.slot_id && db.prepare("SELECT 1 FROM slots WHERE id = ? AND deck_id = ?").get(id, deckId)),
              item_id: i.id,
              reason: i.reason,
            }
          : { action: "cut" as const, oracle_id: i.oracle_id, side: !!i.side, park: !!i.to_maybe, item_id: i.id, reason: i.reason },
      );
    changes.unshift(...moves.map(({ add, cut }): Change => ({ action: "move", oracle_id: add.oracle_id, side: !!add.side, quantity: 1, add: item(add), cut: item(cut) })));
    // Re-check combined copy limits against current counts (the deck may have grown since creation).
    const format = formatOf(requireDeck(db, actor, deckId).format);
    const delta = new Map<string, number>();
    for (const c of changes)
      if (c.action === "add" || c.action === "cut")
        delta.set(c.oracle_id, (delta.get(c.oracle_id) ?? 0) + (c.action === "add" ? 1 : -1));
    for (const [oracleId, by] of delta) {
      if (by <= 0) continue;
      const card = requireCardById(db, oracleId), row = findDeckCard(db, actor, deckId, oracleId);
      const before = row && !row.maybe ? row.quantity + row.side : 0;
      const cap = copyLimit(card, format, legalityIn(format, card.legalities));
      if (before + by > cap)
        throw new ServiceError(
          before
            ? `${card.name} is already in the deck, and a ${format.name} deck holds ${cap === 1 ? "one copy" : `${cap} copies`} of it`
            : `A ${format.name} deck holds ${cap === 1 ? "one copy" : `${cap} copies`} of ${card.name}`,
        );
    }
    const logId = applyChanges(db, actor, deckId, changes, {
      kind: "accept",
      printings: new Map(printing.map(i => [i.oracle_id, JSON.parse(i.picks!)])),
      printingItems: new Map(printing.map(i => [i.oracle_id, i])),
      decision_reason: reason,
      proposal_id: items[0].proposal_id,
    });
    markItems(db, actor, items, "accepted");
    resolveProposalIfDone(db, actor, items[0].proposal_id);
    return logId!;
  });
}

/** Reject items. Nothing changes; the decision and its optional reason are logged. */
export function rejectItems(
  db: Database,
  actor: Actor,
  itemIds: number[],
  reason = "",
): number {
  reason = decisionReason(reason);
  const items = itemsToRule(db, actor, itemIds);
  requireUi(actor, "decide a proposal");
  const deckId = items[0].deck_id;
  requireEditableDeck(db, actor, deckId);

  return withTransaction(db, () => {
    const cards: LogCardInput[] = items.map((i) => ({
      oracle_id: i.oracle_id,
      card_name: requireCardById(db, i.oracle_id).name,
      action: i.action,
      side: !!i.side,
      item_id: i.id,
      reason: i.reason,
    }));
    const logId = writeLog(
      db,
      actor,
      {
        deck_id: deckId,
        kind: "reject",
        summary:
          cards.length === 1
            ? `Skipped ${cards[0].action === "add" ? "adding" : cards[0].action === "printing" ? "changing printings for" : "cutting"} ${cards[0].card_name}`
            : `Skipped ${cards.length} proposed changes`,
        decision_reason: reason,
        proposal_id: items[0].proposal_id,
      },
      cards,
    );
    markItems(db, actor, items, "rejected");
    resolveProposalIfDone(db, actor, items[0].proposal_id);
    return logId;
  });
}

export interface ReviewDecision {
  item_id: number;
  keep: boolean;
  /** The owner's optional reason; kept with a skip so the proposer can read it. */
  reason?: string;
}

/** The owner applies a review in one act (contract §8): every kept change of
 * every proposal named lands, every skipped one is declined, or nothing
 * happens. Per proposal, the kept changes are one logged acceptance and each
 * skipped change (a swap is one change) its own rejection, so its reason stays
 * beside it. Returns the log entries written; `undoReview` reverses them all. */
export function applyReview(db: Database, actor: Actor, deckId: number, expectedRevision: number, decisions: ReviewDecision[]): number[] {
  requireUi(actor, "decide proposals");
  requireEditableDeck(db, actor, deckId);
  if (!Array.isArray(decisions) || !decisions.length) throw new ServiceError("Decide at least one change");
  return withTransaction(db, () => {
    requireRevision(db, actor, deckId, expectedRevision);
    const byId = new Map<number, ReviewDecision & { row: ItemRow }>();
    for (const d of decisions) {
      if (!Number.isSafeInteger(d?.item_id) || typeof d.keep !== "boolean")
        throw new ServiceError("Each decision is an item_id with keep true or false");
      if (byId.has(d.item_id)) throw new ServiceError(`Item ${d.item_id} is decided twice`);
      const row = db.prepare(`${ITEM_ROW} WHERE pi.id = ?`).get(d.item_id) as ItemRow | undefined;
      if (!row || row.deck_id !== deckId) throw new ServiceError(`Proposal item ${d.item_id} is not in this deck`, 404);
      byId.set(d.item_id, { ...d, reason: decisionReason(d.reason), row });
    }
    // A swap or other group is one change: every pending part, one verdict.
    for (const { row, keep } of byId.values()) {
      if (!row.group_id) continue;
      const parts = db.prepare(`${ITEM_ROW} WHERE pi.proposal_id = ? AND pi.group_id = ? AND pi.status = 'pending'`).all(row.proposal_id, row.group_id) as unknown as ItemRow[];
      if (parts.some(p => byId.get(p.id)?.keep !== keep))
        throw new ServiceError("A swap is decided as one change: keep or skip both of its cards");
    }
    const proposals = [...new Set([...byId.values()].map(d => d.row.proposal_id))].sort((a, b) => a - b);
    const logIds: number[] = [];
    for (const proposalId of proposals) {
      const mine = [...byId.values()].filter(d => d.row.proposal_id === proposalId);
      const kept = mine.filter(d => d.keep).map(d => d.row.id);
      if (kept.length) logIds.push(acceptItems(db, actor, kept, "", {
        expected_revision: requireDeck(db, actor, deckId).revision,
        // The owner decided against the deck at expectedRevision, checked
        // above; only this batch has moved it since.
        acknowledge_stale: true,
      }));
      const skipped = new Map<string, typeof mine>();
      for (const d of mine.filter(d => !d.keep)) {
        const key = d.row.group_id ?? `item-${d.row.id}`;
        skipped.set(key, [...(skipped.get(key) ?? []), d]);
      }
      for (const change of skipped.values())
        logIds.push(rejectItems(db, actor, change.map(d => d.row.id), change.find(d => d.reason)?.reason ?? ""));
    }
    return logIds;
  });
}

/** Undo a review (contract §8): reverse what its acceptances changed, and put
 * every change it decided, kept or skipped, back in front of the owner, except
 * a change whose proposal was since amended or withdrawn, or one already
 * waiting again in another proposal. Returns what it could not put back. */
export function undoReview(db: Database, actor: Actor, deckId: number, logIds: number[]): string[] {
  requireUi(actor, "undo a decision");
  requireEditableDeck(db, actor, deckId);
  if (!Array.isArray(logIds) || !logIds.length || !logIds.every(Number.isSafeInteger))
    throw new ServiceError("log_ids must be a non-empty array of decision IDs");
  return withTransaction(db, () => {
    const skipped: string[] = [];
    for (const id of [...new Set(logIds)].sort((a, b) => b - a)) {
      const entry = getLogEntry(db, actor, id);
      if (!entry || entry.deck_id !== deckId || entry.proposal_id == null || (entry.kind !== "accept" && entry.kind !== "reject"))
        throw new ServiceError(`Decision ${id} is not a decision on this deck's proposals`, 404);
      if (entry.undone_by != null) throw new ServiceError("This decision has already been undone");
      if (entry.kind === "accept") skipped.push(...undo(db, actor, id, { partial: true }).skipped);
      else {
        const undoId = writeLog(db, actor, { deck_id: deckId, kind: "undo", summary: `Undo of #${id}: ${entry.summary}`, undo_of: id });
        db.prepare("UPDATE log SET undone_by = ? WHERE id = ?").run(undoId, id);
      }
      const proposal = db.prepare("SELECT disposition FROM proposals WHERE id = ?").get(entry.proposal_id) as { disposition: string };
      const items = entry.cards.filter(c => c.item_id != null);
      if (proposal.disposition !== "current") {
        skipped.push(...items.map(c => `${c.card_name} was in a proposal since ${proposal.disposition === "withdrawn" ? "withdrawn" : "replaced"}`));
        continue;
      }
      // A change is reopened whole (both cards of a swap) unless one of its
      // cards is already waiting with the same action elsewhere on this deck.
      const rows = db.prepare(`SELECT id, group_id, action, side, oracle_id FROM proposal_items WHERE proposal_id = ? AND id IN (${items.map(() => "?").join(",")})`)
        .all(entry.proposal_id, ...items.map(c => c.item_id!)) as unknown as Array<{ id: number; group_id: string | null; action: string; side: number; oracle_id: string }>;
      const waiting = db.prepare(`SELECT 1 FROM proposal_items pi JOIN proposals p ON p.id = pi.proposal_id
        WHERE p.deck_id = ? AND p.status = 'open' AND p.disposition = 'current' AND pi.status = 'pending'
          AND pi.action = ? AND pi.side = ? AND pi.oracle_id = ? AND pi.id != ? LIMIT 1`);
      const name = new Map(items.map(c => [c.item_id!, c.card_name]));
      const changes = new Map<string, typeof rows>();
      for (const r of rows) changes.set(r.group_id ?? `item-${r.id}`, [...(changes.get(r.group_id ?? `item-${r.id}`) ?? []), r]);
      const reopen = db.prepare("UPDATE proposal_items SET status = 'pending', resolved_at = NULL WHERE id = ?");
      for (const parts of changes.values()) {
        const dup = parts.find(r => waiting.get(deckId, r.action, r.side, r.oracle_id, r.id));
        if (dup) { skipped.push(`${name.get(dup.id)} is already waiting in another proposal`); continue; }
        for (const r of parts) reopen.run(r.id);
      }
      db.prepare(`UPDATE proposals SET status = 'open' WHERE id = ?
        AND EXISTS (SELECT 1 FROM proposal_items WHERE proposal_id = proposals.id AND status = 'pending')`).run(entry.proposal_id);
    }
    return skipped;
  });
}

/** Every item of a proposal that is still pending. */
export function pendingItemIds(db: Database, actor: Actor, proposalId: number): number[] {
  if (!getProposal(db, actor, proposalId)) throw new ServiceError(`Proposal ${proposalId} not found`, 404);
  return (
    db
      .prepare("SELECT id FROM proposal_items WHERE proposal_id = ? AND status = 'pending' ORDER BY id")
      .all(proposalId) as unknown as { id: number }[]
  ).map((r) => r.id);
}

/** Only current pending work can be revised. Items already ruled on remain
 * immutable in the previous proposal; the replacement describes remaining work. */
function requireOwnPending(db: Database, actor: Actor, id: number): ProposalView {
  const proposal = getProposal(db, actor, id, true);
  if (!proposal) throw new ServiceError(`Proposal ${id} not found`, 404);
  requireEditableDeck(db, actor, proposal.deck_id);
  if (actor.via !== "ui" && !isAuthor(actor, proposal))
    throw new PermissionError("Agents can amend or withdraw only their own pending proposals");
  if (!proposal.is_current || !proposal.items.some(i => i.status === "pending"))
    throw new ServiceError("Only a current proposal with pending items can be amended or withdrawn");
  return proposal;
}

export function withdrawProposal(db: Database, actor: Actor, id: number, reason: string, expectedRevision?: number): void {
  withTransaction(db, () => {
    const proposal = requireOwnPending(db, actor, id);
    requireRevision(db, actor, proposal.deck_id, expectedRevision);
    if (!reason?.trim()) throw new ServiceError("Withdrawing a proposal needs a reason");
    lintProse(db, reason);
    db.prepare("UPDATE proposals SET status = 'resolved', disposition = 'withdrawn' WHERE id = ?").run(id);
    recordActivity(db, actor, "withdraw_proposal", proposal.deck_id, `Withdrew proposal #${id}: ${reason}`);
  });
}

export function amendProposal(db: Database, actor: Actor, id: number,
  input: { summary?: string; items: ProposalItemInput[]; expected_revision?: number }): number {
  return withTransaction(db, () => {
    const proposal = requireOwnPending(db, actor, id);
    requireRevision(db, actor, proposal.deck_id, input.expected_revision);
    db.prepare("UPDATE proposals SET status = 'resolved', disposition = 'superseded' WHERE id = ?").run(id);
    const replacement = createProposal(db, actor, proposal.deck_id, input);
    db.prepare("UPDATE proposals SET superseded_by = ? WHERE id = ?").run(replacement, id);
    recordActivity(db, actor, "amend_proposal", proposal.deck_id, `Proposal #${replacement} supersedes #${id}`);
    return replacement;
  });
}
