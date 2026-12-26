import { MAX_COPIES } from "./deck/quantity.ts";
import { randomBytes } from "node:crypto";
import { z } from "zod";
import type { Actor } from "./actor.ts";
import type { Database } from "./sqlite.ts";
import { ServiceError } from "./errors.ts";
import { DEFAULT_FORMAT, FORMAT_IDS, formatOf } from "./formats.ts";
import type { Allocation } from "./printings.ts";
import { deckState, type DeckState } from "./state.ts";
import { dealtDeck } from "./playtest/service.ts";
import { MAX_RESULTS, SEARCH_SORTS, search } from "./search/index.ts";
import { applyChanges, type Change } from "./deck/membership.ts";
import { addCard, patchCard, removeCard } from "./deck/card-edit.ts";
import { updateBrief } from "./deck/brief.ts";
import { applyImport, exportDeck, importChoices, previewImport, type ImportDiff } from "./deck/interop.ts";
import {
  createDeck, createSlot, createTag, deleteSlot, deleteTag, listDecks, organizeCard,
  renameDeck, renameTag, setDeckCategory, shortlistCard, updateSlot,
} from "./deck/service.ts";

const key = z.int().positive().max(2147483647);
const oid = z.string().regex(/^[a-z0-9-]{1,80}$/);
const name = z.string().trim().min(1).max(200);
const category = z.enum(["theorycrafted", "paper", "archived"]);
const target = z.int().min(0).max(1000).nullable();
const slot = z.strictObject({ name, target_min: target, target_max: target });
const brief = z.strictObject({ thesis: z.string().max(16000), constraints_md: z.string().max(16000) });
const printing = z.strictObject({ id: oid, set: z.string().regex(/^[A-Z0-9]{1,10}$/), number: z.string().regex(/^[^\s()[\]]{1,40}$/),
  quantity: z.int().min(1).max(MAX_COPIES), finish: z.enum(["nonfoil", "foil", "etched"]) });
const fields = z.strictObject({
  printings: z.array(printing).max(MAX_COPIES).optional(),
  side_printings: z.array(printing).max(MAX_COPIES).optional(),
  role: z.enum(["commander", "companion", "card"]), quantity: z.int().min(0).max(MAX_COPIES), side: z.int().min(0).max(MAX_COPIES).default(0),
  maybe_note: z.string().max(2000), slot_id: key.nullable(),
  secondary_slot_ids: z.array(key).max(32), tag_ids: z.array(key).max(64),
});
const card = fields.extend({ oracle_id: oid, maybe: z.union([z.literal(0), z.literal(1)]) }).refine(
  c => c.maybe ? c.role === "card" && c.quantity === 1 && !c.side : !c.maybe_note && c.quantity + c.side > 0,
);
const snapshot = z.strictObject({
  name, category, format: z.enum(FORMAT_IDS).default(DEFAULT_FORMAT.id), brief, cards: z.array(card).max(300),
  tags: z.array(z.strictObject({ id: key, name })).max(64),
  slots: z.array(slot.extend({ id: key })).max(64),
}).refine(deck => deck.cards.reduce((n, c) => n + c.tag_ids.length + c.secondary_slot_ids.length, 0) <= 1500);
const expectedCard = z.strictObject({ quantity: z.int().min(0).max(MAX_COPIES), side: z.int().min(0).max(MAX_COPIES), maybe: z.boolean().optional() });
const patch = fields.partial().extend({ side: z.int().min(0).max(MAX_COPIES).optional(), maybe: z.boolean().optional(), expected: expectedCard.optional() });
const paste = z.string().max(32000).refine(text => text.split("\n").length <= 350);
const action = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("read") }),
  z.strictObject({ kind: z.literal("rename"), name }),
  z.strictObject({ kind: z.literal("category"), category }),
  z.strictObject({ kind: z.literal("format"), format: z.enum(FORMAT_IDS) }),
  z.strictObject({ kind: z.literal("add"), oid, patch }),
  z.strictObject({ kind: z.literal("patch"), oid, patch }),
  z.strictObject({ kind: z.literal("remove"), oid, expected: expectedCard.optional() }),
  z.strictObject({ kind: z.literal("brief"), patch: brief.partial(), expected: brief.partial() }),
  z.strictObject({ kind: z.literal("tag"), key: key.optional(), name }),
  z.strictObject({ kind: z.literal("slot"), key: key.optional(), patch: slot.partial() }),
  z.strictObject({ kind: z.literal("deleteTag"), key }),
  z.strictObject({ kind: z.literal("deleteSlot"), key }),
  z.strictObject({ kind: z.literal("search"), query: z.string().max(1000), filter: z.boolean(), tokens: z.boolean(),
    sort: z.enum(SEARCH_SORTS), limit: z.int().min(1).max(MAX_RESULTS) }),
  z.strictObject({ kind: z.literal("export"), options: z.strictObject({
    printings: z.boolean().optional(), categories: z.boolean().optional(), includeMaybe: z.boolean().optional(), oracleIds: z.array(oid).max(300).optional(),
  }) }),
  z.strictObject({ kind: z.literal("table") }),
  z.strictObject({ kind: z.literal("preview"), text: paste, choices: importChoices.optional() }),
  z.strictObject({ kind: z.literal("import"), text: paste, note: z.string().max(2000).optional(), choices: importChoices.optional() }),
]);
const input = z.strictObject({ deck: snapshot, action });
export type GuestSnapshot = z.infer<typeof snapshot>;
export type GuestAction = z.infer<typeof action>;

