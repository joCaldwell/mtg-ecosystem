import type { Change, GuestAction, GuestSnapshot } from "@mtg-ecosystem/deck-builder/contracts";
import type { AccountApi, DeckState, DeckSummary, ImportChoices, ImportDiff, PublicDeckState, TableCard } from "./client.ts";
import { ApiError, localError, request } from "./transport.ts";
import {
  changeGuestSleeves, createGuestDeck, deleteGuestDeck, guestLayout, guestLooks, listGuestDecks, readGuestDeck, saveGuestDeck, saveGuestLook,
  snapshot, type GuestDeck, type GuestDeckContents, type SavedLook,
} from "./guest-library.ts";

type Reply = { state: DeckState; snapshot: GuestSnapshot; summary: DeckSummary };
type Imported = Awaited<ReturnType<AccountApi["importList"]>>;
type TableDeck = { card: TableCard; role: GuestSnapshot["cards"][number]["role"]; quantity: number }[];
type Pending = { reason: "conflict" | "storage"; edit: GuestDeck; state: DeckState };

// The editor uses numeric IDs. A negative 52-bit key keeps all local links
// distinct from account links. IndexedDB always compares the full UUID.
const key = ({ id }: { id: string }) => -1 - parseInt(id.replaceAll("-", "").slice(0, 13), 16);
// Roster actions must use the revision the user actually saw, too.
let roster = new Map<number, GuestDeck>();
let opened: GuestDeck | undefined;
const pending = new Map<number, Pending>();
const writes = new Map<number, Promise<unknown>>();
const changed = () => window.dispatchEvent(new Event("guest-library"));

// Tells the browser's other tabs what was saved, as the change stream does for
// an account. A channel never hears its own messages, so each tab keeps one.
let tabs: BroadcastChannel | undefined;
const channel = () => tabs ??= new BroadcastChannel("multiverse-guest-library");
export function tellGuestTabs(kind: "deck" | "playtest" | "preferences", id?: number) {
  channel().postMessage({ kind, resources: kind === "deck" ? ["deck", "decks"] : [kind], deck_id: id } satisfies Change);
}
export function followGuestTabs(apply: (changes: Change[]) => void) {
  const heard = (event: MessageEvent<Change>) => apply([event.data]);
  const listening = channel();
  listening.addEventListener("message", heard);
  return () => listening.removeEventListener("message", heard);
}
export function closeGuestDeck(id: number) {
  if (opened && key(opened) === id) opened = undefined;
}
export function pendingSave(id: number) { return pending.get(id); }

function beforeUnload(e: BeforeUnloadEvent) {
  if (pending.size || writes.size) e.preventDefault();
}
function serial<T>(id: number, task: () => Promise<T>) {
  window.addEventListener("beforeunload", beforeUnload);
  const done = (writes.get(id) ?? Promise.resolve()).then(task, task).finally(() => {
    if (writes.get(id) === done) writes.delete(id);
    if (!writes.size && !pending.size) window.removeEventListener("beforeunload", beforeUnload);
  });
  writes.set(id, done);
  return done;
}
const missing = () => new ApiError(404, "This deck isn’t in this browser.");
async function find(id: number) {
  const listed = roster.get(id);
  const deck = listed ? await readGuestDeck(listed.id) : (await listGuestDecks()).find(d => key(d) === id);
  if (!deck) throw missing();
  return deck;
}
/** A local deck's whole ID, for what is saved beside it. */
export const guestDeckId = async (id: number) => (await find(id)).id;
export async function guestTableLooks() {
  const { looks, sleeveDesigns } = await guestLooks();
  const deckLooks: Record<number, SavedLook> = {};
  for (const [id, look] of looks) {
    // Only public catalog images belong in a signed-out session.
    if (typeof look.mat === "object" && !look.mat?.image_art_crop?.startsWith("/api/card-images/public/")) {
      delete look.mat;
      delete look.intensity;
    }
    if (typeof look.sleeve === "object" && "oracle_id" in look.sleeve && !look.sleeve?.image_art_crop?.startsWith("/api/card-images/public/")) delete look.sleeve;
    if (id) deckLooks[key({ id })] = look;
  }
  return { tableLook: looks.get("") ?? null, deckLooks, sleeveDesigns };
}

