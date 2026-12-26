import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import type { BoardStart } from "@multiverse/game-server-sdk";
import type { GameCoordinatorOptions, GameDiagnosticEvent, GameOpening, GamePause, StoredGame, GameStopTarget, NativeGameAdapter, NativeGameStatus, SeatChange, SeatChanged, SeatWait } from "../shared/contracts.ts";
import { ended, sameIdentity, statusValid, validateOpening, type CallFn } from "./games-admission.ts";
import type { FinalReads } from "./final-reads.ts";
import type { Presence } from "./presence.ts";
import type { Signals } from "./signals.ts";
import { readDepartures } from "./native-routes.ts";
import { hostGame, hostRef, seatCall } from "./host-game.ts";
import { collectOpening, MissingMatch } from "./relay-protocol.ts";
import { seatGrant } from "./game-view.ts";
import { heard, playerOf, playing, rememberDepartures } from "./seat-players.ts";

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
  read: (actor: Actor, id: string) => StoredGame;
  writeRecord: (record: StoredGame) => boolean;
  save: (record: StoredGame) => Promise<boolean>;
  owned: Map<string, StoredGame>;
  inflight: Map<string, Promise<StoredGame>>;
  presence: Presence;
  signals: Signals;
  reads: FinalReads;
}

/** Ends a game without a result; `seat` is whoever is gone. */
export function interrupt(record: StoredGame, pause: GamePause, seat?: number): void {
  delete record.limit_stop;
  record.state = "interrupted"; record.pause = pause; record.outcome = null; record.absent_since = null;
  if (seat !== undefined) record.pause_seat = seat;
}

