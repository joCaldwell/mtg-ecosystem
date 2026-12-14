import { useEffect, useLayoutEffect, useRef, useState, type ComponentPropsWithoutRef, type CSSProperties, type ReactNode, type RefObject } from 'react';
import { PlayIcon } from './PlayIcon.tsx';
import { TableKeys } from './TableBar.tsx';
import { takesPrimaryKey, type SpaceOptions } from './prompt-key.ts';
import { useTableVoid } from './TableVoid.tsx';
import styles from './TableActions.module.css';

/** A callback ref, such as `useTableMenu().trigger.ref`. */
type ButtonRef = ((element: HTMLButtonElement | null) => void) | undefined;

/** The table's choices in one quiet row, as `PlayTable`'s `prompt`: under
 * the opening hand, or above the hand in play. The playtester's Keep and
 * Mulligan and every live decision use it alike. */
export function TableActions({ label, busy, backdrop, className, children }: {
  label: string;
  /** The row is the slot's decision, with the void behind it. */
  backdrop?: boolean | undefined;
  /** An answer is on its way. */
  busy?: boolean | undefined;
  className?: string | undefined;
  children: ReactNode;
}) {
  const row = useRef<HTMLElement>(null);
  const voided = useTableVoid(row, !!backdrop);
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
  return <section ref={row} className={`${styles.row} ${className ?? ''}`} aria-label={label} aria-busy={busy || undefined} data-play-keep=""
    data-void={voided || undefined}>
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
 * names the key that performs it, such as Space; `keysIdle` dims them
 * while another button takes the key. `busy`: its
 * answer is on the way; a spinner covers the label in place, at the same width. */
export function TableAction({ tone = 'quiet', keys, keysIdle, badge, busy, className, children, ...props }: ComponentPropsWithoutRef<'button'> & {
  tone?: 'quiet' | 'go' | 'plain' | undefined;
  keys?: readonly string[] | undefined;
  keysIdle?: boolean | undefined;
  /** A mark inside the button, such as its place in an order; null keeps
   * the mark's room empty so the button never changes width. */
  badge?: ReactNode | undefined;
  busy?: boolean | undefined;
  ref?: ButtonRef;
}) {
  return <button type="button" className={`${styles.action} ${className ?? ''}`} data-tone={tone} data-busy={busy || undefined} aria-busy={busy || undefined}
    aria-keyshortcuts={keys?.length && !keysIdle ? keys.join(' ') : undefined} {...props}>
    {children}{badge !== undefined && <span className={styles.badge} data-empty={badge === null || undefined}>{badge}</span>}
    {keys && keys.length > 0 && <TableKeys keys={keys} className={`${styles.keys} ${keysIdle ? styles.keysIdle : ''}`} />}
  </button>;
}

/** An exact amount from `min` to `max` (null: no bound) as −, the number
 * and +: typing keeps the last amount in range, never an error, and the
 * arrow keys step. `up`/`down` false holds a step back, such as + once
 * nothing is left to assign. Its width follows `max`'s digits, so it never
 * changes as the amount does. `children` names it beside its `media`. */
export function TableActionStepper({ label, media, value, min, max, up = true, down = true, disabled, onChange, children }: {
  label: string;
  media?: ReactNode;
  value: string;
  min: string;
  max: string | null;
  up?: boolean | undefined;
  down?: boolean | undefined;
  disabled?: boolean | undefined;
  onChange: (value: string) => void;
  children?: ReactNode;
}) {
  const [text, setText] = useState<string | null>(null);
  const low = BigInt(min), high = max === null ? null : BigInt(max), now = BigInt(value || min);
  const clamp = (n: bigint) => String(high !== null && n > high ? high : n < low ? low : n);
  const less = !disabled && down && now > low, more = !disabled && up && (high === null || now < high);
  const step = (by: 1n | -1n) => { setText(null); if (by > 0 ? more : less) onChange(clamp(now + by)); };
  const digits = Math.min(Math.max(max?.length ?? 3, 2), 6);
  return <span className={styles.stepper} role="group" aria-label={label}>
    {media}{children !== undefined && <span className={styles.stepLabel}>{children}</span>}
    <button type="button" aria-label={`Less: ${label}`} disabled={!less} onClick={() => step(-1n)}>−</button>
    <input inputMode="numeric" aria-label={label} disabled={disabled} value={text ?? value} style={{ inlineSize: `calc(${digits}ch + 12px)` }}
      onChange={(e) => {
        const typed = e.target.value.replace(/\D/g, '').replace(/^0+(?=\d)/, '');
        setText(typed);
        if (!typed) return;
        const n = BigInt(typed);
        // In range, the field shows the value its owner kept, which may cap it lower.
        if (n >= low) { onChange(clamp(n)); setText(null); }
      }}
      onBlur={() => setText(null)}
      onKeyDown={(e) => {
        if (e.key === 'ArrowUp' || e.key === 'ArrowDown') { e.preventDefault(); step(e.key === 'ArrowUp' ? 1n : -1n); }
      }} />
    <button type="button" aria-label={`More: ${label}`} disabled={!more} onClick={() => step(1n)}>+</button>
  </span>;
}

/** One printed choice as a full-width row of the decision tray, such as a
 * mode or an additional cost: its lead control, its printed `children`
 * (wrapping) and its `cost` at the end. The lead is a box, ticked while
 * `pressed`, the whole row toggling it; `locked` shows a required term,
 * taken and fixed; with `count`, − n + for a choice taken more than once
 * (a repeatable mode, multikicker), each step allowed only when the host
 * says (`up`/`down`). The host supplies every bound. */
export function TableChoiceRow({ label, pressed, locked, count, cost, disabled, onToggle, children }: {
  label: string;
  pressed?: boolean | undefined;
  locked?: boolean | undefined;
  count?: { readonly value: number; readonly up: boolean; readonly down: boolean; readonly onChange: (value: number) => void } | undefined;
  cost?: ReactNode;
  disabled?: boolean | undefined;
  onToggle?: (() => void) | undefined;
  children: ReactNode;
}) {
  // A step held back stays focusable (aria-disabled), so focus never drops to the page.
  const step = (allowed: boolean, by: 1 | -1) => ({ 'aria-disabled': disabled || !allowed || undefined,
    onClick: () => { if (!disabled && allowed && count) count.onChange(count.value + by); } });
  const body = <><span className={styles.choiceText}>{children}</span>{cost && <span className={styles.choiceCost}>{cost}</span>}</>;
  if (count) return <span className={styles.choice} role="group" aria-label={label} data-pressed={count.value > 0 || undefined}>
    <span className={styles.choiceCount}>
      <button type="button" aria-label={`Fewer: ${label}`} {...step(count.down, -1)}>−</button>
      <output aria-label={label}>{count.value}</output>
      <button type="button" aria-label={`More: ${label}`} {...step(count.up, 1)}>+</button>
    </span>{body}
  </span>;
  return <button type="button" className={styles.choice} aria-pressed={locked || !!pressed} disabled={disabled || locked} data-locked={locked || undefined}
    title={locked ? 'Required' : undefined} onClick={onToggle}>
    <span className={styles.choiceBox} aria-hidden="true">{locked ? <PlayIcon name="lock" />
      : <svg viewBox="0 0 16 16"><path d="m3.5 8.5 3 3 6-7" /></svg>}</span>{body}
  </button>;
}

/** A heading among the options, such as an opponent's seat or a source's
 * share: inline in the bar, a full-width section heading in its tray. */
export function TableActionHeading({ children }: { children: ReactNode }) {
  return <span className={styles.heading}>{children}</span>;
}

/** The box a decision bar may fill: the table's prompt row, else its parent. */
function roomOf(bar: HTMLElement): HTMLElement | null {
  return bar.closest<HTMLElement>('[data-play-prompt]') ?? bar.parentElement;
}
/** The width inside that box's padding (the void's ends sit in the padding). */
function roomWidth(room: HTMLElement): number {
  const style = getComputedStyle(room);
  return room.clientWidth - (parseFloat(style.paddingLeft) || 0) - (parseFloat(style.paddingRight) || 0);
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
  /** L with C and R beside it did not fit (`stack` only): 2, L takes a
   * row above C and R; 3, C and R did not fit one row either, so each
   * zone has its own, R's buttons wrapping. */
  readonly stacked: 2 | 3 | null;
}

/** A decision in one bar of three zones that never move while it is open
 * (PLAYBAR-AUDIT §3): L the name, a reserved progress slot and the prompt
 * (or `alert`, red, for an answer the host refused); C the options, pinned
 * left in a fixed order; R the commit group pinned right, primary last.
 * Every zone's width is measured once from all of its content when the
 * decision opens (`layoutKey`), so pressed states, badges and progress
 * never move a button; callers keep every button from open to close,
 * disabling rather than removing. Options too wide for the room move, all
 * together, to a tray that opens upward at the bar's width; `trayed` sends
 * them there from open, as for more than three amounts. `find` stays in C
 * before them, so a long list filters in its tray. `reason`, the host's
 * words for why a pressed answer falls short, opens above the bar at its
 * width (in the tray, when open), so the bar never changes its outline
 * for it. A prompt wider than
 * the room L is left wraps, and the bar grows taller. With `stack`, a room
 * too narrow for L beside C and R, as on a phone, puts L in a row above
 * them, and C and R in rows of their own if they still do not fit. */
export function TableDecisionBar({ label, layoutKey, name, progress, prompt, promptTitle, alert, reason, find, options, trayed, commits, busy, stack, trayLabel = 'Choices', hold, className }: {
  label: string;
  layoutKey: string;
  name?: ReactNode;
  progress?: ReactNode;
  prompt: ReactNode;
  /** The prompt in full, on hover. */
  promptTitle?: string | null | undefined;
  alert?: string | null | undefined;
  reason?: string | null | undefined;
  find?: ReactNode;
  options?: ReactNode;
  trayed?: boolean | undefined;
  commits?: ReactNode;
  busy?: boolean | undefined;
  stack?: boolean | undefined;
  trayLabel?: string | undefined;
  /** Keeps the outline the bar has for contents that stand in a while
   * (a browsed pile's row over a decision's) when they fit in it: they
   * crossfade, and the bar's own row returns to its exact outline. */
  hold?: boolean | undefined;
  className?: string | undefined;
}) {
  const bar = useRef<HTMLElement>(null);
  const voided = useTableVoid(bar);
  const [fit, setFit] = useState<BarFit | null>(null);
  const [open, setOpen] = useState<string | null>(layoutKey);
  // A held key whose contents fit the outline the bar keeps.
  const [kept, setKept] = useState<string | null>(null);
  const holding = !!hold && !!fit && kept === layoutKey;
  const probing = fit?.key !== layoutKey && !holding;
  // Contents swap in a held outline: each swap fades in, never the first row.
  const held = useRef<boolean | undefined>(undefined);
  const swaps = useRef(0);
  if (held.current !== undefined && held.current !== !!hold) swaps.current += 1;
  held.current = !!hold;
  useLayoutEffect(() => {
    const element = bar.current;
    if (!probing || !element) return;
    const zone = (z: string) => element.querySelector<HTMLElement>(`[data-zone="${z}"]`)?.getBoundingClientRect().width ?? 0;
    const host = roomOf(element), room = (host && roomWidth(host)) || Infinity;
    const l = zone('l'), c = zone('c'), r = zone('r'), found = zone('find');
    // The trayed C zone: its inset and the find box beside the toggle.
    const zc = element.querySelector<HTMLElement>('[data-zone="c"]'), zs = zc && getComputedStyle(zc);
    const toggle = zone('toggle') + (zs && parseFloat(zs.paddingInlineStart) || 0) + (found ? found + (zs && parseFloat(zs.columnGap) || 0) : 0);
    if (hold && fit && l <= fit.l + 1 && c <= fit.c + 1 && r <= fit.r + 1) { setKept(layoutKey); return; }
    const chrome = element.getBoundingClientRect().width - l - c - r;
    const gap = parseFloat(getComputedStyle(element).columnGap) || 0;
    // L keeps 200 px beside the options (380 before they tray), in a tight
    // room down to its own width (140 at least), and then takes the room C
    // and R leave; a prompt wider than that wraps to a second line.
    const low = Math.min(200, Math.max(l, 140));
    const least = c ? trayed ? toggle : Math.min(c, toggle) : 0;
    const most = Math.max(low, room - chrome - r - least);
    if (stack && chrome + low + least + r > room) {
      // L spans the bar; C (or its toggle) and R share the row under it,
      // or, too wide together, take a row each.
      const pad = chrome - 2 * gap;
      const beside = (w: number) => pad + w + gap + r <= room;
      // The options beside R, else their toggle, else a row of their own.
      const tray = c > 0 && (!!trayed || (!beside(c) && (beside(toggle) || pad + c > room)));
      const wc = tray ? toggle : c;
      const shared = beside(wc);
      setFit({ key: layoutKey, room, width: Math.min(room, pad + Math.max(l, shared ? wc + gap + r : Math.max(wc, r))),
        l, c: wc, r: shared ? r : Math.max(0, Math.min(r, room - pad)), tray, stacked: shared ? 2 : 3 });
    } else {
      const want = Math.min(Math.max(l, 200), c ? Math.min(380, most) : most);
      const tray = c > 0 && (!!trayed || chrome + want + c + r > room);
      const wc = tray ? toggle : c;
      const wl = Math.max(low, Math.min(Math.max(l, 200), room - chrome - wc - r));
      // Each zone then grows to a 2rem grid while the room allows, so
      // decisions whose words differ a little, such as attackers and then
      // blockers, open in one outline: R first, then L, then C.
      const grid = 2 * (parseFloat(getComputedStyle(element.ownerDocument.documentElement).fontSize) || 16);
      let spare = room - chrome - wl - wc - r;
      const grow = (w: number) => { const g = Math.max(0, Math.min(Math.ceil(w / grid - 0.01) * grid - w, spare)); spare -= g; return w + g; };
      const gr = grow(r), gl = grow(wl), gc = wc && grow(wc);
      setFit({ key: layoutKey, room, width: Math.min(room, chrome + gl + gc + gr), l: gl, c: gc, r: gr, tray, stacked: null });
    }
    setOpen(layoutKey);
  });
  // A new room (a window resize, the stack panel) measures again.
  useEffect(() => {
    const element = bar.current && roomOf(bar.current);
    if (!element || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(() => setFit((was) => was && Math.abs(roomWidth(element) - was.room) > 1 ? null : was));
    watch.observe(element);
    return () => watch.disconnect();
  }, []);
  const style = fit && !probing ? { '--game-bar-w': `${fit.width}px`, '--game-bar-l': `${fit.l}px`, '--game-bar-c': `${fit.c}px`, '--game-bar-r': `${fit.r}px` } as CSSProperties : undefined;
  const tray = !probing && !holding && !!fit?.tray;
  const trayOpen = tray && open === layoutKey;
  // One node from shown to cleared, through a measure or the tray, so it is announced once.
  const why = reason ? <p className={styles.reason} role="alert">{reason}</p> : null;
  return <section ref={bar} className={`${styles.bar} ${className ?? ''}`} aria-label={label} aria-busy={busy || undefined}
    data-play-keep="" data-void={voided || undefined} data-probe={probing || undefined} data-stacked={!probing && fit?.stacked || undefined} style={style}>
    <div className={styles.zl} data-zone="l" key={`l${swaps.current}`} data-swap={swaps.current ? '' : undefined}>
      <span className={styles.name}>{name}</span>
      <span className={styles.progress} role="status" aria-live="polite">{progress}</span>
      <span className={styles.prompt} data-alert={alert ? '' : undefined} title={alert ?? promptTitle ?? undefined}
        role={alert ? 'alert' : undefined}>{alert ?? prompt}</span>
    </div>
    <div className={styles.zc} data-zone="c" data-empty={!options && !find || undefined} key={`c${swaps.current}`} data-swap={swaps.current ? '' : undefined}>
      {find && <span className={styles.findSlot} data-zone="find">{find}</span>}
      {tray ? <TableAction aria-expanded={trayOpen} onClick={() => setOpen(trayOpen ? null : layoutKey)}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d={trayOpen ? 'm4 6 4 4 4-4' : 'm4 10 4-4 4 4'} /></svg>{trayLabel}
      </TableAction> : options}
    </div>
    <div className={styles.zr} data-zone="r" key={`r${swaps.current}`} data-swap={swaps.current ? '' : undefined}>{commits}</div>
    {probing && options && <span className={styles.toggleProbe} data-zone="toggle" aria-hidden="true">
      <TableAction tabIndex={-1}><svg viewBox="0 0 16 16" /> {trayLabel}</TableAction>
    </span>}
    {(trayOpen || why) && <div className={styles.tray} role={trayOpen ? 'group' : undefined} aria-label={trayOpen ? trayLabel : undefined}>{why}{trayOpen && options}</div>}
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
