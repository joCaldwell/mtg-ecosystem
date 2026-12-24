import { useEffect, useRef, useState, type ReactNode } from 'react';
import { float } from './FloatPanel.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './TablePrompts.module.css';

const QUICK = [1, 2, 3, 4, 5, 6, 7] as const;

type CountPromptProps = {
  title: string;
  verb: string;
  onSubmit: (count: number) => void;
  onClose: (escaped: boolean) => void;
} & ({
  /** The table overlay handles outside presses. Starts with `start`, else the whole stack. */
  stepper?: false;
  max: number;
  min?: 0;
  start?: number;
  /** Whether `max` is all there are; absent, it is. */
  all?: boolean;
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

/** A Float panel: its title and ×, quick numbers that confirm immediately
 * (All too, for a group of more than seven), then − n + and the go button,
 * which Enter and Space in the number press. */
export function CountPrompt(props: CountPromptProps) {
  const { title, verb, max = 1000, onSubmit, onClose, stepper } = props;
  const { min = 1, start = max, all = true } = stepper ? {} : props;
  const [draft, setDraft] = useState(String(start));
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
  const ok = Number.isInteger(n) && n >= min && n <= max;
  const step = (delta: number) => onChange(String(Math.min(max, Math.max(min, (Number.isInteger(n) ? n : 0) + delta))));
  return <form ref={root} className={`${float.surface} ${styles.prompt}`} role="dialog" aria-label={title}
    onSubmit={(e) => { e.preventDefault(); if (ok && !disabled) onSubmit(n); }}
    onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Escape') { e.preventDefault(); onClose(true); } }}>
    <div className={float.head}>
      <span className={float.title}>{title}</span>
      <button type="button" className={float.close} aria-label="Close" tabIndex={-1} onClick={() => onClose(true)}>×</button>
    </div>
    {stepper && props.head}
    <div className={float.chips}>
      {QUICK.filter((q) => q <= max).map((q) => <button key={q} type="button" data-current={q === n || undefined}
        disabled={disabled} onClick={() => onSubmit(q)}>{q}</button>)}
      {!stepper && max > QUICK.length && <button type="button" data-current={max === n || undefined} onClick={() => onSubmit(max)}>{all ? 'All' : max}</button>}
    </div>
    <div className={float.line}>
      <span className={float.stepper}>
        <button type="button" aria-label="One fewer" title="One fewer" disabled={!ok || n <= min} onClick={() => step(-1)}><PlayIcon name="minus" /></button>
        <input ref={input} type="number" min={min} max={max} inputMode="numeric"
          aria-label={stepper ? props.field ?? `Number of cards to ${verb.toLowerCase()}` : `${title}: how many`}
          value={value} onChange={(e) => onChange(e.target.value)} onFocus={(e) => e.currentTarget.select()}
          onKeyDown={(e) => { if (e.key === ' ') { e.preventDefault(); if (!e.repeat) e.currentTarget.form!.requestSubmit(); } }} />
        <button type="button" aria-label="One more" title="One more" disabled={ok && n >= max} onClick={() => step(1)}><PlayIcon name="plus" /></button>
      </span>
      <button type="submit" className={float.go} disabled={disabled || !ok}>{ok ? `${verb} ${n}` : verb}</button>
    </div>
    {stepper && props.foot}
  </form>;
}
