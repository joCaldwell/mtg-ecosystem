import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import type { BoardStart } from "@multiverse/game-server-sdk";
import type { GameCoordinatorOptions, GameDiagnosticEvent, GameOpening, GamePause, GameRecord, GameStopTarget, NativeGameAdapter, NativeGameStatus } from "../shared/contracts.ts";
import { ended, sameIdentity, statusValid, validateOpening, type CallFn } from "./games-admission.ts";
import { collectOpening } from "./relay-protocol.ts";

export interface SupervisionContext {
  ports: ApplicationPorts;
  options: GameCoordinatorOptions;
  sql: <T>(work: () => T) => Promise<T>;
  now: () => number;
  timeout: number;
  thinkTime: number;
  lifetime: number;
  isClosed: () => boolean;
  adapterFor: (game: { server?: string }) => NativeGameAdapter | undefined;
  browserQualified: (game: { server?: string }, adapter: NativeGameAdapter) => boolean;
  call: CallFn;
  diagnostic: (event: GameDiagnosticEvent) => void;
  read: (actor: Actor, id: string) => GameRecord;
  writeRecord: (record: GameRecord) => boolean;
  save: (record: GameRecord) => Promise<boolean>;
  owned: Map<string, GameRecord>;
  inflight: Map<string, Promise<GameRecord>>;
}

