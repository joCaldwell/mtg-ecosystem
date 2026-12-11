import { useEffect, useRef, type ComponentPropsWithoutRef, type ReactNode, type RefObject } from 'react';
import { PlayIcon } from './PlayIcon.tsx';
import { TableKeys } from './TableBar.tsx';
import { takesPrimaryKey, type SpaceOptions } from './prompt-key.ts';
import styles from './TableActions.module.css';

/** A callback ref, such as `useTableMenu().trigger.ref`. */
type ButtonRef = ((element: HTMLButtonElement | null) => void) | undefined;

/** The table's choices in one quiet row, as `PlayTable`'s `prompt`: under
 * the opening hand, or above the hand in play. The playtester's Keep and
 * Mulligan and every live decision use it alike. */
export function TableActions({ label, busy, className, children }: {
  label: string;
  /** An answer is on its way. */
  busy?: boolean | undefined;
  className?: string | undefined;
  children: ReactNode;
}) {
  const row = useRef<HTMLElement>(null);
  // A row that scrolls sideways scrolls with a mouse's vertical wheel too.
  useEffect(() => {
    const element = row.current!;
    const wheel = (e: WheelEvent) => {
      const room = element.scrollWidth - element.clientWidth;
      if (room <= 0 || e.ctrlKey || Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
      const delta = e.deltaY * (e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? element.clientWidth : 1);
      const left = Math.max(0, Math.min(room, element.scrollLeft + delta));
      if (left === element.scrollLeft) return;
      e.preventDefault();
      element.scrollLeft = left;
    };
    element.addEventListener('wheel', wheel, { passive: false });
    return () => element.removeEventListener('wheel', wheel);
  }, []);
  return <section ref={row} className={`${styles.row} ${className ?? ''}`} aria-label={label} aria-busy={busy || undefined} data-play-keep="">
    {children}
  </section>;
}

/** A find-by-name field in the row, for a long list of choices such as
 * creature types; `count` is how many the text leaves. */
export function TableActionFind({ label, value, count, onChange }: {
  label: string;
  value: string;
  count: number;
  onChange: (value: string) => void;
}) {
  return <label className={styles.find}>
    <PlayIcon name="search" />
    <input type="search" aria-label={label} placeholder="Find" value={value} onChange={(e) => onChange(e.target.value)}
      onKeyDown={(e) => { if (e.key === 'Escape' && value) { e.preventDefault(); e.stopPropagation(); onChange(''); } }} />
    <small aria-live="polite">{count}</small>
  </label>;
}

/** One button of the row: `quiet` (Mulligan), `go` (Keep, the felt's own
 * green, never the accent) or `plain` (a menu that leads the row). `keys`
 * names the key that performs it, such as Space. */
export function TableAction({ tone = 'quiet', keys, className, children, ...props }: ComponentPropsWithoutRef<'button'> & {
  tone?: 'quiet' | 'go' | 'plain' | undefined;
  keys?: readonly string[] | undefined;
  ref?: ButtonRef;
}) {
  return <button type="button" className={`${styles.action} ${className ?? ''}`} data-tone={tone}
    aria-keyshortcuts={keys?.length ? keys.join(' ') : undefined} {...props}>
    {children}{keys && keys.length > 0 && <TableKeys keys={keys} className={styles.keys} />}
  </button>;
}

/** Quiet text in the row, its bold parts bright, such as `Bottom <b>1 of
 * 2</b>`; `alert` reddens them. `divided` draws a hairline after it,
 * before the buttons. */
export function TableActionNote({ alert, divided, id, className, children }: {
  alert?: boolean | undefined;
  divided?: boolean | undefined;
  id?: string | undefined;
  className?: string | undefined;
  children: ReactNode;
}) {
  return <span id={id} className={`${styles.note} ${divided ? styles.divided : ''} ${className ?? ''}`} data-alert={alert || undefined}>{children}</span>;
}

/** A drafted choice as a small chip, such as a chosen target; a click
 * removes it. `label` names it for assistive technology, as `Remove target
 * 2: Seat 3`. */
export function TableActionChip({ label, media, disabled, title, onRemove, children }: {
  label: string;
  media?: ReactNode;
  disabled?: boolean | undefined;
  title?: string | undefined;
  onRemove: () => void;
  children: ReactNode;
}) {
  return <button type="button" className={styles.chip} aria-label={label} title={title ?? label} disabled={disabled} onClick={onRemove}>
    {media}<span>{children}</span>
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m5 5 6 6M11 5l-6 6" /></svg>
  </button>;
}

/** Several parts of the row kept together, such as a menu and its panel or
 * a pile with its count; `divided` draws a hairline after them. Buttons
 * inside are styled by their own `TableAction`. */
export function TableActionGroup({ divided, className, children }: {
  divided?: boolean | undefined;
  className?: string | undefined;
  children: ReactNode;
}) {
  return <span className={`${styles.group} ${divided ? styles.divided : ''} ${className ?? ''}`}>{children}</span>;
}

/** Space performs `run` while focus is inside `scope` (or nowhere) and on
 * nothing that answers Space itself (see takesPrimaryKey). One per table: the host
 * passes whichever command is primary now, or null; `ctrl` also takes
 * Space with Ctrl held. */
export function useSpaceAction(scope: RefObject<Element | null>, run: (() => void) | null | undefined, options: SpaceOptions = {}) {
  const current = useRef(run);
  current.current = run;
  const ctrl = !!options.ctrl;
  useEffect(() => {
    const owner = scope.current?.ownerDocument;
    if (!owner) return;
    function key(e: KeyboardEvent) {
      if (!current.current || !takesPrimaryKey(e, scope.current, { ctrl })) return;
      e.preventDefault();
      e.stopPropagation();
      current.current();
    }
    // A mouse click leaves no focus on the table's buttons and cards, so the
    // next Space passes instead of pressing what was just clicked. Keyboard
    // presses (detail 0) keep focus.
    function click(e: MouseEvent) {
      const target = e.target as Element | null;
      if (e.detail === 0 || !target || typeof target.closest !== 'function' || !scope.current?.contains(target)) return;
      const control = target.closest('button, [role="button"]');
      if (!control || control.closest('[role="menu"], [role="dialog"], dialog')) return;
      setTimeout(() => { if (owner!.activeElement === control) (control as HTMLElement).blur(); });
    }
    owner.addEventListener('keydown', key, true);
    owner.addEventListener('click', click);
    return () => { owner.removeEventListener('keydown', key, true); owner.removeEventListener('click', click); };
  }, [scope, ctrl]);
}
