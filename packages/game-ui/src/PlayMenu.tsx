import { useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react';
import { FloatPanel, float } from './FloatPanel.tsx';
import { useDismiss } from './play-dismiss.ts';
import { PlayManaText } from './PlayMana.tsx';
import type { PlayMenuItem } from './play-adapter.ts';
import { spokenMana } from './play-model.ts';

const ITEM = ':scope > li > [role="menuitem"]:not(:disabled), :scope > li > [data-menu-input] input';

function focusables(menu: HTMLElement | null): HTMLElement[] {
  return menu ? Array.from(menu.querySelectorAll<HTMLElement>(ITEM)) : [];
}

/** A card or seat menu in a `FloatPanel` beside its card (or at the
 * pointer): a deeper list drills into the same panel with Back, and
 * one-line entries open in place. Focus returns to the card unless the menu
 * was dismissed outside, or by Escape after a pointer opened it: Space then
 * goes on instead of pressing the card or button again. */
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
  const list = useRef<HTMLUListElement>(null);
  const closed = useRef(false);
  // Read before focus enters the menu.
  const [byKeyboard] = useState(() => !!returnFocus?.matches(':focus-visible'));
  // The open path of deeper lists, by item id; empty at the top.
  const [path, setPath] = useState<readonly string[]>([]);
  const [entry, setEntry] = useState<string | null>(null);
  // After Back or leaving an entry, focus returns to the item it came from.
  const refocus = useRef<string | null>(null);
  let shown = items, title = label;
  for (const id of path) {
    const next = shown.find((item) => item.id === id);
    if (!next?.items) break;
    shown = next.items;
    title = next.label;
  }
  useLayoutEffect(() => {
    const element = root.current;
    // An open entry focuses its own field.
    if (!element || entry) return;
    const back = refocus.current && list.current?.querySelector<HTMLElement>(`[data-item="${CSS.escape(refocus.current)}"]`);
    refocus.current = null;
    if (!back) element.scrollTop = 0;
    // With nothing enabled, the menu itself takes focus, so its keys (Escape, Tab) still close it.
    (back || focusables(list.current)[0] || element).focus({ preventScroll: true });
    if (back) back.scrollIntoView({ block: 'nearest' });
  }, [path, entry]);
  function close(how: 'outside' | 'inside') {
    if (closed.current) return;
    closed.current = true;
    const element = root.current;
    if (element?.matches(':popover-open')) element.hidePopover();
    if (how === 'inside' && returnFocus?.isConnected) returnFocus.focus({ preventScroll: true });
    onClose(how === 'inside');
  }
  function back() {
    if (!path.length) return;
    refocus.current = path.at(-1)!;
    setEntry(null);
    setPath(path.slice(0, -1));
  }
  function open(id: string) { setEntry(null); setPath([...path, id]); }
  // A manual popover: native light dismiss would close a menu that a
  // right-click opened on press as soon as the button is released. One
  // table menu is open at a time; scrolling what holds its opener closes it.
  useDismiss(root, () => close('outside'), {
    toggle: returnFocus?.hasAttribute('aria-haspopup') ? returnFocus : null, anchor: returnFocus, exclusive: true,
  });
  function keyDown(e: KeyboardEvent<HTMLDivElement>) {
    e.stopPropagation();
    const target = e.target as HTMLElement, typing = target.tagName === 'INPUT';
    if (e.key === 'Tab') { e.preventDefault(); close('inside'); return; }
    if (e.key === 'Escape') {
      e.preventDefault();
      if (typing && entry) { refocus.current = entry; setEntry(null); return; }
      if (path.length) back(); else close(byKeyboard ? 'inside' : 'outside');
      return;
    }
    if (e.key === 'ArrowLeft' && !typing && path.length) { e.preventDefault(); back(); return; }
    const all = focusables(list.current), index = all.indexOf(target);
    const next = e.key === 'ArrowDown' ? (index + 1) % all.length : e.key === 'ArrowUp' ? (index - 1 + all.length) % all.length
      : e.key === 'Home' && !typing ? 0 : e.key === 'End' && !typing ? all.length - 1 : -1;
    if (next < 0 || !all.length) return;
    e.preventDefault();
    all[next]?.focus();
  }
  return <FloatPanel panelRef={root} tabIndex={-1} layoutKey={path.join('/')} title={title} onBack={path.length ? back : undefined}
    onDismiss={() => close('inside')} onKeyDown={keyDown} onContextMenu={(e) => e.preventDefault()}
    source={() => beside ? { left: beside.left, right: beside.right, top: y, bottom: y } : { left: x, right: x, top: y, bottom: y }}>
    <ul ref={list} role="menu" aria-label={title} style={{ listStyle: 'none', margin: 0, padding: 0 }}>
      {shown.map((item) => {
        const sub = item.items && item.items.length > 0;
        const rule = item.separated ? <hr className={float.rule} /> : null;
        if (item.input && entry === item.id) {
          const input = item.input;
          return <li key={item.id}>{rule}
            <form data-menu-input="" className={float.line} style={{ paddingInlineStart: '.125rem' }} onSubmit={(e) => {
              e.preventDefault();
              const value = new FormData(e.currentTarget).get('value');
              if (typeof value === 'string' && (value.trim() || input.clears)) { input.onSubmit(value.trim()); close('inside'); }
            }}>
              <input name="value" className={float.field} aria-label={item.label} placeholder={input.placeholder} defaultValue={input.initial ?? ''}
                {...(input.number ? { type: 'number', min: 0, step: 1, inputMode: 'numeric' as const } : {})}
                autoComplete="off" spellCheck={false} ref={(el) => el?.focus({ preventScroll: true })} />
              <button type="submit" className={float.go}>{input.submitLabel}</button>
            </form>
          </li>;
        }
        return <li key={item.id}>{rule}
          <button type="button" role="menuitem" tabIndex={-1} disabled={item.disabled} data-tone={item.tone} data-item={item.id}
            className={float.row} title={item.title && spokenMana(item.title)} aria-haspopup={sub ? 'menu' : undefined}
            onClick={(e) => {
              if (sub) { open(item.id); return; }
              if (item.input) { setEntry(item.id); return; }
              item.onSelect?.();
              if (!item.keepOpen) close('inside');
              else e.currentTarget.focus();
            }}
            onKeyDown={(e) => {
              if (sub && (e.key === 'ArrowRight' || e.key === 'Enter' || e.key === ' ')) {
                e.preventDefault();
                e.stopPropagation();
                open(item.id);
              }
            }}>
            <span className={float.label}><PlayManaText text={item.label} />{item.input ? '…' : ''}</span>
            {item.detail && <span className={float.detail}>{item.detail}</span>}
            {item.hint && <kbd className={float.kbd}>{item.hint}</kbd>}
            {sub && <span className={float.kbd} aria-hidden="true">›</span>}
          </button>
        </li>;
      })}
    </ul>
  </FloatPanel>;
}
