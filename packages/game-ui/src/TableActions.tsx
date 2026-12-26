import { useContext, useEffect, useLayoutEffect, useRef, useState, type ComponentPropsWithoutRef, type CSSProperties, type FocusEvent, type PointerEvent, type ReactNode, type RefObject } from 'react';
import { PlayIcon } from './PlayIcon.tsx';
import { TableKeys } from './TableBar.tsx';
import { PlayContext } from './play-context.ts';
import { spokenMana, type PlayCard } from './play-model.ts';
import { takesPrimaryKey, type SpaceOptions } from './prompt-key.ts';
import { useTableVoid } from './TableVoid.tsx';
import { useBarFlow } from './bar-flow.ts';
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
  const voided = useTableVoid(row, { enabled: !!backdrop });
  useBarFlow(row);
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
    <div className={styles.flow} data-flow="">{children}</div>
  </section>;
}

/** A find-by-name field in the row, for a long list of choices such as
 * creature types; `count` is how many the text leaves. `start` puts the
 * cursor in it as it appears, unless a dialog or another field has it. */
export function TableActionFind({ label, value, count, start, onChange }: {
  label: string;
  value: string;
  count: number;
  start?: boolean | undefined;
  onChange: (value: string) => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!start) return;
    // The bar is hidden while it measures itself; the next frame shows it.
    const frame = requestAnimationFrame(() => {
      const page = field.current?.ownerDocument;
      if (page && !page.querySelector('dialog[open]') && !page.activeElement?.closest('input, textarea, [contenteditable]')) field.current?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  }, [start]);
  return <label className={styles.find}>
    <PlayIcon name="search" />
    <input ref={field} type="search" aria-label={label} placeholder="Find" value={value} onChange={(e) => onChange(e.target.value)}
      onKeyDown={(e) => { if (e.key === 'Escape' && value) { e.preventDefault(); e.stopPropagation(); onChange(''); } }} />
    <small aria-live="polite">{count}</small>
  </label>;
}

/** One button of the row: `quiet` (Mulligan), `go` (Keep, the felt's own
 * green, never the accent) or `plain` (a menu that leads the row). `keys`
 * names the key that performs it, such as Space; `keysIdle` keeps only
 * their room while another button takes the key. `busy`: its
 * answer is on the way; a spinner covers the label in place, at the same width.
 * `card`: one it names that the table no longer shows, previewed at the button.
 * `lights`: one it names that the table shows, lit while the button is pointed at or has keyboard focus. */
export function TableAction({ tone = 'quiet', keys, keysIdle, badge, busy, card, lights, className, children, ...props }: ComponentPropsWithoutRef<'button'> & {
  tone?: 'quiet' | 'go' | 'plain' | undefined;
  keys?: readonly string[] | undefined;
  keysIdle?: boolean | undefined;
  /** A mark inside the button, such as its place in an order. */
  badge?: ReactNode | undefined;
  busy?: boolean | undefined;
  card?: PlayCard | undefined;
  lights?: string | undefined;
  ref?: ButtonRef;
}) {
  const play = useContext(PlayContext);
  const light = play?.light;
  const [pointed, setPointed] = useState(false), [focused, setFocused] = useState(false);
  const lit = pointed || focused;
  useEffect(() => lit && lights ? light?.([lights]) : undefined, [lit, lights, light]);
  const show = (element: HTMLElement) => { if (card) play?.hover(card, element, true); }, hide = () => { if (card) play?.hover(null, null); };
  const preview = (card || lights) && { ...(card && { 'data-play-id': card.id }), onPointerEnter: (e: PointerEvent<HTMLElement>) => { if (e.pointerType !== 'touch') { setPointed(true); show(e.currentTarget); } },
    onPointerLeave: () => { setPointed(false); hide(); }, onFocus: (e: FocusEvent<HTMLElement>) => { setFocused(e.currentTarget.matches(':focus-visible')); show(e.currentTarget); }, onBlur: () => { setFocused(false); hide(); } };
  return <button type="button" {...preview} className={`${styles.action} ${className ?? ''}`} data-tone={tone} data-busy={busy || undefined} aria-busy={busy || undefined}
    aria-keyshortcuts={keys?.length && !keysIdle ? keys.join(' ') : undefined} {...props}>
    {children}{badge != null && <span className={styles.badge}>{badge}</span>}
    {keys && keys.length > 0 && <TableKeys keys={keys} className={`${styles.keys} ${keysIdle ? styles.keysIdle : ''}`} />}
  </button>;
}