// Browser keys are only meaningful inside this snapshot. Never use one in SQL.
class Vocabulary {
  local = new Map<number, number>();
  remote = new Map<number, number>();
  bind(key: number, id: number) {
    if (this.remote.has(key)) throw new ServiceError("Duplicate label");
    this.remote.set(key, id);
    this.local.set(id, key);
  }
  resolve = (key: number) => {
    const id = this.remote.get(key);
    if (!id) throw new ServiceError("Unknown label");
    return id;
  };
  project = (id: number) => {
    if (!this.local.has(id)) this.bind(Math.max(0, ...this.remote.keys()) + 1, id);
    return this.local.get(id)!;
  };
}

/** Synchronous inside the HTTP database reservation. Even successful edits
 * roll back before the result leaves the reservation. No account lookup. */
export function guestDeck(db: Database, body: unknown) {
  const parsed = input.safeParse(body);
  if (!parsed.success) throw new ServiceError("Check the deck contents and list size.");
  const { deck, action: a } = parsed.data;
  if (new Set(deck.cards.map(c => c.oracle_id)).size !== deck.cards.length) throw new ServiceError("Duplicate card");
  db.exec("BEGIN IMMEDIATE");
  try {
    const user = db.prepare("INSERT INTO users(handle, display_name) VALUES(?, 'Guest')").run(randomBytes(12).toString("hex"));
    const actor: Actor = { user_id: Number(user.lastInsertRowid), via: "ui", label: "ui" };
    const id = createDeck(db, actor, deck.name, { format: deck.format });
    const tags = new Vocabulary(), slots = new Vocabulary();
    for (const t of deck.tags) tags.bind(t.id, createTag(db, actor, id, t.name));
    for (const s of deck.slots) slots.bind(s.id, createSlot(db, actor, id, s.name, s.target_min, s.target_max));
    const assignments = (c: Pick<z.infer<typeof patch>, "slot_id" | "secondary_slot_ids" | "tag_ids">) => ({
      slot_id: c.slot_id == null ? c.slot_id : slots.resolve(c.slot_id),
      secondary_slot_ids: c.secondary_slot_ids?.map(slots.resolve), tag_ids: c.tag_ids?.map(tags.resolve),
    });
    const main = deck.cards.filter(c => !c.maybe);
    if (main.length) applyChanges(db, actor, id, main.flatMap((c): Change[] => {
      const card = { action: "add" as const, oracle_id: c.oracle_id, ...assignments(c) };
      return [...c.quantity ? [{ ...card, role: c.role, quantity: c.quantity }] : [], ...c.side ? [{ ...card, side: true, quantity: c.side }] : []];
    }), { kind: "edit" });
    for (const c of deck.cards) if (c.maybe) {
      shortlistCard(db, actor, id, c.oracle_id, c.maybe_note);
      const p = assignments(c);
      organizeCard(db, actor, id, c.oracle_id, { slotId: p.slot_id, secondarySlotIds: p.secondary_slot_ids, tagIds: p.tag_ids });
    }
    // Only restore inert references from a saved snapshot. All artwork
    // and quotes still come from the server catalog, with fallback for delisted IDs.
    const selected = (key: "printings" | "side_printings") => new Map(deck.cards.flatMap(c => c[key]?.length ? [[c.oracle_id, c[key]] as const] : []));
    const printings = selected("printings"), sidePrintings = selected("side_printings");
    if (printings.size || sidePrintings.size) applyChanges(db, actor, id, [], { kind: "edit", restoringGuest: true, printings, sidePrintings });
    if (deck.brief.thesis || deck.brief.constraints_md) updateBrief(db, actor, id, deck.brief);
    if (deck.category !== "theorycrafted") setDeckCategory(db, actor, id, deck.category);
    const projectDiff = (diff: ImportDiff) => {
      for (const c of diff.adds) if (c.slot_id != null) c.slot_id = slots.project(c.slot_id);
      return diff;
    };
    let imported;
    switch (a.kind) {
      case "search": return search(db, actor, a.query, { deckId: id, filterByDeckIdentity: a.filter, tokens: a.tokens, sort: a.sort, limit: a.limit, anonymousLimits: true });
      case "export": return exportDeck(db, actor, id, a.options);
      case "table": return { cards: dealtDeck(db, actor, id).cards };
      case "preview": return projectDiff(previewImport(db, actor, id, a.text, a.choices));
      case "import": {
        const result = applyImport(db, actor, id, a.text, a.note, a.choices);
        imported = { applied: result.applied, log_id: null, diff: projectDiff(result.diff) };
        break;
      }
      case "rename": renameDeck(db, actor, id, a.name); break;
      case "category": setDeckCategory(db, actor, id, a.category); break;
      case "format": applyChanges(db, actor, id, [], { kind: "edit", format: formatOf(a.format) }); break;
      case "brief": updateBrief(db, actor, id, a.patch, a.expected); break;
      case "add": addCard(db, actor, id, a.oid, { ...a.patch, ...assignments(a.patch) }); break;
      case "patch": patchCard(db, actor, id, a.oid, { ...a.patch, ...assignments(a.patch) }); break;
      case "remove": removeCard(db, actor, id, a.oid, a.expected); break;
      case "deleteTag": deleteTag(db, actor, id, tags.resolve(a.key)); break;
      case "deleteSlot": deleteSlot(db, actor, id, slots.resolve(a.key)); break;
      case "tag":
        if (a.key) renameTag(db, actor, id, tags.resolve(a.key), a.name);
        else createTag(db, actor, id, a.name);
        break;
      case "slot":
        if (a.key) updateSlot(db, actor, id, slots.resolve(a.key), {
          name: a.patch.name, targetMin: a.patch.target_min, targetMax: a.patch.target_max,
        });
        else createSlot(db, actor, id, a.patch.name ?? "", a.patch.target_min, a.patch.target_max);
        break;
    }
    const view = deckState(db, actor, id);
    const summary = listDecks(db, actor)[0];
    const cards = view.cards.map(c => ({
      ...c, slot_id: c.slot_id == null ? null : slots.project(c.slot_id),
      secondary_slot_ids: c.secondary_slot_ids.map(slots.project), tag_ids: c.tag_ids.map(tags.project),
    }));
    const allocation = ({ id, set, number, finish, quantity }: Allocation) => ({ id, set, number, finish, quantity });
    const next = snapshot.safeParse({
      name: view.deck.name, category: view.deck.category, format: view.deck.format,
      brief: { thesis: view.brief.thesis, constraints_md: view.brief.constraints_md },
      tags: view.tags.map(t => ({ id: tags.project(t.id), name: t.name })),
      slots: view.slots.map(({ id, name, target_min, target_max }) => ({ id: slots.project(id), name, target_min, target_max })),
      cards: cards.map(({ oracle_id, quantity, side, role, maybe, maybe_note, slot_id, secondary_slot_ids, tag_ids, printings, side_printings }) =>
        ({ oracle_id, quantity, side, role, maybe, maybe_note, slot_id, secondary_slot_ids, tag_ids,
          printings: printings?.map(allocation), side_printings: side_printings?.map(allocation) })),
    });
    if (!next.success || Buffer.byteLength(JSON.stringify(next.data)) > 384000) throw new ServiceError("This deck exceeds the browser deck limits.");
    const state: DeckState = {
      deck: { ...view.deck, id: 0 }, cards, tags: next.data.tags,
      slots: view.slots.map(s => ({ ...s, id: slots.project(s.id) })),
      computed: { ...view.computed, slot_deltas: view.computed.slot_deltas.map(s => ({ ...s, slot_id: slots.project(s.slot_id) })) },
      checks: view.checks.map(c => ({ ...c, key: c.key.replace(/^(slot_\w+:)(\d+)$/, (_, prefix, key) => prefix + slots.project(Number(key))) })),
      brief: view.brief, power: view.power, tokens: view.tokens, tokens_status: view.tokens_status, memory_budget: view.memory_budget,
      proposals: [], document_edits: [],
      // The first membership change rebuilt the snapshot. Only this edit is new.
      log: view.log.filter(e => e.revision > (main.length ? 1 : 0)).map(e => ({
        ...e, id: 0, deck_id: null, author_user_id: 0, read_only: true,
      })),
    };
    return { state, snapshot: next.data, summary: { ...summary, id: 0 }, import: imported };
  } finally {
    db.exec("ROLLBACK");
  }
}
