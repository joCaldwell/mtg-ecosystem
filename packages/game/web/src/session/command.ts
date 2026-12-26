import type { CommandEnvelope, CommandExecution, Answer, RejectionReason, SubmissionResult } from '@multiverse/game-server-sdk';
import type { CommandJournal, DefinitiveDisposition, JournalBinding, JournalRecord } from './contracts.ts';
import { JournalFailure, sameBinding, type CommandCodec, type JournalFailureKind } from './journal.ts';
import { immutable } from './read-state.ts';

export interface CommandContext {
  readonly binding: JournalBinding;
  readonly incarnation: number;
  readonly revision: string;
  readonly token: string;
}
/** Only a new, explicit human callback creates an envelope. No stored draft or
 * automatic policy may invoke this action after a rejection or new decision. */
export interface DecisionIntent {
  readonly kind: 'decision';
  readonly source: 'human';
  readonly context: CommandContext;
  readonly response: Answer;
}
/** Conceding (CR 104.3a), only from the player's explicit confirmation, at
 * the read the player saw; it needs no decision of theirs. */
export interface ConcedeIntent {
  readonly kind: 'concede';
  readonly source: 'human';
  readonly revision: string;
}
export interface CommandTransport {
  submitExact(exactBody: string, signal: AbortSignal): Promise<SubmissionResult>;
  execution(id: string, signal: AbortSignal): Promise<CommandExecution | null>;
  cancelQueued(id: string, signal: AbortSignal): Promise<SubmissionResult>;
}
/** The latest committed read: its revision and the decision it offers. */
export interface ReadPosition { readonly revision: string; readonly token: string | null }
export interface CommandEffects {
  readonly journal: CommandJournal<CommandEnvelope>;
  readonly codec: CommandCodec;
  readonly transport: CommandTransport;
  readonly protocol: string;
  readonly protocolVersion: number;
  newId(): string;
}
export type CommandPhase = 'disabled' | 'scanning' | 'ready' | 'sending' | 'unresolved' | 'blocked';
export interface CommandSnapshot {
  readonly phase: CommandPhase;
  readonly commandId: string | null;
  readonly disposition: DefinitiveDisposition | null;
  /** Identifies a confirmed move even if recovery finished before the table mounted. */
  readonly consumedId: string | null;
  readonly rejection: RejectionReason | null;
  readonly failure: JournalFailureKind | 'binding' | 'transport' | null;
}
export const disabledCommand = (): CommandSnapshot => ({ phase: 'disabled', commandId: null, disposition: null, consumedId: null, rejection: null, failure: null });
export function journalBinding(binding: import('./read-state.ts').ReadBinding, protocol: string): JournalBinding {
  return immutable({ origin: binding.server_origin, match: binding.match_id, seat: String(binding.viewer), engineBuild: binding.engine_build_id,
    serverBuild: binding.server_build_id, protocol });
}
function sameContext(a: CommandContext | null, b: CommandContext): boolean {
  return !!a && a.incarnation === b.incarnation && a.revision === b.revision && a.token === b.token && sameBinding(a.binding, b.binding);
}
/** Owned by the existing read generation. One move costs one host round trip:
 * the send, while the open long poll brings the new view. */