export async function saveGuestTableLook(look: SavedLook, deckId?: number) {
  try {
    const id = deckId === undefined ? undefined : await guestDeckId(deckId);
    if (!await saveGuestLook(look, id)) throw missing();
    tellGuestTabs("preferences", deckId);
  } catch (error) {
    throw localError(error, "This browser couldn’t save the table settings. Check site storage and try again.");
  }
}

/** The saved deck a playtest deals from, once this tab's edits are in it. */
export function savedGuestDeck(id: number) {
  return serial(id, async () => {
    if (pending.has(id)) throw new ApiError(409, "Resolve this deck’s unsaved change first.");
    return find(id);
  });
}
/** Counts a local deck's list changes: like an account deck's revision it
 * grows with each, but a rename, tag or thesis leaves it alone. */
export const listRevision = (state: DeckState) => state.log[0]?.id ?? 0;
async function current(id: number) {
  const result = opened && key(opened) === id ? opened : roster.get(id);
  if (!result) throw missing();
  return result;
}
function send<T>(deck: GuestSnapshot, action: GuestAction, signal?: AbortSignal) {
  return request<T>("POST", "/api/guest/deck", { deck: snapshot(deck), action }, signal);
}
/** The deck's main cards as the table shows them. */
export const tableCards = async (deck: GuestDeck) => (await send<{ cards: TableDeck }>(deck, { kind: "table" })).cards;
function blank(name: string, format: string): GuestSnapshot {
  return { name, category: "theorycrafted", format, tags: [], slots: [], brief: { thesis: "", constraints_md: "" }, cards: [] };
}

function display(state: DeckState, deck: GuestDeck) {
  const id = key(deck);
  return { ...state, deck: { ...state.deck, id, name: deck.name, revision: deck.revision, edit_version: deck.revision },
    log: deck.decisions.slice(0, 40).map((d, i) => ({
      ...d, id: deck.decisions.length - i, deck_id: id, deck_name: deck.name, read_only: true, decision_reason: "",
      proposal_id: null, document_edit_id: null, author: "owner", author_via: "ui" as const, author_user_id: 0,
      author_label: "ui", undo_of: null, undone_by: null, reviewed_at: null, hidden: 0, shortlisted: 0, reformatted: 0,
    })),
  };
}
function contents(reply: Reply, previous?: GuestDeck): GuestDeckContents {
  const revision = (previous?.revision ?? 0) + 1;
  return { ...reply.snapshot, info: { ...reply.summary, created_at: previous?.info.created_at ?? reply.summary.created_at },
    decisions: [...reply.state.log.map(entry => ({ ...entry, revision })), ...previous?.decisions ?? []],
  };
}
async function create(reply: Reply) {
  const deck = await createGuestDeck(contents(reply)).catch(() => {
    throw new ApiError(0, "This browser couldn’t save the deck. Check site storage and try again.");
  });
  roster.set(key(deck), deck);
  changed();
  return { state: display(reply.state, deck) };
}

async function commit(edit: GuestDeck, state: DeckState) {
  const id = key(edit);
  const saved = await saveGuestDeck(edit).catch(() => null);
  if (!saved || saved === "conflict") {
    pending.set(id, { reason: saved ? "conflict" : "storage", edit, state });
    changed();
    throw new ApiError(0, "Your edit is still in this tab. Use the save options in the deck header.");
  }
  if (opened && key(opened) === id) opened = saved;
  roster.set(id, saved);
  pending.delete(id);
  changed();
  tellGuestTabs("deck", id);
  return { state: display(state, saved) };
}
function edit(id: number, action: GuestAction, expectedRevision?: number) {
  return serial(id, async () => {
    if (pending.has(id)) throw new ApiError(0, "Resolve the unsaved change first.");
    const deck = await current(id);
    if (expectedRevision !== undefined && deck.revision !== expectedRevision)
      throw new ApiError(409, "This changed since you opened it. Reload and try again.");
    const reply = await send<Reply>(deck, action);
    return commit({ ...deck, ...contents(reply, deck) }, reply.state);
  });
}
export function resolveSave(id: number, choice: "retry" | "copy" | "discard") {
  return serial(id, async () => {
    const draft = pending.get(id);
    if (!draft) throw missing();
    if (choice === "retry") return commit(draft.edit, draft.state);
    let result;
    if (choice === "copy") {
      const copy = await createGuestDeck({ ...draft.edit, name: draft.edit.name.slice(0, 193) + " (copy)" });
      roster.set(key(copy), copy);
      result = { state: display(draft.state, copy) };
    } else {
      const newer = await readGuestDeck(draft.edit.id);
      if (newer) result = { reload: true } as const;
    }
    pending.delete(id);
    changed();
    return result;
  });
}