/** An exact amount from `min` to `max` (null: no bound) as −, the number
 * and +: typing keeps the last amount in range, never an error, and the
 * arrow keys step. `up`/`down` false holds a step back, such as + once
 * nothing is left to assign. Its width follows `max`'s digits, so it never
 * changes as the amount does. `children` names it beside its `media`.
 * While what is typed is no amount, `min` counts at once and shows once the
 * field is left; with `blankable` the owner is told `''` instead, and the
 * field stays empty until it holds one, so nothing unseen can be confirmed. */
export function TableActionStepper({ label, media, value, min, max, up = true, down = true, disabled, blankable, sends, onChange, children }: {
  label: string;
  media?: ReactNode;
  value: string;
  min: string;
  max: string | null;
  up?: boolean | undefined;
  down?: boolean | undefined;
  disabled?: boolean | undefined;
  blankable?: boolean | undefined;
  /** Space and Enter in the field press the table's primary action, unless it holds none. */
  sends?: boolean | undefined;
  onChange: (value: string) => void;
  children?: ReactNode;
}) {
  const [text, setText] = useState<string | null>(null);
  const low = BigInt(min), high = max === null ? null : BigInt(max), now = BigInt(value || 0);
  const clamp = (n: bigint) => String(high !== null && n > high ? high : n < low ? low : n);
  const less = !disabled && down && now > low, more = !disabled && up && (high === null || now < high);
  const step = (by: 1n | -1n) => { setText(null); if (by > 0 ? more : less) onChange(clamp(now + by)); };
  const digits = Math.min(Math.max(max?.length ?? 3, 2), 6);
  return <span className={styles.stepper} role="group" aria-label={label}>
    {media}{children !== undefined && <span className={styles.stepLabel}>{children}</span>}
    <button type="button" aria-label={`Less: ${label}`} disabled={!less} onClick={() => step(-1n)}>−</button>
    <input inputMode="numeric" data-sends={(sends && now > 0n && !text) || undefined} aria-label={label} disabled={disabled} value={text ?? value} style={{ inlineSize: `calc(${digits}ch + 12px)` }}
      onChange={(e) => {
        const typed = e.target.value.replace(/\D/g, '').replace(/^0+(?=\d)/, '');
        setText(typed);
        // In range, the field shows the value its owner kept, which may cap it lower.
        if (typed && BigInt(typed) >= low) { onChange(clamp(BigInt(typed))); setText(null); }
        else onChange(blankable ? '' : min);
      }}
      onBlur={() => setText(null)}
      onKeyDown={(e) => {
        if (e.key === 'ArrowUp' || e.key === 'ArrowDown') { e.preventDefault(); step(e.key === 'ArrowUp' ? 1n : -1n); }
        // Typed over the marked number, it would empty the field.
        if (e.key === ' ') e.preventDefault();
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
export function TableChoiceRow({ label, note, pressed, locked, count, cost, short, disabled, onToggle, children }: {
  label: string;
  /** What else has to be chosen with it, under its words. */
  note?: string | undefined;
  pressed?: boolean | undefined;
  locked?: boolean | undefined;
  count?: { readonly value: number; readonly up: boolean; readonly down: boolean; readonly onChange: (value: number) => void } | undefined;
  cost?: ReactNode;
  /** Short on mana: quieter, still clickable. */
  short?: boolean | undefined;
  disabled?: boolean | undefined;
  onToggle?: (() => void) | undefined;
  children: ReactNode;
}) {
  const spoken = spokenMana(label);
  // A step held back stays focusable (aria-disabled), so focus never drops to the page.
  const step = (allowed: boolean, by: 1 | -1) => ({ 'aria-disabled': disabled || !allowed || undefined,
    onClick: () => { if (!disabled && allowed && count) count.onChange(count.value + by); } });
  const body = <><span className={styles.choiceText}>{children}{note && <small className={styles.choiceWith}> {note}</small>}</span>{cost && <span className={styles.choiceCost}>{cost}</span>}</>;
  if (count) return <span className={styles.choice} role="group" aria-label={spoken} data-pressed={count.value > 0 || undefined} data-short={short || undefined}>
    <span className={styles.choiceCount}>
      <button type="button" aria-label={`Fewer: ${spoken}`} {...step(count.down, -1)}>−</button>
      <output aria-label={spoken}>{count.value}</output>
      <button type="button" aria-label={`More: ${spoken}`} {...step(count.up, 1)}>+</button>
    </span>{body}
  </span>;
  return <button type="button" className={styles.choice} aria-pressed={locked || !!pressed} disabled={disabled || locked} data-locked={locked || undefined} data-short={short || undefined} aria-label={short ? [spoken, note].filter(Boolean).join(', ') : undefined}
    title={locked ? 'Required' : short ? 'Not enough mana' : undefined} onClick={onToggle}>
    <span className={styles.choiceBox} aria-hidden="true">{locked ? <PlayIcon name="lock" />
      : <svg viewBox="0 0 16 16"><path d="m3.5 8.5 3 3 6-7" /></svg>}</span>{body}
  </button>;
}

/** A heading among the options, such as an opponent's seat or a source's
 * share: inline in the bar, a full-width section heading in its tray. */
export function TableActionHeading({ children }: { children: ReactNode }) {
  return <span className={styles.heading}>{children}</span>;
}

/** A node that draws something: never an empty slot kept for it. */
const shown = (node: ReactNode) => node !== null && node !== undefined && node !== false && node !== '';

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
  /** Whether it had its void then, whose insets are wider: a table's first bar gets it a render late. */
  readonly voided: boolean;
  /** The bar's width at open: the stacked bar's, and its tray's, so a
   * pick never rewraps the options under the pointer. A bar in one row
   * hugs its content. */
  readonly width: number;
  /** The options did not fit: they open in a tray above the bar. */
  readonly tray: boolean;
  /** The `extra` control fits beside the rest. */
  readonly extra?: boolean;
  /** Its width, left free on the other side too, so the rest stands as it does without it. */
  readonly shift?: number;
  /** L with C and R beside it did not fit (`stack` only): `under`, only
   * the note did not, so it takes a row under all three; 2, L takes a
   * row above C and R; `ends`, C does not fit beside R but does beside the
   * whole of L, at the far end of its row; 3, each zone has its own row,
   * R's buttons wrapping. */
  readonly stacked: 'under' | 2 | 'ends' | 3 | null;
}

/** A decision in one bar of three zones: L the name, the progress and the
 * prompt (or `alert`, red, for an answer the host refused); C the options
 * in a fixed order; R the commit group, primary last. The bar hugs its
 * content, and as that changes it resizes and its controls glide, come and
 * go smoothly (useBarFlow). When the decision opens (`layoutKey`) its
 * zones are measured once to choose its shape: options too wide for the
 * room move, all together, to a tray that opens upward at the bar's width;
 * `trayed` sends them there from open, as for more than three amounts;
 * the tray keeps the bar's width at open, centred over it, and starts
 * closed with `shut` until its toggle or a find opens it.
 * `find` stays in C before them, so a long list filters in its tray.
 * A name or prompt wider than
 * the room L is left wraps, as a `note` under it does, and the bar grows upward. With `stack`, a note
 * that takes fewer lines across the bar goes there, under the name, the
 * prompt and the answers; a room too narrow for L beside C and R puts L in
 * a row above them, or L and C above R, and each in a row of its own only
 * if neither fits. Above its answers, a noted L with no progress keeps its name and prompt on one line if they fit. */
export function TableDecisionBar({ label, layoutKey, name, progress, prompt, promptTitle, note, alert, find, options, trayed, shut, commits, extra, busy, stack, trayLabel = 'Choices', className }: {
  label: string;
  layoutKey: string;
  name?: ReactNode;
  progress?: ReactNode;
  prompt: ReactNode;
  /** The prompt in full, on hover. */
  promptTitle?: string | null | undefined;
  /** What the choice does, whole, under the prompt. */
  note?: ReactNode;
  alert?: string | null | undefined;
  find?: ReactNode;
  options?: ReactNode;
  trayed?: boolean | undefined;
  shut?: boolean | undefined;
  commits?: ReactNode;
  /** A control after the commits, only where it takes no room from the rest:
   * left out once the prompt or the answers would wrap or move for it. */
  extra?: ReactNode;
  busy?: boolean | undefined;
  stack?: boolean | undefined;
  trayLabel?: string | undefined;
  className?: string | undefined;
}) {
  const bar = useRef<HTMLElement>(null);
  const voided = useTableVoid(bar);
  useBarFlow(bar);
  const [fit, setFit] = useState<BarFit | null>(null);
  const [open, setOpen] = useState<string | null>(shut ? null : layoutKey);
  // The options move into the tray under the focus: it goes to the tray's toggle, never to another answer.
  const refocus = useRef(false);
  const probing = fit?.key !== layoutKey || fit.voided !== voided;
  useLayoutEffect(() => {
    const element = bar.current;
    if (!probing || !element) return;
    const zone = (z: string) => element.querySelector<HTMLElement>(`[data-zone="${z}"]`)?.getBoundingClientRect().width ?? 0;
    const host = roomOf(element), room = (host && roomWidth(host)) || Infinity;
    // Measuring, the note lies outside L, on one line; shown, it wraps from 640 px.
    const head = zone('l'), c = zone('c'), r = zone('r'), found = zone('find');
    const words = element.querySelector('[data-about]')?.getBoundingClientRect().width ?? 0;
    const about = words > 0, l = Math.max(head, Math.min(words, 640));
    // The trayed C zone: its inset and the find box beside the toggle.
    const zc = element.querySelector<HTMLElement>('[data-zone="c"]'), zs = zc && getComputedStyle(zc);
    const inset = zs && parseFloat(zs.paddingInlineStart) || 0;
    const toggle = zone('toggle') + inset + (found ? found + (zs && parseFloat(zs.columnGap) || 0) : 0);
    const chrome = element.getBoundingClientRect().width - head - c - r;
    const gap = parseFloat(getComputedStyle(element.querySelector<HTMLElement>('[data-flow]')!).columnGap) || 0;
    // Options stay in the bar while the prompt keeps its own width beside
    // them, up to 380 px (a longer one wraps); stacked, L goes above them
    // once it would narrow below 140. A note wraps from 260 px either way.
    const lead = Math.min(l, about ? 260 : 380);
    const least = c ? trayed ? toggle : Math.min(c, toggle) : 0;
    // Stacked, C has no inset.
    const pad = chrome - 2 * gap, whole = Math.max(0, c - inset), small = toggle - inset;
    const pair = (a: number, b: number) => pad + a + gap + b <= room;
    const tight = c > 0 && (!!trayed || chrome + lead + c + r > room);
    // A row of its own is worth it once it saves height: a lone prompt is
    // shorter than the answers beside it, so it must save two lines.
    const beside = room - chrome - c - r, lines = (width: number) => Math.ceil(words / Math.min(640, width));
    if (stack && about && !trayed && head <= beside && (beside < Math.min(l, 260) || lines(beside) - lines(room - pad) >= (shown(name) || shown(progress) ? 1 : 2))) {
      setFit({ key: layoutKey, room, voided, width: Math.min(room, Math.max(chrome + head + c + r, pad + l)), tray: false, stacked: 'under' });
    } else if (stack && (chrome + Math.min(l, about ? 260 : 140) + least + r > room || (about && tight && !trayed && pair(whole, r)))) {
      // L spans the bar; C (or its toggle) and R share the row under it, or
      // C goes up beside L, or, too wide for either, each takes a row.
      const ends = c > 0 && !trayed && !pair(whole, r) && pair(l, whole) && pad + r <= room;
      // The options beside R, else their toggle, else a row of their own.
      const tray = c > 0 && !ends && (!!trayed || (!pair(whole, r) && (pair(small, r) || pad + whole > room)));
      const wc = tray ? small : whole, shared = !ends && pair(wc, r);
      const widest = ends ? Math.max(l + gap + wc, r) : Math.max(l, shared ? wc + gap + r : Math.max(wc, r));
      setFit({ key: layoutKey, room, voided, width: Math.min(room, pad + widest), tray, stacked: ends ? 'ends' : shared ? 2 : 3 });
    } else {
      const more = zone('extra') && zone('extra') + (r ? gap : 0), roomy = more > 0 && !tight && words <= 640 && chrome + l + c + r + 2 * more <= room;
      setFit({ key: layoutKey, room, voided, width: Math.min(room, chrome + l + (tight ? toggle : c) + r + (roomy ? more : 0)), tray: tight, stacked: null, extra: roomy, ...(roomy && { shift: more }) });
    }
    refocus.current ||= !!zc?.querySelector(':focus-visible');
    // Measured again, a tray the player opened stays so.
    setOpen((was) => shut && was !== layoutKey ? null : layoutKey);
  });
  // A new room (a window resize, the stack panel) measures again.
  useEffect(() => {
    const element = bar.current && roomOf(bar.current);
    if (!element || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(() => {
      // Measuring takes the tray and its toggle away, and the focus with them.
      refocus.current ||= !!bar.current?.querySelector(':is([data-zone="c"], [data-tray]) :focus-visible');
      setFit((was) => was && Math.abs(roomWidth(element) - was.room) > 1 ? null : was);
    });
    watch.observe(element);
    return () => watch.disconnect();
  }, []);
  const stacked = !probing && fit?.stacked || undefined;
  const style = fit && !probing ? { '--game-bar-w': `${fit.width}px`, ...(fit.shift && { marginInlineStart: fit.shift }) } as CSSProperties : undefined;
  const tray = !probing && !!fit?.tray;
  const trayOpen = tray && open === layoutKey;
  // A tray of one line, such as X's amount, is the bar's second row: the
  // table's prompt row keeps its room, so the board fits above it, not under
  // it. A longer list lies over the table.
  const trayRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (probing) return;
    if (refocus.current && tray) bar.current?.querySelector<HTMLElement>('[data-zone="c"] > [aria-expanded]')?.focus();
    refocus.current = false;
  }, [tray, probing]);
  useLayoutEffect(() => {
    const own = trayRef.current, row = bar.current?.closest<HTMLElement>('[data-play-prompt]');
    if (!own || !row) return;
    // Decided once as it opens, so a find filtering it never refits the board:
    // its own height and its gap above the bar (.tray's inset).
    const items = [...own.querySelectorAll<HTMLElement>(':scope > * > *')];
    if (!items.every((item) => item.offsetTop === items[0]?.offsetTop)) return;
    row.style.setProperty('--game-tray-room', `${Math.ceil(own.offsetHeight) + 8}px`);
    return () => { row.style.removeProperty('--game-tray-room'); };
  }, [trayOpen]);
  return <section ref={bar} className={`${styles.bar} ${className ?? ''}`} aria-label={label} aria-busy={busy || undefined}
    data-play-keep="" data-void={voided || undefined} data-probe={probing || undefined} data-stacked={stacked} style={style}>
    <div className={styles.flow} data-flow="">
      <div className={styles.zl} data-zone="l">
        {shown(name) && <span className={styles.name}>{name}</span>}
        {shown(progress) && <span className={styles.progress} role="status" aria-live="polite">{progress}</span>}
        <span className={styles.prompt} data-alert={alert ? '' : undefined} title={alert ?? (promptTitle ? spokenMana(promptTitle) : undefined)}
          role={alert ? 'alert' : undefined}>{alert ?? prompt}</span>
        {shown(note) && <span className={styles.about} data-about="">{note}</span>}
      </div>
      <div className={styles.zc} data-zone="c" data-empty={!options && !find || undefined}>
        {find && <span className={styles.findSlot} data-zone="find" onInput={() => setOpen(layoutKey)}>{find}</span>}
        {tray ? <TableAction aria-expanded={trayOpen} onClick={() => setOpen(trayOpen ? null : layoutKey)}>
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d={trayOpen ? 'm4 6 4 4 4-4' : 'm4 10 4-4 4 4'} /></svg>{trayLabel}
        </TableAction> : options}
      </div>
      <div className={styles.zr} data-zone="r">{commits}{!probing && fit?.extra && extra}</div>
    </div>
    {probing && options && <span className={styles.toggleProbe} data-zone="toggle" aria-hidden="true">
      <TableAction tabIndex={-1}><svg viewBox="0 0 16 16" /> {trayLabel}</TableAction>
    </span>}
    {probing && extra && <span className={styles.toggleProbe} data-zone="extra" aria-hidden="true" inert>{extra}</span>}
    {trayOpen && <div ref={trayRef} className={styles.tray} data-tray="" role="group" aria-label={trayLabel}>
      <div className={styles.trayList}>{options}</div>
    </div>}
  </section>;
}

/** Quiet text in the row, its bold parts bright, such as `Bottom <b>1 of
 * 2</b>`; `alert` reddens them. `divided` adds space after it,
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
 * a pile with its count; `divided` adds space after them. Buttons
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
    owner.addEventListener('keydown', key, true);
    return () => owner.removeEventListener('keydown', key, true);
  }, [scope, ctrl]);
  useClickKeepsNoFocus(scope);
}

/** Whether the focus is on a stage's card or its button, where Space chooses instead of pressing the bar's button. */
export function useStageTakesSpace(scope: RefObject<Element | null>): boolean {
  const [taken, setTaken] = useState(false);
  const read = () => setTaken(!!scope.current?.ownerDocument.activeElement?.closest('[data-stage-card] button:not([data-leaves-space])'));
  // A pick changes what Space does on the card without moving the focus.
  useLayoutEffect(read);
  useEffect(() => {
    const owner = scope.current?.ownerDocument;
    const moved = () => queueMicrotask(read);
    owner?.addEventListener('focusin', moved);
    owner?.addEventListener('focusout', moved);
    return () => { owner?.removeEventListener('focusin', moved); owner?.removeEventListener('focusout', moved); };
  }, [scope]);
  return taken;
}

/** A mouse click leaves no focus on the table's buttons and cards, so the
 * next Space goes on instead of pressing what was just clicked. Keyboard
 * presses (detail 0) keep focus. */
export function useClickKeepsNoFocus(scope: RefObject<Element | null>) {
  useEffect(() => {
    const owner = scope.current?.ownerDocument;
    if (!owner) return;
    function click(e: MouseEvent) {
      const target = e.target as Element | null;
      if (e.detail === 0 || !target || typeof target.closest !== 'function' || !scope.current?.contains(target)) return;
      const control = target.closest('button, [role="button"]');
      // An open list closes as its combobox loses focus.
      if (!control || control.closest('[role="menu"], [role="dialog"], dialog, [role="combobox"]')) return;
      // A card name inside the control takes focus for its keyboard preview.
      const reference = target.closest<HTMLElement>('[data-card-reference]');
      setTimeout(() => {
        if (owner!.activeElement === control) (control as HTMLElement).blur();
        else if (reference && owner!.activeElement === reference) reference.blur();
      });
    }
    owner.addEventListener('click', click);
    return () => owner.removeEventListener('click', click);
  }, [scope]);
}
