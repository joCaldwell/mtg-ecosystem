import { Fragment, useEffect, useMemo, useRef, useState } from 'react';
import { TableAction, TableDecisionBar, type PlaySeat } from '@multiverse/game-ui';
import { seatName } from '../../presentation/seat-names.ts';
import { seatHandle, type View } from '../../presentation/live-printings.ts';
import { listNames } from './live-table-model.ts';
import { clockText, waitClock, waitedFor, waitKey, type Clock, type Company } from './company.ts';
import type { TableNudge } from './use-table-signals.ts';
import styles from './WaitingBar.module.css';

export interface Waiting { readonly seat: number; readonly online: boolean; readonly start: number; readonly siteStart?: number | undefined }
/** A shorter wait shows nothing, so quick answers never flash a bar. */
const SHOW_AFTER_MS = 2_000;
/** Nudge appears once the shown wait reaches 30 seconds. */
const NUDGE_AFTER_MS = 30_000;

/** The people the table waits for and since when, once that is worth saying. */
export function useWaiting(view: View, company: Company | undefined, cursor: string, over: boolean): readonly Waiting[] {
  const waited = company && !over ? waitedFor(view, company) : [];
  const clocks = useRef(new Map<number, Clock>()), opened = useRef(cursor), stood = useRef(false);
  // A paused game names nobody. Going on, the decision it stood at is one this page finds open, as after a reload.
  const stands = company?.people.length === 0;
  if (stands && !stood.current) opened.current = cursor;
  stood.current = stands;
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
  return key && (view.setup || shown === key) ? waited.map(({ seat, online, waited_ms }) => ({ seat, online, start: clocks.current.get(seat)!.start, ...(waited_ms !== undefined ? { siteStart: company!.at - waited_ms } : {}) })) : [];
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

export interface Away { readonly seat: number; readonly start: number; readonly passable: boolean }
/** Who is away while the viewer has nothing to decide (`idle`): whoever the table
 * waits for, and anyone who can be passed for, whose decision may be hidden. */
export function useAway(view: View, company: Company | undefined, idle: boolean): readonly Away[] {
  const waited = company && idle ? waitedFor(view, company) : [];
  const away = company && idle ? company.people.filter((person) => !person.online && (person.can_pass || waited.includes(person))) : [];
  const key = away.map(({ seat }) => seat).join();
  const [shown, setShown] = useState('');
  useEffect(() => {
    if (!key) return setShown('');
    const timer = setTimeout(() => setShown(key), SHOW_AFTER_MS);
    return () => clearTimeout(timer);
  }, [key]);
  const starts = useAwaySince(company);
  return key && shown === key ? away.map(({ seat, can_pass }) => ({ seat, start: starts.get(seat)!, passable: !!can_pass })) : [];
}

/** When each absent person's browser left, on this page's clock: held still between the site's answers. */
export function useAwaySince(company: Company | undefined): ReadonlyMap<number, number> {
  const starts = useRef<ReadonlyMap<number, number>>(new Map());
  return starts.current = new Map((company?.people ?? []).flatMap(({ seat, online, away_ms }) => {
    if (online) return [];
    const told = company!.at - (away_ms ?? 0), was = starts.current.get(seat);
    return [[seat, was !== undefined && Math.abs(was - told) < 3_000 ? was : told] as const];
  }));
}

/** What each person's seat says of who plays it, or that nobody does. */
export function useSeatNotes(company: Company | undefined, over: boolean): ReadonlyMap<string, Pick<PlaySeat, 'note'>> {
  const starts = useAwaySince(company);
  return useMemo(() => new Map(over ? [] : (company?.people ?? []).flatMap((person) => {
    const start = starts.get(person.seat);
    const note = person.gone || person.played_by === 'bot' ? { label: 'Bot plays on', view: 'Bot plays on' }
      : person.played_by === 'passive' ? { label: 'Table passes', view: 'Table passes' }
      : start !== undefined ? { label: 'Away', view: <>Away <Elapsed start={start} /></>, away: true } : null;
    return note ? [[seatHandle(person.seat), { note }] as const] : [];
  })), [company, over]);
}

/** The time since `start`, counting. */
export function Elapsed({ start }: { start: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setTimeout(() => setNow(Date.now()), 1_000 - (Math.max(0, Date.now() - start) % 1_000));
    return () => clearTimeout(timer);
  }, [now, start]);
  return <span className={styles.digits}>{clockText(Math.max(now, start) - start)}</span>;
}

