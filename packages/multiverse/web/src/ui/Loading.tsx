import { useEffect, useState, useSyncExternalStore } from "react";
import styles from "./Loading.module.css";

// The page's first paint is a splash (#boot in web/index.html). While the app
// starts, every Loading keeps that splash up instead of showing itself; the
// splash fades once nothing is loading, or after BOOT_MAX_MS. Later waits show
// in place, and only if they last longer than SHOW_AFTER_MS.
const BOOT_MAX_MS = 6000;
const SHOW_AFTER_MS = 300;
let booting = typeof document !== "undefined" && document.getElementById("boot") !== null;
let holds = 0;
const listeners = new Set<() => void>();
function finishBoot() {
  if (!booting) return;
  booting = false;
  const splash = document.getElementById("boot");
  if (splash) { splash.dataset.done = ""; setTimeout(() => splash.remove(), 300); }
  for (const listener of listeners) listener();
}
if (booting) setTimeout(finishBoot, BOOT_MAX_MS);
// One Loading can give way to the next in the same commit (the session check to
// a lazy page); wait a frame before deciding nothing is loading.
const settle = () => requestAnimationFrame(() => requestAnimationFrame(() => { if (holds === 0) finishBoot(); }));
const subscribe = (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; };

/** `example` (the style guide's) shows in place and never holds the splash. */
export function Loading({ example = false }: { example?: boolean }) {
  const boot = useSyncExternalStore(subscribe, () => booting && !example, () => false);
  useEffect(() => {
    if (!booting || example) return;
    holds++;
    return () => { holds--; settle(); };
  }, [example]);
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (boot) return;
    const timer = setTimeout(() => setShown(true), SHOW_AFTER_MS);
    return () => clearTimeout(timer);
  }, [boot]);
  if (boot) return null;
  return (
    <div className={styles.loading} role="status">
      {shown && <Fan />}
      <span className={styles.label}>Loading…</span>
    </div>
  );
}

/** The splash geometry lives in index.html. Widen the gap and star at 28px. */
function Fan() {
  return (
    <svg className={`mv-fan ${styles.fan}`} viewBox="0 0 100 78" aria-hidden="true" focusable="false">
      <use className="wing" href="#mv-card" />
      <use className="wing left" href="#mv-card" />
      <g className="front">
        <use href="#mv-face" strokeWidth={9} />
        <use href="#mv-star" transform="translate(50 33.5) scale(1.27)" />
      </g>
    </svg>
  );
}
