import { useId, useLayoutEffect, useRef, useState } from 'react';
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
 * returns focus to the anchor. */
export function PlayCounterPanel({ title, keywords, anchor, rows, suggestions, onStep, toggles = [], onToggle, onOther, onClose, readOnly = false }: {
  title: string;
  keywords?: string;
  /** Totals only, without steppers, such as a defeated seat's. */
  readOnly?: boolean;
  /** The opener, or the card it edits: the panel sits beside it, and Escape returns focus to it. */
  anchor: HTMLElement;
  rows: readonly PlayBadge[];
  /** Known names for "Other counter"; a typed label is sent as its key. */
  suggestions?: readonly { readonly key: string; readonly label: string }[] | undefined;
  onStep?: ((key: string, delta: number) => void) | undefined;
  toggles?: readonly PlayToggle[];
  onToggle?: ((key: string) => void) | undefined;
  onOther?: ((name: string) => void) | undefined;
  onClose: () => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const escaped = useRef(false);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const list = useId();
  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    if (!element.matches(':popover-open')) element.showPopover();
    const view = element.ownerDocument.defaultView, box = element.getBoundingClientRect(), at = anchor.getBoundingClientRect();
    const width = view?.innerWidth ?? box.right, height = view?.innerHeight ?? box.bottom, gap = 8;
    const right = at.right + gap, left = at.left - gap - box.width;
    const fitsRight = right + box.width <= width - gap, fitsLeft = left >= gap;
    // The side of the anchor's row with fewer cards, so it covers fewer.
    const row = anchor.closest('[data-play-row], [data-play-hand]');
    let before = 0, after = 0;
    for (const card of row?.querySelectorAll('[data-play-card]') ?? []) {
      const r = card.getBoundingClientRect(), c = r.left + r.width / 2;
      if (c < at.left) before++;
      else if (c > at.right) after++;
    }
    const preferLeft = before < after;
    const x = preferLeft && fitsLeft ? left : fitsRight ? right : fitsLeft ? left : Math.max(gap, width - box.width - gap);
    const y = Math.max(gap, Math.min(at.top, height - box.height - gap));
    setPosition({ left: x, top: y });
    (element.querySelector<HTMLElement>('button:not(:disabled)') ?? element).focus({ preventScroll: true });
  }, [anchor]);
  return <div ref={root} popover="auto" className={styles.panel} data-play-popup="" role="dialog" aria-label={title} tabIndex={-1}
    data-read-only={readOnly || undefined}
    style={position ?? { visibility: 'hidden' }}
    onToggle={(e) => {
      if (e.newState !== 'closed') return;
      if (escaped.current && anchor.isConnected) anchor.focus({ preventScroll: true });
      onClose();
    }}
    onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Escape') escaped.current = true; }}
    onContextMenu={(e) => e.preventDefault()}>
    <div className={styles.heading}>{title}</div>
    {keywords && <div className={styles.keywords}>{keywords}</div>}
    <ul className={styles.rows}>
      {rows.map((row) => {
        const name = row.short || row.label;
        const value = row.value ?? 0;
        // Exact string totals and rows the host keeps are shown, not stepped.
        const exact = typeof value === 'string' || row.adjustable === false;
        return <li key={row.key} className={styles.row} data-zero={amountIsZero(value) || undefined}>
          <span className={styles.name}>{row.icon && <PlayIcon name={row.icon} className={styles.icon} />}{name}</span>
          {!readOnly && <button type="button" className={styles.step} aria-label={`Remove one: ${row.label}`} disabled={!onStep || exact || value <= 0}
            onClick={() => onStep?.(row.key, -1)}><PlayIcon name="minus" /></button>}
          <span className={styles.value} aria-label={`${row.label}: ${value}`}>{value}</span>
          {!readOnly && <button type="button" className={styles.step} aria-label={`Add one: ${row.label}`} disabled={!onStep || exact}
            onClick={() => onStep?.(row.key, 1)}><PlayIcon name="plus" /></button>}
        </li>;
      })}
    </ul>
    {onOther && <form className={styles.other} onSubmit={(e) => {
      e.preventDefault();
      const input = e.currentTarget.elements.namedItem('name') as HTMLInputElement | null;
      const value = input?.value.trim();
      if (!value) return;
      const known = suggestions?.find((s) => s.label.toLowerCase() === value.toLowerCase() || s.key === value);
      onOther(known?.key ?? value);
      input!.value = '';
    }}>
      <input name="name" aria-label="Other counter name" placeholder="Other counter" autoComplete="off" spellCheck={false}
        list={suggestions?.length ? list : undefined} />
      {suggestions && suggestions.length > 0 && <datalist id={list}>{suggestions.map((s) => <option key={s.key} value={s.label} />)}</datalist>}
      <button type="submit">Add</button>
    </form>}
    {toggles.length > 0 && <div className={styles.toggles}>
      {toggles.map((t) => <button key={t.key} type="button" className={styles.toggle} aria-pressed={t.active} disabled={!onToggle}
        onClick={() => onToggle?.(t.key)}>{t.icon && <PlayIcon name={t.icon} />}{t.label}</button>)}
    </div>}
  </div>;
}
