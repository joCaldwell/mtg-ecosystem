import { createContext, useContext, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { TableVoidEngine, VOID_LAYERS } from './table-void.ts';
import styles from './TableVoid.module.css';

const VoidSlot = createContext<TableVoidEngine | null>(null);

/** The decision bar's slot (PlayTable's prompt), with the event horizon
 * behind whichever bar shows in it (`useTableVoid`). The void outlives a
 * bar, so it closes after one goes, and stays open when one replaces
 * another. It never takes the pointer. */
export function TableVoid({ children }: { children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null);
  const [engine, setEngine] = useState<TableVoidEngine | null>(null);
  useLayoutEffect(() => {
    if (typeof ResizeObserver === 'undefined' || typeof IntersectionObserver === 'undefined') return;
    const made = new TableVoidEngine(root.current!);
    setEngine(made);
    return () => made.dispose();
  }, []);
  return <VoidSlot.Provider value={engine}>
    <div ref={root} className={`${styles.void} ${styles.void}`} aria-hidden="true">
      {VOID_LAYERS.map((layer) => <canvas key={layer} className={styles[layer]} />)}
    </div>
    {children}
  </VoidSlot.Provider>;
}

/** Puts the slot's void behind this bar while it shows; true when it does,
 * and the bar then drops its own plate. */
export function useTableVoid(bar: RefObject<HTMLElement | null>, { enabled = true, steady = false }: { enabled?: boolean; steady?: boolean } = {}) {
  const engine = useContext(VoidSlot);
  useLayoutEffect(() => {
    const element = bar.current;
    if (!engine || !enabled || !element) return;
    return engine.attach(element, steady);
  }, [engine, enabled, bar, steady]);
  return !!engine && enabled;
}
