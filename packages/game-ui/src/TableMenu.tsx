import {
  Fragment, useCallback, useEffect, useId, useLayoutEffect, useRef, useState,
  type CSSProperties, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode, type RefObject,
} from 'react';
import { TableBarButton, TableBarIcon, TableKeys } from './TableBar.tsx';
import styles from './TableBar.module.css';

/** One row of a table menu: a command, a toggle, a switch, a one-of-a-set
 * row, a rule or a settings section heading. */
export type TableMenuItem =
  | { kind: 'action'; id: string; label: ReactNode; keys?: readonly string[]; disabled?: boolean;
    /** Quiet text at the row's end, such as the current value; `link` draws
     * it as the row's command, such as Remove. */
    detail?: ReactNode; detailTone?: 'link' | undefined;
    /** A small image before the label. */
    media?: ReactNode;
    /** A quiet second line under the label. */
    sub?: ReactNode;
    /** Keep the menu open when changing its contents. */
    stays?: boolean | undefined; onSelect: () => void }
  | { kind: 'disclosure'; id: string; label: string; items: readonly TableMenuItem[] }
  | { kind: 'check'; id: string; label: ReactNode; checked: boolean; onToggle: () => void }
  /** An on/off setting drawn as a switch at the row's end. */
  | { kind: 'switch'; id: string; label: ReactNode; checked: boolean; disabled?: boolean; sub?: ReactNode; stays?: boolean; onToggle: () => void }
  /** Independent settings sharing a row label. */
  | { kind: 'switches'; id: string; label: ReactNode; options: readonly {
    name: string; title?: string | undefined; checked: boolean; onToggle: () => void;
  }[] }
  /** A row that only says something, such as what a menu acts on. */
  | { kind: 'text'; id: string; label: ReactNode; media?: ReactNode; sub?: ReactNode }
  /** A menu's closing command, drawn as a button at the end. */
  | { kind: 'button'; id: string; label: ReactNode; disabled?: boolean; onSelect: () => void }
  /** One of a set that closes the menu, like a select's option. */
  | { kind: 'choice'; id: string; label: ReactNode; checked: boolean; onSelect: () => void }
  | { kind: 'radio'; id: string; label: string; options: readonly { value: string; label: ReactNode }[]; value: string;
    disabled?: boolean; onChange: (value: string) => void }
  | { kind: 'separator'; id: string }
  /** A group's title in a settings menu; the rows keep their own names. */
  | { kind: 'heading'; id: string; label: ReactNode };

/** The table beside an element: the nearest `[data-play-table]` among its ancestors' descendants. */
function tableNear(el: HTMLElement): HTMLElement | null {
  for (let at: HTMLElement | null = el; at; at = at.parentElement) {
    const table = at.querySelector<HTMLElement>('[data-play-table]');
    if (table) return table;
  }
  return null;
}

const nativeFocusGroup = () => typeof HTMLElement !== 'undefined' && 'focusGroup' in HTMLElement.prototype;
const enabledItems = (list: HTMLElement | null) => Array.from(list?.querySelectorAll<HTMLElement>('button:not(:disabled)') ?? []);

/** Open state for a table menu and the props for its trigger: a pointer
 * open leaves focus on the trigger, a keyboard open (Enter, Space, arrows)
 * enters the menu. `openAt` opens it at a point instead, such as a
 * right-click on the table, with focus in the menu; render `point` for it
 * to anchor to. */
