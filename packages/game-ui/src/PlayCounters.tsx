import { useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { FloatPanel, float } from './FloatPanel.tsx';
import { amountIsZero, type PlayBadge } from './play-model.ts';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayCounters.module.css';

export interface PlayToggle {
  readonly key: string;
  readonly label: string;
  readonly icon?: PlayBadge['icon'];
  readonly active: boolean;
}

/** A small top-layer panel of counters, each with -/+ on its row, and
 * optionally designations and a named "Other" counter with suggestions.
 * Controls the host does not offer stay visible and disabled. It sits beside
 * its anchor on the side of its row with fewer cards, flipping at the
 * window's edge, and never covers it; Escape
 * returns focus to its opener. */
export function PlayCounterPanel({ title, keywords, anchor, opener = anchor, rows, suggestions, onStep, toggles = [], onToggle, onOther, onClose, readOnly = false, children }: {
  title: string;
  keywords?: string;
  /** Totals only, without steppers, such as a defeated seat's. */
  readOnly?: boolean;
  /** The opener, or the card it edits: the panel sits beside it. */
  anchor: HTMLElement;
  /** What opened it, if not the anchor: Escape returns focus to it. */
  opener?: HTMLElement | undefined;
  rows: readonly PlayBadge[];
  /** Known names for "Other counter"; a typed label is sent as its key. */
  suggestions?: readonly { readonly key: string; readonly label: string }[] | undefined;
  onStep?: ((key: string, delta: number) => void) | undefined;
  toggles?: readonly PlayToggle[];
  onToggle?: ((key: string) => void) | undefined;
  onOther?: ((name: string) => void) | undefined;
  onClose: () => void;
  /** More of what the panel is about, after its counters. */
  children?: ReactNode;
}) {
  const root = useRef<HTMLDivElement>(null);
  const escaped = useRef(false);
  const list = useId();
  // The side of the anchor's row with fewer cards, so it covers fewer.
  const [prefer] = useState(() => {
    const at = anchor.getBoundingClientRect(), row = anchor.closest('[data-play-row], [data-play-hand]');
    let before = 0, after = 0;
    for (const card of row?.querySelectorAll('[data-play-card]') ?? []) {
      const r = card.getBoundingClientRect(), c = r.left + r.width / 2;
      if (c < at.left) before++;
      else if (c > at.right) after++;
    }
    return before < after ? 'left' as const : 'right' as const;
  });
  useLayoutEffect(() => {
    (root.current?.querySelector<HTMLElement>('button:not(:disabled):not([aria-label="Close"])') ?? root.current)?.focus({ preventScroll: true });
  }, []);
  return <FloatPanel panelRef={root} popover="auto" role="dialog" aria-label={title} tabIndex={-1} className={styles.panel}
    data-read-only={readOnly || undefined} source={() => anchor.getBoundingClientRect()} prefer={prefer}
    title={title} onDismiss={() => { escaped.current = true; root.current?.hidePopover(); }}
    onToggle={(e) => {
      if (e.newState !== 'closed') return;
      if (escaped.current && opener.isConnected) opener.focus({ preventScroll: true });
      onClose();
    }}
    onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Escape') escaped.current = true; }}
    onContextMenu={(e) => e.preventDefault()}>
    {keywords && <div className={styles.keywords}>{keywords}</div>}
    <ul className={styles.rows}>
      {rows.map((row) => {
        const name = row.short || row.label;
        const value = row.value ?? 0;
        // Exact string totals and rows the host keeps are shown, not stepped.
        const exact = typeof value === 'string' || row.adjustable === false;
        return <li key={row.key} className={float.line} data-zero={amountIsZero(value) || undefined}>
          <span className={styles.name}>{row.icon && <PlayIcon name={row.icon} className={styles.icon} />}{name}</span>
          {readOnly ? <span className={float.value} aria-label={`${row.label}: ${value}`}>{value}</span> : <span className={float.stepper}>
            <button type="button" aria-label={`Remove one: ${row.label}`} disabled={!onStep || exact || value <= 0}
              onClick={() => onStep?.(row.key, -1)}><PlayIcon name="minus" /></button>
            <span className={float.value} aria-label={`${row.label}: ${value}`}>{value}</span>
            <button type="button" aria-label={`Add one: ${row.label}`} disabled={!onStep || exact}
              onClick={() => onStep?.(row.key, 1)}><PlayIcon name="plus" /></button>
          </span>}
        </li>;
      })}
    </ul>
    {children}
    {onOther && <><hr className={float.rule} /><form className={float.line} onSubmit={(e) => {
      e.preventDefault();
      const input = e.currentTarget.elements.namedItem('name') as HTMLInputElement | null;
      const value = input?.value.trim();
      if (!value) return;
      const known = suggestions?.find((s) => s.label.toLowerCase() === value.toLowerCase() || s.key === value);
      onOther(known?.key ?? value);
      input!.value = '';
    }}>
      <input name="name" className={float.field} aria-label="Other counter name" placeholder="Other counter" autoComplete="off" spellCheck={false}
        list={suggestions?.length ? list : undefined} />
      {suggestions && suggestions.length > 0 && <datalist id={list}>{suggestions.map((s) => <option key={s.key} value={s.label} />)}</datalist>}
      <button type="submit" className={float.go}>Add</button>
    </form></>}
    {toggles.length > 0 && <><hr className={float.rule} /><div className={`${float.chips} ${styles.toggles}`}>
      {toggles.map((t) => <button key={t.key} type="button" aria-pressed={t.active} disabled={!onToggle}
        onClick={() => onToggle?.(t.key)}>{t.icon && <PlayIcon name={t.icon} />}{t.label}</button>)}
    </div></>}
  </FloatPanel>;
}
