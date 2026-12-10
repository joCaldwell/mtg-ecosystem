import { useEffect, useId, useRef, useState } from 'react';
import styles from './LiveTableParts.module.css';

const QUICK = [1, 2, 3, 4, 5, 6, 7] as const;

/** How many of a dropped stack attack, as the playtester asks: a number
 * picks at once; the field takes any other count up to the stack. */
export function LiveCountPrompt({ title, verb, max, onSubmit, onClose }: {
  readonly title: string;
  readonly verb: string;
  readonly max: number;
  readonly onSubmit: (count: number) => void;
  readonly onClose: () => void;
}) {
  const [value, setValue] = useState(String(max));
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => { input.current?.focus({ preventScroll: true }); input.current?.select(); }, []);
  const n = Number(value);
  const ok = Number.isInteger(n) && n >= 1 && n <= max;
  return <form className={styles.prompt} role="dialog" aria-label={title}
    onSubmit={(e) => { e.preventDefault(); if (ok) onSubmit(n); }}
    onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Escape') { e.preventDefault(); onClose(); } }}>
    <div className={styles.quick}>
      {QUICK.filter((q) => q <= max).map((q) => <button key={q} type="button" className={styles.number} data-current={q === n || undefined}
        onClick={() => onSubmit(q)}>{q}</button>)}
    </div>
    <div className={styles.custom}>
      <input ref={input} className={styles.field} type="number" min={1} max={max} inputMode="numeric" aria-label={title}
        value={value} onChange={(e) => setValue(e.target.value)} />
      <button type="submit" className={styles.go} disabled={!ok}>{ok ? `${verb} ${n}` : verb}</button>
    </div>
  </form>;
}

const KEYS: readonly { readonly title: string; readonly keys: readonly (readonly [string, string])[] }[] = [
  { title: 'Turn', keys: [['Space', 'Pass priority, or the highlighted choice'], ['Hold Ctrl', 'Full control: stop at every priority']] },
  { title: 'Table', keys: [['0', 'Show your board'], ['1–5', "Show that seat's board"], ['Shift', 'Show the other face'], ['Esc', 'Close a menu or viewer']] },
  { title: 'Cards', keys: [['Click', 'Choose what core offers'], ['Right-click', "The card's choices"], ['Drag', 'Attack a seat, block an attacker, play from hand']] },
  { title: 'Help', keys: [['?', 'This list']] },
];

/** The live table's keys, from `?`, as the playtester's hotkey sheet. */
export function LiveKeysDialog({ onClose }: { readonly onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => { const el = dialog.current; if (el && !el.open) el.showModal(); }, []);
  return <dialog ref={dialog} className={styles.keys} aria-labelledby={`${id}-title`} onClose={onClose} onCancel={(e) => { e.preventDefault(); onClose(); }}>
    <h2 id={`${id}-title`} className={styles.keysTitle}>Keyboard shortcuts</h2>
    {KEYS.map((group) => <section key={group.title}>
      <h3 className={styles.group}>{group.title}</h3>
      <dl className={styles.list}>{group.keys.map(([key, label]) => <div key={key} className={styles.entry}>
        <dt><kbd className={styles.kbd}>{key}</kbd></dt><dd>{label}</dd>
      </div>)}</dl>
    </section>)}
    <footer className={styles.foot}><button type="button" className={styles.go} onClick={onClose}>Done</button></footer>
  </dialog>;
}
