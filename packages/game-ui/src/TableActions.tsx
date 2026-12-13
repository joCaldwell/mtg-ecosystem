import { useEffect, useLayoutEffect, useRef, useState, type ComponentPropsWithoutRef, type CSSProperties, type ReactNode, type RefObject } from 'react';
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
export function TableAction({ tone = 'quiet', keys, badge, className, children, ...props }: ComponentPropsWithoutRef<'button'> & {
  tone?: 'quiet' | 'go' | 'plain' | undefined;
  keys?: readonly string[] | undefined;
  /** A mark inside the button, such as its place in an order; null keeps
   * the mark's room empty so the button never changes width. */
  badge?: ReactNode | undefined;
  ref?: ButtonRef;
}) {
  return <button type="button" className={`${styles.action} ${className ?? ''}`} data-tone={tone}
    aria-keyshortcuts={keys?.length ? keys.join(' ') : undefined} {...props}>
    {children}{badge !== undefined && <span className={styles.badge} data-empty={badge === null || undefined}>{badge}</span>}
    {keys && keys.length > 0 && <TableKeys keys={keys} className={styles.keys} />}
  </button>;
}

/** One printed symbol's choices as one split control, such as a hybrid
 * {G/W}: the chosen part lit, a click on the other replaces it. */
export function TableActionSplit({ label, parts, disabled }: {
  label: string;
  parts: readonly { readonly id: string; readonly label: string; readonly media: ReactNode; readonly pressed: boolean; readonly onSelect: () => void }[];
  disabled?: boolean | undefined;
}) {
  return <span className={styles.split} role="group" aria-label={label}>
    {parts.map((part) => <button key={part.id} type="button" aria-label={part.label} title={part.label} aria-pressed={part.pressed}
      disabled={disabled} onClick={part.onSelect}>{part.media}</button>)}
  </span>;
}

/** The box a decision bar may fill: the table's prompt row, else its parent. */
function roomOf(bar: HTMLElement): HTMLElement | null {
  return bar.closest<HTMLElement>('[data-play-prompt]') ?? bar.parentElement;
}

interface BarFit {
  readonly key: string;
  /** The room the bar had when measured. */
  readonly room: number;
  readonly width: number;
  readonly l: number;
  readonly c: number;
  readonly r: number;
  /** The options did not fit: they open in a tray above the bar. */
  readonly tray: boolean;
}

/** A decision in one bar of three zones that never move while it is open
 * (PLAYBAR-AUDIT §3): L the name, a reserved progress slot and the prompt
 * (or `alert`, red, for an answer the host refused); C the options, pinned
 * left in a fixed order; R the commit group pinned right, primary last.
 * Every zone's width is measured once from all of its content when the
 * decision opens (`layoutKey`), so pressed states, badges and progress
 * never move a button; callers keep every button from open to close,
 * disabling rather than removing. Options too wide for the room move, all
 * together, to a tray that opens upward at the bar's width. */
export function TableDecisionBar({ label, layoutKey, name, progress, prompt, promptTitle, alert, options, commits, busy, trayLabel = 'Choices', className }: {
  label: string;
  layoutKey: string;
  name?: ReactNode;
  progress?: ReactNode;
  prompt: ReactNode;
  /** The prompt in full, on hover. */
  promptTitle?: string | null | undefined;
  alert?: string | null | undefined;
  options?: ReactNode;
  commits?: ReactNode;
  busy?: boolean | undefined;
  trayLabel?: string | undefined;
  className?: string | undefined;
}) {
  const bar = useRef<HTMLElement>(null);
  const [fit, setFit] = useState<BarFit | null>(null);
  const [open, setOpen] = useState<string | null>(layoutKey);
  const probing = fit?.key !== layoutKey;
  useLayoutEffect(() => {
    const element = bar.current;
    if (!probing || !element) return;
    const zone = (z: string) => element.querySelector<HTMLElement>(`[data-zone="${z}"]`)?.getBoundingClientRect().width ?? 0;
    const room = roomOf(element)?.clientWidth || Infinity;
    const l = zone('l'), c = zone('c'), r = zone('r'), toggle = zone('toggle');
    const chrome = element.getBoundingClientRect().width - l - c - r;
    // L takes 200–380 px; with no options it may take what R leaves.
    const most = Math.max(200, room - chrome - r - (c ? Math.min(c, toggle) : 0));
    const wl = Math.min(Math.max(l, 200), c ? Math.min(380, most) : most);
    const tray = c > 0 && chrome + wl + c + r > room;
    const wc = tray ? toggle : c;
    setFit({ key: layoutKey, room, width: Math.min(room, chrome + wl + wc + r), l: wl, c: wc, r, tray });
    setOpen(layoutKey);
  });
  // A new room (a window resize, the stack panel) measures again.
  useEffect(() => {
    const element = bar.current && roomOf(bar.current);
    if (!element || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(() => setFit((was) => was && Math.abs(element.clientWidth - was.room) > 1 ? null : was));
    watch.observe(element);
    return () => watch.disconnect();
  }, []);
  const style = fit && !probing ? { '--game-bar-w': `${fit.width}px`, '--game-bar-l': `${fit.l}px`, '--game-bar-c': `${fit.c}px`, '--game-bar-r': `${fit.r}px` } as CSSProperties : undefined;
  const tray = !probing && !!fit?.tray;
  const trayOpen = tray && open === layoutKey;
  return <section ref={bar} className={`${styles.bar} ${className ?? ''}`} aria-label={label} aria-busy={busy || undefined}
    data-play-keep="" data-probe={probing || undefined} style={style}>
    <div className={styles.zl} data-zone="l">
      <span className={styles.name}>{name}</span>
      <span className={styles.progress} role="status" aria-live="polite">{progress}</span>
      <span className={styles.prompt} data-alert={alert ? '' : undefined} title={alert ?? promptTitle ?? undefined}
        role={alert ? 'alert' : undefined}>{alert ?? prompt}</span>
    </div>
    <div className={styles.zc} data-zone="c" data-empty={!options || undefined}>
      {tray ? <TableAction aria-expanded={trayOpen} onClick={() => setOpen(trayOpen ? null : layoutKey)}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d={trayOpen ? 'm4 6 4 4 4-4' : 'm4 10 4-4 4 4'} /></svg>{trayLabel}
      </TableAction> : options}
    </div>
    <div className={styles.zr} data-zone="r">{commits}</div>
    {probing && options && <span className={styles.toggleProbe} data-zone="toggle" aria-hidden="true">
      <TableAction tabIndex={-1}><svg viewBox="0 0 16 16" /> {trayLabel}</TableAction>
    </span>}
    {trayOpen && <div className={styles.tray} role="group" aria-label={trayLabel}>{options}</div>}
  </section>;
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