export function useTableMenu() {
  const [open, setOpen] = useState(false);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  const [pointAnchor, setPointAnchor] = useState<HTMLSpanElement | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  const enter = useRef<'first' | 'last' | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const trigger = {
    ref: setAnchor,
    'aria-haspopup': 'menu' as const,
    'aria-expanded': open,
    onClick: (e: MouseEvent<HTMLButtonElement>) => {
      enter.current = e.detail === 0 ? 'first' : null;
      setAt(null);
      setOpen((o) => !o);
    },
    onKeyDown: (e: KeyboardEvent<HTMLButtonElement>) => {
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      e.preventDefault();
      // Already open from a pointer: focus moves in now, as no open follows.
      if (open) {
        const items = enabledItems(list.current);
        (e.key === 'ArrowUp' ? items.at(-1) : items[0])?.focus();
        return;
      }
      enter.current = e.key === 'ArrowUp' ? 'last' : 'first';
      setAt(null);
      setOpen(true);
    },
  };
  const close = useCallback(() => { setOpen(false); setAt(null); }, []);
  /** Opens at a viewport point with focus on the first item; focus
   * returns to `from` on close. */
  const openAt = useCallback((x: number, y: number, from: HTMLElement | null = null) => {
    opener.current = from;
    enter.current = 'first';
    setAt({ x, y });
    setOpen(true);
  }, []);
  const point = <span ref={setPointAnchor} aria-hidden="true"
    style={{ position: 'fixed', inlineSize: 0, blockSize: 0, pointerEvents: 'none', left: at?.x ?? 0, top: at?.y ?? 0 }} />;
  const menu = {
    open, enter, list, onClose: close,
    anchor: at ? pointAnchor : anchor,
    ...(at ? { align: 'start' as const, restore: () => opener.current, manual: true } : {}),
  };
  return { open, setOpen, anchor, trigger, openAt, point, menu, atPoint: !!at };
}

/** Both tables use one gear. A right-click on empty felt goes straight to the game commands. */
export function TableSettingsMenu({ control, menuAt, table, gameplay, shortcuts, game, context = [...shortcuts, ...game] }: {
  control: ReturnType<typeof useTableMenu>;
  menuAt?: RefObject<((x: number, y: number) => void) | null> | undefined;
  table: readonly TableMenuItem[];
  gameplay: readonly TableMenuItem[];
  shortcuts: readonly TableMenuItem[];
  game: readonly TableMenuItem[];
  context?: readonly TableMenuItem[];
}) {
  const { openAt, atPoint, trigger, point, menu, anchor } = control;
  useEffect(() => {
    if (!menuAt) return;
    menuAt.current = (x, y) => {
      const active = anchor?.ownerDocument.activeElement;
      openAt(x, y, active instanceof HTMLElement ? active : null);
    };
    return () => { menuAt.current = null; };
  }, [menuAt, openAt, anchor]);
  const groups = { Table: table, Gameplay: gameplay, Shortcuts: shortcuts, 'This game': game };
  const items = Object.entries(groups).flatMap(([label, rows]): TableMenuItem[] =>
    rows.length ? [{ kind: 'heading', id: label.replace(' ', '-'), label }, ...rows] : []);
  return <>
    <TableBarButton icon="gear" label="Settings" {...trigger} />
    {point}
    <TableMenu label={atPoint ? 'Game' : 'Settings'} {...menu} variant={atPoint ? undefined : 'settings'}
      items={atPoint ? context : items} />
  </>;
}

/** Keep occasional actions in the same keyboard order, resetting on dismissal. */
function Disclosure({ label, children, ...props }: React.ComponentPropsWithoutRef<'button'> & { label: string }) {
  const [open, setOpen] = useState(false);
  return <>
    <button {...props} role="menuitem" className={styles.menuItem} aria-expanded={open} onClick={() => setOpen(!open)}>
      {label}<TableBarIcon name="down" className={styles.disclosure} />
    </button>
    {open && <div role="group" aria-label={label} className={styles.disclosed}>{children}</div>}
  </>;
}

/** A menu in the top layer by its anchor (native focusgroup, or one legacy
 * ARIA menu), with toggles, switches and one-of-a-set rows besides
 * commands. Commands close it; toggles and choices keep it open so the
 * change shows, except Enter on a toggle (APG). The `settings` variant sets
 * rows under sentence-case headings with each control at the row's end. */
