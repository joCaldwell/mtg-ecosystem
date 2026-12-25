import { setTimeout as delay } from "node:timers/promises";
import { GameClient } from "@multiverse/game-server-sdk";
import type { HostGameRef, GameIdentity, LimitStopKind, NativeGameStatus, SeatPlayer } from "../shared/contracts.ts";
import { nativeDiagnostics, nativeFailureCause, monotonicStamp, type NativeDiagnosticCause, type NativeFileDetail, type NativeTimingDetail } from "./native-diagnostics.ts";
import type { NativeFileObserver } from "./native-private.ts";
import { validSeatPlayer } from "./relay-protocol.ts";

/** `status.json`'s word for a game standing still at a limit. */
export const limitStop = (value: unknown): value is LimitStopKind | null => value === null || value === "paused" || value === "stopped";

/** The adapter's status boundary, separated for synthetic transport/file tests.
 * Reads remain lazy so child liveness is checked before private seat access. */
export async function nativeStatus(game: HostGameRef, signal: AbortSignal, input: {
  identity: GameIdentity;
  state?: { child: { exitCode: number | null; signalCode: string | null }; stopping: boolean; origin?: string;
    live?: boolean; catalog?: string;
    /** How many seats the native worker plays. */
    bots: number };
  /** The lifecycle's issued operator file; its capability reads seat 0 on a
   * reserved permit, so relayed browser reads never starve supervision. */
  operator(observe?: NativeFileObserver): string;
  readStatus(observe?: NativeFileObserver): string;
  diagnostic: ReturnType<typeof nativeDiagnostics>;
}): Promise<NativeGameStatus> {
  let cause: NativeDiagnosticCause = "state_unavailable";
  let fileDetail: NativeFileDetail | undefined;
  let timing: NativeTimingDetail | undefined, started = NaN, reported = false;
  const mark = (key: Exclude<keyof NativeTimingDetail, "timing_phase" | "timing_attempt">) => {
    const elapsed = monotonicStamp() - started;
    if (timing && Number.isFinite(elapsed) && elapsed >= 0) timing[key] = Math.min(86_400_000, elapsed);
  };
  const summary = () => {
    if (!timing || reported) return undefined;
    reported = true; mark("timing_elapsed_ms");
    return { ...timing };
  };
  // Even a fetch ignoring abort may never settle. Snapshot its current attempt
  // on cancellation without waiting for it or touching the Response body.
  const aborted = () => {
    const detail = summary();
    if (detail) input.diagnostic(game.id, "status", "status_timing", undefined, undefined, detail);
  };
  try {
    signal.throwIfAborted();
    const state = input.state;
    if (state && (state.child.exitCode !== null || state.child.signalCode !== null)) { cause = "child_already_exited"; throw new Error("Native lifecycle unavailable"); }
    if (!state || state.stopping || !state.live || !state.catalog) throw new Error("Native lifecycle unavailable");
    const catalog = state.catalog;
    cause = "identity_failure";
    if (!["catalog_sha256", "profile", "engine_build_id", "server_build_id"].every(key => game.identity[key as keyof GameIdentity] === input.identity[key as keyof GameIdentity])) throw new Error("Native lifecycle unavailable");
    cause = "private_file";
    const bytes = input.operator(detail => { fileDetail = detail; });
    cause = "schema_failure";
    const capability = operatorCapability(bytes, game.id);
    const originalFetch = globalThis.fetch;
    const sdk = new GameClient({ baseURL: state.origin!, matchId: game.id, capability,
      fetch: async function (this: typeof globalThis, ...args: Parameters<typeof fetch>) {
        mark("timing_request_ms");
        const response = await Reflect.apply(originalFetch, this, args);
        mark("timing_headers_ms");
        if (timing) timing.timing_phase = "resume";
        return response;
      } });
    signal.addEventListener("abort", aborted, { once: true });
    for (let attempt = 0; attempt < 4; attempt++) {
      started = monotonicStamp(); reported = false;
      timing = { timing_attempt: (attempt + 1) as 1 | 2 | 3 | 4, timing_phase: "fetch" };
      cause = "adapter_failure";
      const resume = await sdk.resume({ signal });
      mark("timing_resume_ms"); timing.timing_phase = "identity";
      cause = "identity_failure";
      if (resume.viewer !== 0 || resume.engine_build_id !== game.identity.engine_build_id || resume.server_build_id !== game.identity.server_build_id) throw new Error("Native lifecycle unavailable");
      cause = "private_file";
      fileDetail = { file_scope: "status" };
      timing.timing_phase = "status_file"; mark("timing_file_ms");
      const statusBytes = input.readStatus(detail => { fileDetail = { ...detail, file_scope: "status" }; });
      timing.timing_phase = "status_decode"; mark("timing_decode_ms");
      cause = "status_decode";
      const row = JSON.parse(statusBytes) as { version: number; people: { seat: number; waiting_since: number | null; hidden?: true; decision_token: string | null; clock_expired: boolean; out: boolean; handed?: SeatPlayer }[]; stalled: boolean; rule_fault: boolean; limit_stop: LimitStopKind | null };
      if (row.version !== 1 || !Array.isArray(row.people) || row.people[0]?.seat !== 0
        || !row.people.every(person => Number.isSafeInteger(person.seat) && typeof person.clock_expired === "boolean" && typeof person.out === "boolean" && (person.handed === undefined || validSeatPlayer(person.handed)) && (person.waiting_since === null || Number.isSafeInteger(person.waiting_since) && person.waiting_since >= 0))
        || typeof row.stalled !== "boolean" || typeof row.rule_fault !== "boolean" || !limitStop(row.limit_stop)) throw new Error("Native lifecycle unavailable");
      const token = resume.state.status === "available" ? resume.state.observation.decision?.token ?? null : null;
      timing.timing_phase = "compare"; mark("timing_compare_ms");
      const outcome: NativeGameStatus["outcome"] = resume.outcome ? resume.outcome.outcome === "win" ? { kind: "win", winner: resume.outcome.player } : { kind: "draw" } : null;
      // A stall shows in the automated seats. Among people alone nobody reports it, so it fails this
      // read: supervision starts the game again, and after too many tries waits for Resume.
      // A clock that ran out stands still too, and the read says whose.
      if (row.stalled && !state.bots && !outcome && !row.people.some(person => person.clock_expired)) { cause = "adapter_failure"; throw new Error("Native lifecycle unavailable"); }
      // The file is as new as this read when seat 0's decision agrees; another
      // person's is at most one sweep old. Diagnostics do not change the four
      // attempts, 100ms waits or final fail-closed rejection. Whoever else plays
      // seat 0 answers at once, so its decision never stands still to compare.
      if (row.people[0].decision_token === token || (row.people[0].handed?.player ?? "person") !== "person") return { identity: { ...input.identity }, catalog_sha256: catalog, consumers: Array.from({ length: state.bots }, () => row.stalled ? "failed" : "running"), people: row.people.map(({ seat, waiting_since, hidden, clock_expired, out, handed }) => ({ seat, waiting_since, ...(hidden && { hidden }), clock_expired, out, ...(handed && { handed }) })), rule_fault: row.rule_fault, limit_stop: row.limit_stop, outcome };
      input.diagnostic(game.id, "status", "token_mismatch", (attempt + 1) as 1 | 2 | 3 | 4, undefined, summary());
      timing.timing_phase = "retry_wait";
      await delay(100, undefined, { signal });
    }
    cause = "token_mismatch_exhausted";
    throw new Error("Native lifecycle unavailable");
  } catch (error) {
    input.diagnostic(game.id, "status", nativeFailureCause(error, signal, cause), undefined, fileDetail, summary());
    throw error;
  } finally { signal.removeEventListener("abort", aborted); }
}

/** game-server registry.rs IssuedFile, purpose "create". */
export function operatorCapability(bytes: string, matchId: string): string {
  const file = JSON.parse(bytes) as { purpose?: unknown; match_id?: unknown; initial?: { operator?: unknown } };
  const operator = file.initial?.operator;
  if (file.purpose !== "create" || file.match_id !== matchId || typeof operator !== "string" || !/^[0-9a-f]{64}$/.test(operator)) throw new Error("Native lifecycle unavailable");
  return operator;
}