const allocation = ({ id, set, number, quantity, finish }: NonNullable<GuestSnapshot["cards"][number]["printings"]>[number]) => ({ id, set, number, quantity, finish });

export async function copyPublicDeck(shared: PublicDeckState, name: string) {
  const deck = blank(name, shared.deck.format);
  deck.brief = shared.brief;
  deck.slots = shared.slots.map((slot, index) => ({ ...slot, id: index + 1 }));
  const localSlot = (id: number) => shared.slots.findIndex(slot => slot.id === id) + 1;
  deck.cards = shared.cards.map(c => ({
    oracle_id: c.oracle_id, quantity: c.quantity, side: c.side, role: c.role,
    printings: c.printings?.map(allocation), side_printings: c.side_printings?.map(allocation), maybe: c.maybe ? 1 : 0, tag_ids: [], maybe_note: "",
    slot_id: c.slot_id == null ? null : localSlot(c.slot_id), secondary_slot_ids: c.secondary_slot_ids.map(localSlot),
  }));
  return create(await send<Reply>(deck, { kind: "read" }));
}

export async function importGuest(id: number | null, name: string, format: string, category: GuestSnapshot["category"], text: string, revision: number, note?: string, choices?: ImportChoices) {
  return serial(id ?? 0, async (): Promise<Imported> => {
    if (id && pending.has(id)) throw new ApiError(0, "Resolve the unsaved change first.");
    const previous = id ? await find(id) : undefined;
    if (previous && previous.revision !== revision) throw new ApiError(409, "This deck changed. Read the list again.");
    const reply = await send<Reply & Imported>(previous ?? { ...blank(name, format), category }, { kind: "import", text, note, choices });
    const result = previous ? await commit({ ...previous, ...contents(reply, previous) }, reply.state) : await create(reply);
    return { ...result, import: reply.import };
  });
}

type Methods = "changeSleeves" | "listDecks" | "createDeck" | "getDeck" | "renameDeck" | "setDeckCategory" | "setDeckFormat" | "deleteDeck" | "saveDeckLayout"
  | "addCard" | "updateCard" | "removeCard" | "cardHistory" | "updateBrief" | "createSlot" | "updateSlot" | "deleteSlot"
  | "createTag" | "renameTag" | "deleteTag" | "exportDeck" | "previewImport" | "importList" | "search";
