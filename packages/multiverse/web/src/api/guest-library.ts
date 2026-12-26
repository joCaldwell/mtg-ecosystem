import type { GuestSnapshot } from "@mtg-ecosystem/deck-builder/contracts";
import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import type { AccountApi, SleeveDesign, DeckLayout, DeckState, DeckSummary } from "./client.ts";

type Decision = Pick<DeckState["log"][number], "kind" | "summary" | "ts" | "revision" | "cards">;
export interface GuestDeckContents extends GuestSnapshot {
  info: Pick<DeckSummary, "created_at" | "edited_at" | "commanders" | "commander_art" | "card_count" | "color_identity">;
  decisions: Decision[];
}

export interface GuestDeck extends GuestDeckContents {
  id: string;
  revision: number;
}

const STORE = "decks", PLAYTESTS = "playtests";

// Keep the projection explicit even when handed a full composite or library row.
export function snapshot({ name, cards, category, format = DEFAULT_FORMAT.id, brief, tags, slots }: GuestSnapshot): GuestSnapshot {
  if (typeof name !== "string" || !name.trim() || !Array.isArray(cards)) throw new TypeError("Invalid guest deck");
  return {
    name, category, format, brief: { thesis: brief.thesis, constraints_md: brief.constraints_md },
    tags: tags.map(({ id, name }) => ({ id, name })),
    slots: slots.map(({ id, name, target_min, target_max }) => ({ id, name, target_min, target_max })),
    cards: cards.map(({ oracle_id, role, quantity, side = 0, maybe, maybe_note, slot_id, secondary_slot_ids, tag_ids, printings, side_printings }) => {
      if (typeof oracle_id !== "string" || !oracle_id || !["card", "commander", "companion"].includes(role)
        || !Number.isSafeInteger(quantity) || !Number.isSafeInteger(side) || quantity < 0 || side < 0 || quantity + side < 1 || (maybe !== 0 && maybe !== 1) || typeof maybe_note !== "string") {
        throw new TypeError("Invalid guest deck entry");
      }
      return { oracle_id, role, quantity, side, maybe, maybe_note, slot_id, secondary_slot_ids, tag_ids, printings, side_printings };
    }),
  };
}

function stored(value: GuestDeck): GuestDeck {
  const { id, revision } = value;
  if (typeof id !== "string" || !id || !Number.isSafeInteger(revision) || revision < 1) throw new TypeError("Invalid guest revision");
  const { created_at, edited_at, commanders, commander_art, card_count, color_identity } = value.info;
  return { id, revision, ...snapshot(value),
    info: { created_at, edited_at, commanders, card_count, color_identity,
      commander_art: commander_art.map(({ oracle_id, name, artist, image_art_crop }) => ({ oracle_id, name, artist, image_art_crop })) },
    decisions: value.decisions.map(({ kind, summary, ts, revision, cards }) => ({
      kind, summary, ts, revision, cards: cards.map(({ oracle_id, card_name, action, quantity, side = 0, to_maybe }) =>
        ({ oracle_id, card_name, action, quantity, side, to_maybe, reason: "", item_id: null, group_id: null })),
    })),
  };
}

// One connection per operation. Only a completed transaction confirms a save.
// https://w3c.github.io/IndexedDB/#transaction-scheduling
function transact<T>(mode: IDBTransactionMode, run: (store: IDBObjectStore, tx: IDBTransaction) => () => T, tables = [STORE]): Promise<T> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open("multiverse-guest-library", 3);
    let blocked = false;
    open.onblocked = () => {
      blocked = true;
      reject(new DOMException("Guest storage blocked", "InvalidStateError"));
    };
    open.onerror = () => reject(open.error);
    open.onupgradeneeded = () => {
      const have = open.result.objectStoreNames;
      if (!have.contains(STORE)) open.result.createObjectStore(STORE, { keyPath: "id" });
      for (const name of ["layout", PLAYTESTS]) if (!have.contains(name)) open.result.createObjectStore(name);
    };
    open.onsuccess = () => {
      const db = open.result;
      try {
        if (blocked) return;
        const tx = db.transaction(tables, mode, { durability: "strict" });
        tx.onabort = () => reject(tx.error);
        const result = run(tx.objectStore(tables[0]!), tx);
        tx.oncomplete = () => {
          try { resolve(result()); } catch (error) { reject(error); }
        };
      } catch (error) {
        reject(error);
      } finally {
        // Existing transactions finish before close takes effect.
        db.close();
      }
    };
  });
}

export function readGuestDeck(id: string): Promise<GuestDeck | undefined> {
  return transact("readonly", store => {
    const read = store.get(id);
    return () => read.result === undefined ? undefined : stored(read.result);
  });
}

export function listGuestDecks(): Promise<GuestDeck[]> {
  return transact("readonly", store => {
    const read = store.getAll();
    return () => read.result.map(stored);
  });
}

export async function createGuestDeck(contents: GuestDeckContents): Promise<GuestDeck> {
  const deck = stored({ ...contents, id: crypto.randomUUID(), revision: 1 });
  return transact("readwrite", store => {
    store.add(deck);
    return () => deck;
  });
}

/** Compare and write in one transaction. A stale tab must reload before retrying,
 * even if the local copy has since been moved to an account and deleted. */
