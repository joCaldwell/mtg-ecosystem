import { useEffect, useRef, useState, type ReactNode } from 'react';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './TablePrompts.module.css';

const QUICK = [1, 2, 3, 4, 5, 6, 7] as const;

type CountPromptProps = {
  title: string;
  verb: string;
  onSubmit: (count: number) => void;
  onClose: (escaped: boolean) => void;
} & ({
  /** The table overlay handles outside presses. Start with the whole stack. */
  stepper?: false;
  max: number;
} | {
  /** The host keeps the draft across changes of library action. */
  stepper: true;
  value: string;
  onChange: (value: string) => void;
  disabled: boolean;
  max?: number;
  field?: string;
  head?: ReactNode;
  foot?: ReactNode;
  /** A press on this opener toggles the panel itself. */
  keep?: string;
});

/** A quick number confirms immediately. Enter confirms the field instead. */
export function CountPrompt(props: CountPromptProps) {
  const { title, verb, max = 1000, onSubmit, onClose, stepper } = props;
  const [draft, setDraft] = useState(String(max));
  const value = stepper ? props.value : draft;
  const onChange = stepper ? props.onChange : setDraft;
  const disabled = stepper && props.disabled;
  const root = useRef<HTMLFormElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  const keep = stepper ? props.keep : undefined;
  useEffect(() => {
    input.current?.focus({ preventScroll: true });
    input.current?.select();
  }, []);
  useEffect(() => {
    const form = root.current;
    if (!stepper || !form) return;
    const outside = (e: PointerEvent) => {
      const target = e.target as Element;
      if (form.contains(target) || (keep && target.closest?.(keep))) return;
      close.current(false);
    };
    form.ownerDocument.addEventListener('pointerdown', outside, true);
    return () => form.ownerDocument.removeEventListener('pointerdown', outside, true);
  }, [stepper, keep]);

  const n = Number(value);
  const ok = Number.isInteger(n) && n >= 1 && n <= max;
  const step = (delta: number) => onChange(String(Math.min(max, Math.max(1, (Number.isInteger(n) ? n : 0) + delta))));
  return <form ref={root} className={styles.prompt} data-stepper={stepper || undefined} role="dialog" aria-label={title}
    onSubmit={(e) => { e.preventDefault(); if (ok && !disabled) onSubmit(n); }}
    onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Escape') { e.preventDefault(); onClose(true); } }}>
    {stepper && props.head}
    <div className={styles.quick}>
      {QUICK.filter((q) => q <= max).map((q) => <button key={q} type="button" className={styles.number} data-current={q === n || undefined}
        disabled={disabled} onClick={() => onSubmit(q)}>{q}</button>)}
    </div>
    <div className={styles.custom}>
      {stepper && <button type="button" className={styles.step} aria-label="One fewer" title="One fewer"
        disabled={!ok || n <= 1} onClick={() => step(-1)}><PlayIcon name="minus" /></button>}
      <input ref={input} className={styles.field} type="number" min={1} max={max} inputMode="numeric"
        aria-label={stepper ? props.field ?? `Number of cards to ${verb.toLowerCase()}` : title}
        value={value} onChange={(e) => onChange(e.target.value)} onFocus={stepper ? (e) => e.currentTarget.select() : undefined} />
      {stepper && <button type="button" className={styles.step} aria-label="One more" title="One more"
        disabled={ok && n >= max} onClick={() => step(1)}><PlayIcon name="plus" /></button>}
      <button type="submit" className={styles.go} disabled={disabled || !ok}>{ok ? `${verb} ${n}` : verb}</button>
    </div>
    {stepper && props.foot}
  </form>;
}
