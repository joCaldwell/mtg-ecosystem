import type { AdviceRequest, AutopilotAsk } from '../decisions/payment.ts';
import type { AutopilotResult, CardNamesRequest, CardNamesResponse, DraftCheckRequest, DraftCheckResponse, Observation, PaymentAdviceResponse, PrintedCard, RejectionReason, SeatResume, ResolvedPage } from '@multiverse/game-server-sdk';
import type { ExternalStore } from './contracts.ts';
import { CommandLifecycle, disabledCommand, journalBinding, type CommandContext, type CommandEffects, type CommandSnapshot, type ConcedeIntent, type DecisionIntent } from './command.ts';
import { extendTrail, immutable, resumeRead, streamRead, withCards, SessionFailure, type FailureKind, type ReadBinding, type TrailStep } from './read-state.ts';
import { MAX_READ_RETRY_MS } from './retry.ts';

export type { DraftCheckResponse };
export type CombatDraft = DraftCheckRequest['draft'];
export type CheckDraft = (request: Omit<DraftCheckRequest, 'protocol_version'>, signal: AbortSignal) => Promise<DraftCheckResponse | null>;

export type FindCardNames = (request: Omit<CardNamesRequest, 'protocol_version'>, signal: AbortSignal) => Promise<CardNamesResponse['found'] | null>;

export interface ReadTransport {
  /** The host's search of every card name a player may choose. */
  cardNames?: FindCardNames;
  checkDraft?: CheckDraft;
  /** Remaining server-requested read cooldown, confined to this authorization. */
  retryAfter?(): number;
  resume(signal: AbortSignal): Promise<SeatResume>;
  /** Entries with changes applied to `base`; null when they do not reach the
   *  host's digest, so the caller reads a full view. */
  poll(after: string, signal: AbortSignal, base: Observation | null, waitMs?: number): Promise<ResolvedPage | null>;
  /** Optional browser effect called right after the validated opening read
   * arrives, before durable journal recovery and React commit. */
  onOpening?(read: SeatResume, cards: readonly PrintedCard[]): void;
  /** Core's read-only preview of the seat's current payment and its staged
   * plan, bound to the decision token and the revision it was offered at. */
  paymentAdvice?(request: AdviceRequest, signal: AbortSignal): Promise<PaymentAdviceResponse>;
  /** The host answers for the seat: its pass stops, the asked decision and
   * auto-pay of the open payment decision; with the autopilot's status. */
  autopilot?(request: AutopilotAsk, signal: AbortSignal): Promise<AutopilotResult>;
}
export interface Authorization { readonly binding: ReadBinding; readonly transport: ReadTransport; readonly commands?: CommandEffects }
export interface SessionEffects<Input> {
  authorize(input: Input, signal: AbortSignal): Promise<Authorization>;
  cancellation(): { readonly signal: AbortSignal; abort(): void };
  acquire(binding: ReadBinding, signal: AbortSignal): Promise<null | (() => void)>;
  wait(milliseconds: number, signal: AbortSignal): Promise<void>;
  httpStatus?(error: unknown): number | undefined;
  classify(error: unknown): FailureKind;
}
export type Connection = 'idle' | 'importing' | 'owning' | 'blocked' | 'authenticating' | 'pending' | 'ready' | 'retrying' | 'ended' | FailureKind;
export interface ReadSnapshot {
  readonly command: CommandSnapshot;
  readonly connection: Connection;
  readonly binding: ReadBinding | null;
  readonly read: SeatResume | null;
  /** The committed views behind `read`, newest last (`extendTrail`). */
  readonly trail: readonly TrailStep[];
  /** The printed cards this seat's answers have named, first seen first. */
  readonly cards: readonly PrintedCard[];
  readonly retry: number;
  readonly httpStatus?: number | undefined;
  readonly failure: FailureKind | null;
}
const empty = (): ReadSnapshot => immutable({ command: disabledCommand(), connection: 'idle', binding: null, read: null, trail: [], cards: [], retry: 0, failure: null });
let nextIncarnation = 0;
/** How long the end waits for a hold before the session closes. */
const HOLD_MS = 12_000;
/** Failures a later read may not meet again. */
const RETRIED: readonly FailureKind[] = ['rate-limited', 'unavailable', 'disconnected'];
const position = (read: SeatResume) => ({ revision: read.next, token: read.state.status === 'available' ? read.state.observation.decision?.token ?? null : null });
export type BackfillOutcome = 'complete' | 'gap' | 'aborted';
export interface BackfillRequest {
  readonly after: string;
  readonly base: Observation | null;
  readonly until: string;
  onPage(steps: readonly TrailStep[], cards: readonly PrintedCard[]): void;
  onDone(outcome: BackfillOutcome): void;
}
interface BackfillJob {
  after: string;
  base: Observation | null;
  readonly until: string;
  readonly onPage: BackfillRequest['onPage'];
  readonly onDone: BackfillRequest['onDone'];
  retries: number;
  retryAt: number;
  cancelled: boolean;
}
interface Run {
  readonly cancel: ReturnType<SessionEffects<unknown>['cancellation']>;
  pollCancel: ReturnType<SessionEffects<unknown>['cancellation']> | null;
  pollPreempted: boolean;
  bfInFlight: boolean;
  backfill: BackfillJob | null;
  backfillHolds: number;
  wakeHold: (() => void) | null;
  release: (() => void) | null;
  commands: CommandLifecycle | null;
  transport?: ReadTransport;
  effects?: CommandEffects;
  commandsBinding?: import('./contracts.ts').JournalBinding;
  finishing: boolean;
  incarnation: number;
}

