import { useEffect, useId, useState, useSyncExternalStore } from "react";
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

/** The brand mark's fan (app/BrandMark.tsx's geometry) opening and closing. */
function Fan() {
  const id = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const card = { x: 7, y: 6, width: 10, height: 14, rx: 1.6 };
  const cutter = { ...card, fill: "black", stroke: "black", strokeWidth: 2.6 };
  return (
    <svg className={styles.fan} viewBox="0.5 5.5 23 16.3" fill="currentColor" aria-hidden="true" focusable="false">
      <defs>
        <mask id={`${id}-0`} maskUnits="userSpaceOnUse"><rect x="-10" y="-10" width="44" height="44" fill="white" /><rect {...cutter} /></mask>
        <mask id={`${id}-1`} maskUnits="userSpaceOnUse"><rect x="-10" y="-10" width="44" height="44" fill="white" /><rect {...cutter} className={styles.right} /></mask>
      </defs>
      <g mask={`url(#${id}-0)`}><rect {...card} className={styles.left} /></g>
      <g mask={`url(#${id}-1)`}><rect {...card} /></g>
      <rect {...card} className={styles.right} />
    </svg>
  );
}
