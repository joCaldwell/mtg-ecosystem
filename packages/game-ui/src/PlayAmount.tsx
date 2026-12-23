import { type KeyboardEvent } from 'react';
import { usePlay } from './play-context.ts';
import type { PlayAmountStep } from './play-adapter.ts';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayAmount.module.css';

const STEP_KEYS: Readonly<Record<string, 1 | -1>> = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 };

/** An amount on a card, such as damage assigned to a blocker or how many of
 * its stack are chosen: one Tab stop that the arrow keys step, with − and +
 * for a pointer. It moves nothing under it. A stack's number opens its picker
 * by a click or Enter; while none is chosen it says what a click on the stack takes. */
export function PlayAmount({ id, group, step }: { id: string; group: readonly string[]; step: PlayAmountStep }) {
  const { adapter } = usePlay();
  const { pile } = step, take = pile?.take;
  const by = (delta: 1 | -1) => { if (delta > 0 ? step.up : step.down) adapter.stepAmount?.(id, delta, group); };
  const type = pile && (() => adapter.typeAmount?.(id, group));
  // Arrows step. Escape keeps a split's amount and the board shown, but takes a
  // stack's last step back; Space goes no further than the bar's primary action.
  const key = (e: KeyboardEvent) => {
    const delta = STEP_KEYS[e.key], typing = type && e.key === 'Enter';
    if (!delta && !typing && (e.key !== 'Escape' || pile) && e.key !== ' ') return;
    e.preventDefault(); e.stopPropagation();
    if (typing) type(); else if (delta) by(delta);
  };
  // A press leaves the focus where it was, so Space still confirms after it.
  const button = (delta: 1 | -1) => take === undefined && <button type="button" tabIndex={-1} aria-hidden="true" disabled={!(delta > 0 ? step.up : step.down)}
    onMouseDown={(e) => e.preventDefault()} onClick={() => by(delta)}><PlayIcon name={delta > 0 ? 'plus' : 'minus'} /></button>;
  return <span className={styles.room} data-play-amount="" data-pile={pile ? '' : undefined}>
    <span className={styles.amount} data-zero={step.value === '0' || undefined} data-take={take !== undefined ? '' : undefined}
      onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
      {button(-1)}
      <span className={styles.value} role="spinbutton" tabIndex={0} aria-label={step.label} aria-valuenow={Number(step.value)}
        aria-valuetext={pile?.said ?? step.value} title={pile && 'Type a number'} onKeyDown={key} onClick={type}>
        {take === undefined ? step.value : <><span className={styles.word}>Choose </span>{take}</>}</span>
      {button(1)}
    </span>
  </span>;
}