export function TableMenu({ label, items, open, anchor, enter, list: shared, onClose, align = 'end', placement = 'below',
  variant, narrow, className, note, restore, manual }: {
  label: string;
  items: readonly TableMenuItem[];
  open: boolean;
  anchor: HTMLElement | null;
  /** Set before opening from the keyboard: focus enters the menu. */
  enter: { current: 'first' | 'last' | null };
  /** The item list, shared with the trigger so arrows reach an open menu. */
  list?: RefObject<HTMLDivElement | null> | undefined;
  onClose: () => void;
  align?: 'start' | 'end' | 'center' | undefined;
  placement?: 'below' | 'above' | undefined;
  variant?: 'settings' | undefined;
  /** A short menu of a few choices, with no room for a row label. */
  narrow?: boolean | undefined;
  className?: string | undefined;
  /** A line of plain text above the items, such as why a save failed. */
  note?: ReactNode;
  /** Where focus returns after a keyboard open; where it was by default. */
  restore?: (() => HTMLElement | null) | undefined;
  /** Dismiss by hand, not natively: a menu a right-click opens would close
   * on that button's release (Firefox), as the press began outside it. */
  manual?: boolean | undefined;
}) {
  const own = useRef<HTMLDivElement>(null);
  const list = shared ?? own;
  const id = useId();
  const native = nativeFocusGroup();
  const enabled = () => enabledItems(list.current);
  /** Where a keyboard open came from; null after a pointer's. */
  const origin = useRef<Element | null>(null);

  useEffect(() => {
    if (!open) return;
    const to = enter.current, page = list.current?.ownerDocument;
    enter.current = null;
    origin.current = to && page && page.activeElement !== page.body ? page.activeElement : null;
    // A first row of choices is entered at the current one, so a second Space
    // changes nothing.
    const [first] = enabled(), current = first?.role === 'menuitemradio' ? first.parentElement?.querySelector<HTMLElement>('[aria-checked="true"]') : null;
    if (to) (to === 'last' ? enabled().at(-1) : current ?? first)?.focus();
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  /** Focus returns to where a keyboard open came from. A pointer's menu
   * leaves none behind, and a command from a menu off the table returns it
   * to the table, so Space never presses the menu's button again. */
  function finish(reason?: 'outside' | 'escape' | 'command') {
    onClose();
    if (reason === 'outside') return;
    const table = reason === 'command' && anchor && !anchor.closest('[data-play-table]') ? tableNear(anchor) : null;
    const back = table ?? (origin.current && (restore?.() ?? origin.current)) as HTMLElement | null;
    if (back) back.focus({ preventScroll: true });
    else (anchor?.ownerDocument.activeElement as HTMLElement | null)?.blur();
  }

  /** A command whose one key cap is a letter or digit takes that key. */
  function keyed(e: Pick<KeyboardEvent<HTMLElement>['nativeEvent'], 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'preventDefault'>): boolean {
    const letter = !e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1 ? e.key.toLowerCase() : null;
    const item = letter && items.find((item): item is Extract<TableMenuItem, { kind: 'action' }> =>
      item.kind === 'action' && !item.disabled && item.keys?.length === 1 && item.keys[0]!.toLowerCase() === letter);
    if (!item) return false;
    e.preventDefault(); finish('command'); item.onSelect();
    return true;
  }
  // Opened by pointer, focus stays on the anchor, or nowhere once the table
  // lets go of a clicked button (useSpaceAction): its keys still choose,
  // and the arrows still enter.
  const keyedRef = useRef(keyed);
  keyedRef.current = keyed;
  useEffect(() => {
    if (!open || !anchor) return;
    const page = anchor.ownerDocument;
    const down = (e: KeyboardEvent<HTMLElement>['nativeEvent']) => {
      if (e.target !== anchor && e.target !== page.body || e.defaultPrevented || e.isComposing || keyedRef.current(e)) return;
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      e.preventDefault();
      enabledItems(list.current).at(e.key === 'ArrowUp' ? -1 : 0)?.focus();
    };
    page.addEventListener('keydown', down);
    return () => page.removeEventListener('keydown', down);
  }, [open, anchor]);

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.defaultPrevented || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
    if (e.key === 'Tab') { (restore?.() ?? anchor)?.focus(); onClose(); return; }
    if (keyed(e)) return;
    if (native && ['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    const els = enabled(), i = els.indexOf(e.currentTarget.ownerDocument.activeElement as HTMLElement);
    const next = e.key === 'ArrowDown' ? (i + 1) % els.length : e.key === 'ArrowUp' ? (i - 1 + els.length) % els.length
      : e.key === 'Home' ? 0 : e.key === 'End' ? els.length - 1 : -1;
    if (next < 0) return;
    e.preventDefault();
    els[next]?.focus();
  }

  const itemProps = (disabled?: boolean) => ({
    type: 'button' as const,
    tabIndex: native ? undefined : -1,
    disabled,
    onPointerMove: (e: PointerEvent<HTMLButtonElement>) => { if (!disabled) e.currentTarget.focus({ preventScroll: true }); },
  });
  const toggle = (onToggle: () => void) => ({
    onKeyDown: (e: KeyboardEvent) => { if (e.key === ' ') { e.preventDefault(); onToggle(); } },
    onClick: (e: MouseEvent) => { onToggle(); if (e.detail === 0) setTimeout(() => finish(), 300); },
  });

  return (
    <MenuPopover anchor={anchor} open={open} onClose={finish} align={align} placement={placement} manual={manual}
      variant={variant} narrow={narrow} className={className}>
      {note && <p className={styles.menuNote}>{note}</p>}
      <div ref={list} id={id} {...({ focusgroup: 'menu nomemory' } as Record<string, string>)} role="menu"
        aria-label={label} className={styles.menu} onKeyDown={onKeyDown}>
        {sections(items).map((section) => section.heading ? (
          // A heading names its rows as a group; it is not a menu item.
          <div key={section.heading.id} role="group" aria-labelledby={`${id}-${section.heading.id}`} className={styles.menuGroup}>
            <p id={`${id}-${section.heading.id}`} className={styles.heading} aria-hidden="true">{section.heading.label}</p>
            {section.items.map(row)}
          </div>
        ) : section.items.map(row))}
      </div>
    </MenuPopover>
  );

  function row(item: TableMenuItem) {
    return <Fragment key={item.id}>
          {item.kind === 'separator' ? <hr className={styles.menuRule} />
            : item.kind === 'heading' ? null
            : item.kind === 'disclosure' ? (
              <Disclosure {...itemProps()} label={item.label}>{item.items.map(row)}</Disclosure>
            ) : item.kind === 'action' ? (
              <button {...itemProps(item.disabled)} role="menuitem" className={styles.menuItem}
                data-tall={item.sub != null || undefined} onClick={() => { if (!item.stays) finish('command'); item.onSelect(); }}>
                {item.media != null && <span className={styles.media}>{item.media}</span>}
                {lines(item.label, item.sub)}
                {item.detail != null && <span className={styles.detail} data-tone={item.detailTone}>{item.detail}</span>}
                {item.keys && <TableKeys keys={item.keys} />}
              </button>
            ) : item.kind === 'text' ? (
              <div className={styles.menuRow} data-text="">
                {item.media != null && <span className={styles.media}>{item.media}</span>}
                {lines(item.label, item.sub)}
              </div>
            ) : item.kind === 'button' ? (
              <div className={styles.menuEnd}>
                <button {...itemProps(item.disabled)} role="menuitem" className={styles.menuButton}
                  onClick={() => { finish('command'); item.onSelect(); }}>{item.label}</button>
              </div>
            ) : item.kind === 'choice' ? (
              <button {...itemProps()} role="menuitemradio" aria-checked={item.checked} className={styles.menuItem}
                onClick={() => { finish('command'); item.onSelect(); }}>
                <span className={styles.slot} />{item.label}
              </button>
            ) : item.kind === 'check' ? (
              <button {...itemProps()} role="menuitemcheckbox" aria-checked={item.checked} className={styles.menuItem} {...toggle(item.onToggle)}>
                <span className={styles.slot} />{item.label}
              </button>
            ) : item.kind === 'switches' ? (
              <div className={styles.switchRow}>
                {item.label}
                {item.options.map(option => (
                  <button key={option.name} {...itemProps()} role="menuitemcheckbox" aria-label={option.name}
                    aria-checked={option.checked} title={option.title} className={styles.menuItem} onClick={option.onToggle}>
                    <span className={styles.switch} />
                  </button>
                ))}
              </div>
            ) : item.kind === 'switch' ? (
              <button {...itemProps(item.disabled)} role="menuitemcheckbox" aria-checked={item.checked} className={styles.menuItem}
                data-tall={item.sub != null || undefined} {...(item.stays ? { onClick: item.onToggle } : toggle(item.onToggle))}>
                {lines(item.label, item.sub)}<span className={styles.switch} />
              </button>
            ) : (
              <div className={styles.menuRow}>
                <span id={`${id}-${item.id}`}>{item.label}</span>
                <span role="group" aria-labelledby={`${id}-${item.id}`} className={styles.seg}>
                  {item.options.map((o) => (
                    <button key={o.value} {...itemProps(item.disabled)} role="menuitemradio" aria-checked={o.value === item.value}
                      className={styles.segOption} onClick={() => item.onChange(o.value)}>{o.label}</button>
                  ))}
                </span>
              </div>
            )}
        </Fragment>;
  }
}

/** A row's label, with its quiet second line when it has one. */
function lines(label: ReactNode, sub: ReactNode) {
  return sub == null ? label : <span className={styles.lines}><span>{label}</span><span className={styles.sub}>{sub}</span></span>;
}

type Heading = Extract<TableMenuItem, { kind: 'heading' }>;
/** Items split at headings: each heading takes the rows after it up to the
 * next separator or heading. Other rows stand alone. */
function sections(items: readonly TableMenuItem[]) {
  const out: { heading?: Heading; items: TableMenuItem[] }[] = [];
  let group: { heading: Heading; items: TableMenuItem[] } | undefined;
  for (const item of items) {
    if (item.kind === 'heading') out.push(group = { heading: item, items: [] });
    else if (group && item.kind !== 'separator') group.items.push(item);
    else { group = undefined; out.push({ items: [item] }); }
  }
  return out;
}

// Fallback panels share one Escape stack per document, keyed by a registered
// symbol so the host's own layers (multiverse `ui/internal.ts`) join it: one
// Escape closes only the topmost surface.
const ESCAPE_LAYERS = Symbol.for('mtg.escapeLayers');
function escapeLayersOf(doc: object): (() => void)[] {
  const owner = doc as { [ESCAPE_LAYERS]?: (() => void)[] };
  return owner[ESCAPE_LAYERS] ??= [];
}

/** Where a box of `size` goes beside `anchor` in a viewport of `view`: the
 * preferred side if it fits, else the opposite side if that fits or has
 * more room, clamped inside the viewport. */
function placeNear(anchor: DOMRect, size: { width: number; height: number }, view: { width: number; height: number },
  prefer: 'below' | 'above', align: 'start' | 'end' | 'center'): { left: number; top: number } {
  const gap = 4, margin = 8;
  const below = view.height - margin - (anchor.bottom + gap), above = anchor.top - gap - margin;
  const side = prefer === 'below'
    ? below < size.height && (above >= size.height || above > below) ? 'above' : 'below'
    : above < size.height && (below >= size.height || below > above) ? 'below' : 'above';
  const top = side === 'below' ? anchor.bottom + gap : anchor.top - gap - size.height;
  const left = align === 'end' ? anchor.right - size.width : align === 'center' ? anchor.left + (anchor.width - size.width) / 2 : anchor.left;
  const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(v, Math.max(lo, hi)));
  return { left: clamp(left, margin, view.width - size.width - margin), top: clamp(top, margin, view.height - size.height - margin) };
}

/** A panel by its anchor in the top layer: anchor-positioned where CSS
 * supports it, measured otherwise. Native light dismiss closes it where the
 * browser knows its source; elsewhere an outside press or Escape does.
 * `onClose` says `outside` when focus has left both panel and anchor. */
function MenuPopover({ anchor, open, onClose, placement, align, manual, variant, narrow, className, children }: {
  anchor: HTMLElement | null;
  open: boolean;
  onClose: (reason?: 'outside' | 'escape') => void;
  placement: 'below' | 'above';
  align: 'start' | 'end' | 'center';
  manual?: boolean | undefined;
  variant?: 'settings' | undefined;
  narrow?: boolean | undefined;
  className?: string | undefined;
  children: ReactNode;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const anchorName = `--game-menu-${useId().replace(/[^a-zA-Z0-9_-]/g, '')}`;
  const nativePopover = typeof HTMLElement !== 'undefined' && Object.hasOwn(HTMLElement.prototype, 'popover');
  // Native light dismiss treats a button's <label> as outside its source;
  // labelled triggers keep manual dismissal while still in the top layer.
  const labelledAnchor = typeof HTMLButtonElement !== 'undefined' && anchor instanceof HTMLButtonElement && !!anchor.labels?.length;
  const nativeDismiss = nativePopover && !manual && !labelledAnchor && typeof ToggleEvent !== 'undefined' && 'source' in ToggleEvent.prototype;
  const anchored = nativePopover && typeof CSS !== 'undefined' && CSS.supports('position-area: block-end');
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const closeRef = useRef(onClose);
  useLayoutEffect(() => { closeRef.current = onClose; });

  useLayoutEffect(() => {
    if (!open || !anchor || !panel.current) { setPos(null); return; }
    const el = panel.current, doc = el.ownerDocument, view = doc.defaultView;
    const previousAnchor = anchor.style.getPropertyValue('anchor-name');
    if (anchored) anchor.style.setProperty('anchor-name', [previousAnchor, anchorName].filter(Boolean).join(', '));
    // beforetoggle keeps controlled state in step before another input can
    // reopen a natively dismissed panel; toggle is queued too late.
    const onToggle = (event: Event) => {
      if ((event as ToggleEvent).newState !== 'closed') return;
      const focused = doc.activeElement;
      closeRef.current(focused === anchor || (focused !== null && el.contains(focused)) ? 'escape' : 'outside');
    };
    el.addEventListener('beforetoggle', onToggle);
    if (nativePopover) (el.showPopover as (options: { source: HTMLElement }) => void)({ source: anchor });
    const place = () => {
      if (anchored || !view) return;
      const { width, height } = el.getBoundingClientRect();
      setPos(placeNear(anchor.getBoundingClientRect(), { width, height }, { width: view.innerWidth, height: view.innerHeight }, placement, align));
    };
    place();
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(place);
    observer?.observe(el);
    observer?.observe(anchor);
    view?.addEventListener('resize', place);
    view?.addEventListener('scroll', place, true);
    return () => {
      el.removeEventListener('beforetoggle', onToggle);
      observer?.disconnect();
      view?.removeEventListener('resize', place);
      view?.removeEventListener('scroll', place, true);
      if (nativePopover && el.matches(':popover-open')) el.hidePopover();
      if (anchored) {
        if (previousAnchor) anchor.style.setProperty('anchor-name', previousAnchor);
        else anchor.style.removeProperty('anchor-name');
      }
    };
  }, [open, anchor, placement, align, anchored, nativePopover, anchorName]);

  useEffect(() => {
    const el = panel.current;
    if (!open || nativeDismiss || !el) return;
    const doc = el.ownerDocument;
    const onDown = (e: Event) => {
      const t = e.target as Node;
      // The anchor toggles the panel itself; closing here would reopen it.
      if (el.contains(t) || anchor?.contains(t)) return;
      if (anchor instanceof HTMLButtonElement && Array.from(anchor.labels ?? []).some((l) => l.contains(t))) {
        e.preventDefault();
        return;
      }
      closeRef.current('outside');
    };
    const close = () => closeRef.current('escape');
    const escapeLayers = escapeLayersOf(doc);
    escapeLayers.push(close);
    const onKey = (e: Event) => {
      const k = e as Event & { isComposing: boolean; keyCode: number; key: string };
      if (k.isComposing || k.keyCode === 229 || k.key !== 'Escape' || escapeLayers.at(-1) !== close) return;
      k.preventDefault(); k.stopImmediatePropagation(); close();
    };
    doc.addEventListener('pointerdown', onDown);
    doc.addEventListener('keydown', onKey, true);
    return () => {
      const index = escapeLayers.indexOf(close);
      if (index >= 0) escapeLayers.splice(index, 1);
      doc.removeEventListener('pointerdown', onDown);
      doc.removeEventListener('keydown', onKey, true);
    };
  }, [open, anchor, nativeDismiss]);

  if (!open || !anchor) return null;
  return (
    <div ref={panel} popover={nativePopover ? (nativeDismiss ? 'auto' : 'manual') : undefined}
      data-placement={placement} data-align={align} data-anchored={anchored || undefined}
      data-variant={variant} data-narrow={narrow || undefined}
      className={`${styles.menuPanel} ${className ?? ''}`}
      onKeyDown={(event) => {
        // Keep Escape inside without cancelling the browser's own dismissal.
        if (event.key === 'Escape' && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) event.stopPropagation();
      }}
      style={anchored ? { positionAnchor: anchorName } as CSSProperties : pos ? { left: pos.left, top: pos.top } : { left: 0, top: 0, opacity: 0 }}>
      {children}
    </div>
  );
}
