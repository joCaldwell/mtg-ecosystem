import { Fragment, useEffect, useRef, useState } from 'react';
import { TableDecisionBar } from '@multiverse/game-ui';
import { seatName } from '../../presentation/seat-names.ts';
import type { View } from '../../presentation/live-printings.ts';
import { clockText, waitClock, waitedFor, waitKey, type Clock, type Company } from './company.ts';
import styles from './WaitingBar.module.css';

export interface Waiting { readonly seat: number; readonly online: boolean; readonly start: number }
/** A shorter wait shows nothing, so quick answers never flash a bar. */
const SHOW_AFTER_MS = 2_000;

/** The people the table waits for and since when, once that is worth saying. */
export function useWaiting(view: View, company: Company | undefined, cursor: string, over: boolean): readonly Waiting[] {
  const waited = company && !over ? waitedFor(view, company) : [];
  const clocks = useRef(new Map<number, Clock>()), opened = useRef(cursor);
  clocks.current = new Map(waited.map((person) => [person.seat, waitClock(clocks.current.get(person.seat),
    waitKey(view, person.seat, cursor), person, company!.at, Date.now(), opened.current === cursor)]));
  const key = waited.map(({ seat }) => seat).join();
  const [shown, setShown] = useState('');
  useEffect(() => {
    setShown('');
    if (!key) return;
    const timer = setTimeout(() => setShown(key), SHOW_AFTER_MS);
    return () => clearTimeout(timer);
  }, [key]);
  return key && (view.setup || shown === key) ? waited.map(({ seat, online }) => ({ seat, online, start: clocks.current.get(seat)!.start })) : [];
}

/** "Maya 0:42", each person with their own clock, and whether they are away. */
export function WaitingFor({ people }: { people: readonly Waiting[] }) {
  const [now, setNow] = useState(Date.now);
  const first = people[0]?.start ?? 0;
  useEffect(() => {
    const timer = setTimeout(() => setNow(Date.now()), 1_000 - (Math.max(0, Date.now() - first) % 1_000));
    return () => clearTimeout(timer);
  }, [now, first]);
  return <>{people.map(({ seat, online, start }, i) => <Fragment key={seat}>{i > 0 && ', '}
    <span className={styles.person}>{seatName(seat)} <span className={styles.clock}>{clockText(Math.max(now, start) - start)}</span>{!online && ' · away'}</span></Fragment>)}</>;
}

/** Who the table waits for, in the decision bar's place while the viewer has nothing to decide. */
export function WaitingBar({ people }: { people: readonly Waiting[] }) {
  return <TableDecisionBar label="Waiting" layoutKey={`waiting:${people.map(({ seat, online }) => `${seat}${online}`).join()}`}
    name="Waiting for" prompt={<WaitingFor people={people} />} stack />;
}