export async function saveGuestDeck(edit: GuestDeck): Promise<GuestDeck | "conflict"> {
  const next = stored(edit);
  if (next.revision === Number.MAX_SAFE_INTEGER) throw new RangeError("Guest revision exhausted");
  return transact("readwrite", store => {
    const read = store.get(next.id);
    let result: GuestDeck | "conflict" = "conflict";
    read.onsuccess = () => {
      if (read.result?.revision !== next.revision) return;
      next.revision++;
      store.put(next);
      result = next;
    };
    return () => result;
  });
}

export type SavedLook = NonNullable<Awaited<ReturnType<AccountApi["getPreferences"]>>["table_look"]>;

// Layout keys are independent of the transferable deck, its revision and any deal.
const lookKey = (id = "") => ["table", id];

export function guestLooks() {
  return transact("readonly", store => {
    const library = store.get("sleeves");
    const looks = new Map<string, SavedLook>();
    const read = store.openCursor();
    read.onsuccess = () => {
      const row = read.result;
      if (!row) return;
      if (Array.isArray(row.key) && row.key[0] === "table") looks.set(String(row.key[1]), row.value);
      row.continue();
    };
    return () => ({ looks, sleeveDesigns: (library.result ?? []) as SleeveDesign[] });
  }, ["layout"]);
}

// Serialize assignment and removal in the same layout store. A stale tab
// cannot replace an original, remove an assigned sleeve or revive a reference.
export function changeGuestSleeves(item: SleeveDesign | { remove: string }) {
  return transact("readwrite", store => {
    const read = store.get("sleeves");
    let error: string | undefined;
    read.onsuccess = () => {
      const library: SleeveDesign[] = read.result ?? [];
      if ("remove" in item) {
        const looks = store.getAll(IDBKeyRange.bound(["table"], ["table", []]));
        looks.onsuccess = () => {
          if (looks.result.some(look => look.sleeve?.design_id === item.remove))
            error = "Choose another sleeve wherever this design is in use first.";
          else store.put(library.filter(d => d.id !== item.remove), "sleeves");
        };
      } else if (library.some(d => d.id === item.id)) error = "Save a new copy of this design.";
      else if (library.length >= 100) error = "Remove an unused design before saving another.";
      else store.put([item, ...library], "sleeves");
    };
    return () => error;
  }, ["layout"]);
}

export function saveGuestLook(look: SavedLook, id?: string) {
  return transact("readwrite", (store, tx) => {
    const sleeve = look.sleeve;
    if (typeof sleeve === "object" && "design_id" in sleeve) {
      const library = store.get("sleeves");
      library.onsuccess = () => {
        if (!library.result?.some((d: SleeveDesign) => d.id === sleeve.design_id)) tx.abort();
      };
    }
    if (!id) {
      store.put(look, lookKey());
      return () => true;
    }
    // An autosave from another tab must not recreate a deleted deck's look.
    const deck = tx.objectStore(STORE).getKey(id);
    deck.onsuccess = () => {
      if (deck.result === undefined) return;
      if (Object.keys(look).length) store.put(look, lookKey(id));
      else store.delete(lookKey(id));
    };
    return () => deck.result !== undefined;
  }, ["layout", STORE]);
}

/** Deletes the deck, its look and its playtest together. */
export function deleteGuestDeck(deck: GuestDeck) {
  return transact("readwrite", (store, tx) => {
    const read = store.get(deck.id);
    let deleted = false;
    read.onsuccess = () => {
      if (read.result?.revision !== deck.revision) return;
      store.delete(deck.id);
      tx.objectStore(PLAYTESTS).delete(deck.id);
      tx.objectStore("layout").delete(lookKey(deck.id));
      deleted = true;
    };
    return () => deleted;
  }, [STORE, PLAYTESTS, "layout"]);
}

/** A deck's saved table as JSON, and any it replaced that no longer read. */
export interface GuestPlaytest { payload: string; unreadable?: string[] }

/** Reads a deck's playtest and saves what `step` makes of it in one
 * transaction, so no other tab's write falls between and a deck deleted
 * meanwhile keeps none (undefined). A `step` that throws saves nothing.
 * `opponents` is the count last chosen, on any deck. */
export function guestPlaytest<T>(mode: IDBTransactionMode, id: string,
  step: (saved: GuestPlaytest | undefined, opponents: unknown) => { result: T; save?: GuestPlaytest; opponents?: number }): Promise<T | undefined> {
  return transact(mode, (store, tx) => {
    const playtests = tx.objectStore(PLAYTESTS);
    const deck = store.getKey(id), saved = playtests.get(id), opponents = playtests.get("opponents");
    let done: () => T | undefined = () => undefined;
    opponents.onsuccess = () => {
      if (deck.result === undefined) return;
      try {
        const { result, save, opponents: count } = step(saved.result, opponents.result);
        if (save) playtests.put(save, id);
        if (count !== undefined) playtests.put(count, "opponents");
        done = () => result;
      } catch (error) {
        done = () => { throw error; };
      }
    };
    return () => done();
  }, [STORE, PLAYTESTS]);
}

export function guestLayout(next?: DeckLayout) {
  return transact(next ? "readwrite" : "readonly", store => {
    const read = store.get("folders");
    let result: DeckLayout | undefined;
    read.onsuccess = () => {
      if (!next) result = read.result;
      else if ((read.result?.revision ?? 0) === next.revision) {
        result = { ...next, revision: next.revision + 1 };
        store.put(result, "folders");
      }
    };
    return () => result;
  }, ["layout"]);
}
