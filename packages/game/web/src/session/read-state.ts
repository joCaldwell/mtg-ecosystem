import type { Observation, PrintedCard, SeatBootstrap, SeatResume, StreamPage, ResolvedPage, VisibleTableEvent } from '@multiverse/game-server-sdk';

/** Capability-free authorization identity. Never pass the imported file to views. */
export type ReadBinding = Readonly<Omit<SeatBootstrap, 'capability' | 'bootstrap_version'>>;
export type FailureKind = 'invalid-file' | 'incompatible' | 'unauthorized' | 'rate-limited' | 'unavailable' | 'disconnected' | 'locks-unavailable';
export class SessionFailure extends Error {
  readonly kind: FailureKind;
  constructor(kind: FailureKind) { super(kind); this.kind = kind; }
}

/** These are intentionally tested read/display capabilities, not gameplay coverage. */
export const READ_PROFILES = ['commander-foundations-v1', 'commander-dynamic', 'commander-board'] as const;

/** Every card the seat has seen this far: each answer brings the ones it names.
 * The same list when `more` brings none that are new. */
export function withCards(seen: readonly PrintedCard[], more: readonly PrintedCard[] | undefined): readonly PrintedCard[] {
  if (!more?.length) return seen;
  const known = new Set(seen.map((card) => card.oracle_id));
  const added = more.filter((card) => !known.has(card.oracle_id));
  return added.length ? [...seen, ...added] : seen;
}

export function immutable<T>(value: T): T {
  if (value && typeof value === 'object' && !Object.isFrozen(value)) {
    for (const child of Object.values(value)) immutable(child);
    Object.freeze(value);
  }
  return value;
}

function sameIdentity(binding: ReadBinding, value: SeatResume): void {
  for (const key of ['protocol_version', 'match_id', 'engine_build_id', 'server_build_id'] as const) {
    if (value[key] !== binding[key]) throw new SessionFailure('incompatible');
  }
}
function checkObservation(binding: ReadBinding, observation: Observation): void {
  if (observation.view.viewer !== binding.viewer
    || (observation.decision !== null && observation.decision.player !== binding.viewer)) throw new SessionFailure('incompatible');
  const { decision, decision_context: context } = observation;
  if (decision && (!context?.name || !context.prompt || (context.candidates?.length ?? 0) !== decision.candidates.length
    || !!decision.cancel !== !!context.cancel)) throw new SessionFailure('unavailable');
}

/** Past a limit the host reports `running` with no stop well before its next
 * view, so a stop lasts until that view, another status or the outcome. */
const goingOn = (lifecycle: SeatResume['lifecycle']) => lifecycle?.status === 'running';

/** A resume is installed atomically. Pending/lifecycle-only reads cannot erase a
 * previously committed view in the same authorization. No command disposition is inferred.
 * Its cards join the session's own list (`withCards`), not the read. */
export function resumeRead(binding: ReadBinding, previous: SeatResume | null, { cards: _, ...incoming }: SeatResume): SeatResume {
  sameIdentity(binding, incoming);
  if (!READ_PROFILES.some(profile => profile === incoming.profile)) throw new SessionFailure('incompatible');
  if (incoming.viewer !== binding.viewer || (previous && BigInt(incoming.next) < BigInt(previous.next))) throw new SessionFailure('incompatible');
  if (incoming.state.status === 'available') checkObservation(binding, incoming.state.observation);
  const state = incoming.state.status === 'pending' && previous ? previous.state : incoming.state;
  // The host publishes only views that differ: the same one is no newer than the stop.
  const stop = incoming.stop ?? (goingOn(incoming.lifecycle) && previous?.stop && JSON.stringify(state) === JSON.stringify(previous.state) ? previous.stop : null);
  return immutable({ ...incoming, state, stop });
}

/** SDK owns wire/cursor validation; session also binds every replacement to its
 * authorization. Validate the entire page before publishing any of it. */
export function streamRead(binding: ReadBinding, previous: SeatResume, page: StreamPage): SeatResume {
  if (page.protocol_version !== binding.protocol_version || page.entries.length > PAGE_ENTRIES || (!page.entries.length && page.has_more)) throw new SessionFailure('incompatible');
  let next = previous;
  for (const entry of page.entries) {
    if (BigInt(entry.cursor) <= BigInt(next.next)) throw new SessionFailure('incompatible');
    switch (entry.publication.kind) {
      case 'view_replaced':
        checkObservation(binding, entry.publication.observation);
        next = { ...next, next: entry.cursor, state: { status: 'available', observation: entry.publication.observation }, stop: goingOn(next.lifecycle) ? null : next.stop ?? null };
        break;
      case 'lifecycle': next = { ...next, next: entry.cursor, lifecycle: entry.publication.status, stop: entry.publication.stop ?? (goingOn(entry.publication.status) ? next.stop ?? null : null) }; break;
      case 'outcome': next = { ...next, next: entry.cursor, outcome: entry.publication.result }; break;
      // The controller resolves changes to full views first (SDK resolvePage).
      case 'view_changed': throw new SessionFailure('incompatible');
    }
  }
  if (page.next !== next.next) throw new SessionFailure('incompatible');
  return immutable(next);
}

/** A committed observation, the cursor it was published at and core's events
 * for it; none when they are unknown (a resume, a skipped stretch). */
export interface TrailStep { readonly cursor: string; readonly observation: Observation; readonly events?: readonly VisibleTableEvent[] }
/** Entries a poll asks for: the host's page cap (`recent::PAGE_ENTRIES`). */
export const PAGE_ENTRIES = 64;
/** Two full stream pages. React renders after each publish and a publish adds
 * at most one page, so readers that fold at render still see every step. */
export const TRAIL_STEPS = 2 * PAGE_ENTRIES;
/** Every view this session committed, newest last, not only a page's last
 * one, for readers that compare consecutive views (the table's log). A
 * resume adds its view at its cursor; cursors never repeat or go back. */
export function extendTrail(trail: readonly TrailStep[], read: SeatResume, page?: ResolvedPage): readonly TrailStep[] {
  const steps: TrailStep[] = page
    ? page.entries.flatMap((entry) => entry.publication.kind === 'view_replaced' ? [{ cursor: entry.cursor, observation: entry.publication.observation, ...(entry.events ? { events: entry.events } : {}) }] : [])
    : read.state.status === 'available' ? [{ cursor: read.next, observation: read.state.observation }] : [];
  const last = trail.at(-1)?.cursor;
  const added = last === undefined ? steps : steps.filter((step) => BigInt(step.cursor) > BigInt(last));
  return added.length ? immutable([...trail, ...added].slice(-TRAIL_STEPS)) : trail;
}
