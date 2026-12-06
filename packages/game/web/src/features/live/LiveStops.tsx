import type { ReactNode } from 'react';
import { STOP_STEPS, stepName, stepShort, yieldLabel, type PriorityMoment, type PriorityStops, type PriorityYield, type StopStep } from '../../decisions/priority-stops.ts';
import styles from './LiveStops.module.css';

/** The viewer's phase stops and yields. A lit step keeps priority there with
 * an empty stack; an unlit one is passed for the player. While a priority
 * decision is open, the yields it can take are offered here; each active
 * yield is one button that cancels it. */
export function LiveStops({ stops, moment, yields, offers, onToggle, onCancel, onYield, children }: {
  readonly stops: PriorityStops;
  /** The current step and whose turn it is, for marking the step. */
  readonly moment: PriorityMoment | null;
  /** Yields in force now. */
  readonly yields: readonly PriorityYield[];
  /** Yields the open priority decision can take; empty otherwise. */
  readonly offers: readonly PriorityYield[];
  readonly onToggle: (side: keyof PriorityStops, step: StopStep) => void;
  readonly onCancel: (y: PriorityYield) => void;
  readonly onYield: (y: PriorityYield) => void;
  /** The table's own toggles, at the bar's end. */
  readonly children?: ReactNode;
}) {
  const row = (side: keyof PriorityStops, name: string, title: string) => {
    const here = moment && moment.own === (side === 'own') ? moment.step : null;
    return <div className={styles.row} role="group" aria-label={title}>
      <span className={styles.side} aria-hidden="true">{name}</span>
      {STOP_STEPS.map((step) => {
        const on = stops[side].includes(step);
        return <button key={step} type="button" className={styles.step} aria-pressed={on} data-on={on || undefined}
          aria-current={here === step ? 'step' : undefined} title={`${stepName(step)}: ${on ? 'stop here' : 'pass with an empty stack'}`}
          aria-label={stepName(step)} onClick={() => onToggle(side, step)}>{stepShort(step)}</button>;
      })}
    </div>;
  };
  const key = (y: PriorityYield) => y.kind === 'object' ? `object:${y.id}` : y.kind;
  return <div className={styles.stops} aria-label="Priority stops and yields" role="region">
    <div className={styles.rows}>
      {row('own', 'You', 'Stops on your turn')}
      {row('others', 'Others', 'Stops on other turns')}
    </div>
    {(yields.length > 0 || offers.length > 0) && <div className={styles.yields}>
      {yields.map((y) => <button key={key(y)} type="button" className={styles.yield} data-active=""
        aria-label={`${yieldLabel(y)}. Cancel`} title="Cancel this yield" onClick={() => onCancel(y)}>
        <span>{yieldLabel(y)}</span><span className={styles.cancel} aria-hidden="true">Cancel</span>
      </button>)}
      {offers.length > 0 && <div className={styles.offers} role="group" aria-label="Yield priority">
        <span className={styles.side} aria-hidden="true">Yield</span>
        {offers.map((y) => <button key={key(y)} type="button" className={styles.yield} aria-label={offerLabel(y)} title={offerLabel(y)}
          onClick={() => onYield(y)}>{offerShort(y)}</button>)}
      </div>}
    </div>}
    {children && <div className={styles.tools}>{children}</div>}
  </div>;
}

function offerLabel(y: PriorityYield): string {
  if (y.kind === 'turn') return 'Yield until end of turn';
  if (y.kind === 'stack') return 'Yield until the stack is empty';
  return `Yield while ${y.name} is on the stack`;
}
function offerShort(y: PriorityYield): string {
  if (y.kind === 'turn') return 'End of turn';
  if (y.kind === 'stack') return 'Stack empty';
  return `${y.name} leaves`;
}
