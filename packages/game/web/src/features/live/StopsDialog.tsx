import { useEffect, useId, useRef } from 'react';
import { STOP_STEPS, stepName, type PriorityStops, type StopStep, type TurnStep } from '../../decisions/priority-stops.ts';
import styles from './StopsDialog.module.css';

/** Every phase stop on both sides of the turn, from Settings. A lit step
 * keeps priority there with an empty stack; an unlit one is passed for the
 * player. Changes apply at once; Escape or Done closes it. */
export function StopsDialog({ stops, current, onToggle, onClose }: {
  readonly stops: PriorityStops;
  /** The step now, on its side of the turn. */
  readonly current: { readonly side: keyof PriorityStops; readonly step: TurnStep } | null;
  readonly onToggle: (side: keyof PriorityStops, step: StopStep) => void;
  readonly onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const el = dialog.current;
    if (el && !el.open) el.showModal();
  }, []);
  const row = (side: keyof PriorityStops, name: string) => {
    const here = current?.side === side ? current.step : null;
    return <div className={styles.row} role="group" aria-labelledby={`${id}-${side}`}>
      <span id={`${id}-${side}`} className={styles.side}>{name}</span>
      <span className={styles.steps}>
        {STOP_STEPS.map((step) => {
          const on = stops[side].includes(step);
          return <button key={step} type="button" className={styles.step} aria-pressed={on}
            aria-current={here === step ? 'step' : undefined} title={`${stepName(step)}: ${on ? 'stop here' : 'pass with an empty stack'}`}
            onClick={() => onToggle(side, step)}>{stepName(step)}</button>;
        })}
      </span>
    </div>;
  };
  return <dialog ref={dialog} className={styles.dialog} aria-labelledby={`${id}-title`} onClose={onClose}
    onCancel={(e) => { e.preventDefault(); onClose(); }}>
    <h2 id={`${id}-title`} className={styles.title}>Stops</h2>
    <p className={styles.lead}>A lit step keeps priority for you there; the rest pass for you while the stack is empty.</p>
    {row('own', 'Your turn')}
    {row('others', "Others' turns")}
    <div className={styles.actions}><button type="button" className={styles.done} onClick={onClose}>Done</button></div>
  </dialog>;
}