export function createGameSupervisor(ctx: SupervisionContext) {
  const { ports, options, sql, now, timeout, thinkTime, lifetime, isClosed, adapterFor, browserQualified, call, diagnostic, read, writeRecord, save, owned, inflight, presence, signals, reads } = ctx;
  const { database: db, transaction } = ports;
  // Consecutive failed ensure/status calls per game on a host that stayed
  // connected. A live game rides out a few; a longer outage pauses it as
  // absence, which the next good sweep resumes, until too many in a row make
  // it a fault that waits for Resume.
  const failures = new Map<string, number>();
  const TOLERATED = 3, RETRIED = 12;
  // Only seat 0's wait is as new as its read; another person's may be from before
  // their last answer. Their host's own clock is exact and comes first.
  const BEHIND_MS = 5_000;
  /** Matches a host runs at once (`native-lifecycle.ts`). */
  const HOST_GAMES = 2;

  /** When each server last came or went: an absence between two sweeps is no time to think either. */
  const changed = new Map<string, number>();
  /** Whether a finished game's host still answers its people's reads. A server that went away
   * since has stopped it. Callers hold `sql`. */
  const finalReads = (game: StoredGame): boolean => game.state === "completed" && !game.consumers_stopped
    && !(game.server && (changed.get(game.server) ?? 0) > (game.completed_at ?? 0))
    && reads.waits(game, (db.prepare("SELECT seat FROM game_grants WHERE game_id=?").all(game.id) as { seat: number }[]).map(row => row.seat));

  /** Fold a finished host absence into the record before it runs again. */
  function endAbsence(record: StoredGame) {
    if (record.absent_since == null) return;
    const resumed = now(), away = Math.max(0, resumed - record.absent_since);
    record.absent_ms = (record.absent_ms ?? 0) + away;
    // Keep elapsed time only if the host still reports the same decision.
    for (const wait of record.waits) wait.since += away;
    record.absent_since = null; record.resumed_at = resumed;
  }

  async function pause(native: NativeGameAdapter, record: StoredGame, reason: GamePause | "completed") {
    // Persist intent before stop. Recovery keeps trying stop if its acknowledgment
    // was lost. A supervision fault has no invented rules outcome.
    // An ended game only stops its seats: its state and cause stay as they are.
    if (reason !== "completed" && record.state !== "completed" && record.state !== "interrupted") {
      delete record.limit_stop;
      record.state = reason === "human_timeout" || reason === "lifetime_exceeded" || reason === "owner_ended" || reason === "person_gone" ? "interrupted" : "paused"; record.pause = reason;
    }
    await save(record);
    await call(signal => native.stop(structuredClone(record), reason, signal), timeout, { game_id: record.id, stage: "stop", phase: "operation" });
    record.consumers_stopped = true;
    await save(record);
    owned.delete(record.id);
  }

  /** Stops what is left of a game just ended. A failed or deferred stop stays owned; supervision retries it. */
  async function stopEnded(record: StoredGame, reason: GamePause | "completed"): Promise<void> {
    if (record.consumers_stopped) return;
    owned.set(record.id, record);
    const native = adapterFor(record);
    if (native) try { await pause(native, record, reason); } catch { /* retried */ }
  }

  /** Stops a finished game that still answers reads, for whatever needs its host or its data now. */
  async function release(game: StoredGame): Promise<void> {
    await exclusive(game.id, game, async () => {
      const row = await sql(() => db.prepare("SELECT record_json FROM game_launches WHERE id=?").get(game.id)) as { record_json: string } | undefined;
      const record = row && JSON.parse(row.record_json) as StoredGame;
      if (record?.state === "completed") await stopEnded(record, "completed");
    });
  }
  /** Before a game starts, the finished ones its host has no room for stop, the oldest first. */
  async function makeRoom(record: StoredGame): Promise<void> {
    const others = (await sql(() => db.prepare("SELECT record_json FROM game_launches WHERE id<>? AND json_extract(record_json,'$.consumers_stopped')=0").all(record.id)) as { record_json: string }[])
      .map(row => JSON.parse(row.record_json) as StoredGame).filter(game => game.server === record.server);
    const finished = others.filter(game => game.state === "completed").sort((a, b) => (a.completed_at ?? 0) - (b.completed_at ?? 0));
    await Promise.all(finished.slice(0, Math.max(0, others.length + 1 - HOST_GAMES)).map(release));
  }

  /** The seats of a shared game whose people left for good, and the end of every such person's polls. Callers hold `sql`. */
  function goneSeats(record: StoredGame): number[] {
    if (!record.shared || ended(record)) return [];
    const gone = (db.prepare("SELECT seat FROM game_people WHERE game_id=? AND (revoked_at IS NOT NULL OR user_id IS NULL) ORDER BY seat").all(record.id) as { seat: number }[]).map(row => row.seat);
    for (const seat of gone) { presence.cut(record.id, seat); signals.dropSeat(record.id, seat); }
    return gone;
  }
  /** Who left last, if no person plays any more and no bot has taken their seat yet. Callers hold `sql`. */
  function lastGone(record: StoredGame): number | undefined {
    const gone = goneSeats(record);
    return playing(record, gone).length ? undefined : gone.find(seat => !record.out?.includes(seat) && playerOf(record, seat).player !== "bot");
  }

  /** Asks the host to change a seat's player. It rejects when nobody knows what became of it; the next status tells. */
  async function changePlayer(native: NativeGameAdapter, record: StoredGame, seat: number, change: Omit<SeatChange, "changes">): Promise<SeatChanged> {
    const { changes } = playerOf(record, seat);
    const answer = await call(signal => native.changeSeat({ ...seatCall(record, seat), change: { ...change, changes } }, signal));
    heard(record, seat, answer);
    if (answer.state === "changed") record.waits = record.waits.filter(wait => wait.seat !== seat);
    return answer;
  }

  /** The record's server is away or was removed. Absence pauses a live game
   * from the last moment it was supervised; nothing here is a game result. */
  async function away(record: StoredGame, server: string): Promise<StoredGame> {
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

  async function reconcile(record: StoredGame, onOpening?: (opening: GameOpening, adapter: NativeGameAdapter) => void): Promise<StoredGame> {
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
        // A server that has to update serves nobody, and waits for this one to stop.
        if (record.consumers_stopped || browserQualified(record, native) && await sql(() => finalReads(record))) return record;
        await pause(native, record, record.state === "completed" ? "completed" : record.pause!); return record;
      }
      record.consumers_stopped = false;
      owned.set(record.id, record);
      if (now() - record.created_at - (record.absent_ms ?? 0) >= lifetime) { await pause(native, record, "lifetime_exceeded"); return record; }
      // Reserve durable cleanup ownership before any operation that may start
      // consumers. A concurrent account deletion must observe this false flag
      // and atomically retain its minimal native stop identity.
      if (!await save(record)) { owned.delete(record.id); return record; }
      if (record.state === "provisioning") await makeRoom(record);
      supervising = true;
      const wantOpening = Boolean(onOpening) && browserQualified(record, native);
      let status: NativeGameStatus;
      // An answer slow to arrive tells of waits as they were when it was asked for.
      const asked = now();
      let bundledOpening: GameOpening | undefined;
      const board = record.others ? undefined : await sql(() => {
        const row = db.prepare("SELECT board_json FROM game_boards WHERE game_id=?").get(record.id) as { board_json: string } | undefined;
        return row && JSON.parse(row.board_json) as BoardStart;
      });
      if (native.ensureWithStatus) {
        const ensured = await call(signal => native.ensureWithStatus!(hostGame(record), { opening: wantOpening, ...(board ? { board } : {}) }, signal), timeout, { game_id: record.id, stage: "ensure", phase: "operation" });
        status = ensured.status;
        bundledOpening = ensured.opening;
      } else {
        await call(signal => native.ensure(hostGame(record), signal, board), timeout, { game_id: record.id, stage: "ensure", phase: "operation" });
        status = await call(signal => native.status(hostRef(record), signal), timeout, { game_id: record.id, stage: "status", phase: "operation" });
      }
      supervising = false; failures.delete(record.id);
      const validStatus = statusValid(status, record, now);
      // The host's first report names the match's own catalog for good.
      if (validStatus && record.catalog_sha256 === undefined) {
        record.catalog_sha256 = status.catalog_sha256;
        await save(record);
      }
      if (!validStatus || !sameIdentity(record.identity, status.identity) || record.catalog_sha256 !== status.catalog_sha256) {
        diagnostic({ source: "coordinator", game_id: record.id, stage: "status", phase: "operation", cause: validStatus ? "identity_failure" : "status_invalid" });
        await pause(native, record, "identity_mismatch"); return record;
      }
      if (status.outcome?.kind !== "draw") {
        rememberDepartures(record, status.departures ?? []);
        rememberDepartures(record, status.people.filter(person => person.out));
      }
      if (status.outcome) {
        record.outcome = status.outcome.kind === "draw" ? { kind: "draw" } : { kind: "win", winner: status.outcome.winner };
        record.state = "completed"; record.pause = null; delete record.limit_stop; record.completed_at = now();
        await save(record);
        return record;
      }
      // A rules error stops the game for good; resuming would only replay it.
      if (status.rule_fault) { await pause(native, record, "rule_fault"); return record; }
      // A status from before the last change says nothing of that seat's clock.
      for (const { seat, handed } of status.people) if (handed) heard(record, seat, handed);
      const people = status.people.filter(({ seat, handed }) => (handed?.changes ?? 0) === playerOf(record, seat).changes);
      // A self-hosted server's clock is its own, so its new wait starts when the site first sees it.
      record.waits = people.flatMap(({ seat, waiting_since, hidden }) => waiting_since === null ? [] :
        [record.waits.find(wait => wait.seat === seat && wait.host_since === waiting_since) ?? { seat, since: record.server ? now() : waiting_since, host_since: waiting_since, ...(hidden && { hidden }) }]);
      const late = (wait: SeatWait) => asked - Math.max(wait.since, record.resumed_at ?? 0, record.server && changed.get(record.server) || 0) >= thinkTime + (wait.seat ? BEHIND_MS : 0);
      // A bot plays on for whoever is gone or lets their time run out; without another person the game ends.
      const gone = await sql(() => goneSeats(record));
      const leaving = [
        ...gone.filter(seat => playerOf(record, seat).player !== "bot").map(seat => ({ seat, reason: "person_gone" as const, waiting_since: null })),
        ...people.filter(({ seat, clock_expired }) => !gone.includes(seat) && (clock_expired || record.waits.some(wait => wait.seat === seat && late(wait))))
          .map(({ seat, waiting_since }) => ({ seat, reason: "human_timeout" as const, waiting_since })),
      ];
      const seats = [...gone, ...leaving.map(({ seat }) => seat)];
      if (!playing(record, seats).length) {
        const last = leaving.find(({ seat }) => !record.out?.includes(seat));
        // The last one may have lost or conceded while others were already played for. With every person out, the bots play to a result.
        const left = record.modes.flatMap((mode, seat) => mode === "person" && !record.out?.includes(seat) ? [seat] : []);
        const seat = last?.seat ?? left.find(seat => gone.includes(seat));
        if (last || left.length) { if (seat !== undefined) record.pause_seat = seat; await pause(native, record, last?.reason ?? "person_gone"); return record; }
      }
      // One lost answer leaves the seat to the next sweep, as does a host that is updating.
      if (browserQualified(record, native)) for (const { seat, waiting_since } of leaving) await changePlayer(native, record, seat, { to: "bot", waiting_since }).catch(() => {});
      if (status.consumers.some(v => v !== "running")) { await pause(native, record, "consumer_failed"); return record; }
      // At a limit the host stands still and waits: never the site's own pause, which would stop it.
      if (status.limit_stop) record.limit_stop = status.limit_stop; else delete record.limit_stop;
      record.state = "active"; record.pause = null;
      if (!await save(record)) { await call(signal => native.stop(record, "owner_deleted", signal), timeout, { game_id: record.id, stage: "stop", phase: "owner_deleted" }); owned.delete(record.id); return record; }
      if (wantOpening) {
        if (!bundledOpening && !native.ensureWithStatus && native.proxy) {
          const collected = await call(signal => collectOpening(native, seatCall(record, 0), signal)).catch(() => undefined);
          if (collected?.opening) bundledOpening = { bootstrap_file: collected.bootstrap_file, ...collected.opening };
        }
        const verified = validateOpening(native, record, bundledOpening);
        if (verified) {
          if (rememberDepartures(record, readDepartures(verified.resume))) await save(record);
          onOpening!(verified, native);
        }
      }
    } catch (error) {
      if (error instanceof MissingMatch && record.catalog_sha256 && adapterFor(record) === native) {
        interrupt(record, "native_unavailable");
        await stopEnded(record, "native_unavailable");
        return record;
      }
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

  function run(record: StoredGame, restartActor?: Actor, onOpening?: (opening: GameOpening, adapter: NativeGameAdapter) => void): Promise<StoredGame> {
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
          return saved ? JSON.parse(saved.record_json) as StoredGame : null;
        })();
        // While it runs, its host is asked first: it may have a result already.
        const gone = row?.state === "paused" ? lastGone(row) : undefined;
        if (row && gone !== undefined) { interrupt(row, "person_gone", gone); writeRecord(row); }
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
  async function runOpened(actor: Actor, record: StoredGame, restartActor?: Actor): Promise<{ game: StoredGame; opening?: GameOpening }> {
    let opening: GameOpening | undefined;
    let openingAdapter: NativeGameAdapter | undefined;
    const game = await run(record, restartActor, (bundled, adapter) => { opening = bundled; openingAdapter = adapter; });
    const verified = await sql(() => read(actor, game.id));
    // Whoever has to be given their seat, or left it, gets no opening of it.
    const sits = playerOf(verified, 0).player === "person" && !await sql(() => seatGrant(ports, actor, game.id).left);
    const safeOpening = !isClosed() && sits && verified.state === "active" && opening && openingAdapter && adapterFor(verified) === openingAdapter
      && browserQualified(verified, openingAdapter) && sameIdentity(verified.identity, openingAdapter.identity)
      ? validateOpening(openingAdapter, verified, opening) : undefined;
    return { game, ...(safeOpening ? { opening: safeOpening } : {}) };
  }

  /** Runs `work` in this game's supervision slot, after any work already
   * there, so a sweep cannot reconcile a stale snapshot over it. Its error
   * reaches only this caller. */
  async function exclusive<T>(id: string, snapshot: StoredGame, work: () => Promise<T>): Promise<T> {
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
    const records = rows.map(row => JSON.parse(row.record_json) as StoredGame);
    // Removed people lose their open polls before any host is asked anything.
    const gone = await sql(() => new Set(records.filter(record => lastGone(record) !== undefined).map(record => record.id)));
    const live = new Set(records.filter(record => !ended(record)).map(record => record.id));
    presence.prune(game => !live.has(game));
    signals.prune(game => !live.has(game));
    const running = new Set(records.filter(record => !record.consumers_stopped).map(record => record.id));
    reads.prune(game => !running.has(game));
    // A game whose server record is gone ends, paused or not, even when its
    // removal was interrupted or predates this process.
    const servers = new Set(records.flatMap(r => r.server && !ended(r) ? [r.server] : []));
    const removed = new Set<string>();
    for (const server of servers) if (!options.servers?.adapter(server) && !await sql(() => ports.servers.exists(server))) removed.add(server);
    // One queue per adapter: games on one host run in turn, but a server that
    // never answers cannot stall supervision of the site's or anyone else's.
    const queues = new Map<string, StoredGame[]>();
    // A game paused for absence comes back when its host answers again.
    for (const record of records) if ((!["completed", "paused", "interrupted"].includes(record.state)) || record.pause === "native_unavailable" && record.absent_since != null || !record.consumers_stopped || gone.has(record.id) || owned.has(record.id) || record.server && removed.has(record.server) && !ended(record)) {
      const key = record.server ?? "", queue = queues.get(key);
      if (queue) queue.push(record); else queues.set(key, [record]);
    }
    await Promise.allSettled([...queues.values()].map(async queue => { for (const record of queue) await run(record); }));
    // Clean up ended practice games only after consumers have stopped; deleting
    // the row triggers `game_stop_jobs` to remove only the practice directory on
    // disk without touching the source match.
    for (const record of records) {
      if (record.practice && ended(record) && record.consumers_stopped && !inflight.has(record.id)) {
        await sql(() => db.prepare(
          "DELETE FROM game_launches WHERE id=? AND json_extract(record_json,'$.practice') IS NOT NULL AND json_extract(record_json,'$.consumers_stopped')=1 AND json_extract(record_json,'$.state') IN ('completed','interrupted')",
        ).run(record.id));
        owned.delete(record.id);
      }
    }
    await drainStopJobs();
  }

  return { changed, finalReads, release, goneSeats, lastGone, changePlayer, save, pause, stopEnded, reconcile, run, runOpened, exclusive, drainStopJobs, tick };
}
