import { type KeyboardEvent } from 'react';
import { usePlay } from './play-context.ts';
import type { PlayAmountStep } from './play-adapter.ts';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayAmount.module.css';

const STEP_KEYS: Readonly<Record<string, 1 | -1>> = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 };

/** A split's amount on a card, such as damage assigned to a blocker: one
 * Tab stop that the arrow keys step, with − and + for a pointer. It moves
 * nothing under it. */
export function PlayAmount({ id, step }: { id: string; step: PlayAmountStep }) {
  const { adapter } = usePlay();
  const by = (delta: 1 | -1) => { if (delta > 0 ? step.up : step.down) adapter.stepAmount?.(id, delta); };
  // Arrows step; Escape keeps the amount and the board shown; Space does not
  // reach the bar's primary action.
  const key = (e: KeyboardEvent) => {
    const delta = STEP_KEYS[e.key];
    if (!delta && e.key !== 'Escape' && e.key !== ' ') return;
    e.preventDefault(); e.stopPropagation();
    if (delta) by(delta);
  };
  return <span className={styles.amount} data-play-amount="" data-zero={step.value === '0' || undefined}
    onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
    <button type="button" tabIndex={-1} aria-hidden="true" disabled={!step.down} onClick={() => by(-1)}><PlayIcon name="minus" /></button>
    <span className={styles.value} role="spinbutton" tabIndex={0} aria-label={step.label} aria-valuenow={Number(step.value)}
      aria-valuetext={step.value} onKeyDown={key}>{step.value}</span>
    <button type="button" tabIndex={-1} aria-hidden="true" disabled={!step.up} onClick={() => by(1)}><PlayIcon name="plus" /></button>
  </span>;
}
