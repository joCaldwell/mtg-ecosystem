import type { ChildProcess } from "node:child_process";

export async function deadline<T>(work: Promise<T>, milliseconds: number): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try { return await Promise.race([work, new Promise<never>((_, fail) => { timer = setTimeout(() => fail(Error("deadline")), milliseconds); })]); }
  finally { clearTimeout(timer); }
}

export function readCooldownPending(rateCount: number, resumesAtLastRate: number, successfulResumes: number) {
  return rateCount > 0 && successfulResumes <= resumesAtLastRate;
}

/** Browser-observation ledger, never a command sender or journal writer. A
 * missing execution only permits byte-identical delivery of an existing intent. */
export class SubmissionAudit<T> {
  readonly records = new Map<string, { body: string; original: T; attempts: number; rateLimited: boolean;
    missing: boolean; accepted: boolean; consumed: boolean; resolved: boolean; resumeAtRate: number }>();
  active: string | null = null;
  attempts = 0; replays = 0; rateLimits = 0; missingExecutions = 0; resolutions = 0; recovered = 0;
  attempt(id: string, body: string, original?: T) {
    let record = this.records.get(id);
    const replay = Boolean(record);
    if (record) {
      if (body !== record.body) throw Error("replay_changed_bytes");
      if (original !== undefined || this.active !== id || record.consumed || record.resolved
        || !record.rateLimited || !record.missing) throw Error("unexplained_command_replay");
      if (record.attempts >= 5) throw Error("submission_attempt_bound");
      record.missing = false; this.replays++;
    } else {
      if (this.active !== null || original === undefined) throw Error("new_intent_while_unresolved");
      record = { body, original: structuredClone(original), attempts: 0, rateLimited: false,
        missing: false, accepted: false, consumed: false, resolved: false, resumeAtRate: 0 };
      this.records.set(id, record); this.active = id;
    }
    record.attempts++; this.attempts++;
    return { replay, original: record.original };
  }
  #record(id: string) { const value = this.records.get(id); if (!value) throw Error("unrelated_command_response"); return value; }
  rateLimited(id: string, successfulResumes: number) {
    const record = this.#record(id); record.rateLimited = true; record.resumeAtRate = successfulResumes; this.rateLimits++;
  }
  missing(id: string) {
    const record = this.#record(id); this.missingExecutions++;
    if (!record.consumed && !record.resolved) record.missing = true;
  }
  accepted(id: string) { this.#record(id).accepted = true; }
  consumed(id: string) { this.#record(id).consumed = true; }
  resolve(id: string) {
    const record = this.#record(id);
    if (!record.accepted || !record.consumed || record.resolved || this.active !== id) throw Error("unproven_command_resolution");
    record.resolved = true; this.active = null; this.resolutions++;
    if (record.rateLimited) this.recovered++;
  }
  get pendingRateLimited() { return this.active !== null && this.records.get(this.active)!.rateLimited; }
}

/** Waits only for the caller's authoritative UI/receipt predicate. Observed read
 * cooldown can extend 20s to 90s; it never establishes command disposition. */
export async function waitForUiRead(effects: {
  end: number; code: string; now(): number; healthy(): void; ratePending(): boolean;
  predicate(): Promise<boolean>; wait(): Promise<void>; onCooldown(): void;
}) {
  const started = effects.now(); let extended = false;
  for (;;) {
    effects.healthy();
    if (!extended && effects.ratePending()) { extended = true; effects.onCooldown(); }
    if (effects.now() >= Math.min(effects.end, started + (extended ? 90_000 : 20_000))) throw Error(effects.code);
    if (await effects.predicate()) return extended;
    await effects.wait();
  }
}

/** Receipt-only parsing; this never schedules or changes product I/O. */
export function boundedRetryAfter(value: string | null, now: number): number | null {
  if (value === null) return null;
  const seconds = /^\d+$/.test(value) ? Number(value) : Math.ceil((Date.parse(value) - now) / 1_000);
  return Number.isSafeInteger(seconds) && seconds >= 0 && seconds <= 60 ? seconds : null;
}
class ShutdownCancellation extends Error {}
export interface NaturalCompletionEvidence {
  recordState: string;
  recordedOutcome: { kind: "win"; winner: number } | { kind: "draw" } | null;
  observedOutcome: { outcome: "win"; player: number } | { outcome: "draw" } | null;
  outcomeVisible: boolean;
  journalUnresolved: boolean;
}

/** Cancellation is classified only at the response-body transport boundary.
 * Syntax/schema/context errors and page errors never become shutdown noise. */
export class ObserverAudit {
  closing = false;
  protocolFailed = false;
  pageErrors = 0;
  expectedCancellations = 0;
  readonly #jobs = new Set<Promise<void>>();
  expectedAbort(errorText?: string) { return this.closing && ["net::ERR_ABORTED", "NS_BINDING_ABORTED"].includes(errorText ?? ""); }
  track(operation: () => Promise<void>) {
    const job = Promise.resolve().then(operation).catch(error => {
      if (this.closing && error instanceof ShutdownCancellation) this.expectedCancellations++;
      else this.protocolFailed = true;
    });
    this.#jobs.add(job); void job.finally(() => this.#jobs.delete(job));
    return job;
  }
  async json(response: { json(): Promise<any>; request(): { failure(): { errorText: string } | null } }) {
    try { return await response.json(); }
    catch (error) {
      if (this.expectedAbort(response.request().failure()?.errorText) && !(error instanceof SyntaxError)) throw new ShutdownCancellation();
      throw error;
    }
  }
  async drain(milliseconds: number) {
    const end = Date.now() + milliseconds;
    do {
      if (this.#jobs.size) await deadline(Promise.all([...this.#jobs]), Math.max(1, end - Date.now()));
      // Context/browser close is awaited first. Flush queued response/pageerror
      // callbacks as well as jobs created while an earlier body was draining.
      await new Promise<void>(done => setImmediate(done));
    } while (this.#jobs.size && Date.now() < end);
    if (this.#jobs.size) throw Error("observer_drain_deadline");
  }
  verdict(failure: string, complete: boolean, natural?: NaturalCompletionEvidence) {
    let reason = failure || (this.pageErrors ? "page_error" : this.protocolFailed ? "protocol_failed" : !complete ? "all_command_proofs" : "");
    if (!reason && natural) {
      const recorded = natural.recordedOutcome, observed = natural.observedOutcome;
      // Consumed command prefixes, elapsed bounds and operational pauses are
      // useful receipts, but none qualifies a completed natural game.
      reason = natural.journalUnresolved ? "natural_unresolved_command"
        : natural.recordState !== "completed" || !recorded ? "natural_game_not_completed"
        : recorded.kind === "win" && (!Number.isInteger(recorded.winner) || recorded.winner < 0 || recorded.winner > 3) ? "natural_invalid_outcome"
        : observed && (observed.outcome !== recorded.kind || (observed.outcome === "win" && recorded.kind === "win" && observed.player !== recorded.winner)) ? "natural_outcome_mismatch"
        : !natural.outcomeVisible ? "natural_outcome_not_visible" : "";
    }
    return { passed: !reason, failure: reason };
  }
}

/** Always escalates a stalled owned child and releases IPC, then independently
 * bounds native/lease verification. Escalation remains an incomplete cleanup. */
export async function finishOwnedChild(child: ChildProcess, join: (signal: AbortSignal) => Promise<number>,
  limits = { graceful: 40_000, term: 20_000, kill: 5_000, join: 25_000 }) {
  let exited = child.exitCode !== null || child.signalCode !== null;
  const closed = exited ? Promise.resolve() : new Promise<void>(done => child.once("close", () => { exited = true; done(); }));
  let escalated = false, leases = 0, verified = false;
  try {
    if (child.connected) { try { child.send({ stop: true }, () => {}); } catch { /* escalation still runs */ } }
    try { await deadline(closed, limits.graceful); }
    catch {
      escalated = true; child.kill("SIGTERM");
      try { await deadline(closed, limits.term); }
      catch { child.kill("SIGKILL"); await deadline(closed, limits.kill).catch(() => {}); }
    }
  } finally {
    if (child.connected) { try { child.disconnect(); } catch { /* channel already closing */ } }
    if (!exited) child.unref();
    const abort = new AbortController();
    try { leases = await deadline(Promise.resolve().then(() => join(abort.signal)), limits.join); verified = true; }
    catch { verified = false; }
    finally { abort.abort(); }
  }
  return { complete: exited && !escalated && child.exitCode === 0 && verified, exited, escalated,
    ipcDisconnected: !child.connected, verified, leases };
}
