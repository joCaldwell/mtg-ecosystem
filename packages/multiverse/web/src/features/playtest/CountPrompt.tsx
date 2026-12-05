import { useEffect, useRef, type ReactNode } from "react";
import { Button, Icon, IconButton } from "../../ui/index.ts";
import styles from "./CountPrompt.module.css";

const QUICK = [1, 2, 3, 4, 5, 6, 7] as const;
const MAX = 1000;

/** How many cards to draw, mill or look at, in a small popover beside the
 * library: a number picks and confirms at once; the field takes any other
 * count, with Enter confirming. Keys typed here stay here; Escape and a
 * pointer outside close it, except on `keep` (its opener, which toggles it). */
export function CountPrompt({ title, verb, value, disabled, onChange, onSubmit, onClose, max = MAX, field, head, foot, keep }: {
  title: string;
  /** The confirm button and the field's name: "Draw", "Mill" or "Look". */
  verb: string;
  /** The largest count, such as the cards in a stack. */
  max?: number;
  /** The field's spoken name, when not "Number of cards to <verb>". */
  field?: string;
  value: string;
  disabled: boolean;
  onChange: (value: string) => void;
  onSubmit: (count: number) => void;
  onClose: (escaped: boolean) => void;
  /** Shown above the numbers, such as a choice of verb. */
  head?: ReactNode;
  /** Shown below the field, such as one-click actions. */
  foot?: ReactNode;
  /** A selector for elements whose press does not close it. */
  keep?: string;
}) {
  const root = useRef<HTMLFormElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  const kept = useRef(keep);
  kept.current = keep;
  useEffect(() => {
    input.current?.focus({ preventScroll: true });
    input.current?.select();
    const outside = (e: PointerEvent) => {
      const target = e.target as Element;
      if (root.current?.contains(target) || (kept.current && target.closest?.(kept.current))) return;
      close.current(false);
    };
    document.addEventListener("pointerdown", outside, true);
    return () => document.removeEventListener("pointerdown", outside, true);
  }, []);
  const n = Number(value);
  const ok = Number.isInteger(n) && n >= 1 && n <= max;
  const step = (delta: number) => onChange(String(Math.min(max, Math.max(1, (Number.isInteger(n) ? n : 0) + delta))));
  return (
    <form ref={root} className={styles.prompt} role="dialog" aria-label={title}
      onSubmit={(e) => { e.preventDefault(); if (ok && !disabled) onSubmit(n); }}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") { e.preventDefault(); onClose(true); }
      }}>
      {head}
      <div className={styles.quick}>
        {QUICK.filter((q) => q <= max).map((q) => <button key={q} type="button" className={styles.number} data-current={q === n || undefined}
          disabled={disabled} onClick={() => onSubmit(q)}>{q}</button>)}
      </div>
      <div className={styles.custom}>
        <IconButton size="sm" label="One fewer" disabled={!ok || n <= 1} onClick={() => step(-1)}><Icon name="minus" /></IconButton>
        <input ref={input} className={styles.field} type="number" min={1} max={max} inputMode="numeric"
          aria-label={field ?? `Number of cards to ${verb.toLowerCase()}`} value={value}
          onChange={(e) => onChange(e.target.value)} onFocus={(e) => e.currentTarget.select()} />
        <IconButton size="sm" label="One more" disabled={ok && n >= max} onClick={() => step(1)}><Icon name="plus" /></IconButton>
        <Button size="sm" variant="primary" type="submit" disabled={disabled || !ok}>{ok ? `${verb} ${n}` : verb}</Button>
      </div>
      {foot}
    </form>
  );
}