/** "Pass for Maya": once pressed, it holds until they are back. */
export function PassFor({ seat, company }: { seat: number; company: Company | undefined }) {
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  return company?.pass ? <TableAction tone="quiet" busy={busy} disabled={busy} onClick={() => {
    setBusy(true);
    void company.pass!(seat).finally(() => { if (mounted.current) setBusy(false); });
  }}>Pass for {seatName(seat)}</TableAction> : null;
}

/** Who is away and since when, with the way on once the site offers it. */
export function AwayBar({ people, company }: { people: readonly Away[]; company: Company | undefined }) {
  const passable = people.filter((person) => person.passable), names = people.map(({ seat }) => seatName(seat));
  return <TableDecisionBar label="Away" layoutKey={`away:${people.map(({ seat, passable }) => `${seat}${passable}`).join()}`}
    name={people.length === 1 ? <>Lost connection <Elapsed start={people[0]!.start} /> ago</> : <>Lost connection {people.map(({ seat, start }, i) => <Fragment key={seat}>{i > 0 && ', '}<Elapsed start={start} /></Fragment>)} ago</>}
    prompt={`${listNames(names)} ${names.length > 1 ? 'are' : 'is'} away`}
    note={passable.length ? 'This lasts until they’re back. Choices they must make, like discards, are still made for them.' : undefined}
    commits={passable.length ? passable.map(({ seat }) => <PassFor key={seat} seat={seat} company={company} />) : null} stack />;
}

/** The Nudge button once any shown wait reaches 30 seconds; disabled until
 * the site's clock agrees and for a minute after a press. */
export function useNudgeButton(people: readonly Waiting[], nudge: TableNudge | undefined) {
  const [now, setNow] = useState(Date.now);
  const earliestShow = people.length ? Math.min(...people.map(({ start }) => start)) + NUDGE_AFTER_MS : Infinity;
  const earliestReady = people.length ? Math.min(...people.map(({ start, siteStart }) => (siteStart ?? start) + NUDGE_AFTER_MS)) : Infinity;
  const nextAt = nudge ? [earliestShow, earliestReady, nudge.cooldownUntil].filter((at) => Number.isFinite(at) && at > now).sort((a, b) => a - b)[0] : undefined;
  useEffect(() => {
    if (nextAt === undefined) return;
    const timer = setTimeout(() => setNow(Date.now()), Math.max(0, nextAt - Date.now()) + 10);
    return () => clearTimeout(timer);
  }, [nextAt]);
  const shown = !!nudge && people.length > 0 && now >= earliestShow;
  if (!shown) return null;
  const disabled = now < earliestReady || nudge.busy || now < nudge.cooldownUntil;
  return <TableAction tone="quiet" busy={nudge.busy} disabled={disabled} onClick={nudge.send}>Nudge</TableAction>;
}

/** Who the table waits for, in the decision bar's place while the viewer has nothing to decide. */
export function WaitingBar({ people, nudge }: { people: readonly Waiting[]; nudge?: TableNudge | undefined }) {
  const button = useNudgeButton(people, nudge);
  return <TableDecisionBar label="Waiting" layoutKey={`waiting:${people.map(({ seat, online }) => `${seat}${online}`).join()}:${button ? 'nudge' : ''}`}
    name="Waiting for" prompt={<WaitingFor people={people} />} commits={button} stack />;
}
