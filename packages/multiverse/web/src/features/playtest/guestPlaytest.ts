// A signed-out visitor's playtest: the server's own rules for a saved table
// (`playtest/session.ts`), over this browser's storage. Only a deal and a
// token ask the server, for card facts; a move never does.
import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import {
  actionInput, changeSession, checkVersion, newSession, patchSessionUi, readSession, rememberedOpponents, replacedSession, startInput, view,
  type DealtDeck, type Expected,
} from "@mtg-ecosystem/deck-builder/playtest/session";
import { api, type PlaytestView } from "../../api/client.ts";
import { guestDeckId, savedGuestDeck, tableCards, tellGuestTabs } from "../../api/guest-client.ts";
import { guestPlaytest, type GuestPlaytest } from "../../api/guest-library.ts";
import { ApiError, localError } from "../../api/transport.ts";
import type { SyncIO } from "./playtestSync.ts";

type Session = PlaytestView["session"];
const MISSING = "This deck isn’t in this browser.";
const UNSAVED = "This browser couldn’t save the table. Check site storage and try again.";
const UNREAD = "This browser couldn’t open the table. Check site storage and try again.";

async function dealt(id: number): Promise<DealtDeck> {
  const deck = await savedGuestDeck(id);
  return { id, name: deck.name, revision: deck.decisions.length, life: formatOf(deck.format).life, cards: await tableCards(deck) };
}

export function guestIO(deckId: number): Pick<SyncIO, "get" | "saveUi" | "act" | "start" | "observe" | "scratch"> {
  // The deck's whole ID, found once: a deleted deck then stays missing.
  let found: Promise<string> | undefined;
  const uuid = () => found ??= guestDeckId(deckId).catch((error) => { found = undefined; throw error; });
  /** Saves the table `change` leaves; one it leaves alone (false) stays. */
  async function write(change: (saved: GuestPlaytest | undefined, opponents: number) => { session: Session; changed?: boolean; unreadable?: string[]; count?: number }) {
    try {
      const done = await guestPlaytest("readwrite", await uuid(), (saved, opponents) => {
        const { session, changed = true, unreadable = saved?.unreadable, count } = change(saved, rememberedOpponents(opponents));
        if (changed) session.updated_at = new Date().toISOString();
        return { result: { playtest: view(session), changed }, save: changed ? { payload: JSON.stringify(session), unreadable } : undefined, opponents: count };
      });
      if (!done) throw new ApiError(404, MISSING);
      if (done.changed) tellGuestTabs("playtest", deckId);
      return { playtest: done.playtest };
    } catch (error) {
      throw localError(error, UNSAVED);
    }
  }
  function current(saved: GuestPlaytest | undefined, expected: Expected) {
    if (!saved) throw new ApiError(404, "This table is no longer in this browser.");
    const session = readSession(saved.payload, deckId);
    checkVersion(session, expected);
    return session;
  }
  return {
    async get(held) {
      try {
        const read = await guestPlaytest("readonly", await uuid(), (saved) => ({ result: { session: saved ? readSession(saved.payload, deckId) : null } }));
        if (!read) throw new ApiError(404, MISSING);
        const { session } = read;
        return held && session?.id === held.id && session.version === held.version ? { playtest_held: held }
          : { playtest: session && view(session) };
      } catch (error) {
        throw localError(error, UNREAD);
      }
    },
    async start(mode, prior, replace) {
      const input = startInput({ mode, replace, session_id: prior?.session.id, expected_version: prior?.session.version });
      const deck = await dealt(deckId).catch((error) => { throw localError(error, UNREAD); });
      return write((saved, opponents) => {
        const previous = replacedSession(saved?.payload, deckId, input);
        // A table that no longer reads is kept before anything replaces it.
        return previous === "unreadable"
          ? { session: newSession(deck, mode, opponents, null), unreadable: [...saved!.unreadable ?? [], saved!.payload] }
          : { session: newSession(deck, mode, opponents, previous) };
      });
    },
    async act(session_id, expected_version, input) {
      try {
        const action = actionInput(input);
        const from = action.type === "new-game" ? deckId : action.type === "seat-deck" ? action.deck_id : null;
        const [deck, token] = await Promise.all([
          from === null ? undefined : dealt(from),
          action.type === "token" && action.oracle_id ? api.tableCard(action.oracle_id).then(({ card }) => card) : undefined,
        ]);
        return await write((saved, opponents) => {
          const session = current(saved, { session_id, expected_version });
          return { session, changed: changeSession(session, action, { deck, token, opponents }),
            count: action.type === "opponents" ? action.count : undefined };
        });
      } catch (error) {
        throw localError(error, UNSAVED);
      }
    },
    saveUi: (session_id, expected_version, patch) => write((saved) => {
      const session = current(saved, { session_id, expected_version });
      patchSessionUi(session, patch, session.deck_revision);
      return { session };
    }),
    // Observations are the account's memories; the table offers guests none.
    observe: () => Promise.reject(new ApiError(403, "Sign in to save observations.")),
    scratch: { read: () => null, write: () => {}, remove: () => {} },
  };
}
