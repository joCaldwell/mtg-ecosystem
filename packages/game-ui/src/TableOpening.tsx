import type { ComponentPropsWithoutRef, CSSProperties } from 'react';
import { TableAction, TableActionGroup, TableActionNote } from './TableActions.tsx';
import styles from './TableActions.module.css';

/** The opening hand's parts of the row, shared by the playtester and the
 * live table: each mulligan sets a face-down card aside (three show the
 * pile) beside the count; `word` names it, as `mulligan` or `redraw`. */
export function TableSetAside({ count, word = 'mulligan' }: { count: number; word?: string }) {
  if (count <= 0) return null;
  return <TableActionGroup className={styles.setAside} divided>
    <span className={styles.backs} aria-hidden="true">
      {Array.from({ length: Math.min(count, 3) }, (_, i) => <span key={i} style={{ '--game-back-i': i } as CSSProperties} />)}
    </span>
    <TableActionNote><b>{count}</b> {word}{count === 1 ? '' : 's'}</TableActionNote>
  </TableActionGroup>;
}

/** The mulligans set aside as a decision bar's progress mark: one small
 * card back and the count, named in full for assistive tech. */
export function TableSetAsideMark({ count, word = 'mulligan' }: { count: number; word?: string }) {
  if (count <= 0) return null;
  const name = `${count} ${word}${count === 1 ? '' : 's'}`;
  return <span className={styles.asideMark} role="img" aria-label={name} title={name}><span aria-hidden="true" />{count}</span>;
}

/** Mulligan: its label (Mulligan, Redraw seven) and `free` when it costs no
 * card (CR 103.5c: the first mulligan in multiplayer). `free` false keeps
 * the word's room empty, so a bar's buttons never move between hands. */
export function TableMulligan({ label = 'Mulligan', free, ...props }: Omit<ComponentPropsWithoutRef<typeof TableAction>, 'children'> & {
  label?: string;
  free?: boolean | undefined;
}) {
  return <TableAction {...props}>
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3h-3" /></svg>
    {label}{free !== undefined && <small data-empty={!free || undefined}>free</small>}
  </TableAction>;
}

/** Keep, with the number of cards the hand keeps. */
export function TableKeep({ count, ...props }: Omit<ComponentPropsWithoutRef<typeof TableAction>, 'children' | 'tone'> & { count: number }) {
  return <TableAction tone="go" {...props}>Keep <span>{count}</span></TableAction>;
}
