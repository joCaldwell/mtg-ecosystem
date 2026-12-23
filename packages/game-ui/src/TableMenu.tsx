import {
  useCallback, useEffect, useId, useRef, useState,
  type KeyboardEvent, type MouseEvent, type ReactNode, type RefObject,
} from 'react';
import { MenuPopover } from './MenuPopover.tsx';
import { TableBarButton } from './TableBar.tsx';
import { sections, TableMenuRow, type TableMenuItem } from './TableMenuRow.tsx';
import styles from './TableBar.module.css';

export type { TableMenuItem } from './TableMenuRow.tsx';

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
            {section.items.map((item) => <TableMenuRow key={item.id} item={item} menuId={id} native={native} finish={finish} />)}
          </div>
        ) : section.items.map((item) => <TableMenuRow key={item.id} item={item} menuId={id} native={native} finish={finish} />))}
      </div>
    </MenuPopover>
  );
}
