import { useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react';
import { useDismiss } from './play-dismiss.ts';
import type { PlayMenuItem } from './play-model.ts';
import styles from './PlayMenu.module.css';

const ITEM = ':scope > li > [role="menuitem"]:not(:disabled), :scope > li > [data-menu-input] input';

function focusables(menu: HTMLElement | null): HTMLElement[] {
  return menu ? Array.from(menu.querySelectorAll<HTMLElement>(ITEM)) : [];
}

/** A pointer-positioned card menu in the top layer, with submenus and one-line
 * entries. Focus returns to the card unless the menu was dismissed outside. */
export function PlayMenu({ label, items, x, y, beside, returnFocus, onClose }: {
  label: string;
  items: readonly PlayMenuItem[];
  x: number;
  y: number;
  /** A card's sides: the menu opens past one of them, never over the card. */
  beside?: { readonly left: number; readonly right: number } | undefined;
  returnFocus: HTMLElement | null;
  /** `inside` is true when a choice or key in the menu closed it. */
  onClose: (inside: boolean) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState({ left: x, top: y });
  const closed = useRef(false);
  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    if (!element.matches(':popover-open')) element.showPopover();
    const view = element.ownerDocument.defaultView, box = element.getBoundingClientRect();
    const width = view?.innerWidth ?? box.right, height = view?.innerHeight ?? box.bottom;
    const left = beside && x + box.width > width - 8 && beside.left - box.width >= 8 ? beside.left - box.width
      : Math.max(8, Math.min(x, width - box.width - 8));
    setPosition({ left, top: Math.max(8, Math.min(y, height - box.height - 8)) });
    // With nothing enabled, the menu itself takes focus, so its keys (Escape, Tab) still close it.
    (focusables(element.querySelector<HTMLElement>('[role="menu"]'))[0] ?? element).focus({ preventScroll: true });
  }, [x, y, beside?.left]);
  function close(how: 'outside' | 'inside') {
    if (closed.current) return;
    closed.current = true;
    const element = root.current;
    if (element?.matches(':popover-open')) element.hidePopover();
    if (how === 'inside' && returnFocus?.isConnected) returnFocus.focus({ preventScroll: true });
    onClose(how === 'inside');
  }
  // A manual popover: native light dismiss would close a menu that a
  // right-click opened on press as soon as the button is released. One
  // table menu is open at a time; scrolling what holds its opener closes it.
  useDismiss(root, () => close('outside'), {
    toggle: returnFocus?.hasAttribute('aria-haspopup') ? returnFocus : null, anchor: returnFocus, exclusive: true,
  });
  return <div ref={root} popover="manual" tabIndex={-1} className={styles.menu} data-play-popup="" style={{ left: position.left, top: position.top }}
    onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Tab' || e.key === 'Escape') { e.preventDefault(); close('inside'); } }}
    onContextMenu={(e) => e.preventDefault()}>
    <div className={styles.heading}>{label}</div>
    <MenuList label={label} items={items} onDone={() => close('inside')} onEscape={() => close('inside')} />
  </div>;
}

