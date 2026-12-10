import type { Observation, PassStops, PaymentAdviceResponse, PublicManifest, SeatResume, StreamPage } from '@multiverse/game-server-sdk';
import type { PresentationArtifact } from '../../../generated/presentation.d.ts';
import type { ExternalStore } from './contracts.ts';
import { CommandLifecycle, disabledCommand, journalBinding, type CommandContext, type CommandEffects, type CommandSnapshot, type DecisionIntent } from './command.ts';
import { checkManifest, extendTrail, immutable, resumeRead, streamRead, SessionFailure, type FailureKind, type ReadBinding, type TrailStep } from './read-state.ts';
import { MAX_READ_RETRY_MS } from './retry.ts';

export interface ReadTransport {
  /** Remaining server-requested read cooldown, confined to this authorization. */
  retryAfter?(): number;
  manifest(signal: AbortSignal): Promise<PublicManifest>;
  resume(signal: AbortSignal): Promise<SeatResume>;
  /** The seat's pages after `after` as the host commits them, each page's
   *  changes applied to the view before it (from `base`). Null when they do not
   *  reach the host's digest, so the caller reads a full view; the stream then
   *  ends. It also ends when the connection drops. */
  stream(after: string, signal: AbortSignal, base: Observation | null): AsyncIterable<StreamPage | null>;
  /** Null means an explicit missing metadata response, never failed validation. */
  presentation(signal: AbortSignal): Promise<PresentationArtifact | null>;
  /** Core's read-only preview of the seat's current payment, bound to the
   * decision token and the revision it was offered at. */
  paymentAdvice?(revision: string, token: string, signal: AbortSignal): Promise<PaymentAdviceResponse>;
  /** The host answers for the seat: its pass stops, and auto-pay of the
   * open payment decision. True when the payment moved past that decision. */
  autopilot?(request: AutopilotAsk, signal: AbortSignal): Promise<boolean>;
}
/** The seat's pass stops (none: the host passes nothing) and the payment to auto-pay. */
export interface AutopilotAsk {
  readonly stops: { readonly [K in keyof PassStops]: PassStops[K] extends readonly (infer T)[] ? readonly T[] : PassStops[K] } | null;
  readonly pay?: { readonly revision: string; readonly token: string };
}
export interface Authorization { readonly binding: ReadBinding; readonly transport: ReadTransport; readonly commands?: CommandEffects }
export interface SessionEffects<Input> {
  authorize(input: Input, signal: AbortSignal): Promise<Authorization>;
  cancellation(): { readonly signal: AbortSignal; abort(): void };
  acquire(binding: ReadBinding, signal: AbortSignal): Promise<null | (() => void)>;
  wait(milliseconds: number, signal: AbortSignal): Promise<void>;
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
  readonly metadata: PresentationArtifact | null;
  readonly metadataMissing: boolean;
  readonly retry: number;
  readonly failure: FailureKind | null;
}
const empty = (): ReadSnapshot => immutable({ command: disabledCommand(), connection: 'idle', binding: null, read: null, trail: [], metadata: null, metadataMissing: false, retry: 0, failure: null });
let nextIncarnation = 0;
const position = (read: SeatResume) => ({ revision: read.next, token: read.state.status === 'available' ? read.state.observation.decision?.token ?? null : null });
interface VerifiedReads { readonly manifest: PublicManifest; readonly metadata: PresentationArtifact | null }
interface Run {
  readonly cancel: ReturnType<SessionEffects<unknown>['cancellation']>;
  streamCancel: ReturnType<SessionEffects<unknown>['cancellation']> | null;
  release: (() => void) | null;
  commands: CommandLifecycle | null;
  transport?: ReadTransport;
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
    run.streamCancel?.abort();
    run.cancel.abort();
    run.release?.();
    run.release = null;
  };
  commandContext = (): CommandContext | null => {
    const run = this.#run, snapshot = this.#snapshot;
    if (!run || !this.#current(run) || !run.commands || snapshot.command.phase !== 'ready' || snapshot.connection !== 'ready'
      || !snapshot.binding || snapshot.read?.outcome || snapshot.read?.state.status !== 'available') return null;
    const decision = snapshot.read.state.observation.decision;
    if (!decision) return null;
    return immutable({ binding: run.commandsBinding!, incarnation: run.incarnation, revision: snapshot.read.next, token: decision.token });
  };
  /** Payment advice for a decision of this authorization; null without a
   * current session. The read ends with the session or the caller's signal. */
  paymentAdvice = async (request: { readonly revision: string; readonly token: string }, signal: AbortSignal): Promise<PaymentAdviceResponse | null> => {
    const run = this.#run;
    if (!run || !this.#current(run) || !run.transport?.paymentAdvice) return null;
    return run.transport.paymentAdvice(request.revision, request.token, AbortSignal.any([signal, run.cancel.signal]));
  };
  /** Sets the seat's autopilot; null without a current session. */
  autopilot = async (request: AutopilotAsk, signal?: AbortSignal): Promise<boolean | null> => {
    const run = this.#run;
    if (!run || !this.#current(run) || !run.transport?.autopilot) return null;
    return run.transport.autopilot(request, signal ? AbortSignal.any([signal, run.cancel.signal]) : run.cancel.signal);
  };
  submitIntent = async (intent: DecisionIntent): Promise<void> => { await this.#run?.commands?.submitIntent(intent); };
  retryCommand = async (): Promise<void> => { await this.#run?.commands?.reconcile(true); };
  cancelQueuedCommand = async (): Promise<void> => { await this.#run?.commands?.cancelQueued(); };
  stop = (): void => { this.#joinIntent++; if (this.#run) this.#finish(this.#run); this.#publish(empty()); };
  /** Every import creates a fresh authorization/generation. A stale cleanup or
   * late transport completion has no authority over a replacement session. */
  join = async (input: Input): Promise<void> => {
    this.stop();
    const intent = this.#joinIntent;
    if (intent !== this.#joinIntent) return;
    const run: Run = { cancel: this.#effects.cancellation(), streamCancel: null, release: null, commands: null, finishing: false, incarnation: ++nextIncarnation };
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
      // Keep completed stages of the current verification across a hinted 429.
      // A sliding window may allow only one request after each cooldown.
      let verification: { manifest: PublicManifest; reads?: VerifiedReads } | null = null;
      let consecutiveFailures = 0;
      // Only a page read resets a collision/rate-limit budget.
      let rateLimitFailures = 0;
      let cooledDown = false;
      /** Publish a new read (none: the opening one is out); true when the
       * session is over. A stream read renews the retry budget; a recovery
       * resume alone cannot, since the next read may still fail. */
      const settled = async (next: NonNullable<ReadSnapshot['read']> | null, page?: StreamPage): Promise<boolean> => {
        if (next) {
          // One publish (one render) carries the view and the move it settled.
          const command = run.commands?.settle(position(next));
          this.#update({ read: next, trail: extendTrail(this.#snapshot.trail, next, page), ...(command ? { command } : {}) });
          verification = null;
          consecutiveFailures = 0;
          // Successful reads after an observed server cooldown establish real
          // recovery. Hintless collision loops retain their bounded budget.
          if (cooledDown) { rateLimitFailures = 0; cooledDown = false; }
        }
        const read = this.#snapshot.read!;
        this.#update({ connection: read.outcome ? 'ended' : read.state.status === 'pending' ? 'pending' : 'ready', retry: 0, failure: null });
        await run.commands?.read();
        return !this.#current(run) || !!read.outcome;
      };
      while (this.#current(run)) {
        try {
          if (!initialized) {
            this.#update({ connection: 'authenticating' });
            // The opening reads run at once (each is a relay round trip); the
            // resume is checked only after the manifest and presentation are.
            const resuming = transport.resume(signal);
            resuming.catch(() => {});
            let assets: VerifiedReads | undefined = verification?.reads;
            if (!assets) {
              const presenting = transport.presentation(signal);
              presenting.catch(() => {});
              if (!verification) {
                const manifest = await transport.manifest(signal);
                if (!this.#current(run)) return;
                checkManifest(binding, manifest);
                verification = { manifest: immutable(manifest) };
              }
              const metadata = await presenting;
              if (!this.#current(run)) return;
              if (metadata && metadata.catalog_sha256 !== binding.catalog_sha256) throw new SessionFailure('incompatible');
              assets = verification.reads = immutable({ manifest: verification.manifest, metadata });
            }
            const read = resumeRead(binding, this.#snapshot.read, await resuming);
            if (!this.#current(run)) return;
            const { metadata } = assets;
            this.#update({ read, trail: extendTrail(this.#snapshot.trail, read), metadata, metadataMissing: metadata === null });
            if (commands && !run.commands) {
              run.commandsBinding = journalBinding(binding, commands.protocol);
              run.commands = new CommandLifecycle({ effects: commands, binding: run.commandsBinding, signal,
                active: () => this.#current(run), context: this.commandContext,
                publish: command => this.#update({ command }), position: () => this.#snapshot.read && position(this.#snapshot.read) });
              await run.commands.recover();
              if (!this.#current(run)) return;
            }
            if (!cooledDown) verification = null;
            initialized = true;
            if (await settled(null)) return;
          }
          // The host pushes each page as it commits. A stream that delivered
          // pages and then dropped reopens at once from the last page's
          // cursor; one that delivered none counts as a failed read.
          const opened = this.#snapshot.read!;
          const streamCancel = this.#effects.cancellation();
          run.streamCancel = streamCancel;
          let delivered = false, mismatch = false;
          try {
            for await (const page of transport.stream(opened.next, streamCancel.signal, opened.state.status === 'available' ? opened.state.observation : null)) {
              if (!this.#current(run)) return;
              if (!page) { mismatch = true; break; }
              delivered = true;
              if (await settled(streamRead(binding, this.#snapshot.read!, page), page)) return;
            }
          } catch (error) {
            if (!delivered || !this.#current(run) || this.#effects.classify(error) !== 'disconnected') throw error;
          } finally { streamCancel.abort(); if (run.streamCancel === streamCancel) run.streamCancel = null; }
          if (!this.#current(run)) return;
          if (mismatch) {
            // Changes that do not lead to the host's digest: a full view replaces the view.
            const read = resumeRead(binding, this.#snapshot.read!, await transport.resume(signal));
            if (!this.#current(run)) return;
            if (await settled(read)) return;
          } else if (!delivered) throw new SessionFailure('disconnected');
        } catch (error) {
          if (!this.#current(run)) return;
          const kind = error instanceof SessionFailure ? error.kind : this.#effects.classify(error);
          if (!['rate-limited', 'unavailable', 'disconnected'].includes(kind)) throw new SessionFailure(kind);
          consecutiveFailures += 1;
          if (kind === 'rate-limited') rateLimitFailures += 1;
          const attempt = Math.max(consecutiveFailures, kind === 'rate-limited' ? rateLimitFailures : 0);
          if (attempt > 4) throw new SessionFailure(kind);
          this.#update({ connection: 'retrying', retry: attempt, failure: kind });
          const hint = kind === 'rate-limited' ? transport.retryAfter?.() ?? 0 : 0;
          const cooldown = Number.isFinite(hint) ? Math.min(MAX_READ_RETRY_MS, Math.max(0, hint)) : 0;
          if (cooldown === 0) verification = null;
          await this.#effects.wait(Math.max(500 * 2 ** (attempt - 1), cooldown), signal);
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
        this.#update({ connection: kind, failure: kind, ...(clear ? { read: null, trail: [], metadata: null } : {}) });
      }
    } finally { this.#finish(run); }
  };
}