export function guestMethods(account: AccountApi): Pick<AccountApi, Methods> {
  return {
    async listDecks() {
      const decks = await listGuestDecks();
      roster = new Map(decks.map(deck => [key(deck), deck]));
      return decks.map((d): DeckSummary => ({
        ...d.info, side_count: d.cards.reduce((n, card) => n + card.side, 0), id: key(d), name: d.name, category: d.category, format: d.format, revision: d.revision, edit_version: d.revision,
        parent_id: null, parent_name: null, visibility: "private", slug: null, pending_items: 0, pending_document_edits: 0,
      })).sort((a, b) => b.edited_at.localeCompare(a.edited_at));
    },
    async changeSleeves(item) {
      try {
        const error = await changeGuestSleeves(item);
        if (error) throw new ApiError(409, error);
        tellGuestTabs("preferences");
        return { ok: true };
      } catch (error) {
        throw localError(error, "This browser couldn’t save your designs. Check site storage and try again.");
      }
    },
    async saveDeckLayout(layout) {
      const saved = await guestLayout(layout);
      if (!saved) throw new ApiError(409, "The folders changed in another tab. Try again.");
      return saved;
    },
    async createDeck(name, format, category = "theorycrafted", commander) {
      return create(await send<Reply>({ ...blank(name, format), category }, commander
        ? { kind: "add", oid: commander, patch: { role: "commander" } } : { kind: "read" }));
    },
    getDeck: (id, signal) => serial(id, async () => {
      const draft = pending.get(id);
      if (draft) return { state: display(draft.state, draft.edit) };
      const deck = await find(id);
      const reply = await send<Reply>(deck, { kind: "read" }, signal);
      opened = deck;
      return { state: display(reply.state, deck) };
    }),
    renameDeck: (id, name) => edit(id, { kind: "rename", name }),
    setDeckCategory: (id, category) => edit(id, { kind: "category", category }),
    setDeckFormat: (id, format) => edit(id, { kind: "format", format }),
    async deleteDeck(id) {
      if (pending.has(id) || writes.has(id) || !await deleteGuestDeck(await current(id))) throw new ApiError(409, "Reopen this deck before deleting it.");
      roster.delete(id);
      changed();
      tellGuestTabs("deck", id);
      tellGuestTabs("playtest", id);
      return { ok: true };
    },
    addCard: (id, oid, opts = {}) => edit(id, { kind: "add", oid, patch: {
      slot_id: opts.slotId, secondary_slot_ids: opts.secondarySlotIds, role: opts.role, maybe: opts.maybe, side: opts.side,
    } }),
    updateCard: (id, oid, { expected_revision, ...patch }) => edit(id, { kind: "patch", oid, patch }, expected_revision),
    removeCard: (id, oid, expectedRevision) => edit(id, { kind: "remove", oid }, expectedRevision),
    async cardHistory(id, oid) {
      const deck = await current(id);
      return { decisions: displayLog(deck, oid), memories: [], ownership: [] };
    },
    updateBrief: (id, field, value, original) => edit(id, { kind: "brief", patch: { [field]: value }, expected: { [field]: original } }),
    createTag: (id, name) => edit(id, { kind: "tag", name }),
    renameTag: (id, key, name) => edit(id, { kind: "tag", key, name }),
    deleteTag: (id, key) => edit(id, { kind: "deleteTag", key }),
    createSlot: (id, name, target_min, target_max) => edit(id, { kind: "slot", patch: { name, target_min, target_max } }),
    updateSlot: (id, key, patch) => edit(id, { kind: "slot", key, patch }),
    deleteSlot: (id, key) => edit(id, { kind: "deleteSlot", key }),
    exportDeck: async (id, options = {}) => send(pending.get(id)?.edit ?? await current(id), { kind: "export", options }),
    async previewImport(id, format, text, choices, signal) {
      const deck = id ? await find(id) : undefined;
      const diff = await send<ImportDiff>(deck ?? blank("Import", format), { kind: "preview", text, choices }, signal);
      return { ...diff, revision: deck?.revision ?? 0 };
    },
    importList: (id, text, revision, note, choices) => importGuest(id, "", "", "theorycrafted", text, revision, note, choices),
    search: async (query, options = {}, signal) => {
      const { deckId, filterIdentity: filter = true, tokens = false, sort = "match", limit = 30 } = options;
      return deckId === undefined ? account.search(query, options, signal)
        : send(await current(deckId), { kind: "search", query, filter, tokens, sort, limit }, signal);
    },
  };
}

function displayLog(deck: GuestDeck, oid: string) {
  return deck.decisions.flatMap((d, i) => d.cards.filter(c => c.oracle_id === oid).map(c => ({
    log_id: deck.decisions.length - i, kind: d.kind, action: c.action, revision: d.revision, reason: "", decision_reason: "",
    author: "owner", author_user_id: 0, author_via: "ui" as const, author_label: "ui", undone: false, ts: d.ts, from_deck: null,
  }))).slice(0, 20);
}