function MenuList({ label, items, onDone, onEscape, onBack }: {
  label: string;
  items: readonly PlayMenuItem[];
  onDone: () => void;
  onEscape: () => void;
  onBack?: () => void;
}) {
  const list = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [entry, setEntry] = useState<string | null>(null);
  // Leaving a one-line entry with Escape returns focus to its item.
  const refocus = useRef<string | null>(null);
  function keyDown(e: KeyboardEvent<HTMLUListElement>) {
    if (e.currentTarget !== list.current) return;
    // Nested lists handle their own keys first.
    if ((e.target as HTMLElement).closest('ul') !== list.current) return;
    const all = focusables(list.current), index = all.indexOf(e.target as HTMLElement);
    const typing = (e.target as HTMLElement).tagName === 'INPUT';
    let next = -1;
    if (e.key === 'ArrowDown') next = (index + 1) % all.length;
    else if (e.key === 'ArrowUp') next = (index - 1 + all.length) % all.length;
    else if (e.key === 'Home' && !typing) next = 0;
    else if (e.key === 'End' && !typing) next = all.length - 1;
    else if (e.key === 'ArrowLeft' && onBack && !typing) { e.preventDefault(); e.stopPropagation(); onBack(); return; }
    else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      (onBack ?? onEscape)();
      return;
    } else return;
    e.preventDefault();
    e.stopPropagation();
    all[next]?.focus();
  }
  return <ul ref={list} role="menu" aria-label={label} className={styles.list} onKeyDown={keyDown}>
    {items.map((item) => {
      const sub = item.items && item.items.length > 0;
      if (item.input && entry === item.id) {
        const input = item.input;
        return <li key={item.id} data-separated={item.separated || undefined}>
          <form data-menu-input="" className={styles.entry} onSubmit={(e) => {
            e.preventDefault();
            const value = new FormData(e.currentTarget).get('value');
            if (typeof value === 'string' && value.trim()) { input.onSubmit(value.trim()); onDone(); }
          }}>
            <input name="value" aria-label={item.label} placeholder={input.placeholder} defaultValue={input.initial ?? ''}
              autoComplete="off" spellCheck={false} ref={(el) => el?.focus({ preventScroll: true })}
              onKeyDown={(e) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); refocus.current = item.id; setEntry(null); } }} />
            <button type="submit">{input.submitLabel}</button>
          </form>
        </li>;
      }
      return <li key={item.id} data-separated={item.separated || undefined} className={styles.row}
        onPointerEnter={() => setOpen(sub ? item.id : null)}>
        <button type="button" role="menuitem" tabIndex={-1} disabled={item.disabled} data-tone={item.tone}
          ref={(el) => { if (el && refocus.current === item.id) { refocus.current = null; el.focus({ preventScroll: true }); } }}
          aria-haspopup={sub ? 'menu' : undefined} aria-expanded={sub ? open === item.id : undefined}
          onClick={(e) => {
            if (sub) { setOpen(item.id); return; }
            if (item.input) { setEntry(item.id); return; }
            item.onSelect?.();
            if (!item.keepOpen) onDone();
            else e.currentTarget.focus();
          }}
          onKeyDown={(e) => {
            if (sub && (e.key === 'ArrowRight' || e.key === 'Enter' || e.key === ' ')) {
              e.preventDefault();
              e.stopPropagation();
              setOpen(item.id);
            }
          }}>
          <span className={styles.label}>{item.label}{item.input ? '…' : ''}</span>
          {item.detail && <span className={styles.detail}>{item.detail}</span>}
          {item.hint && <kbd className={styles.hint}>{item.hint}</kbd>}
          {sub && <span className={styles.chevron} aria-hidden="true">›</span>}
        </button>
        {sub && open === item.id && <Submenu label={item.label} items={item.items!} onDone={onDone} onEscape={onEscape}
          onBack={() => { setOpen(null); (list.current?.querySelector<HTMLElement>(`[aria-expanded="true"]`) ?? null)?.focus(); }} />}
      </li>;
    })}
  </ul>;
}

function Submenu({ label, items, onDone, onEscape, onBack }: {
  label: string;
  items: readonly PlayMenuItem[];
  onDone: () => void;
  onEscape: () => void;
  onBack: () => void;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const [flip, setFlip] = useState({ x: false, y: 0, max: 0 });
  useLayoutEffect(() => {
    const element = panel.current;
    if (!element) return;
    const view = element.ownerDocument.defaultView, box = element.getBoundingClientRect();
    const width = view?.innerWidth ?? box.right, height = view?.innerHeight ?? box.bottom;
    // Long lists such as "Attach to" scroll inside the viewport.
    const max = height - 16;
    setFlip({ x: box.right > width - 8, y: Math.max(8 - box.top, Math.min(0, height - 8 - Math.min(box.bottom, box.top + max))), max });
    const focused = element.ownerDocument.activeElement;
    // Keyboard opening moves into the submenu; pointer hover leaves focus alone.
    if (focused instanceof HTMLElement && focused.getAttribute('aria-expanded') === 'true') focusables(element.querySelector('ul'))[0]?.focus({ preventScroll: true });
  }, []);
  return <div ref={panel} className={styles.submenu} data-flip={flip.x || undefined}
    style={{ marginBlockStart: flip.y, ...(flip.max ? { maxBlockSize: flip.max, overflowY: 'auto' } : {}) }}>
    <MenuList label={label} items={items} onDone={onDone} onEscape={onEscape} onBack={onBack} />
  </div>;
}
