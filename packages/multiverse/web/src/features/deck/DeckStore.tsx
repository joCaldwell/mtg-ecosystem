import { closeGuestDeck, pendingSave } from "../../api/guest-client.ts";
import { DeckListProvider } from "./DeckListStore.tsx";
export { DeckListProvider, useDeckList } from "./DeckListStore.tsx";
// One store per open deck. Server state is authoritative — every mutation
// returns the fresh composite under `state` (the server's envelope rule) —
// so the client never merges: apply() overwrites. Components call
// `run(() => api.x(...))` and the response lands here; no setState or mutate
// callbacks are threaded through props.

import { createContext, useCallback, useContext, useEffect, useReducer, useRef, useState, type ReactNode } from "react";
import { api, ApiError, errorWords, type DeckState, type Envelope } from "../../api/client.ts";
import { acceptsDeckState } from "./stateOrdering.ts";
import { useLive } from "../../api/live.tsx";
import { useToast } from "../../ui/index.ts";

interface DeckData {
  state: DeckState | null;
  /** The deck does not exist (deleted, or a stale link). */
  missing: boolean;
  loadError: { status: number; message: string } | null;
}

type Action =
  | { t: "apply"; payload: Envelope }
  | { t: "loadError"; status: number; message: string };

function reducer(data: DeckData, action: Action): DeckData {
  switch (action.t) {
    case "apply":
      if (!action.payload.state || !acceptsDeckState(data.state?.deck.id ?? action.payload.state.deck.id, data.state, action.payload.state)) return data;
      return { ...data, state: action.payload.state, missing: false, loadError: null };
    case "loadError":
      return { ...data, state: action.status === 403 || action.status === 404 ? null : data.state,
        missing: action.status === 404, loadError: { status: action.status, message: action.message } };
  }
}

export interface DeckStore extends DeckData {
  deckId: number;
  apply: (payload: Envelope) => void;
  /** Run an API call: applies the response, and on failure shows an error
   *  toast with Try again and resolves null instead of throwing. */
  /** Lands a command's result; a failure is an error toast with Try again, or
   * `stopped`'s words (no retry) for one step of a batch. */
  run: <T extends Envelope>(fn: () => Promise<T>, stopped?: (words: string) => string) => Promise<T | null>;
  retry: () => void;
}

const DeckContext = /* @__PURE__ */ createContext<DeckStore | null>(null);

export function DeckProvider({ deckId, children }: { deckId: number; children: ReactNode }) {
  // Keep a new deck's first render separate even when a consumer forgets key.
  return <DeckSession key={deckId} deckId={deckId}>{children}</DeckSession>;
}

function DeckSession({ deckId, children }: { deckId: number; children: ReactNode }) {
  const [data, dispatch] = useReducer(reducer, { state: null, missing: false, loadError: null });
  const { toast } = useToast();
  const lifetime = useRef(0);
  const writes = useRef(0);
  const inFlight = useRef(0);
  useEffect(() => {
    lifetime.current += 1;
    return () => { lifetime.current += 1; if (deckId < 0) closeGuestDeck(deckId); };
  }, [deckId]);
  // Mutations in this tab already receive and apply the authoritative fresh
  // server composite; only another tab, an agent, or a reconnect refetches.
  const live = useLive({ resources: ["deck"], deckId, ignoreSelf: true });
  const [attempt, setAttempt] = useState(0);
  const retry = useCallback(() => setAttempt(n => n + 1), []);

  // A local command invalidates older reads, even when only proposal/log data
  // changed (those do not all increment the membership/edit versions).
  const apply = useCallback((payload: Envelope, concurrent = false) => {
    if (!payload.state || payload.state.deck.id !== deckId) return;
    writes.current += 1;
    dispatch({ t: "apply", payload });
    // Only reconcile with a follow-up GET when another command overlapped this one.
    if (deckId > 0 && concurrent) retry();
  }, [deckId, retry]);
  const shown = useRef(false);
  shown.current = data.state !== null;
  const run = useCallback(async <T extends Envelope>(fn: () => Promise<T>, stopped?: (words: string) => string): Promise<T | null> => {
    const generation = lifetime.current;
    const overlapped = inFlight.current > 0;
    inFlight.current += 1;
    try {
      const result = await fn();
      inFlight.current = Math.max(0, inFlight.current - 1);
      if (lifetime.current === generation) apply(result, overlapped || inFlight.current > 0);
      return result;
    } catch (e: unknown) {
      inFlight.current = Math.max(0, inFlight.current - 1);
      if (lifetime.current === generation && !pendingSave(deckId))
        toast(stopped ? stopped(errorWords(e)) : `That change didn't save. ${errorWords(e)}`,
          { tone: "error", ...(stopped ? {} : { action: { label: "Try again", onAction: () => void run(fn) } }) });
      return null;
    }
  }, [apply, toast, deckId]);

  // Refetched whenever the server reports a change, so what an agent does in
  // another window shows up here without a reload.
  useEffect(() => {
    let current = true;
    const write = writes.current;
    api
      .getDeck(deckId)
      .then((r) => {
        if (current && write === writes.current && r.state.deck.id === deckId) dispatch({ t: "apply", payload: r });
      })
      .catch((error: unknown) => {
        if (!current || write !== writes.current) return;
        const status = error instanceof ApiError ? error.status : 0;
        dispatch({ t: "loadError", status, message: errorWords(error) });
        // A deck already on screen stays; only the refresh failed.
        if (shown.current && status !== 403 && status !== 404)
          toast(`Couldn't refresh this deck. ${errorWords(error)}`, { tone: "error", action: { label: "Try again", onAction: retry } });
      });
    return () => {
      current = false;
    };
  }, [deckId, live, attempt, retry, toast]);

  return (
    <DeckContext.Provider value={{ ...data, deckId, apply, run, retry }}>
      {data.state ? <DeckListProvider state={data.state}>{children}</DeckListProvider> : children}
    </DeckContext.Provider>
  );
}

// ---------- the list's own context ----------
// The list, its groups and rows read only this, so the same components draw a
// shared deck (contract §18.5) and the phone view (§11) as well as the editor.

export function useDeck(): DeckStore {
  const store = useContext(DeckContext);
  if (!store) throw new Error("useDeck outside DeckProvider");
  return store;
}

/** The loaded deck. For components rendered only once the deck has arrived. */
export function useDeckState(): DeckState {
  const { state } = useDeck();
  if (!state) throw new Error("useDeckState before the deck loaded");
  return state;
}
