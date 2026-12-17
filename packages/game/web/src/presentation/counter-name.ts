import type { VisibleTableEvent } from '@multiverse/game-server-sdk';

type Counter = Extract<VisibleTableEvent, { kind: 'counters_changed' }>['counter'];
/** A counter kind as the table names it: "+1/+1", "-1/-1", "flying", "oil". */
export function counterName(counter: Counter): string {
  switch (counter.counter) {
    case 'plus_one_plus_one': return '+1/+1';
    case 'minus_one_minus_one': return '-1/-1';
    case 'keyword': return counter.keyword.replaceAll('_', ' ');
    case 'named': return counter.name;
    default: return counter.counter;
  }
}
