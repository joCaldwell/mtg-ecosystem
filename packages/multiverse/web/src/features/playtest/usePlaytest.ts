import { useEffect, useMemo, useSyncExternalStore } from "react";
import { expandView, predict } from "@mtg-ecosystem/deck-builder/playtest";
import { useLive } from "../../api/live.tsx";
import { api } from "../../api/client.ts";
import { PlaytestSync, type SyncIO } from "./playtestSync.ts";

function browserIO(deckId: number): SyncIO {
  return {
    get: (held) => api.getPlaytest(deckId, held),
    saveUi: (sessionId, version, patch) => api.playtestUi(deckId, sessionId, version, patch),
    act: (sessionId, version, action) => api.playtestAction(deckId, sessionId, version, action),
    start: (mode, prior, replace) => api.startPlaytest(deckId, mode, prior, replace),
    observe: (draft) => api.playtestObservation(deckId, draft),
    predict,
    expand: expandView,
    scratch: {
      read: (key) => localStorage.getItem(key),
      write: (key, value) => localStorage.setItem(key, value),
      remove: (key) => localStorage.removeItem(key),
    },
    uuid: () => crypto.randomUUID(),
    later: (run, ms) => setTimeout(run, ms),
    cancel: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
  };
}

/** The deck's playtest table and its saved UI, kept in sync with the server
 * and the change stream (see `PlaytestSync`). */
export function usePlaytest(deckId: number) {
  const live = useLive({ resources: ["playtest"], deckId });
  const sync = useMemo(() => new PlaytestSync(deckId, browserIO(deckId)), [deckId]);
  const state = useSyncExternalStore(sync.subscribe, () => sync.state);
  useEffect(() => {
    sync.mount();
    return () => sync.unmount();
  }, [sync]);
  useEffect(() => { if (live) void sync.reload(); }, [live, sync]);
  return {
    ...state,
    act: sync.act,
    editUi: sync.editUi,
    start: sync.start,
    reload: () => sync.reload(),
    saveObservation: sync.saveObservation,
    retrySave: sync.retrySave,
  };
}
export type PlaytestController = ReturnType<typeof usePlaytest>;
