import { useSyncExternalStore, type ComponentPropsWithoutRef, type ReactNode, type RefObject } from 'react';
import styles from './surface.module.css';

/** Scoped presentation defaults; never changes the host document or account. */
export function GameSurface({ className, ...props }: ComponentPropsWithoutRef<'div'> & { ref?: RefObject<HTMLDivElement | null> }) {
  return <div className={`${styles.surface} ${className ?? ''}`} {...props} />;
}

// The smallest window a table supports: a medium iPad held sideways, so
// 1024 px wide and never portrait (Josh, 2026-12-13).
const FITS = '(min-width: 64rem) and (orientation: landscape)';
const fits = () => typeof matchMedia !== 'function' || matchMedia(FITS).matches;
const watch = (change: () => void) => {
  if (typeof matchMedia !== 'function') return () => {};
  const list = matchMedia(FITS);
  list.addEventListener('change', change);
  return () => list.removeEventListener('change', change);
};

/** A table, or below 64rem or in portrait the one message the live table and the
 * playtester share. The table unmounts there, so its keys stop with it;
 * the host's own state, such as a live session, lives above and is kept. */
export function TableMinWidth({ back, children }: {
  /** The way out: a link with `href`, else a button. */
  back?: { readonly label: string; readonly href?: string | undefined; readonly onClick?: (() => void) | undefined } | undefined;
  children: ReactNode;
}) {
  return useSyncExternalStore(watch, fits, () => true) ? children : <GameSurface className={styles.narrow}>
    <section role="status"><h2>The table needs a landscape screen at least 1024 px wide</h2>
      {back && (back.href !== undefined ? <a className={styles.control} href={back.href}>{back.label}</a>
        : <button type="button" className={styles.control} onClick={back.onClick}>{back.label}</button>)}</section>
  </GameSurface>;
}
