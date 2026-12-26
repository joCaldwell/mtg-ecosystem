import type { Actor, ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import { playersFit, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { AdmittedDeck, GameAdmission, GameIdentity, GameOpening, StoredGame, GameStopTarget, NativeGameAdapter, NativeGameStatus, SeatChoice, SeatDeck } from "../shared/contracts.ts";
import { hash, playedDecks, sameIdentity, statusValid, validateOpening, type CallFn } from "./games-admission.ts";
import { rememberDepartures } from "./seat-players.ts";
import { readDepartures } from "./native-routes.ts";
import { hostGame, hostRef, seatCall } from "./host-game.ts";
import { collectOpening } from "./relay-protocol.ts";

export interface SpeculativeEntry {
  userId: number;
  inputHash: string;
  deckKey: string;
  server: string | undefined;
  adapter: NativeGameAdapter;
  record: StoredGame;
  controller: AbortController;
  timer: ReturnType<typeof setTimeout>;
  expiresAt: number;
  state: "preparing" | "ready" | "dead";
  hostStarted: boolean;
  status?: NativeGameStatus;
  opening?: GameOpening;
  readyPromise: Promise<boolean>;
  evictPromise?: Promise<void>;
}

export const deckKeyOf = (decks: readonly SeatDeck[]) => hash(decks.map(d => "precon" in d ? ["precon", d.precon, d.sha256] : ["deck", d.deck_id, d.revision, d.sha256]));
export const seatsInputHash = (format: Format, seats: readonly SeatChoice[], server: string | undefined) => hash([format.id, seats, server ?? null]);

export interface SpeculativeContext {
  db: ApplicationPorts["database"];
  transaction: ApplicationPorts["transaction"];
  sql: <T>(work: () => T) => Promise<T>;
  now: () => number;
  timeout: number;
  speculativeTtl: number;
  isClosed: () => boolean;
  adapterFor: (game: { server?: string }) => NativeGameAdapter | undefined;
  browserQualified: (game: { server?: string }, adapter: NativeGameAdapter) => boolean;
  call: CallFn;
  newRecord: (format: string, deck: SeatDeck, others: SeatDeck[], identity: GameIdentity, server: string | undefined, at?: number) => StoredGame;
  insertLaunch: (actor: Actor, requestId: string, inputHash: string, record: StoredGame) => void;
  writeRecord: (record: StoredGame) => boolean;
  save: (record: StoredGame) => Promise<boolean>;
  owned: Map<string, StoredGame>;
  inflight: Map<string, Promise<StoredGame>>;
}

export function createSpeculativeManager(ctx: SpeculativeContext) {
  const { db, transaction, sql, now, timeout, speculativeTtl, isClosed, adapterFor, browserQualified, call, newRecord, insertLaunch, writeRecord, save, owned, inflight } = ctx;
  // Bounded in-memory speculative matches (strictly <=1 per owner, <=32 site-wide).
  // Never written to SQLite, never exposed on any GET/list/seat/proxy route, and
  // expired strictly before the self-hosted bridge's 150 s host safety TTL.
  const MAX_SPECULATIVE_OWNERS = 32;
  const speculativeByOwner = new Map<number, SpeculativeEntry>();
  const isSpeculativeDead = (entry: SpeculativeEntry) => entry.state === "dead";

  function stopSpeculativeHost(entry: SpeculativeEntry): Promise<void> {
    if (!entry.hostStarted || adapterFor(entry.record) !== entry.adapter) return Promise.resolve();
    const target: GameStopTarget = { id: entry.record.id, identity: entry.record.identity, ...(entry.record.server ? { server: entry.record.server } : {}) };
    return call(signal => entry.adapter.stop(target, "owner_deleted", signal), timeout).catch(() => {});
  }
  function evictSpeculative(entry: SpeculativeEntry): Promise<void> {
    if (entry.evictPromise) return entry.evictPromise;
    entry.state = "dead";
    clearTimeout(entry.timer);
    if (speculativeByOwner.get(entry.userId) === entry) speculativeByOwner.delete(entry.userId);
    entry.controller.abort();
    entry.evictPromise = stopSpeculativeHost(entry);
    return entry.evictPromise;
  }
  function evictOwnerSpeculative(userId: number): Promise<void> {
    const existing = speculativeByOwner.get(userId);
    return existing ? evictSpeculative(existing) : Promise.resolve();
  }
  function evictServerSpeculative(server: string): void {
    for (const entry of [...speculativeByOwner.values()]) {
      if (entry.server === server) void evictSpeculative(entry);
    }
  }

  function startSpeculation(
    actor: Actor,
    format: Format,
    seats: readonly SeatChoice[],
    server: string | undefined,
    latest: SeatDeck[],
    identity: GameIdentity,
    played: AdmittedDeck[],
  ): void {
    // Fairness gate (fail-closed): speculate only when every opponent seat is
    // explicitly marked as a bot. Any missing or non-bot seat turns it off.
    if (!playersFit(format, seats.length) || seats.slice(1).some(seat => seat.controller !== "bot")) {
      void evictOwnerSpeculative(actor.user_id);
      return;
    }
    const native = adapterFor({ server });
    if (isClosed() || !native?.lifecycle_qualified || !browserQualified({ server }, native)
      || !sameIdentity(identity, native.identity) || (!native.ensureWithStatus && !native.proxy)) {
      void evictOwnerSpeculative(actor.user_id);
      return;
    }
    const inputHash = seatsInputHash(format, seats, server);
    const deckKey = deckKeyOf(latest);
    const existing = speculativeByOwner.get(actor.user_id);
    if (existing && existing.state !== "dead" && existing.inputHash === inputHash && existing.deckKey === deckKey
      && existing.adapter === native && sameIdentity(existing.record.identity, identity) && now() < existing.expiresAt) {
      speculativeByOwner.delete(actor.user_id);
      speculativeByOwner.set(actor.user_id, existing);
      return;
    }
    const prevEvict = existing ? evictSpeculative(existing) : undefined;
    if (speculativeByOwner.size >= MAX_SPECULATIVE_OWNERS) {
      const oldest = speculativeByOwner.keys().next().value;
      if (oldest !== undefined) void evictOwnerSpeculative(oldest);
    }
    const [player, ...others] = playedDecks(latest, played);
    const created = now();
    const record = newRecord(format.id, player, others, identity, server, created);
    const controller = new AbortController();
    const expiresAt = created + speculativeTtl;
    const entry: SpeculativeEntry = {
      userId: actor.user_id,
      inputHash,
      deckKey,
      server,
      adapter: native,
      record,
      controller,
      timer: setTimeout(() => { if (speculativeByOwner.get(actor.user_id) === entry) void evictSpeculative(entry); }, speculativeTtl),
      expiresAt,
      state: "preparing",
      hostStarted: false,
      readyPromise: Promise.resolve(false),
    };
    entry.timer.unref?.();
    speculativeByOwner.set(actor.user_id, entry);
    entry.readyPromise = (async (): Promise<boolean> => {
      try {
        if (prevEvict && !native.claim) await prevEvict;
        if (entry.state === "dead" || isClosed() || controller.signal.aborted || now() >= entry.expiresAt) return false;
        if (adapterFor(record) !== native || !browserQualified(record, native) || !sameIdentity(record.identity, native.identity)) return false;
        entry.hostStarted = true;
        let status: NativeGameStatus;
        let bundledOpening: GameOpening | undefined;
        if (native.ensureWithStatus) {
          const ensured = await call(signal => native.ensureWithStatus!(hostGame(record), { opening: true, speculative: true }, signal), timeout, undefined, controller.signal);
          status = ensured.status;
          bundledOpening = ensured.opening;
        } else {
          await call(signal => native.ensure(hostGame(record), signal), timeout, undefined, controller.signal);
          status = await call(signal => native.status(hostRef(record), signal), timeout, undefined, controller.signal);
          if (native.proxy) {
            const collected = await call(signal => collectOpening(native, seatCall(record, 0), signal), timeout, undefined, controller.signal).catch(() => undefined);
            if (collected?.opening) bundledOpening = { bootstrap_file: collected.bootstrap_file, ...collected.opening };
          }
        }
        if (isSpeculativeDead(entry) || isClosed() || controller.signal.aborted || now() >= entry.expiresAt || speculativeByOwner.get(actor.user_id) !== entry) {
          void stopSpeculativeHost(entry);
          return false;
        }
        const validStatus = statusValid(status, record, now);
        if (!validStatus || !sameIdentity(record.identity, status.identity) || status.outcome !== null || status.people.some(person => person.clock_expired) || status.rule_fault || status.consumers.some(v => v !== "running")) {
          void evictSpeculative(entry);
          return false;
        }
        record.catalog_sha256 = status.catalog_sha256;
        const verifiedOpening = validateOpening(native, record, bundledOpening);
        if (!verifiedOpening) {
          void evictSpeculative(entry);
          return false;
        }
        if (isSpeculativeDead(entry) || isClosed() || speculativeByOwner.get(actor.user_id) !== entry || adapterFor(record) !== native) {
          void stopSpeculativeHost(entry);
          return false;
        }
        entry.status = status;
        entry.opening = verifiedOpening;
        entry.state = "ready";
        return true;
      } catch {
        if (speculativeByOwner.get(actor.user_id) === entry) void evictSpeculative(entry);
        else if (entry.hostStarted) void stopSpeculativeHost(entry);
        return false;
      }
    })();
  }

  async function prepareCandidate(
    userId: number,
    admitted: GameAdmission,
    inputHash: string,
    expectedDeckKey: string,
    server: string | undefined,
    hostBeforeSql: NativeGameAdapter | undefined,
  ): Promise<SpeculativeEntry | undefined> {
    let candidate = speculativeByOwner.get(userId);
    const candidateMatches = Boolean(
      candidate && candidate.state !== "dead" && now() < candidate.expiresAt
      && admitted.state === "supported" && admitted.launch_ready
      && candidate.inputHash === inputHash && candidate.deckKey === expectedDeckKey
      && candidate.server === server && candidate.adapter === hostBeforeSql
      && hostBeforeSql && sameIdentity(candidate.record.identity, admitted.identity),
    );
    if (candidate && !candidateMatches) {
      void evictOwnerSpeculative(userId);
      candidate = undefined;
    } else if (candidate && candidate.state === "preparing") {
      await candidate.readyPromise;
    }
    return candidate;
  }

  function claimInSql(
    candidate: SpeculativeEntry | undefined,
    actor: Actor,
    requestId: string,
    inputHash: string,
    server: string | undefined,
    latest: SeatDeck[],
    admitted: Extract<GameAdmission, { state: "supported" }>,
    host: NativeGameAdapter | undefined,
  ): { kind: "claimed"; record: StoredGame; opening: GameOpening; adapter: NativeGameAdapter } | null {
    const claimedSpec = candidate
      && speculativeByOwner.get(actor.user_id) === candidate
      && candidate.state === "ready"
      && now() < candidate.expiresAt
      && candidate.inputHash === inputHash
      && candidate.deckKey === deckKeyOf(latest)
      && candidate.server === server
      && candidate.adapter === host
      && host && browserQualified({ server }, host)
      && sameIdentity(candidate.record.identity, host.identity)
      && sameIdentity(candidate.record.identity, admitted.identity)
      && candidate.status && candidate.opening
      ? candidate : null;
    if (!claimedSpec) return null;
    // Start clocks at claim time so pre-Start dwell never eats into
    // game lifetime or human think time.
    const claimTime = now();
    const status = claimedSpec.status!;
    const record: StoredGame = {
      id: claimedSpec.record.id, format: claimedSpec.record.format,
      deck: claimedSpec.record.deck,
      others: claimedSpec.record.others,
      modes: claimedSpec.record.modes,
      identity: claimedSpec.record.identity,
      ...(claimedSpec.record.catalog_sha256 ? { catalog_sha256: claimedSpec.record.catalog_sha256 } : {}),
      state: "active",
      pause: null,
      outcome: null,
      created_at: claimTime,
      updated_at: claimTime,
      waits: status.people.flatMap(({ seat, waiting_since, hidden }) => waiting_since === null ? [] : [{ seat, since: claimTime, host_since: waiting_since, ...(hidden && { hidden }) }]),
      consumers_stopped: false,
      ...(server ? { server } : {}),
    };
    rememberDepartures(record, status.departures ?? []);
    rememberDepartures(record, readDepartures(claimedSpec.opening!.resume));
    insertLaunch(actor, requestId, inputHash, record);
    // Consume the speculative entry only after the durable insert succeeds.
    clearTimeout(claimedSpec.timer);
    claimedSpec.state = "dead";
    speculativeByOwner.delete(actor.user_id);
    return { kind: "claimed", record, opening: claimedSpec.opening!, adapter: claimedSpec.adapter };
  }

  function settleClaim(record: StoredGame, adapter: NativeGameAdapter): void {
    owned.set(record.id, record);
    if (!adapter.claim) return;
    // Send claim synchronously over the FIFO relay WebSocket before
    // returning the HTTP response so claim always precedes proxy frames,
    // and hold this game's inflight slot until claim settles so no sweep
    // can race ahead of it.
    const initialClaim = call(signal => adapter.claim!(record.id, signal), timeout);
    const settleClaim = (async (): Promise<StoredGame> => {
      let ok = false;
      try {
        ok = await initialClaim;
      } catch {
        // Retry once if the server stayed connected (e.g. transient pending limit).
        if (!isClosed() && adapterFor(record) === adapter) {
          await new Promise(resolve => setTimeout(resolve, 50));
          try { ok = await call(signal => adapter.claim!(record.id, signal), timeout); } catch { ok = false; }
        }
      }
      if (ok || isClosed()) return record;
      // Claim was never acknowledged: interrupt (never re-deal a different
      // seed on sweep/reconnect/resume) and stop any host worker cleanly so
      // nothing orphans or blocks updates.
      const interrupted = await sql(() => transaction(() => {
        const saved = db.prepare("SELECT record_json FROM game_launches WHERE id=?").get(record.id) as { record_json: string } | undefined;
        if (!saved) return null;
        const row = JSON.parse(saved.record_json) as StoredGame;
        if (row.state !== "active") return null;
        row.state = "interrupted"; row.pause = "native_unavailable"; row.outcome = null; row.absent_since = null;
        writeRecord(row);
        return row;
      }));
      if (!interrupted) return record;
      if (adapterFor(interrupted) === adapter) {
        try {
          await call(signal => adapter.stop(structuredClone(interrupted), "native_unavailable", signal), timeout, { game_id: interrupted.id, stage: "stop", phase: "cleanup" });
          interrupted.consumers_stopped = true;
          await save(interrupted);
          owned.delete(interrupted.id);
        } catch { /* retained in owned for supervision stop retry */ }
      } else {
        // Disconnected before claim arrived: bridge stopAll deleted the
        // unclaimed speculative slot, so no consumer remains to join.
        interrupted.consumers_stopped = true;
        await save(interrupted);
        owned.delete(interrupted.id);
      }
      return interrupted;
    })().finally(() => { if (inflight.get(record.id) === settleClaim) inflight.delete(record.id); });
    inflight.set(record.id, settleClaim);
  }

  return {
    startSpeculation,
    evictSpeculative,
    evictOwnerSpeculative,
    evictServerSpeculative,
    prepareCandidate,
    claimInSql,
    settleClaim,
    evictAll: () => [...speculativeByOwner.values()].map(entry => evictSpeculative(entry)),
  };
}
