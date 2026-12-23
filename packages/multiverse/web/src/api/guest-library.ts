import type { DeckState } from "./client.ts";

// Only the editable snapshot belongs in guest storage. Treat it as untrusted
// input on the server, where membership, checks and prices are resolved.
export interface GuestDeckContents {
  name: string;
  cards: Pick<DeckState["cards"][number], "oracle_id" | "role" | "quantity" | "maybe" | "maybe_note">[];
}

export interface GuestDeck extends GuestDeckContents {
  id: string;
  revision: number;
}

const STORE = "decks";

function snapshot({ name, cards }: GuestDeckContents): GuestDeckContents {
  if (typeof name !== "string" || !name.trim() || !Array.isArray(cards)) throw new TypeError("Invalid guest deck");
  return {
    name,
    cards: cards.map(({ oracle_id, role, quantity, maybe, maybe_note }) => {
      if (typeof oracle_id !== "string" || !oracle_id || !["card", "commander", "companion"].includes(role)
        || !Number.isSafeInteger(quantity) || quantity < 1 || (maybe !== 0 && maybe !== 1) || typeof maybe_note !== "string") {
        throw new TypeError("Invalid guest deck entry");
      }
      return { oracle_id, role, quantity, maybe, maybe_note };
    }),
  };
}

function stored(value: GuestDeck): GuestDeck {
  const { id, revision } = value;
  if (typeof id !== "string" || !id || !Number.isSafeInteger(revision) || revision < 1) throw new TypeError("Invalid guest revision");
  return { id, revision, ...snapshot(value) };
}

// One connection per operation. Only a completed transaction confirms a save.
// https://w3c.github.io/IndexedDB/#transaction-scheduling
function transact<T>(mode: IDBTransactionMode, run: (store: IDBObjectStore) => () => T): Promise<T> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open("multiverse-guest-library");
    let blocked = false;
    open.onblocked = () => {
      blocked = true;
      reject(new DOMException("Guest storage blocked", "InvalidStateError"));
    };
    open.onerror = () => reject(open.error);
    open.onupgradeneeded = () => open.result.createObjectStore(STORE, { keyPath: "id" });
    open.onsuccess = () => {
      const db = open.result;
      try {
        if (blocked) return;
        const tx = db.transaction(STORE, mode, { durability: "strict" });
        tx.onabort = () => reject(tx.error);
        const result = run(tx.objectStore(STORE));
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
  const deck = { id: crypto.randomUUID(), revision: 1, ...snapshot(contents) };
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
