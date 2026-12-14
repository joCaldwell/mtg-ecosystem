import { useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react';
import { FloatPanel, float } from './FloatPanel.tsx';
import { useDismiss } from './play-dismiss.ts';
import styles from './FloatSelect.module.css';

export interface FloatOption<T extends string> { readonly value: T; readonly label: string }

/** A table dropdown in place of a native `<select>`: a button showing the
 * current choice and one chevron that turns while open, and a `FloatPanel`
 * menu below it where the current choice wears a check. Arrows, Home and
 * End move; Enter or Space picks; Escape or Tab closes back to the button. */
export function FloatSelect<T extends string>({ label, value, options, onChange, className }: {
  label: string;
  value: T;
  options: readonly FloatOption<T>[];
  onChange: (value: T) => void;
  className?: string | undefined;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  // A value no option offers any more (the last card of a filtered type left) still shows as itself.
  const shown = options.find((option) => option.value === value)?.label ?? value;
  return <>
    <button ref={button} type="button" className={`${styles.trigger} ${className ?? ''}`} aria-label={`${label}: ${shown}`} aria-haspopup="menu"
      aria-expanded={open} onClick={() => setOpen(!open)} onKeyDown={(e) => {
        if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
        e.preventDefault();
        setOpen(true);
      }}>
      <span>{shown}</span>
      <svg className={styles.chevron} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth={1.4} strokeLinecap="round"
        strokeLinejoin="round" aria-hidden="true" focusable="false"><path d="M4 6l4 4 4-4" /></svg>
    </button>
    {open && <Menu label={label} value={value} options={options} opener={button.current}
      onPick={(next) => { if (next !== value) onChange(next); }} onClose={(inside) => {
        setOpen(false);
        if (inside) button.current?.focus({ preventScroll: true });
      }} />}
  </>;
}

function Menu<T extends string>({ label, value, options, opener, onPick, onClose }: {
  label: string;
  value: T;
  options: readonly FloatOption<T>[];
  opener: HTMLButtonElement | null;
  onPick: (value: T) => void;
  onClose: (inside: boolean) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const items = () => Array.from(list.current?.querySelectorAll<HTMLElement>('[role="menuitemradio"]') ?? []);
  useLayoutEffect(() => {
    (items().find((item) => item.getAttribute('aria-checked') === 'true') ?? items()[0] ?? root.current)?.focus({ preventScroll: true });
  }, []);
  useDismiss(root, () => onClose(false), { toggle: opener, anchor: opener, exclusive: true });
  function keyDown(e: KeyboardEvent<HTMLDivElement>) {
    e.stopPropagation();
    if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); onClose(true); return; }
    const all = items(), at = all.indexOf(e.target as HTMLElement);
    const next = e.key === 'ArrowDown' ? (at + 1) % all.length : e.key === 'ArrowUp' ? (at - 1 + all.length) % all.length
      : e.key === 'Home' ? 0 : e.key === 'End' ? all.length - 1 : -1;
    if (next < 0 || !all.length) return;
    e.preventDefault();
    all[next]?.focus();
  }
  return <FloatPanel panelRef={root} tabIndex={-1} prefer="below" className={styles.menu} onKeyDown={keyDown}
    source={() => opener?.getBoundingClientRect() ?? { left: 0, right: 0, top: 0, bottom: 0 }}>
    <ul role="menu" aria-label={label} ref={list}>
      {options.map((option) => <li key={option.value}>
        <button type="button" role="menuitemradio" tabIndex={-1} aria-checked={option.value === value} className={float.row}
          onClick={() => { onPick(option.value); onClose(true); }}>
          <span className={float.label}>{option.label}</span>
          <svg className={styles.check} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth={1.6} strokeLinecap="round"
            strokeLinejoin="round" aria-hidden="true" focusable="false"><path d="M3.5 8.5l3 3 6-7" /></svg>
        </button>
      </li>)}
    </ul>
  </FloatPanel>;
}