export function createGameSupervisor(ctx: SupervisionContext) {
  const { ports, options, sql, now, timeout, thinkTime, lifetime, isClosed, adapterFor, browserQualified, call, diagnostic, read, writeRecord, save, owned, inflight } = ctx;
  const { database: db, transaction } = ports;
  // Consecutive failed ensure/status calls per game on a host that stayed
  // connected. A live game rides out a few; a longer outage pauses it as
  // absence, which the next good sweep resumes, until too many in a row make
  // it a fault that waits for Resume.
  const failures = new Map<string, number>();
  const TOLERATED = 3, RETRIED = 12;
  // A finished game's host keeps serving reads this long, so the human seat's
  // open long poll (≤20 s) and its retries still bring the final view and outcome.
  const FINAL_READS_MS = 30_000;
  const finalReads = (game: GameRecord) => game.state === "completed" && !game.consumers_stopped && now() - (game.completed_at ?? 0) < FINAL_READS_MS;

  /** Fold a finished host absence into the record before it runs again. */
  function endAbsence(record: GameRecord) {
    if (record.absent_since == null) return;
    record.absent_ms = (record.absent_ms ?? 0) + Math.max(0, now() - record.absent_since);
    record.absent_since = null; record.resumed_at = now();
  }

  async function pause(native: NativeGameAdapter, record: GameRecord, reason: GamePause | "completed") {
    // Persist intent before stop. Recovery keeps trying stop if its acknowledgment
    // was lost. A supervision fault has no invented rules outcome.
    // An ended game only stops its seats: its state and cause stay as they are.
    if (reason !== "completed" && record.state !== "completed" && record.state !== "interrupted") {
      delete record.limit_stop;
      record.state = reason === "human_timeout" || reason === "lifetime_exceeded" || reason === "owner_ended" ? "interrupted" : "paused"; record.pause = reason;
    }
    await save(record);
    await call(signal => native.stop(structuredClone(record), reason, signal), timeout, { game_id: record.id, stage: "stop", phase: "operation" });
    record.consumers_stopped = true;
    await save(record);
    owned.delete(record.id);
  }

  /** The record's server is away or was removed. Absence pauses a live game
   * from the last moment it was supervised; nothing here is a game result. */
  async function away(record: GameRecord, server: string): Promise<GameRecord> {
    const live = record.state === "provisioning" || record.state === "active";
    if (!await sql(() => ports.servers.exists(server))) {
      // Removing a server revokes its key and ends its games, paused ones too,
      // with no result; the server stops its own games when the site refuses
      // it, so there is nothing left to acknowledge here.
      if (record.state !== "completed" && record.state !== "interrupted") { record.state = "interrupted"; record.pause = "native_unavailable"; record.outcome = null; }
      record.consumers_stopped = true; record.absent_since = null;
      await save(record); owned.delete(record.id); return record;
    }
    if (!record.consumers_stopped) owned.set(record.id, record);
    if (live) { record.state = "paused"; record.pause = "native_unavailable"; record.absent_since ??= Math.min(now(), record.updated_at); await save(record); }
    return record;
  }

  async function reconcile(record: GameRecord, onOpening?: (opening: GameOpening, adapter: NativeGameAdapter) => void): Promise<GameRecord> {
    if (isClosed()) return record;
    const native = adapterFor(record);
    if (record.server && !native) return away(record, record.server);
    if (!native?.lifecycle_qualified) return record;
    // The server is back: a game its absence paused resumes exactly.
    if (record.state === "paused" && record.pause === "native_unavailable" && record.absent_since != null) {
      // An obsolete host must not restart an absent game while updating.
      if (record.server && !browserQualified(record, native)) return record;
      endAbsence(record); record.state = "provisioning"; record.pause = null;
    }
    // Recovery must retain unacknowledged stop ownership before every state
    // branch, including already paused/completed/interrupted records.
    if (!record.consumers_stopped) owned.set(record.id, record);
    let supervising = false;
    try {
      if (!sameIdentity(record.identity, native.identity)) { diagnostic({ source: "coordinator", game_id: record.id, stage: "ensure", phase: "operation", cause: "identity_failure" }); owned.set(record.id, record); await pause(native, record, "identity_mismatch"); return record; }
      if (record.state === "paused" || record.state === "completed" || record.state === "interrupted") {
        if (record.consumers_stopped || finalReads(record)) return record;
        await pause(native, record, record.state === "completed" ? "completed" : record.pause!); return record;
      }
      record.consumers_stopped = false;
      owned.set(record.id, record);
      if (now() - record.created_at - (record.absent_ms ?? 0) >= lifetime) { await pause(native, record, "lifetime_exceeded"); return record; }
      // Reserve durable cleanup ownership before any operation that may start
      // consumers. A concurrent account deletion must observe this false flag
      // and atomically retain its minimal native stop identity.
      if (!await save(record)) { owned.delete(record.id); return record; }
      supervising = true;
      const wantOpening = Boolean(onOpening) && browserQualified(record, native);
      let status: NativeGameStatus;
      let bundledOpening: GameOpening | undefined;
      const board = record.bots ? undefined : await sql(() => {
        const row = db.prepare("SELECT board_json FROM game_boards WHERE game_id=?").get(record.id) as { board_json: string } | undefined;
        return row && JSON.parse(row.board_json) as BoardStart;
      });
      if (native.ensureWithStatus) {
        const ensured = await call(signal => native.ensureWithStatus!(structuredClone(record), { opening: wantOpening, ...(board ? { board } : {}) }, signal), timeout, { game_id: record.id, stage: "ensure", phase: "operation" });
        status = ensured.status;
        bundledOpening = ensured.opening;
      } else {
        await call(signal => native.ensure(structuredClone(record), signal, board), timeout, { game_id: record.id, stage: "ensure", phase: "operation" });
        status = await call(signal => native.status(structuredClone(record), signal), timeout, { game_id: record.id, stage: "status", phase: "operation" });
      }
      supervising = false; failures.delete(record.id);
      const validStatus = statusValid(status, !!record.server, now);
      // The host's first report names the match's own catalog for good.
      if (validStatus && record.catalog_sha256 === undefined) {
        record.catalog_sha256 = status.catalog_sha256;
        await save(record);
      }
      if (!validStatus || !sameIdentity(record.identity, status.identity) || record.catalog_sha256 !== status.catalog_sha256) {
        diagnostic({ source: "coordinator", game_id: record.id, stage: "status", phase: "operation", cause: validStatus ? "identity_failure" : "status_invalid" });
        await pause(native, record, "identity_mismatch"); return record;
      }
      if (status.outcome) {
        record.outcome = status.outcome.kind === "draw" ? { kind: "draw" } : { kind: "win", winner: status.outcome.winner };
        record.state = "completed"; record.pause = null; delete record.limit_stop; record.completed_at = now();
        await save(record); return record;
      }
      // The native clock is the human's decision limit; its seats stop on it,
      // so read it before their exit looks like a consumer failure.
      if (status.human_clock_expired) { await pause(native, record, "human_timeout"); return record; }
      // A rules error stops the game for good; resuming would only replay it.
      if (status.rule_fault) { await pause(native, record, "rule_fault"); return record; }
      if (status.consumers.some(v => v !== "running")) { await pause(native, record, "consumer_failed"); return record; }
      // At a limit the host stands still and waits: never the site's own pause, which would stop it.
      if (status.limit_stop) record.limit_stop = status.limit_stop; else delete record.limit_stop;
      if (!record.server) {
        if (record.host_waiting_since === undefined) record.human_waiting_since = status.human_waiting_since;
        else if (status.human_waiting_since !== record.host_waiting_since) { delete record.host_waiting_since; record.human_waiting_since = status.human_waiting_since; }
      }
      else if (status.human_waiting_since === null) { record.human_waiting_since = null; record.host_waiting_since = null; }
      else if (status.human_waiting_since !== record.host_waiting_since) { record.host_waiting_since = status.human_waiting_since; record.human_waiting_since = now(); }
      if (record.human_waiting_since !== null && now() - Math.max(record.human_waiting_since, record.resumed_at ?? 0) >= thinkTime) { await pause(native, record, "human_timeout"); return record; }
      record.state = "active"; record.pause = null;
      if (!await save(record)) { await call(signal => native.stop(record, "owner_deleted", signal), timeout, { game_id: record.id, stage: "stop", phase: "owner_deleted" }); owned.delete(record.id); return record; }
      if (wantOpening) {
        if (!bundledOpening && !native.ensureWithStatus && native.proxy) {
          const collected = await call(signal => collectOpening(native, structuredClone(record), signal)).catch(() => undefined);
          if (collected?.opening) bundledOpening = { bootstrap_file: collected.bootstrap_file, ...collected.opening };
        }
        const verified = validateOpening(native, record, bundledOpening);
        if (verified) onOpening!(verified, native);
      }
    } catch {
      const lost = !!record.server && adapterFor(record) !== native;
      const failed = supervising && !lost ? (failures.get(record.id) ?? 0) + 1 : 0;
      if (failed) failures.set(record.id, failed);
      // A slow or failed call to a host that is still there leaves a live game running.
      if (failed && failed < TOLERATED && record.state === "active") return record;
      if (record.state !== "completed" && record.state !== "interrupted") {
        record.state = "paused"; record.pause = "native_unavailable";
        // Losing the server mid-operation is absence, not a fault; so is a
        // short outage of one still connected.
        if (lost || failed && failed < RETRIED) record.absent_since ??= Math.min(now(), record.updated_at);
        await save(record);
      }
      // Do not release the consumer lease on failed stop; next sweep retries.
      try { await call(signal => native.stop(record, record.state === "completed" ? "completed" : "native_unavailable", signal), timeout, { game_id: record.id, stage: "stop", phase: "cleanup" }); record.consumers_stopped = true; await save(record); owned.delete(record.id); } catch { /* retained for supervision retry */ }
    }
    return record;
  }

  function run(record: GameRecord, restartActor?: Actor, onOpening?: (opening: GameOpening, adapter: NativeGameAdapter) => void): Promise<GameRecord> {
    const existing = inflight.get(record.id); if (existing && !restartActor) return existing;
    // Tick/admission may have awaited other work since their initial read.
    // Serialize by game and re-read current durable state before applying any
    // lifecycle transition; a stale snapshot must never erase a rules outcome.
    const task = (async () => {
      // An explicit resume queues AFTER a pending stop acknowledgment. Ordinary
      // sweeps coalesce; they must not consume and lose a human restart intent.
      if (existing) await existing;
      const current = await sql(() => transaction(() => {
        const row = restartActor ? read(restartActor, record.id) : (() => {
          const saved = db.prepare("SELECT record_json FROM game_launches WHERE id=?").get(record.id) as { record_json: string } | undefined;
          return saved ? JSON.parse(saved.record_json) as GameRecord : null;
        })();
        if (row && restartActor && !isClosed() && (!row.server || options.servers?.browser_session_qualified(row.server)) && row.state === "paused" && row.pause !== "human_timeout" && row.pause !== "lifetime_exceeded" && row.pause !== "rule_fault") {
          failures.delete(row.id); endAbsence(row); row.state = "provisioning"; row.pause = null; row.consumers_stopped = false;
          if (!writeRecord(row)) throw new ServiceError("This game is no longer available.", 404);
        }
        return row;
      }));
      return current ? reconcile(current, onOpening) : record;
    })().finally(() => { if (inflight.get(record.id) === task) inflight.delete(record.id); });
    inflight.set(record.id, task); return task;
  }

  /** Runs the game and hands its first reads to the caller while they are current. */
  async function runOpened(actor: Actor, record: GameRecord, restartActor?: Actor): Promise<{ game: GameRecord; opening?: GameOpening }> {
    let opening: GameOpening | undefined;
    let openingAdapter: NativeGameAdapter | undefined;
    const game = await run(record, restartActor, (bundled, adapter) => { opening = bundled; openingAdapter = adapter; });
    const verified = await sql(() => read(actor, game.id));
    const safeOpening = !isClosed() && verified.state === "active" && opening && openingAdapter && adapterFor(verified) === openingAdapter
      && browserQualified(verified, openingAdapter) && sameIdentity(verified.identity, openingAdapter.identity)
      ? validateOpening(openingAdapter, verified, opening) : undefined;
    return { game, ...(safeOpening ? { opening: safeOpening } : {}) };
  }

  /** Runs `work` in this game's supervision slot, after any work already
   * there, so a sweep cannot reconcile a stale snapshot over it. Its error
   * reaches only this caller. */
  async function exclusive<T>(id: string, snapshot: GameRecord, work: () => Promise<T>): Promise<T> {
    const existing = inflight.get(id);
    let outcome: { value: T } | { error: unknown } | undefined;
    const task = (async () => {
      await existing?.catch(() => {});
      try { outcome = { value: await work() }; } catch (error) { outcome = { error }; }
      return snapshot;
    })().finally(() => { if (inflight.get(id) === task) inflight.delete(id); });
    inflight.set(id, task);
    await task;
    if (!outcome || "error" in outcome) throw outcome?.error;
    return outcome.value;
  }

  async function drainStopJobs(): Promise<void> {
    const jobs = await sql(() => db.prepare("SELECT id,target_json FROM game_stop_jobs").all() as { id: string; target_json: string }[]);
    for (const job of jobs) {
      try {
        const target = JSON.parse(job.target_json) as GameStopTarget;
        const native = adapterFor(target);
        // A removed server (account deletion removes them all) was refused by
        // the site and stopped its own games; an away one is retried later.
        // The record is gone, so the host also deletes the game's stored data;
        // a reported game the owner removed never gets here.
        const gone = !!target.server && !native && !await sql(() => ports.servers.exists(target.server!));
        if (!gone && !native?.lifecycle_qualified) continue;
        // Only a build this site approves deletes the game's data on this stop;
        // an older one would stop it, keep the data and lose the job.
        if (!gone && target.server && !options.servers?.browser_session_qualified(target.server)) continue;
        if (!gone) await call(signal => native!.stop(target, "owner_deleted", signal), timeout, { game_id: target.id, stage: "stop", phase: "owner_deleted" });
        await sql(() => db.prepare("DELETE FROM game_stop_jobs WHERE id=? AND target_json=?").run(job.id, job.target_json));
        owned.delete(job.id);
      } catch { /* durable minimal handoff survives account/process deletion */ }
    }
  }

  async function tick(): Promise<void> {
    if (isClosed() || !options.native?.lifecycle_qualified && !options.servers) return;
    const rows = await sql(() => db.prepare("SELECT record_json FROM game_launches").all() as { record_json: string }[]);
    const records = rows.map(row => JSON.parse(row.record_json) as GameRecord);
    // A game whose server record is gone ends, paused or not, even when its
    // removal was interrupted or predates this process.
    const servers = new Set(records.flatMap(r => r.server && !ended(r) ? [r.server] : []));
    const removed = new Set<string>();
    for (const server of servers) if (!options.servers?.adapter(server) && !await sql(() => ports.servers.exists(server))) removed.add(server);
    // One queue per adapter: games on one host run in turn, but a server that
    // never answers cannot stall supervision of the site's or anyone else's.
    const queues = new Map<string, GameRecord[]>();
    // A game paused for absence comes back when its host answers again.
    for (const record of records) if ((!["completed", "paused", "interrupted"].includes(record.state)) || record.pause === "native_unavailable" && record.absent_since != null || !record.consumers_stopped || owned.has(record.id) || record.server && removed.has(record.server) && !ended(record)) {
      const key = record.server ?? "", queue = queues.get(key);
      if (queue) queue.push(record); else queues.set(key, [record]);
    }
    await Promise.allSettled([...queues.values()].map(async queue => { for (const record of queue) await run(record); }));
    // Clean up ended practice games only after consumers have stopped and final
    // viewing has ended; deleting the row triggers `game_stop_jobs` to remove
    // only the practice directory on disk without touching the source match.
    for (const record of records) {
      if (record.practice && ended(record) && record.consumers_stopped && !finalReads(record) && !inflight.has(record.id)) {
        await sql(() => db.prepare(
          "DELETE FROM game_launches WHERE id=? AND json_extract(record_json,'$.practice') IS NOT NULL AND json_extract(record_json,'$.consumers_stopped')=1 AND json_extract(record_json,'$.state') IN ('completed','interrupted')",
        ).run(record.id));
        owned.delete(record.id);
      }
    }
    await drainStopJobs();
  }

  return { finalReads, pause, run, runOpened, exclusive, drainStopJobs, tick };
}
