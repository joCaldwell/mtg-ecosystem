import { useEffect, useRef } from 'react';
import { float } from './FloatPanel.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayManaSymbol, PlayManaText } from './PlayMana.tsx';
import { PlayManaOrbit } from './PlayManaOrbit.tsx';
import { MANA_NAMES, spokenMana, type PlayManaColor } from './play-model.ts';
import styles from './PlayMana.module.css';

export interface PlayManaChoice {
  mana: readonly PlayManaColor[];
  /** What else the host says the option costs or does; empty for a plain production. */
  label: string;
  choose: () => void;
}

/** Offered productions, ordered by need, in the table's card overlay. When
 * every option is one symbol, each a different one, and does the same besides, they show as an
 * Orbit that says it once; otherwise (costs, restrictions, effects, bundles, repeats) as Float
 * rows. Each unrepeated single symbol is also its key. `label` names rows
 * that are not mana: the panel itself then takes focus, so no stray key picks one. */
export function PlayManaChooser({ choices, amount, label }: {
  choices: readonly PlayManaChoice[]; amount?: string | undefined; label?: string | undefined;
}) {
  const count = amount === '1' ? undefined : amount;
  const panel = useRef<HTMLDivElement>(null);
  const shortcut = (choice: PlayManaChoice) => choice.mana.length === 1 &&
    choices.filter((other) => other.mana.length === 1 && other.mana[0] === choice.mana[0]).length === 1 ? choice.mana[0] : undefined;
  useEffect(() => {
    const owner = panel.current!.ownerDocument;
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.repeat || e.ctrlKey || e.altKey || e.metaKey ||
        (e.target as Element)?.closest('input, textarea, [contenteditable], dialog, [role="menu"]')) return;
      const match = choices.find((choice) => shortcut(choice) === e.key.toUpperCase());
      if (match) { e.preventDefault(); match.choose(); }
    };
    owner.addEventListener('keydown', key);
    return () => owner.removeEventListener('keydown', key);
  }, [choices]);
  useEffect(() => { if (label) panel.current!.focus({ preventScroll: true }); }, [label]);
  const says = choices[0]?.label ?? '', orbit = choices.every((choice) => choice.label === says && shortcut(choice));
  return <div ref={panel} className={orbit ? undefined : `${float.surface} ${styles.chooser}`} role={orbit ? undefined : 'group'}
    aria-label={orbit ? undefined : label ?? 'Mana options'} tabIndex={label ? -1 : undefined}>
    {orbit ? <PlayManaOrbit count={count} says={says && says[0]!.toUpperCase() + says.slice(1)} options={choices.map((choice) => ({ mana: choice.mana[0]!, choose: choice.choose }))} />
      : choices.map((choice, i) => {
        const key = shortcut(choice);
        return <button type="button" key={i} className={float.row} autoFocus={!i && !label} aria-keyshortcuts={key}
          aria-label={spokenMana([count, ...choice.mana.map((color) => `{${color}}`), choice.label].filter(Boolean).join(' '))} onClick={choice.choose}>
          {choice.mana.length > 0 && <span className={styles.chooserMana}>{count}{choice.mana.map((color, j) => <PlayManaSymbol key={j} symbol={color} />)}</span>}
          <span className={`${float.label} ${styles.chooserLabel}`}><PlayManaText text={choice.label} /></span>{key && <kbd className={float.kbd}>{key}</kbd>}
        </button>;
      })}
  </div>;
}

/** "Any combination of colours" (CR 106.1a) in the same overlay: a count per
 * offered colour, what is left of the host's total, and Confirm once nothing
 * is. The host owns the total, the colours and each cap; this only adds up.
 * Letters add one, Shift+letter takes one back, Enter confirms when complete;
 * while it is open no other table key acts. */
export function PlayManaSplit({ title, total, colors, counts, max, onCount, onConfirm, disabled }: {
  title: string;
  total: number;
  colors: readonly PlayManaColor[];
  counts: readonly number[];
  /** Each colour's cap; the total when absent. */
  max?: readonly (number | undefined)[] | undefined;
  onCount: (index: number, count: number) => void;
  onConfirm: () => void;
  disabled?: boolean | undefined;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const left = total - counts.reduce((n, c) => n + c, 0);
  const cap = (i: number) => Math.min(max?.[i] ?? total, counts[i]! + left);
  const step = (i: number, by: 1 | -1) => {
    const next = counts[i]! + by;
    if (!disabled && next >= 0 && next <= cap(i)) onCount(i, next);
  };
  const complete = left === 0 && !disabled;
  const live = useRef({ step, complete, onConfirm });
  live.current = { step, complete, onConfirm };
  useEffect(() => {
    const owner = panel.current!.ownerDocument;
    // Capture, ahead of the table's own keys: a letter here never also acts there.
    const key = (e: KeyboardEvent) => {
      const target = e.target as Element | null;
      if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey || e.isComposing || owner.querySelector('dialog[open]')
        || target?.closest?.('input, textarea, [contenteditable]')) return;
      const at = e.key.length === 1 ? colors.indexOf(e.key.toUpperCase() as PlayManaColor) : -1;
      const inside = !!target && panel.current!.contains(target);
      // Enter on a control outside the panel (the bar's Cancel, a menu) stays that control's.
      const control = !inside && !!target?.closest?.('button, a[href], select, summary, [role^="menuitem"], [role="option"], [role="button"], [role="tab"], [role="checkbox"], [role="switch"]');
      if (at >= 0) live.current.step(at, e.shiftKey ? -1 : 1);
      else if (e.key === 'Enter') {
        if (control || (!inside && !live.current.complete)) return;
        if (live.current.complete) live.current.onConfirm();
      } else if (!(e.key.length === 1 && e.key !== ' ')) return;
      e.preventDefault();
      e.stopPropagation();
    };
    owner.addEventListener('keydown', key, true);
    return () => owner.removeEventListener('keydown', key, true);
  }, [colors]);
  return <div ref={panel} className={`${float.surface} ${styles.chooser} ${styles.split}`} role="group" aria-label={title}>
    <div className={styles.splitHead}><span className={styles.splitTitle}>{title}</span>
      <span className={styles.splitLeft} role="status">{left} left</span></div>
    {colors.map((color, i) => {
      const count = counts[i] ?? 0, name = MANA_NAMES[color];
      return <div key={color} className={`${float.line} ${styles.splitRow}`}>
        <button type="button" className={styles.splitColor} autoFocus={!i} aria-keyshortcuts={color} aria-label={`Add one ${name}`}
          disabled={disabled || count >= cap(i)} onClick={() => step(i, 1)}>
          <PlayManaSymbol symbol={color} state={count ? 'on' : 'owed'} /><kbd className={float.kbd}>{color}</kbd>
        </button>
        <span className={float.stepper}>
          <button type="button" aria-label={`Remove one ${name}`} aria-keyshortcuts={`Shift+${color}`} disabled={disabled || count <= 0}
            onClick={() => step(i, -1)}><PlayIcon name="minus" /></button>
          <span className={float.value} aria-label={`${name}: ${count}`}>{count}</span>
          <button type="button" aria-label={`Add one ${name}`} disabled={disabled || count >= cap(i)}
            onClick={() => step(i, 1)}><PlayIcon name="plus" /></button>
        </span>
      </div>;
    })}
    <button type="button" className={`${float.go} ${styles.splitGo}`} aria-keyshortcuts="Enter" disabled={!complete} onClick={onConfirm}>Confirm</button>
  </div>;
}
