import { useEffect, useRef } from "react";
import { api } from "../api/client.ts";
import { useFocus } from "./Focus.tsx";
const HEARTBEAT_MS = 60_000;
// While the reported context is already this deck and selection, clicks and
// keys only renew it: one report per few seconds is plenty. Otherwise (another
// tab took it, or it went stale) the first click claims it back at once.
const INTERACTION_MS = 5_000;

export function useReportFocus(deckId: number, _deckName: string | null, selected: string[]): void {
  const current = useRef({ deckId, selected });
  current.current = { deckId, selected };
  const { focus } = useFocus();
  const held = useRef(false);
  held.current = focus?.deckId === deckId && focus.selectedCount === selected.length && !focus.stale;
  const reportCurrent = useRef<(claim: boolean) => void>(() => {});
  const selection = selected.join(",");
  useEffect(() => {
    if (deckId < 0) return;
    // A new mount (including StrictMode and bfcache restore) gets a fresh token.
    let tab = { id: crypto.randomUUID(), sequence: 0 };
    let timer: ReturnType<typeof setTimeout> | undefined;
    let claiming = false;
    let sentAt = -Infinity;
    const send = (claim: boolean) => {
      if (document.visibilityState !== "visible") return;
      sentAt = performance.now();
      void api.setFocus(current.current.deckId, current.current.selected,
        { tab_id: tab.id, sequence: ++tab.sequence, claim }).catch(() => {});
    };
    // Pointer/focus/selection bursts share one report and retain its claim.
    const schedule = (claim: boolean) => {
      claiming ||= claim;
      timer ??= setTimeout(() => { timer = undefined; const take = claiming; claiming = false; send(take); }, 75);
    };
    reportCurrent.current = schedule;
    const interact = () => schedule(true);
    const press = () => { if (!held.current || performance.now() - sentAt >= INTERACTION_MS) schedule(true); };
    const visible = () => schedule(false);
    const clear = () => {
      if (timer !== undefined) { clearTimeout(timer); timer = undefined; claiming = false; }
      api.clearFocusOnExit({ tab_id: tab.id, sequence: ++tab.sequence });
    };
    const restore = (event: PageTransitionEvent) => {
      if (event.persisted) { tab = { id: crypto.randomUUID(), sequence: 0 }; schedule(false); }
    };
    // Mount and visibility alone may renew this tab or claim an empty lease.
    schedule(false);
    window.addEventListener("focus", interact);
    window.addEventListener("pointerdown", press);
    window.addEventListener("keydown", press);
    document.addEventListener("visibilitychange", visible);
    window.addEventListener("pagehide", clear);
    window.addEventListener("pageshow", restore);
    const heartbeat = window.setInterval(visible, HEARTBEAT_MS);
    return () => {
      reportCurrent.current = () => {};
      if (timer !== undefined) clearTimeout(timer);
      window.clearInterval(heartbeat);
      window.removeEventListener("focus", interact);
      window.removeEventListener("pointerdown", press);
      window.removeEventListener("keydown", press);
      document.removeEventListener("visibilitychange", visible);
      window.removeEventListener("pagehide", clear);
      window.removeEventListener("pageshow", restore);
      void api.setFocus(null, [], { tab_id: tab.id, sequence: ++tab.sequence }).catch(() => {});
    };
  }, []);
  useEffect(() => { reportCurrent.current(false); }, [deckId, selection]);
}