export class CommandLifecycle {
  readonly #effects: CommandEffects;
  readonly #binding: JournalBinding;
  readonly #signal: AbortSignal;
  readonly #active: () => boolean;
  readonly #context: () => CommandContext | null;
  readonly #publish: (snapshot: CommandSnapshot) => void;
  readonly #position: () => ReadPosition | null;
  #state: CommandSnapshot = { ...disabledCommand(), phase: 'scanning' };
  #record: JournalRecord<CommandEnvelope> | null = null;
  /** The host accepted #record in this session (or reported it pending). */
  #accepted = false;
  /** The running transport step, 0 when none. A read can settle it to ready
   * before its call returns; a move made then starts the next step, so each
   * step clears only its own mark. */
  #busy = 0;
  #steps = 0;
  #attempts = 0;
  /** Currently in-flight submitIntent promise, if any, so a final outcome from
   * /events can let its confirmation settle before cancelling the session. */
  #inflight: Promise<void> | null = null;
  /** Journal writes run in order, off the path of a move. */
  #journal: Promise<void> = Promise.resolve();
  constructor(options: { effects: CommandEffects; binding: JournalBinding; signal: AbortSignal; active(): boolean;
    context(): CommandContext | null; publish(snapshot: CommandSnapshot): void; position(): ReadPosition | null }) {
    this.#effects = options.effects; this.#binding = options.binding; this.#signal = options.signal;
    this.#active = options.active; this.#context = options.context; this.#publish = options.publish; this.#position = options.position;
  }
  #update(patch: Partial<CommandSnapshot>): void {
    if (!this.#active()) return;
    this.#state = immutable({ ...this.#state, ...patch }); this.#publish(this.#state);
  }
  #fail(error: unknown): void {
    this.#update({ phase: error instanceof JournalFailure || !this.#record ? 'blocked' : 'unresolved',
      failure: error instanceof JournalFailure ? error.kind : 'transport' });
  }
  #store(write: () => Promise<void>): void { this.#journal = this.#journal.then(write).catch(() => {}); }
  async recover(): Promise<void> {
    this.#update({ phase: 'scanning' });
    try {
      if (!this.#active()) return;
      // Seat-only scan happens BEFORE comparing/selecting current build bindings.
      const records = await this.#effects.journal.unresolved(this.#binding);
      if (!this.#active()) return;
      if (records.length > 1) throw new JournalFailure('corrupt');
      this.#record = records[0] ?? null;
      if (this.#record && !sameBinding(this.#record.binding, this.#binding)) {
        this.#update({ phase: 'blocked', commandId: this.#record.envelope.command_id, failure: 'binding' }); return;
      }
      this.#update({ phase: this.#record ? 'unresolved' : 'ready', commandId: this.#record?.envelope.command_id ?? null });
    } catch (error) { this.#fail(error); }
  }
  #resolve(disposition: DefinitiveDisposition): void {
    if (!this.#active()) return;
    const record = this.#record!;
    this.#record = null; this.#accepted = false;
    this.#update({ phase: 'ready', commandId: null, disposition, consumedId: disposition === 'consumed' ? record.envelope.command_id : null, failure: null });
    this.#store(() => this.#effects.journal.resolve(record, disposition));
  }
  /** An accepted decision binds to the host's next advance, which commits a
   * new view (game-server worker.rs submit): a read past the revision it
   * expected that no longer offers its decision means the rules consumed it.
   * That holds too after a status check failed, as while the host was away.
   * Settles without publishing, so the read's own update carries it. */
  settle(position: ReadPosition): CommandSnapshot | null {
    const record = this.#record, command = record?.envelope.command;
    if (!record || !this.#accepted || !this.#active() || this.#state.phase !== 'unresolved'
      || position.revision === record.envelope.expected_revision || command?.kind !== 'decision' || position.token === command.token) return null;
    this.#record = null; this.#accepted = false;
    this.#state = immutable({ ...this.#state, phase: 'ready', commandId: null, disposition: 'consumed', consumedId: record.envelope.command_id, failure: null });
    this.#store(() => this.#effects.journal.resolve(record, 'consumed'));
    return this.#state;
  }
  /** After each committed read. A recovered record, never accepted here, asks the host. */
  async read(): Promise<void> {
    if (!this.#record || this.#state.failure === 'binding') return;
    if (!this.#accepted) { await this.reconcile(); return; }
    const position = this.#position(), settled = position && this.settle(position);
    if (settled) this.#publish(settled);
  }
  /** A consumed answer can leave the view unchanged, and then no read comes:
   * ask the host about the accepted command a little later. */
  #later(record: JournalRecord<CommandEnvelope>, delay: number): void {
    const timer = setTimeout(() => {
      if (this.#record !== record || this.#state.phase !== 'unresolved' || this.#state.failure) return;
      void this.reconcile().then(() => { if (delay < 4000) this.#later(record, delay * 2); });
    }, delay);
    this.#signal.addEventListener('abort', () => clearTimeout(timer), { once: true });
  }
  async #submission(result: SubmissionResult): Promise<void> {
    if (!this.#active()) return;
    if (result.command_id !== this.#record?.envelope.command_id) throw new Error('command identity');
    if (result.status === 'accepted') {
      this.#accepted = true;
      this.#update({ phase: 'unresolved', failure: null });
      // The long poll may have brought the new view before this reply.
      const record = this.#record;
      await this.read();
      if (record && this.#record === record) this.#later(record, 400);
    } else { this.#update({ rejection: result.reason }); this.#resolve(result.reason === 'cancelled' ? 'cancelled' : 'rejected'); }
  }
  /** Wait up to `maxWaitMs` for an in-flight submission to settle (bounded by
   * session cancellation), without blocking UI rendering of the outcome. */
  async awaitInFlight(maxWaitMs: number): Promise<void> {
    const task = this.#inflight;
    if (!task || !this.#active()) return;
    await new Promise<void>(resolve => {
      let done = false;
      const finish = () => { if (!done) { done = true; clearTimeout(timer); this.#signal.removeEventListener('abort', finish); resolve(); } };
      const timer = setTimeout(finish, maxWaitMs);
      this.#signal.addEventListener('abort', finish, { once: true });
      void task.finally(finish);
    });
  }
  async submitIntent(intent: DecisionIntent | ConcedeIntent): Promise<void> {
    if (!this.#active() || this.#state.phase !== 'ready' || intent.source !== 'human') return;
    if (intent.kind === 'decision' ? !sameContext(this.#context(), intent.context) : this.#position()?.revision !== intent.revision) return;
    const step = this.#busy = ++this.#steps;
    const task = this.#sendIntent(intent, step);
    this.#inflight = task;
    try { await task; }
    finally { if (this.#inflight === task) this.#inflight = null; }
  }
  async #sendIntent(intent: DecisionIntent | ConcedeIntent, step: number): Promise<void> {
    try {
      const prepared = this.#effects.codec.prepare({ protocol_version: this.#effects.protocolVersion, command_id: this.#effects.newId(),
        ...intent.kind === 'decision'
          ? { expected_revision: intent.context.revision, command: { kind: 'decision', token: intent.context.token, answer: intent.response } }
          : { expected_revision: intent.revision, command: { kind: 'concede' } } });
      const record: JournalRecord<CommandEnvelope> = immutable({ version: 1, binding: this.#binding, ...prepared });
      this.#record = record; this.#accepted = false; this.#attempts = 0;
      this.#update({ phase: 'sending', commandId: record.envelope.command_id, disposition: null, consumedId: null, rejection: null, failure: null });
      // Saved beside the send, so a reload mid-move still finds it; the
      // host deduplicates by command id, so nothing waits on storage.
      this.#store(() => this.#effects.journal.persist(record));
      await this.#submission(await this.#effects.transport.submitExact(record.exactBody, this.#signal));
    } catch (error) { this.#fail(error); }
    finally { if (this.#busy === step) this.#busy = 0; }
  }
  /** The host's status of the unresolved command, from a read, the later
   * check or the human retry callback. Absent execution row is NEVER a resolution. */
  async reconcile(manual = false): Promise<void> {
    if (!this.#active() || this.#busy || !this.#record || this.#state.failure === 'binding'
      || (this.#state.phase === 'blocked' && !manual) || (!manual && this.#attempts >= 4)) return;
    const step = this.#busy = ++this.#steps, record = this.#record; this.#attempts++;
    try {
      const execution = await this.#effects.transport.execution(record.envelope.command_id, this.#signal);
      // A read may have settled it meanwhile.
      if (!this.#active() || this.#record !== record) return;
      if (execution && execution.command_id !== record.envelope.command_id) throw new Error('command identity');
      if (!execution) {
        this.#update({ phase: 'sending' });
        if (!this.#active()) return;
        await this.#submission(await this.#effects.transport.submitExact(record.exactBody, this.#signal));
      } else {
        // Authority: game-server/src/protocol.rs CommandExecutionStatus and
        // worker.rs durable execution updates. No observation/token heuristics.
        switch (execution.status.status) {
          case 'pending': this.#accepted = true; this.#update({ phase: 'unresolved', failure: null }); break;
          case 'consumed_by_rules': this.#resolve('consumed'); break;
          case 'discarded_by_departure': this.#resolve('departure-discarded'); break;
          case 'cancelled': this.#resolve('cancelled'); break;
          case 'rejected': this.#update({ rejection: execution.status.reason }); this.#resolve(execution.status.reason === 'cancelled' ? 'cancelled' : 'rejected'); break;
        }
      }
    } catch (error) { if (this.#record === record) this.#fail(error); }
    finally { if (this.#busy === step) this.#busy = 0; }
  }
  /** Requests cancellation of a SERVER-QUEUED command. It never cancels a local
   * draft, clears a missing command, or reverses accepted rules input. */
  async cancelQueued(): Promise<void> {
    if (!this.#active() || this.#busy || !this.#record || this.#state.failure === 'binding') return;
    const step = this.#busy = ++this.#steps;
    try { await this.#submission(await this.#effects.transport.cancelQueued(this.#record.envelope.command_id, this.#signal)); }
    catch (error) { this.#fail(error); }
    finally { if (this.#busy === step) this.#busy = 0; }
  }
}