/** One read/cursor owner. Optional command lifecycle shares this authorization,
 * Web Lock and generation; every effect remains injected. No SDK runtime or policy. */
export class ReadSession<Input> implements ExternalStore<ReadSnapshot> {
  readonly #effects: SessionEffects<Input>;
  #snapshot = empty();
  #listeners = new Set<() => void>();
  #run: Run | null = null;
  #joinIntent = 0;
  #over = false;
  constructor(effects: SessionEffects<Input>) { this.#effects = effects; }
  getSnapshot = (): ReadSnapshot => this.#snapshot;
  subscribe = (listener: () => void): (() => void) => { this.#listeners.add(listener); return () => this.#listeners.delete(listener); };
  #publish(snapshot: ReadSnapshot): void { this.#snapshot = immutable(snapshot); for (const listener of this.#listeners) listener(); }
  #update(patch: Partial<ReadSnapshot>): void { this.#publish({ ...this.#snapshot, ...patch }); }
  #current(run: Run): boolean { return this.#run === run && !run.cancel.signal.aborted; }
  #finish(run: Run): void {
    if (run.finishing) return;
    run.finishing = true;
    if (this.#run === run) this.#run = null;
    if (run.backfill) {
      const bf = run.backfill;
      run.backfill = null;
      if (!bf.cancelled) { bf.cancelled = true; bf.onDone('aborted'); }
    }
    run.wakeHold?.();
    run.wakeHold = null;
    run.pollCancel?.abort();
    run.cancel.abort();
    run.release?.();
    run.release = null;
  };
  /** Keeps the poll loop open across an outcome while an async restore is still
   * fetching a stored checkpoint (up to 10 s) before calling `backfill`. */
  holdForBackfill = (): (() => void) => {
    const run = this.#run;
    if (!run || !this.#current(run)) return () => {};
    run.backfillHolds += 1;
    let released = false;
    return () => {
      if (released) return;
      released = true;
      run.backfillHolds = Math.max(0, run.backfillHolds - 1);
      if (run.backfillHolds === 0) { run.wakeHold?.(); run.wakeHold = null; }
    };
  };
  /** Pages historical entries from the host's recent ring inside this session's
   * single poll loop (never opening a second concurrent poll on the host). */
  backfill = (request: BackfillRequest): (() => void) => {
    const run = this.#run;
    if (!run || !this.#current(run)) { request.onDone('aborted'); return () => {}; }
    if (run.backfill) {
      const prev = run.backfill;
      run.backfill = null;
      if (!prev.cancelled) { prev.cancelled = true; prev.onDone('aborted'); }
    }
    const job: BackfillJob = { ...request, retries: 0, retryAt: 0, cancelled: false };
    run.backfill = job;
    run.wakeHold?.();
    run.wakeHold = null;
    if (run.pollCancel) {
      run.pollPreempted = true;
      run.pollCancel.abort();
    }
    return () => {
      job.cancelled = true;
      if (run.backfill === job) run.backfill = null;
    };
  };
  commandContext = (): CommandContext | null => {
    const run = this.#run, snapshot = this.#snapshot;
    if (!run || !this.#current(run) || !run.commands || snapshot.command.phase !== 'ready' || snapshot.connection !== 'ready'
      || !snapshot.binding || snapshot.read?.outcome || snapshot.read?.state.status !== 'available') return null;
    const decision = snapshot.read.state.observation.decision;
    if (!decision) return null;
    return immutable({ binding: run.commandsBinding!, incarnation: run.incarnation, revision: snapshot.read.next, token: decision.token });
  };
  checkDraft: CheckDraft = async (request, signal) => {
    const run = this.#run;
    if (!run || !this.#current(run) || !run.transport?.checkDraft) return null;
    return run.transport.checkDraft(request, AbortSignal.any([signal, run.cancel.signal]));
  };
  cardNames: FindCardNames = async (request, signal) => {
    const run = this.#run;
    if (!run || !this.#current(run) || !run.transport?.cardNames) return null;
    return run.transport.cardNames(request, AbortSignal.any([signal, run.cancel.signal]));
  };
  /** Payment advice for a decision of this authorization; null without a
   * current session. The read ends with the session or the caller's signal. */
  paymentAdvice = async (request: AdviceRequest, signal: AbortSignal): Promise<PaymentAdviceResponse | null> => {
    const run = this.#run;
    if (!run || !this.#current(run) || !run.transport?.paymentAdvice) return null;
    return run.transport.paymentAdvice(request, AbortSignal.any([signal, run.cancel.signal]));
  };
  /** Sets the seat's autopilot; null without a current session. */
  autopilot = async (request: AutopilotAsk, signal?: AbortSignal): Promise<AutopilotResult | null> => {
    const run = this.#run;
    if (!run || !this.#current(run) || !run.transport?.autopilot) return null;
    const result = await run.transport.autopilot(request, signal ? AbortSignal.any([signal, run.cancel.signal]) : run.cancel.signal);
    // A pass can name a card that left before this page's first view.
    const cards = withCards(this.#snapshot.cards, result.cards);
    if (this.#current(run) && cards !== this.#snapshot.cards) this.#update({ cards });
    return result;
  };
  submitIntent = async (intent: DecisionIntent): Promise<void> => {
    if (this.#run?.bfInFlight) this.#run.pollCancel?.abort();
    await this.#run?.commands?.submitIntent(intent);
  };
  /** The read a concession would answer, while the seat may concede: a live
   * game with no command on its way; null otherwise. */
  concedeAt = (): string | null => {
    const run = this.#run, snapshot = this.#snapshot;
    return run && this.#current(run) && run.commands && snapshot.command.phase === 'ready' && snapshot.connection === 'ready'
      && snapshot.read && !snapshot.read.outcome ? snapshot.read.next : null;
  };
  /** Concedes the game at `revision` (CR 104.3a), on the player's confirmation only. */
  concede = async (revision: string): Promise<void> => {
    if (this.#run?.bfInFlight) this.#run.pollCancel?.abort();
    const intent: ConcedeIntent = { kind: 'concede', source: 'human', revision };
    await this.#run?.commands?.submitIntent(intent);
  };
  /** Lets the game go on past the limit it stands at. It skips the journal:
   * the move that met the limit may still hold it, and `to` makes a repeat
   * harmless. Null once the host took it, else the reason, null if none came. */
  goOn = async (to: number): Promise<{ readonly refused: RejectionReason | null } | null> => {
    const run = this.#run, read = this.#snapshot.read;
    if (!run?.effects || !this.#current(run) || !read) return { refused: null };
    const { codec, transport, protocolVersion, newId } = run.effects;
    try {
      const { exactBody } = codec.prepare({ protocol_version: protocolVersion, command_id: newId(), expected_revision: read.next, command: { kind: 'go_on', to } });
      const result = await transport.submitExact(exactBody, run.cancel.signal);
      return result.status === 'accepted' ? null : { refused: result.reason };
    } catch { return { refused: null }; }
  };
  retryCommand = async (): Promise<void> => { await this.#run?.commands?.reconcile(true); };
  cancelQueuedCommand = async (): Promise<void> => { await this.#run?.commands?.cancelQueued(); };
  /** The end is read: asking once more from there tells the site this page has it, so the host need not wait for it. */
  async #ended(run: Run): Promise<void> {
    // Not the run's own signal: leaving the table now must not take it back.
    void run.transport?.poll(this.#snapshot.read!.next, this.#effects.cancellation().signal, null, 0).catch(() => {});
    await run.commands?.awaitInFlight(3_000);
  }
  /** The host says this game will not run again: an outage is no longer waited out. */
  gameOver = (): void => { this.#over = true; };
  stop = (): void => { this.#joinIntent++; if (this.#run) this.#finish(this.#run); this.#publish(empty()); };
  /** Every import creates a fresh authorization/generation. A stale cleanup or
   * late transport completion has no authority over a replacement session. */
  join = async (input: Input): Promise<void> => {
    this.stop();
    const intent = this.#joinIntent;
    if (intent !== this.#joinIntent) return;
    const run: Run = { cancel: this.#effects.cancellation(), pollCancel: null, pollPreempted: false, bfInFlight: false, backfill: null, backfillHolds: 0, wakeHold: null, release: null, commands: null, finishing: false, incarnation: ++nextIncarnation };
    this.#run = run;
    this.#update({ connection: 'importing' });
    const signal = run.cancel.signal;
    try {
      const { binding, transport, commands } = await this.#effects.authorize(input, signal);
      if (!this.#current(run)) return;
      run.transport = transport;
      this.#update({ connection: 'owning', binding });
      const release = await this.#effects.acquire(binding, signal);
      if (!this.#current(run)) { release?.(); return; }
      if (!release) { this.#update({ connection: 'blocked' }); return; }
      run.release = release;
      let initialized = false;
      let endDeadline: number | null = null;
      let consecutiveFailures = 0;
      // A successful empty poll does not reset a collision/rate-limit budget.
      let rateLimitFailures = 0;
      let cooledDown = false;
      while (this.#current(run)) {
        const polling = initialized;
        let empty = false;
        let backfillRan = false;
        try {
          if (!initialized) {
            this.#update({ connection: 'authenticating' });
            const resumed = await transport.resume(signal);
            const read = resumeRead(binding, this.#snapshot.read, resumed);
            if (!this.#current(run)) return;
            const cards = withCards(this.#snapshot.cards, resumed.cards);
            transport.onOpening?.(read, cards);
            this.#update({ read, trail: extendTrail(this.#snapshot.trail, read), cards });
            if (commands && !run.commands) {
              run.effects = commands;
              run.commandsBinding = journalBinding(binding, commands.protocol);
              run.commands = new CommandLifecycle({ effects: commands, binding: run.commandsBinding, signal,
                active: () => this.#current(run), context: this.commandContext,
                publish: command => {
                  this.#update({ command });
                  if (command.phase !== 'sending' && command.phase !== 'unresolved') { run.wakeHold?.(); run.wakeHold = null; }
                }, position: () => this.#snapshot.read && position(this.#snapshot.read) });
              await run.commands.recover();
              if (!this.#current(run)) return;
            }
            initialized = true;
          } else {
            const current = this.#snapshot.read!;
            if (current.outcome && endDeadline === null) endDeadline = Date.now() + HOLD_MS;
            const bf = run.backfill;
            // After the end no command matters any more: one whose answer was lost (a concession cut off) must not hold the missed steps back.
            const commandBusy = !current.outcome && (this.#snapshot.command.phase === 'sending' || this.#snapshot.command.phase === 'unresolved');
            if (bf && !bf.cancelled && !commandBusy && Date.now() >= bf.retryAt) {
              let page: ResolvedPage | null = null;
              let failed = false, final = false;
              const bfCancel = this.#effects.cancellation();
              // Short while the game runs, so live reads go on. After the end a page has the time of any other read.
              const bfTimer = current.outcome ? undefined : setTimeout(() => bfCancel.abort(), 3_000);
              run.pollCancel = bfCancel;
              run.bfInFlight = true;
              try { page = await transport.poll(bf.after, bfCancel.signal, bf.base, 0); }
              catch (error) { if (!this.#current(run)) return; failed = true; final = !RETRIED.includes(error instanceof SessionFailure ? error.kind : this.#effects.classify(error)); }
              finally {
                clearTimeout(bfTimer);
                run.bfInFlight = false;
                if (run.pollCancel === bfCancel) run.pollCancel = null;
              }
              if (!this.#current(run)) return;
              if (bf.cancelled) { if (run.backfill === bf) run.backfill = null; continue; }
              if (failed) {
                // Retry the same page up to 3 times, live reads in between. Once the game has ended it is
                // retried for as long as the host may still answer.
                if (bf.retries < 3 || current.outcome && !this.#over && !final) {
                  bf.retries += 1;
                  bf.retryAt = Date.now() + Math.max(current.outcome ? 500 * 2 ** Math.min(bf.retries, 3) : 1_000, transport.retryAfter?.() ?? 0);
                  if (current.outcome) continue;
                } else {
                  if (run.backfill === bf) run.backfill = null;
                  bf.onDone('aborted');
                  continue;
                }
              } else if (!page) {
                if (run.backfill === bf) run.backfill = null;
                bf.onDone('gap');
                continue;
              } else {
                bf.retries = 0;
                bf.retryAt = 0;
                // Evicted ring fallback returns `latest()` whose `view_replaced` carries no `events`;
                // genuine ring entries carry `events` (except cursor 1). Stop cleanly so gaps stay honest.
                const evicted = page.entries.some(entry =>
                  entry.publication.kind === 'view_replaced' && entry.events === undefined && BigInt(entry.cursor) > 1n);
                if (evicted) {
                  if (run.backfill === bf) run.backfill = null;
                  bf.onDone('gap');
                  continue;
                }
                const untilBig = BigInt(bf.until);
                const steps: TrailStep[] = page.entries.flatMap((entry) =>
                  entry.publication.kind === 'view_replaced' && BigInt(entry.cursor) <= untilBig
                    ? [{ cursor: entry.cursor, observation: entry.publication.observation, ...(entry.events ? { events: entry.events } : {}) }]
                    : []);
                if (steps.length) {
                  bf.onPage(steps, page.cards ?? []);
                  bf.base = steps[steps.length - 1]!.observation;
                }
                bf.after = page.next;
                if (BigInt(page.next) >= untilBig || !page.has_more || !page.entries.length) {
                  if (run.backfill === bf) run.backfill = null;
                  bf.onDone(BigInt(page.next) >= untilBig ? 'complete' : 'gap');
                  if (current.outcome && run.backfillHolds === 0) return await this.#ended(run);
                  continue;
                }
                if (current.outcome) continue;
                backfillRan = true;
              }
            } else if (current.outcome) {
              if (bf && !bf.cancelled && Date.now() < bf.retryAt) {
                await this.#effects.wait(Math.max(100, bf.retryAt - Date.now()), signal);
                continue;
              }
              if (run.backfillHolds > 0 && endDeadline! > Date.now()) {
                const holdCancel = this.#effects.cancellation();
                await new Promise<void>(resolve => {
                  const done = () => {
                    if (run.wakeHold === done) run.wakeHold = null;
                    holdCancel.abort();
                    resolve();
                  };
                  run.wakeHold = done;
                  signal.addEventListener('abort', done, { once: true });
                  void this.#effects.wait(endDeadline! - Date.now(), holdCancel.signal).then(done, done);
                });
                if (!this.#current(run)) return;
                continue;
              }
              return await this.#ended(run);
            }
            const pollCancel = this.#effects.cancellation();
            run.pollCancel = pollCancel;
            run.pollPreempted = false;
            // Changes apply to the current view; when they do not lead to the
            // host's digest, a full view (resume) replaces it.
            const base = current.state.status === 'available' ? current.state.observation : null;
            // Only use a non-blocking live check right after a backfill page ran with more pages ready.
            // While a command is busy, use the ordinary long poll; while waiting to retry a failed
            // backfill page, bound the live long poll to the remaining retry delay.
            const liveWaitMs = commandBusy ? undefined
              : backfillRan ? 0
              : run.backfill && run.backfill.retryAt > Date.now() ? Math.max(100, Math.min(20_000, run.backfill.retryAt - Date.now()))
              : undefined;
            let full: ResolvedPage | null;
            try { full = await transport.poll(current.next, pollCancel.signal, base, liveWaitMs); }
            catch (error) {
              if (run.pollPreempted && this.#current(run)) { run.pollPreempted = false; continue; }
              throw error;
            }
            finally { if (run.pollCancel === pollCancel) run.pollCancel = null; }
            if (!this.#current(run)) return;
            empty = full?.entries.length === 0;
            const resumed = full ? null : await transport.resume(signal);
            if (!this.#current(run)) return;
            const read = full ? streamRead(binding, current, full) : resumeRead(binding, current, resumed!);
            // One publish (one render) carries the view and the move it settled.
            const command = run.commands?.settle(position(read));
            this.#update({ read, trail: extendTrail(this.#snapshot.trail, read, full ?? undefined), cards: withCards(this.#snapshot.cards, (full ?? resumed)!.cards), ...(command ? { command } : {}) });
          }
          // A successful recovery resume alone cannot renew the retry budget:
          // the next poll may still fail. Only a successful stream read does.
          if (polling) {
            consecutiveFailures = 0;
            // Successful reads after an observed server cooldown establish real
            // recovery. Hintless collision loops retain their bounded budget.
            if (cooledDown) { rateLimitFailures = 0; cooledDown = false; }
          }
          const read = this.#snapshot.read!;
          if (read.outcome && endDeadline === null) endDeadline = Date.now() + HOLD_MS;
          this.#update({ connection: read.outcome ? 'ended' : read.state.status === 'pending' ? 'pending' : 'ready', retry: 0, failure: null });
          await run.commands?.read();
          if (!this.#current(run)) return;
          if (read.outcome && !run.backfill && run.backfillHolds === 0) {
            return await this.#ended(run);
          }
          // Long poll is bounded at 20s in the adapter. An empty page (the
          // bound elapsed, or a host that answers at once) waits 100ms first;
          // a page with news — or a live check right after a backfill page — goes straight on.
          if (empty && !backfillRan) await this.#effects.wait(100, signal);
        } catch (error) {
          if (!this.#current(run)) return;
          const kind = error instanceof SessionFailure ? error.kind : this.#effects.classify(error);
          if (!RETRIED.includes(kind)) throw error;
          consecutiveFailures += 1;
          if (kind === 'rate-limited') rateLimitFailures += 1;
          const attempt = Math.max(consecutiveFailures, kind === 'rate-limited' ? rateLimitFailures : 0);
          // A table already open waits an outage out, however long: the seat is
          // still its own. Rate limits, opening a table and a game that is over
          // stop for the player.
          const waits = this.#snapshot.read && !this.#over;
          if (waits ? rateLimitFailures > 4 : attempt > 4) throw error;
          this.#update({ connection: 'retrying', retry: attempt, failure: kind });
          const hint = kind === 'rate-limited' ? transport.retryAfter?.() ?? 0 : 0;
          const cooldown = Number.isFinite(hint) ? Math.min(MAX_READ_RETRY_MS, Math.max(0, hint)) : 0;
          await this.#effects.wait(Math.max(500 * 2 ** (Math.min(attempt, 4) - 1), cooldown), signal);
          if (!this.#current(run)) return;
          if (cooldown > 0) cooledDown = true;
          // Reconnect from one committed boundary after a read failure. Never
          // replay historical stream pages or infer command disposition here.
          initialized = false;
        }
      }
    } catch (error) {
      if (this.#current(run)) {
        const kind = error instanceof SessionFailure ? error.kind : this.#effects.classify(error);
        const clear = ['unauthorized', 'incompatible', 'invalid-file'].includes(kind);
        this.#update({ connection: kind, failure: kind, httpStatus: this.#effects.httpStatus?.(error), ...(clear ? { read: null, trail: [], cards: [] } : {}) });
      }
    } finally { this.#finish(run); }
  };
}
