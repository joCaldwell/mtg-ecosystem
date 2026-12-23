import { createHash, randomBytes } from "node:crypto";
import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import type { BoardStart } from "@multiverse/game-server-sdk";
import type { BoardAdmission, GameAdmission, GameBoard, GameCards, GameCoordinatorOptions, GameDiagnosticEvent, GameDeck, GameIdentity, GameOpening, SeatChoice, SeatDeck, GameLaunchResult, GamePause, GameRecord, GameServersView, GameStopTarget, HostedHumanSeat, HumanSeatResult, NativeGameAdapter, NativeGameStatus, Opponents, NativeGameProxyRequest, NativeGameProxyResponse } from "../shared/contracts.ts";
import { openGame, REPORT_NOTE_MAX, reportable } from "../shared/open-game.ts";
import { limitStop } from "./native-status.ts";
import { precon, precons } from "./precons.ts";
import { collectOpening, validOpeningReads } from "./relay-protocol.ts";

const hash = (value: unknown) => createHash("sha256").update(JSON.stringify(value)).digest("hex");
function identityMismatch(a: GameIdentity, b: GameIdentity) {
  if (a.catalog_sha256 !== b.catalog_sha256) return "catalog_changed";
  if (a.profile !== b.profile) return "profile_changed";
  if (a.engine_build_id !== b.engine_build_id) return "engine_changed";
  if (a.server_build_id !== b.server_build_id) return "server_changed";
  return null;
}
const sameIdentity = (a: GameIdentity, b: GameIdentity) => identityMismatch(a, b) === null;
const publicIdentity = (i: GameIdentity): GameIdentity => ({ catalog_sha256: i.catalog_sha256, profile: i.profile, engine_build_id: i.engine_build_id, server_build_id: i.server_build_id });
const validIdentity = (i: GameIdentity) => i && /^[a-f0-9]{64}$/.test(i.catalog_sha256) && [i.profile, i.engine_build_id, i.server_build_id].every(v => typeof v === "string" && v.length > 0 && v.length <= 256);
const unavailable = (reason: Extract<GameAdmission, { state: "unavailable" }>["reason"]): Extract<GameAdmission, { state: "unavailable" }> => ({ state: "unavailable", reason });
/** Allowlisted copy of an adapter's per-card failures, bounded to a deck;
 * `name` is the site's own card name. */
const unplayable = (a: Extract<GameAdmission, { state: "unsupported" }>, name: (oracleId: string) => string | undefined) => ({
  ...(a.unplayable ? { unplayable: a.unplayable.slice(0, 100).map(c => {
    const named = name(String(c.oracle_id));
    return { oracle_id: String(c.oracle_id), ...(named ? { name: named } : {}), reasons: c.reasons.slice(0, 16).map(String) };
  }) } : {}),
  ...(a.deck_issues ? { deck_issues: a.deck_issues.slice(0, 16).map(String) } : {}),
});

/** One coordinator per account DB/process lease. SQL reservations never span
 * native I/O. Account/deck authority is rechecked inside each SQL reservation. */
export function createGameCoordinator(ports: ApplicationPorts, options: GameCoordinatorOptions = {}) {
  const { database: db, transaction, authorizeHuman: authorize } = ports;
  const now = options.now ?? Date.now;
  // A game runs on the site's own host or on one of the owner's self-hosted
  // servers. Each record resolves its adapter; an away server has none.
  const adapterFor = (game: { server?: string }): NativeGameAdapter | undefined => game.server ? options.servers?.adapter(game.server) : options.native;
  const browserQualified = (game: { server?: string }, adapter: NativeGameAdapter): boolean =>
    game.server ? options.servers?.browser_session_qualified(game.server) === true : options.browser_session_qualified === true;
  const timeout = options.operation_timeout_ms ?? 10_000;
  const thinkTime = options.human_think_time_ms ?? 30 * 60_000;
  const lifetime = options.game_lifetime_ms ?? 8 * 60 * 60_000;
  const interval = options.supervision_interval_ms ?? 5_000;
  const speculativeTtl = options.speculative_ttl_ms ?? 90_000;
  for (const n of [timeout, thinkTime, lifetime, interval, speculativeTtl]) if (!Number.isSafeInteger(n) || n < 1) throw new Error("Invalid game coordinator limits");
  // Admission slots per adapter: an unresponsive server only exhausts its own.
  const admissionCalls = new Map<NativeGameAdapter, number>();
  // Bounded site admission cache keyed on exact deck content + server identity
  // (never deck IDs), expired per server on hello/reconnect/disconnect.
  const MAX_ADMISSION_SERVERS = 64, MAX_ADMISSION_ENTRIES = 64;
  const admissionCache = new Map<string, Map<string, { adapter: NativeGameAdapter; decks: GameCards[] }>>();
  // Bounded in-memory speculative matches (strictly <=1 per owner, <=32 site-wide).
  // Never written to SQLite, never exposed on any GET/list/seat/proxy route, and
  // expired strictly before the self-hosted bridge's 150 s host safety TTL.
  const MAX_SPECULATIVE_OWNERS = 32;
  interface SpeculativeEntry {
    userId: number;
    inputHash: string;
    deckKey: string;
    server: string | undefined;
    adapter: NativeGameAdapter;
    record: GameRecord;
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
  const speculativeByOwner = new Map<number, SpeculativeEntry>();
  const isSpeculativeDead = (entry: SpeculativeEntry) => entry.state === "dead";
  const deckKeyOf = (decks: readonly SeatDeck[]) => hash([decks[0]!.sha256, decks.slice(1).map(d => "precon" in d ? ["precon", d.precon] : ["deck", d.deck_id, d.revision, d.sha256])]);
  const seatsInputHash = (seats: readonly SeatChoice[], server: string | undefined) => server ? hash([seats, server]) : hash([seats]);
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
  options.servers?.onServerChange(server => { admissionCache.delete(server); evictServerSpeculative(server); });
  let closed = false, timer: ReturnType<typeof setInterval> | undefined, ticking: Promise<void> | undefined;
  const inflight = new Map<string, Promise<GameRecord>>();
  const owned = new Map<string, GameRecord>();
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
  /** Reports kept per game, and forms opened on it but not sent. */
  const MAX_REPORTS = 20, MAX_OPEN_REPORTS = 8;
  const sql = <T>(work: () => T) => ports.sql(work);
  type Stale = Extract<GameAdmission, { state: "stale_revision" }>;
  function capture(actor: Actor, deckId: number, revision: number): GameDeck | Stale {
    const body = ports.captureOwnedDeck(actor, deckId, revision);
    return "state" in body ? body : { ...body, sha256: hash(body) };
  }
  /** Each seat's deck as it is now: the owner's decks at their revisions,
   * precons (bots only) as listed. */
  function seatDecks(actor: Actor, seats: readonly SeatChoice[]): [GameDeck, ...SeatDeck[]] | Stale {
    const decks: SeatDeck[] = [];
    for (const seat of seats) {
      const deck = "precon" in seat ? precon(seat.precon) : capture(actor, seat.deck_id, seat.revision);
      if (!deck) throw new ServiceError("That precon is not available.", 404);
      if ("state" in deck) return deck;
      decks.push(deck);
    }
    return decks as [GameDeck, ...SeatDeck[]];
  }
  /** A board stands on its own, so its deck is only named, at whatever revision it has. */
  function currentDeck(actor: Actor, deckId: number): GameDeck {
    const deck = capture(actor, deckId, 0);
    return "state" in deck ? capture(actor, deckId, deck.current_revision) as GameDeck : deck;
  }
  const read = (actor: Actor, id: string): GameRecord => {
    authorize(actor);
    const row = db.prepare("SELECT record_json FROM game_launches WHERE id=? AND user_id=?").get(id, actor.user_id) as { record_json: string } | undefined;
    if (!row) throw new ServiceError("This game is no longer available.", 404);
    return JSON.parse(row.record_json);
  };
  const sorted = (cards: GameCards) => JSON.stringify(cards.map(c => [c.oracle_id, c.role === "commander", c.quantity]).sort());
  const admissionKey = (server: string | undefined, identity: GameIdentity, request: readonly { cards: GameCards; fill: boolean }[]) =>
    hash([server ?? "", identity.catalog_sha256, identity.profile, identity.engine_build_id, identity.server_build_id,
      request.map(r => [r.fill, r.cards.map(c => [c.oracle_id, c.role, c.quantity]).sort()])]);
  const validateOpening = (native: NativeGameAdapter, record: GameRecord, candidate: GameOpening | undefined): GameOpening | undefined => {
    if (!candidate || typeof candidate.bootstrap_file !== "string" || candidate.bootstrap_file.length === 0 || Buffer.byteLength(candidate.bootstrap_file) > 4096) return undefined;
    if (!validOpeningReads(candidate) || native.validateHumanBootstrap(candidate.bootstrap_file, structuredClone(record)) !== true) return undefined;
    return {
      bootstrap_file: candidate.bootstrap_file,
      client_config: candidate.client_config,
      resume: candidate.resume,
      presentation_descriptor: candidate.presentation_descriptor,
      presentation_body: candidate.presentation_body,
    };
  };
  const diagnostic = (event: GameDiagnosticEvent) => {
    if (!/^[a-f0-9]{32}$/.test(event.game_id)) return;
    try { void Promise.resolve(options.diagnostic?.(event)).catch(() => {}); } catch { /* observations cannot affect operations */ }
  };
  type Context = Omit<Extract<GameDiagnosticEvent, { source: "coordinator" }>, "source" | "cause">;
  async function call<T>(work: (signal: AbortSignal) => Promise<T>, deadline = timeout, context?: Context, caller?: AbortSignal): Promise<T> {
    if (caller?.aborted) throw new Error("Native game operation unavailable");
    const controller = new AbortController();
    let handle: ReturnType<typeof setTimeout> | undefined, expired = false, onCancel: (() => void) | undefined;
    if (context?.stage === "stop") diagnostic({ source: "coordinator", ...context, cause: "started" });
    try {
      const result = await Promise.race([work(controller.signal), new Promise<never>((_, reject) => {
        if (caller) {
          onCancel = () => { controller.abort(); reject(new Error("Native game operation unavailable")); };
          caller.addEventListener("abort", onCancel, { once: true });
        }
        // Measure at the existing arm point, AFTER work invocation. Clock
        // failures cannot change timer ordering, the delay or abort behavior.
        const stamp = () => { try { return performance.now(); } catch { return NaN; } };
        const scheduled = context ? stamp() + deadline : NaN;
        handle = setTimeout(() => {
          const lateness = context ? stamp() - scheduled : NaN;
          expired = true;
          // Retain the initiating deadline BEFORE abort-triggered cleanup, even
          // for adapters that ignore abort and never settle their operation.
          if (context) diagnostic({ source: "coordinator", ...context, cause: "deadline",
            ...(Number.isFinite(lateness) ? { deadline_lateness_ms: Math.min(86_400_000, Math.max(0, lateness)) } : {}) });
          controller.abort(); reject(new Error("Native game operation unavailable"));
        }, deadline);
      })]);
      if (context?.stage === "stop") diagnostic({ source: "coordinator", ...context, cause: "succeeded" });
      return result;
    } catch (error) {
      if (context && !expired) diagnostic({ source: "coordinator", ...context, cause: "adapter_failure" });
      throw error;
    } finally {
      clearTimeout(handle);
      if (onCancel) caller?.removeEventListener("abort", onCancel);
    }
  }
  /** One of the adapter's four admission slots; null when they are taken or the call fails. */
  async function ask<T>(native: NativeGameAdapter, work: (signal: AbortSignal) => Promise<T>, caller?: AbortSignal): Promise<T | null> {
    const calls = admissionCalls.get(native) ?? 0;
    if (calls >= 4) return null;
    admissionCalls.set(native, calls + 1);
    try { return await call(work, timeout, undefined, caller); } catch { return null; }
    finally {
      const left = (admissionCalls.get(native) ?? 1) - 1;
      if (left > 0) admissionCalls.set(native, left); else admissionCalls.delete(native);
    }
  }
  /** `fill`: precons are a launch's raw lists, whose unplayable cards the
   * host replaces; a game's recorded decks are already filled. */
  async function check(decks: readonly SeatDeck[], server: string | undefined, fill: boolean, useCache = false, caller?: AbortSignal): Promise<{ admission: GameAdmission; decks?: GameCards[] }> {
    const native = adapterFor({ server });
    if (!native) return { admission: unavailable(server ? "server_offline" : "native_unconfigured") };
    if (!validIdentity(native.identity)) return { admission: unavailable("identity_mismatch") };
    const request = decks.map(deck => ({ cards: deck.cards, fill: fill && "precon" in deck }));
    const serverKey = server ?? "", cacheKey = admissionKey(server, native.identity, request);
    if (useCache) {
      const bucket = admissionCache.get(serverKey);
      const cached = bucket?.get(cacheKey);
      if (cached && cached.adapter === native) {
        bucket!.delete(cacheKey); bucket!.set(cacheKey, cached);
        admissionCache.delete(serverKey); admissionCache.set(serverKey, bucket!);
        return { admission: { state: "supported", identity: publicIdentity(native.identity), launch_ready: native.lifecycle_qualified === true && browserQualified({ server }, native) }, decks: structuredClone(cached.decks) };
      }
    }
    try {
      const answer = await ask(native, signal => native.admit(structuredClone(request), signal), caller);
      if (!answer) return { admission: unavailable("native_unavailable") };
      if (answer.state === "supported") {
        if (!validIdentity(answer.identity) || !sameIdentity(answer.identity, native.identity) || !Array.isArray(answer.decks) || answer.decks.length !== 4) return { admission: unavailable("identity_mismatch") };
        // Construct an allowlist: adapter fields and credentials never enter JSON.
        const admitted = answer.decks.map(cards => Array.isArray(cards) ? cards.map(c => ({ oracle_id: String(c?.oracle_id), role: c?.role === "commander" ? "commander" as const : "card" as const, quantity: Number(c?.quantity) })) : []);
        // A server's admitted deck is the one stored and replayed: one or
        // two commanders, whole counts, and a seat not filled comes back as sent.
        if (admitted.some((cards, i) => cards.some(c => !Number.isSafeInteger(c.quantity) || c.quantity < 1)
          || ![1, 2].includes(cards.filter(c => c.role === "commander").length) || !request[i]!.fill && sorted(cards) !== sorted(request[i]!.cards)))
          return { admission: unavailable("native_unavailable") };
        let bucket = admissionCache.get(serverKey);
        if (!bucket) {
          if (admissionCache.size >= MAX_ADMISSION_SERVERS) admissionCache.delete(admissionCache.keys().next().value!);
          bucket = new Map();
          admissionCache.set(serverKey, bucket);
        } else {
          admissionCache.delete(serverKey); admissionCache.set(serverKey, bucket);
        }
        bucket.delete(cacheKey);
        if (bucket.size >= MAX_ADMISSION_ENTRIES) bucket.delete(bucket.keys().next().value!);
        bucket.set(cacheKey, { adapter: native, decks: structuredClone(admitted) });
        return { admission: { state: "supported", identity: publicIdentity(native.identity), launch_ready: native.lifecycle_qualified === true && browserQualified({ server }, native) }, decks: admitted };
      }
      admissionCache.get(serverKey)?.delete(cacheKey);
      if (answer.state === "unsupported" && ["deck", "companion", "catalog"].includes(answer.code) && [0, 1, 2, 3].includes(answer.seat)) return { admission: { state: "unsupported", code: answer.code, seat: answer.seat, ...await sql(() => unplayable(answer, ports.cardName)) } };
      if (answer.state === "unavailable" && answer.reason === "identity_mismatch") return { admission: unavailable("identity_mismatch") };
      return { admission: unavailable("native_unavailable") };
    } catch { return { admission: unavailable("native_unavailable") }; }
  }
  /** Whether a board can start a game on that host. Never cached or logged. */
  async function checkBoard(actor: Actor, board: BoardStart, server?: string, caller?: AbortSignal): Promise<BoardAdmission> {
    await sql(() => { authorize(actor); owns(actor, server); });
    const native = adapterFor({ server });
    if (!native) return unavailable(server ? "server_offline" : "native_unconfigured");
    // A server on another build may not know this request.
    if (server && options.servers?.status(server).status === "update_required") return unavailable("update_required");
    const answer = await ask(native, signal => native.checkBoard(board, signal), caller);
    if (answer?.state === "invalid") throw new ServiceError("This board can't be read, or it is too large.");
    if (answer?.state !== "checked" || !Array.isArray(answer.refusals)) return unavailable(answer?.state === "unavailable" && answer.reason === "identity_mismatch" ? "identity_mismatch" : "native_unavailable");
    if (!validIdentity(answer.identity) || !sameIdentity(answer.identity, native.identity)) return unavailable("identity_mismatch");
    if (answer.refusals.length) return { state: "refused", refusals: answer.refusals.map(({ at, code }) => ({ at, code })) };
    return { state: "supported", identity: publicIdentity(native.identity), launch_ready: native.lifecycle_qualified === true && browserQualified({ server }, native) };
  }
  function startSpeculation(
    actor: Actor,
    seats: readonly SeatChoice[],
    server: string | undefined,
    latest: [GameDeck, ...SeatDeck[]],
    identity: GameIdentity,
    played: GameCards[],
  ): void {
    // Fairness gate (fail-closed): speculate only when every opponent seat is
    // explicitly marked as a bot. Any missing or non-bot seat turns it off.
    if (seats.length !== 4 || seats.slice(1).some(seat => seat.controller !== "bot")) {
      void evictOwnerSpeculative(actor.user_id);
      return;
    }
    const native = adapterFor({ server });
    if (closed || !native?.lifecycle_qualified || !browserQualified({ server }, native)
      || !sameIdentity(identity, native.identity) || (!native.ensureWithStatus && !native.proxy)) {
      void evictOwnerSpeculative(actor.user_id);
      return;
    }
    const inputHash = seatsInputHash(seats, server);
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
    const bots = latest.slice(1).map((deck, i) => "precon" in deck ? { precon: deck.precon, cards: played[i + 1]!, sha256: hash(played[i + 1]) } : deck) as GameRecord["bots"];
    const created = now();
    const record = newRecord(latest[0], bots, identity, server, created);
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
        if (entry.state === "dead" || closed || controller.signal.aborted || now() >= entry.expiresAt) return false;
        if (adapterFor(record) !== native || !browserQualified(record, native) || !sameIdentity(record.identity, native.identity)) return false;
        entry.hostStarted = true;
        let status: NativeGameStatus;
        let bundledOpening: GameOpening | undefined;
        if (native.ensureWithStatus) {
          const ensured = await call(signal => native.ensureWithStatus!(structuredClone(record), { opening: true, speculative: true }, signal), timeout, undefined, controller.signal);
          status = ensured.status;
          bundledOpening = ensured.opening;
        } else {
          await call(signal => native.ensure(structuredClone(record), signal), timeout, undefined, controller.signal);
          status = await call(signal => native.status(structuredClone(record), signal), timeout, undefined, controller.signal);
          if (native.proxy) {
            const collected = await call(signal => collectOpening(native, structuredClone(record), signal), timeout, undefined, controller.signal).catch(() => undefined);
            if (collected?.opening) bundledOpening = { bootstrap_file: collected.bootstrap_file, ...collected.opening };
          }
        }
        if (isSpeculativeDead(entry) || closed || controller.signal.aborted || now() >= entry.expiresAt || speculativeByOwner.get(actor.user_id) !== entry) {
          void stopSpeculativeHost(entry);
          return false;
        }
        const validStatus = statusValid(status, !!record.server);
        if (!validStatus || !sameIdentity(record.identity, status.identity) || status.outcome !== null || status.human_clock_expired || status.rule_fault || status.consumers.some(v => v !== "running")) {
          void evictSpeculative(entry);
          return false;
        }
        record.catalog_sha256 = status.catalog_sha256;
        const verifiedOpening = validateOpening(native, record, bundledOpening);
        if (!verifiedOpening) {
          void evictSpeculative(entry);
          return false;
        }
        if (isSpeculativeDead(entry) || closed || speculativeByOwner.get(actor.user_id) !== entry || adapterFor(record) !== native) {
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
  async function admission(actor: Actor, seats: readonly SeatChoice[], server?: string, signal?: AbortSignal): Promise<GameAdmission> {
    const decks = await sql(() => transaction(() => { owns(actor, server); return seatDecks(actor, seats); }));
    if ("state" in decks) { void evictOwnerSpeculative(actor.user_id); return decks; }
    if (signal?.aborted) return unavailable("native_unavailable");
    const result = await check(decks, server, true, false, signal);
    if (signal?.aborted) return result.admission;
    const final = await sql(() => {
      const latest = seatDecks(actor, seats);
      if ("state" in latest) return { admission: latest as GameAdmission, latest: null, open: true };
      const open = !!openGame((db.prepare("SELECT record_json FROM game_launches WHERE user_id=?").all(actor.user_id) as { record_json: string }[]).map(r => JSON.parse(r.record_json) as GameRecord));
      return { admission: result.admission, latest, open };
    });
    if (final.latest && !final.open && final.admission.state === "supported" && final.admission.launch_ready && result.decks) {
      startSpeculation(actor, seats, server, final.latest, final.admission.identity, result.decks);
    } else {
      void evictOwnerSpeculative(actor.user_id);
    }
    return final.admission;
  }
  /** Only the owner hosts on a server; anyone else sees 404. */
  const owns = (actor: Actor, server: string | undefined) => { if (server !== undefined) ports.servers.requireOwned(actor, server); };
  /** Fold a finished host absence into the record before it runs again. */
  function endAbsence(record: GameRecord) {
    if (record.absent_since == null) return;
    record.absent_ms = (record.absent_ms ?? 0) + Math.max(0, now() - record.absent_since);
    record.absent_since = null; record.resumed_at = now();
  }
  function writeRecord(record: GameRecord): boolean {
    record.updated_at = now();
    // The site keeps a board only until the host holds the match, or it is over.
    if (!record.bots && (record.catalog_sha256 !== undefined || ended(record))) db.prepare("DELETE FROM game_boards WHERE game_id=?").run(record.id);
    return db.prepare("UPDATE game_launches SET record_json=? WHERE id=?").run(JSON.stringify(record), record.id).changes > 0;
  }
  const save = (record: GameRecord): Promise<boolean> => sql(() => writeRecord(record));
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
  function statusValid(status: NativeGameStatus, remote: boolean): boolean {
    // A server's clock is its own, so only the site's host is held to `now()`.
    return !!status && validIdentity(status.identity) && /^[a-f0-9]{64}$/.test(status.catalog_sha256) && Array.isArray(status.consumers) && status.consumers.length === 3 && status.consumers.every(v => ["running", "failed", "stopped"].includes(v)) &&
      typeof status.human_clock_expired === "boolean" && typeof status.rule_fault === "boolean" && limitStop(status.limit_stop) &&
      (status.human_waiting_since === null || Number.isSafeInteger(status.human_waiting_since) && status.human_waiting_since >= 0 && (remote || status.human_waiting_since <= now())) &&
      (status.outcome === null || status.outcome.kind === "draw" || status.outcome.kind === "win" && [0, 1, 2, 3].includes(status.outcome.winner));
  }
  async function reconcile(record: GameRecord, onOpening?: (opening: GameOpening, adapter: NativeGameAdapter) => void): Promise<GameRecord> {
    if (closed) return record;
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
      const validStatus = statusValid(status, !!record.server);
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
  function run(record: GameRecord, restartActor?: Actor, onOpening?: (opening: GameOpening, adapter: NativeGameAdapter) => void): Promise<GameRecord> {
    const existing = inflight.get(record.id); if (existing && !restartActor) return existing;
    // Tick/admission may have awaited other work since their initial read.
    // Serialize by game and re-read current durable state before applying any
    // lifecycle transition; a stale snapshot must never erase a rules outcome.
    const task = (async () => {
      // An explicit resume queues AFTER a pending stop acknowledgment. Ordinary
      // sweeps coalesce; they must not consume and lose a human restart intent.
      if (existing) await existing;
      const current = await sql(() => transaction( () => {
        const row = restartActor ? read(restartActor, record.id) : (() => {
          const saved = db.prepare("SELECT record_json FROM game_launches WHERE id=?").get(record.id) as { record_json: string } | undefined;
          return saved ? JSON.parse(saved.record_json) as GameRecord : null;
        })();
        if (row && restartActor && !closed && (!row.server || options.servers?.browser_session_qualified(row.server)) && row.state === "paused" && row.pause !== "human_timeout" && row.pause !== "lifetime_exceeded" && row.pause !== "rule_fault") {
          failures.delete(row.id); endAbsence(row); row.state = "provisioning"; row.pause = null; row.consumers_stopped = false;
          if (!writeRecord(row)) throw new ServiceError("This game is no longer available.", 404);
        }
        return row;
      }));
      return current ? reconcile(current, onOpening) : record;
    })().finally(() => { if (inflight.get(record.id) === task) inflight.delete(record.id); });
    inflight.set(record.id, task); return task;
  }
  function validLaunch(requestId: string, server: string | undefined): void {
    if (typeof requestId !== "string" || !/^[A-Za-z0-9_-]{16,128}$/.test(requestId)) throw new ServiceError("Use a stable launch request ID (16–128 letters, numbers, _ or -)");
    if (server !== undefined && (typeof server !== "string" || !/^[a-f0-9]{32}$/.test(server))) throw new ServiceError("That server is no longer connected to your account.", 404);
  }
  /** The game this request already started. */
  function launched(actor: Actor, requestId: string, inputHash: string): GameRecord | null {
    authorize(actor);
    const row = db.prepare("SELECT record_json,input_hash FROM game_launches WHERE user_id=? AND request_id=?").get(actor.user_id, requestId) as { record_json: string; input_hash: string } | undefined;
    if (row && row.input_hash !== inputHash) throw new ServiceError("This start request was already used for another deck. Reload the page and try again.", 409);
    return row ? JSON.parse(row.record_json) as GameRecord : null;
  }
  // No more than one live or uncertain match per owner. A failed create
  // must be reconciled with its exact key, never replaced by a new match.
  function requireNoOpenGame(actor: Actor): void {
    const busy = openGame((db.prepare("SELECT record_json FROM game_launches WHERE user_id=?").all(actor.user_id) as { record_json: string }[]).map(r => JSON.parse(r.record_json) as GameRecord));
    if (busy) throw new ServiceError("You already have a game in progress. Resume or end it first.", 409);
  }
  function insertLaunch(actor: Actor, requestId: string, inputHash: string, record: GameRecord): void {
    db.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES(?,?,?,?,?)").run(record.id, actor.user_id, requestId, inputHash, JSON.stringify(record));
  }
  const newRecord = (deck: GameDeck, bots: GameRecord["bots"], identity: GameIdentity, server: string | undefined, at = now()): GameRecord =>
    ({ id: randomBytes(16).toString("hex"), deck, bots, identity, state: "provisioning", pause: null, outcome: null, created_at: at, updated_at: at, human_waiting_since: null, consumers_stopped: false, ...(server ? { server } : {}) });
  /** Runs the game and hands its first reads to the caller while they are current. */
  async function runOpened(actor: Actor, record: GameRecord, restartActor?: Actor): Promise<{ game: GameRecord; opening?: GameOpening }> {
    let opening: GameOpening | undefined;
    let openingAdapter: NativeGameAdapter | undefined;
    const game = await run(record, restartActor, (bundled, adapter) => { opening = bundled; openingAdapter = adapter; });
    const verified = await sql(() => read(actor, game.id));
    const safeOpening = !closed && verified.state === "active" && opening && openingAdapter && adapterFor(verified) === openingAdapter
      && browserQualified(verified, openingAdapter) && sameIdentity(verified.identity, openingAdapter.identity)
      ? validateOpening(openingAdapter, verified, opening) : undefined;
    return { game, ...(safeOpening ? { opening: safeOpening } : {}) };
  }
  /** Starts a game from a board, `opponents` in seats 1-3. `deckId` is the deck
   * whose playtest the board came from. */
  async function launchBoard(actor: Actor, board: BoardStart, opponents: Opponents, deckId: number, requestId: string, server?: string): Promise<GameLaunchResult<BoardAdmission>> {
    if (closed) return { admission: unavailable("native_unavailable") };
    validLaunch(requestId, server);
    const inputHash = hash([{ board, opponents, deck_id: deckId }, server ?? null]);
    const previous = await sql(() => launched(actor, requestId, inputHash));
    // Resuming a board game never answers for a deck.
    if (previous) return resume(actor, previous.id) as Promise<GameLaunchResult<BoardAdmission>>;
    await sql(() => currentDeck(actor, deckId));
    void evictOwnerSpeculative(actor.user_id);
    const admission = await checkBoard(actor, board, server);
    if (admission.state !== "supported" || !admission.launch_ready) return { admission };
    const record = await sql(() => transaction(() => {
      owns(actor, server);
      const deck = currentDeck(actor, deckId), existing = launched(actor, requestId, inputHash);
      if (existing) return existing;
      const host = adapterFor({ server });
      if (!host || !browserQualified({ server }, host) || !sameIdentity(admission.identity, host.identity)) return null;
      requireNoOpenGame(actor);
      const fresh: GameRecord = { ...newRecord(deck, null, admission.identity, server), opponents };
      insertLaunch(actor, requestId, inputHash, fresh);
      db.prepare("INSERT INTO game_boards(game_id,board_json) VALUES(?,?)").run(fresh.id, JSON.stringify(board));
      return fresh;
    }));
    if (!record) return { admission: { ...admission, launch_ready: false } };
    // A check that finished meanwhile may have started another one.
    void evictOwnerSpeculative(actor.user_id);
    return { admission, ...await runOpened(actor, record) };
  }
  async function launch(actor: Actor, seats: readonly SeatChoice[], requestId: string, server?: string): Promise<GameLaunchResult> {
    if (closed) return { admission: unavailable("native_unavailable") };
    validLaunch(requestId, server);
    const inputHash = seatsInputHash(seats, server);
    const previous = await sql(() => launched(actor, requestId, inputHash));
    if (previous) { void evictOwnerSpeculative(actor.user_id); return resume(actor, previous.id); }
    const decks = await sql(() => transaction(() => { owns(actor, server); return seatDecks(actor, seats); }));
    if ("state" in decks) { void evictOwnerSpeculative(actor.user_id); return { admission: decks }; }
    const { admission: admitted, decks: played } = await check(decks, server, true, true);
    const hostBeforeSql = adapterFor({ server });
    const expectedDeckKey = deckKeyOf(decks);
    let candidate = speculativeByOwner.get(actor.user_id);
    const candidateMatches = Boolean(
      candidate && candidate.state !== "dead" && now() < candidate.expiresAt
      && admitted.state === "supported" && admitted.launch_ready
      && candidate.inputHash === inputHash && candidate.deckKey === expectedDeckKey
      && candidate.server === server && candidate.adapter === hostBeforeSql
      && hostBeforeSql && sameIdentity(candidate.record.identity, admitted.identity),
    );
    if (candidate && !candidateMatches) {
      void evictOwnerSpeculative(actor.user_id);
      candidate = undefined;
    } else if (candidate && candidate.state === "preparing") {
      await candidate.readyPromise;
    }
    // Recheck owner/revision even if native reported unavailable/unsupported.
    type CapturedLaunch =
      | Stale
      | { kind: "existing"; record: GameRecord }
      | { kind: "fresh"; record: GameRecord }
      | { kind: "claimed"; record: GameRecord; opening: GameOpening; adapter: NativeGameAdapter }
      | null;
    let captured: CapturedLaunch;
    try {
      captured = await sql(() => transaction((): CapturedLaunch => {
        owns(actor, server);
        const latest = seatDecks(actor, seats);
        if ("state" in latest) return latest;
        if (admitted.state !== "supported" || !admitted.launch_ready || !played) return null;
        const existing = launched(actor, requestId, inputHash);
        if (existing) return { kind: "existing", record: existing };
        // A reconnect can replace the admitted host while SQL was queued.
        const host = adapterFor({ server });
        if (server && (!host || !browserQualified({ server }, host) || !sameIdentity(admitted.identity, host.identity))) {
          admitted.launch_ready = false;
          return null;
        }
        requireNoOpenGame(actor);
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
        if (claimedSpec) {
          // Start clocks at claim time so pre-Start dwell never eats into
          // game lifetime or human think time.
          const claimTime = now();
          const status = claimedSpec.status!;
          const record: GameRecord = {
            id: claimedSpec.record.id,
            deck: latest[0],
            bots: claimedSpec.record.bots,
            identity: claimedSpec.record.identity,
            ...(claimedSpec.record.catalog_sha256 ? { catalog_sha256: claimedSpec.record.catalog_sha256 } : {}),
            state: "active",
            pause: null,
            outcome: null,
            created_at: claimTime,
            updated_at: claimTime,
            human_waiting_since: status.human_waiting_since !== null ? claimTime : null,
            host_waiting_since: status.human_waiting_since,
            consumers_stopped: false,
            ...(server ? { server } : {}),
          };
          insertLaunch(actor, requestId, inputHash, record);
          // Consume the speculative entry only after the durable insert succeeds.
          clearTimeout(claimedSpec.timer);
          claimedSpec.state = "dead";
          speculativeByOwner.delete(actor.user_id);
          return { kind: "claimed", record, opening: claimedSpec.opening!, adapter: claimedSpec.adapter };
        }
        // A bot's precon is recorded as the host filled it.
        const bots = latest.slice(1).map((deck, i) => "precon" in deck ? { precon: deck.precon, cards: played[i + 1]!, sha256: hash(played[i + 1]) } : deck) as GameRecord["bots"];
        const record = newRecord(latest[0], bots, admitted.identity, server);
        insertLaunch(actor, requestId, inputHash, record);
        return { kind: "fresh", record };
      }));
    } catch (error) {
      if (candidate) void evictSpeculative(candidate);
      void evictOwnerSpeculative(actor.user_id);
      throw error;
    }
    if (captured && "current_revision" in captured) { void evictOwnerSpeculative(actor.user_id); return { admission: captured }; }
    if (!captured) { void evictOwnerSpeculative(actor.user_id); return { admission: admitted }; }
    if (captured.kind === "claimed") {
      const { record, opening, adapter } = captured;
      owned.set(record.id, record);
      if (adapter.claim) {
        // Send claim synchronously over the FIFO relay WebSocket before
        // returning the HTTP response so claim always precedes proxy frames,
        // and hold this game's inflight slot until claim settles so no sweep
        // can race ahead of it.
        const initialClaim = call(signal => adapter.claim!(record.id, signal), timeout);
        const settleClaim = (async (): Promise<GameRecord> => {
          let ok = false;
          try {
            ok = await initialClaim;
          } catch {
            // Retry once if the server stayed connected (e.g. transient pending limit).
            if (!closed && adapterFor(record) === adapter) {
              await new Promise(resolve => setTimeout(resolve, 50));
              try { ok = await call(signal => adapter.claim!(record.id, signal), timeout); } catch { ok = false; }
            }
          }
          if (ok || closed) return record;
          // Claim was never acknowledged: interrupt (never re-deal a different
          // seed on sweep/reconnect/resume) and stop any host worker cleanly so
          // nothing orphans or blocks updates.
          const interrupted = await sql(() => transaction(() => {
            const saved = db.prepare("SELECT record_json FROM game_launches WHERE id=?").get(record.id) as { record_json: string } | undefined;
            if (!saved) return null;
            const row = JSON.parse(saved.record_json) as GameRecord;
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
      const safeOpening = !closed ? opening : undefined;
      return { admission: admitted, game: record, ...(safeOpening ? { opening: safeOpening } : {}) };
    }
    void evictOwnerSpeculative(actor.user_id);
    return { admission: admitted, ...await runOpened(actor, captured.record) };
  }
  async function resume(actor: Actor, id: string): Promise<GameLaunchResult> {
    void evictOwnerSpeculative(actor.user_id);
    const initial = await sql(() => read(actor, id));
    const native = adapterFor(initial);
    // A removed server's game ends here even if its removal never finished.
    if (initial.server && !native && !closed) return { admission: unavailable("server_offline"), game: await run(initial) };
    if (!initial.server && !native && !closed) return { admission: unavailable("native_unconfigured"), game: initial };
    if (initial.server && options.servers?.status(initial.server).status === "update_required")
      return { admission: unavailable("update_required"), game: initial };
    if (closed || !native?.lifecycle_qualified || !browserQualified(initial, native)) return { admission: unavailable("session_incomplete"), game: initial };
    // Reconcile the immutable game deck, never the mutable library deck.
    // A board game's host holds and checks its board; only the build can differ.
    const { admission: admitted }: { admission: GameAdmission } = initial.bots
      ? await check([initial.deck, ...initial.bots], initial.server, false, true)
      : { admission: { state: "supported", identity: publicIdentity(native.identity), launch_ready: true } };
    const game = await sql(() => read(actor, id));
    if (admitted.state !== "supported") return { admission: admitted, game };
    const mismatch = identityMismatch(game.identity, admitted.identity);
    if (mismatch) return { admission: unavailable(mismatch), game };
    return { admission: admitted, ...await runOpened(actor, game, actor) };
  }
  const ended = (game: GameRecord) => game.state === "completed" || game.state === "interrupted";
  const ownedOn = (actor: Actor, server: string) => sql(() => {
    owns(actor, server);
    return (db.prepare("SELECT record_json FROM game_launches WHERE user_id=? ORDER BY rowid DESC").all(actor.user_id) as { record_json: string }[])
      .map(row => JSON.parse(row.record_json) as GameRecord).filter(game => game.server === server);
  });
  /** The owner pauses every game on one server. Like absence, the pause counts
   * toward neither lifetime nor think time; Resume restarts the same match. */
  async function pauseServer(actor: Actor, server: string): Promise<{ paused: number }> {
    let paused = 0;
    const gamesOnServer = await ownedOn(actor, server);
    evictServerSpeculative(server);
    for (const game of gamesOnServer.filter(game => !ended(game) && game.pause !== "owner_paused")) {
      // Queue behind this game's supervision, and hold its slot so a sweep
      // cannot reconcile a stale snapshot over the pause.
      const existing = inflight.get(game.id);
      const task = (async () => {
        await existing?.catch(() => {});
        const record = await sql(() => transaction(() => {
          const current = read(actor, game.id);
          // A fault pause stays a fault; only a pause for absence becomes the owner's.
          if (ended(current) || current.pause === "owner_paused" || current.state === "paused" && (current.pause !== "native_unavailable" || current.absent_since == null)) return null;
          current.state = "paused"; current.pause = "owner_paused"; current.absent_since ??= now();
          writeRecord(current);
          return current;
        }));
        if (!record) return game;
        paused++;
        const native = adapterFor(record);
        if (native && !record.consumers_stopped) {
          // A failed stop stays owned; supervision retries it.
          owned.set(record.id, record);
          try { await pause(native, record, "owner_paused"); } catch { /* retried */ }
        }
        return record;
      })().finally(() => { if (inflight.get(game.id) === task) inflight.delete(game.id); });
      inflight.set(game.id, task);
      await task;
    }
    return { paused };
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
  /** The owner ends a starting, live or paused game: it is interrupted with no
   * result and its seats stop. An away server stops it when it reconnects. */
  async function endGame(actor: Actor, id: string): Promise<GameRecord> {
    void evictOwnerSpeculative(actor.user_id);
    return exclusive(id, await sql(() => read(actor, id)), async () => {
      const record = await sql(() => transaction(() => {
        const current = read(actor, id);
        if (ended(current)) throw new ServiceError("This game has already ended.", 409);
        delete current.limit_stop;
        current.state = "interrupted"; current.pause = "owner_ended"; current.outcome = null; current.absent_since = null;
        writeRecord(current);
        return current;
      }));
      const native = adapterFor(record);
      if (!record.consumers_stopped) {
        // A failed or deferred stop stays owned; supervision retries it.
        owned.set(record.id, record);
        if (native) try { await pause(native, record, "owner_ended"); } catch { /* retried */ }
      }
      return record;
    });
  }
  /** The owner removes an ended game. Its host stops anything left and deletes
   * the game's stored data, at once or when it next connects; a reported game's
   * data stays until the account goes. */
  async function removeGame(actor: Actor, id: string): Promise<{ removed: true }> {
    void evictOwnerSpeculative(actor.user_id);
    return exclusive(id, await sql(() => read(actor, id)), async () => {
      await sql(() => transaction(() => {
        const current = read(actor, id);
        if (!ended(current)) throw new ServiceError("End this game before removing it.", 409);
        // Removal never orphans running seats: the delete job may wait for an
        // approved build, so only a stopped game (or one whose server is gone) goes.
        if (!current.consumers_stopped && !(current.server && !ports.servers.exists(current.server))) throw new ServiceError("This game is still stopping. Try again in a moment.", 409);
        // The delete trigger queues the host's own delete.
        db.prepare("DELETE FROM game_launches WHERE id=? AND user_id=?").run(id, actor.user_id);
        db.prepare("DELETE FROM game_reports WHERE game_id=? AND sent_at IS NULL").run(id);
        if (reports(id)) db.prepare("DELETE FROM game_stop_jobs WHERE id=?").run(id);
      }));
      owned.delete(id);
      return { removed: true as const };
    });
  }
  const reports = (id: string) => (db.prepare("SELECT COUNT(*) AS n FROM game_reports WHERE game_id=? AND sent_at IS NOT NULL").get(id) as { n: number }).n;
  /** The owner reports a problem with a game, live or over. Opening the form
   * asks without a note, which fixes the answer the report is about; sending it
   * brings the note, possibly empty. The same request is one report however
   * often it comes, with its last note. Nothing of the game is returned. */
  async function report(actor: Actor, id: string, requestId: string, note?: string): Promise<{ sent: boolean }> {
    validLaunch(requestId, undefined);
    if (note !== undefined && (typeof note !== "string" || note.length > REPORT_NOTE_MAX)) throw new ServiceError(`A note holds up to ${REPORT_NOTE_MAX} characters.`);
    const opened = () => {
      const game = read(actor, id);
      if (!reportable(game)) throw new ServiceError("A game with another person in it can't be reported.", 409);
      const row = db.prepare("SELECT game_id,sent_at FROM game_reports WHERE user_id=? AND request_id=?").get(actor.user_id, requestId) as { game_id: string; sent_at: number | null } | undefined;
      if (row && row.game_id !== id) throw new ServiceError("This report was already used for another game.", 409);
      return { game, row };
    };
    const { game, row } = await sql(opened);
    let answer: number | undefined;
    if (!row) {
      const native = adapterFor(game), away = () => new ServiceError("The game isn't answering right now. Try again in a minute.", 503);
      // A server on another build may not know this request.
      if (closed || !native?.lifecycle_qualified || game.server && options.servers?.status(game.server).status === "update_required") throw away();
      answer = await call(signal => native.lastAnswer(structuredClone(game), signal)).catch(() => { throw away(); });
      if (!Number.isSafeInteger(answer) || answer < 0) throw away();
    }
    return sql(() => transaction(() => {
      const { game, row } = opened();
      if (!row) {
        const target: GameStopTarget = { id, identity: game.identity, ...(game.server ? { server: game.server } : {}) };
        // Forms opened and never sent: only the newest few wait.
        db.prepare("DELETE FROM game_reports WHERE sent_at IS NULL AND rowid IN (SELECT rowid FROM game_reports WHERE user_id=? AND game_id=? AND sent_at IS NULL ORDER BY rowid DESC LIMIT -1 OFFSET ?)").run(actor.user_id, id, MAX_OPEN_REPORTS - 1);
        db.prepare("INSERT INTO game_reports(user_id,request_id,game_id,target_json,answer,opened_at) VALUES(?,?,?,?,?,?)").run(actor.user_id, requestId, id, JSON.stringify(target), answer!, now());
      }
      const sent = row?.sent_at != null;
      if (note === undefined) return { sent };
      if (!sent && reports(id) >= MAX_REPORTS) throw new ServiceError("This game already has as many reports as it can hold.", 409);
      db.prepare("UPDATE game_reports SET note=?,sent_at=coalesce(sent_at,?) WHERE user_id=? AND request_id=?").run(note.trim() || null, now(), actor.user_id, requestId);
      return { sent: true };
    }));
  }
  /** A removed server's games end now, paused ones included, with no result. */
  async function serverRemoved(server: string): Promise<void> {
    evictServerSpeculative(server);
    const games = await sql(() => (db.prepare("SELECT record_json FROM game_launches").all() as { record_json: string }[])
      .map(row => JSON.parse(row.record_json) as GameRecord).filter(game => game.server === server && !ended(game)));
    await Promise.allSettled(games.map(async game => { await inflight.get(game.id)?.catch(() => {}); await run(game); }));
  }
  /** The owner's servers with their status and games, ended ones until removed. */
  async function servers(actor: Actor): Promise<GameServersView> {
    const { records, games } = await sql(() => {
      authorize(actor);
      const games = (db.prepare("SELECT record_json FROM game_launches WHERE user_id=? ORDER BY rowid DESC").all(actor.user_id) as { record_json: string }[])
        .map(row => JSON.parse(row.record_json) as GameRecord).filter(game => game.server);
      return { records: ports.servers.list(actor), games };
    });
    return {
      site_host: options.native !== undefined,
      servers: records.map(server => ({
        id: server.id, name: server.name, platform: server.platform, version: server.version, last_seen_at: server.last_seen_at,
        ...(options.servers?.status(server.id) ?? { status: "offline" as const, engine_build_id: null, needed_version: null }),
        games: games.filter(game => game.server === server.id),
      })),
    };
  }
  async function restartServer(actor: Actor, server: string): Promise<{ restarted: boolean }> {
    await sql(() => owns(actor, server));
    evictServerSpeculative(server);
    return { restarted: options.servers?.restart(server) ?? false };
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
    if (closed || !options.native?.lifecycle_qualified && !options.servers) return;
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
    await drainStopJobs();
  }
  return {
    // Called inside the relay's SQL reservation, before the first recovery
    // sweep. An absent game can still carry its old unacknowledged lease.
    updateBlocked(server: string, user: number) {
      const rows = db.prepare("SELECT record_json FROM game_launches WHERE user_id=?").all(user) as { record_json: string }[];
      return rows.some(row => {
        const game = JSON.parse(row.record_json) as GameRecord;
        return game.server === server && game.state !== "paused" && (!ended(game) || !game.consumers_stopped);
      });
    },
    admission, launch, checkBoard, launchBoard, resume, precons: () => sql(() => precons(ports.commanderDisplay)), servers, pauseServer, restartServer, serverRemoved, endGame, removeGame, report,
    async nativeProxy(actor: Actor, id: string, request: NativeGameProxyRequest, disconnected?: AbortSignal): Promise<NativeGameProxyResponse> {
      const game = await sql(() => read(actor, id));
      const native = adapterFor(game);
      // A finished game still answers the human seat's reads for a moment.
      const readable = (record: GameRecord) => record.state === "active" || request.method === "GET" && finalReads(record);
      if (closed || !native?.lifecycle_qualified || !native.proxy || !readable(game) || !sameIdentity(game.identity, native.identity)) throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      if (!["GET", "POST"].includes(request.method) || typeof request.path !== "string" || request.path.length > 2048 || typeof request.body !== "string" || Buffer.byteLength(request.body) > 65_536 || typeof request.authorization !== "string" || request.authorization.length > 4096) throw new ServiceError("This game request was not valid. Reload the page and try again.", 400);
      let response: NativeGameProxyResponse;
      try {
        // The bridge independently validates exact routes and human authority.
        // Keep the original body bytes and never hold SQLite during native I/O.
        const captured = { method: request.method, path: request.path, body: request.body, authorization: request.authorization };
        response = await call(signal => native.proxy!(structuredClone(game), captured, disconnected ? AbortSignal.any([signal, disconnected]) : signal), 25_000);
        if (!Number.isInteger(response.status) || response.status < 200 || response.status > 599 || typeof response.body !== "string" || Buffer.byteLength(response.body) > 8 * 1024 * 1024) throw Error("Invalid native reply");
      } catch { throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503); }
      const current = await sql(() => read(actor, id));
      if (closed || !readable(current) || adapterFor(current) !== native || !sameIdentity(current.identity, game.identity) || !sameIdentity(current.identity, native.identity)) throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      return { status: response.status, body: response.body };
    },
    async humanSeat(actor: Actor, id: string): Promise<HostedHumanSeat> {
      const game = await sql(() => read(actor, id));
      const native = adapterFor(game);
      if (closed || !native?.lifecycle_qualified || !browserQualified(game, native) || game.state !== "active" || !sameIdentity(game.identity, native.identity)) throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      let delivered: HumanSeatResult;
      try {
        delivered = await call(signal => native.humanOpening ? native.humanOpening(structuredClone(game), signal) : collectOpening(native, structuredClone(game), signal));
        const bytes = delivered.bootstrap_file;
        if (typeof bytes !== "string" || Buffer.byteLength(bytes) > 4096 || bytes.length === 0 || native.validateHumanBootstrap(bytes, structuredClone(game)) !== true) throw new Error("Invalid seat delivery");
      } catch { throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503); }
      // Native adapter must validate generated SeatBootstrap and exact human
      // binding. Recheck ownership after I/O before releasing any capability.
      const current = await sql(() => read(actor, id));
      if (current.state !== "active" || adapterFor(current) !== native) throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      return { deck_id: current.deck.deck_id, bootstrap_file: delivered.bootstrap_file, ...(validOpeningReads(delivered.opening) ? { opening: delivered.opening } : {}) };
    },
    /** The owner's board game as a board, or why not now: stopped by a rules
     * error or at a limit, the last one before it. Changes nothing. */
    async board(actor: Actor, id: string): Promise<GameBoard> {
      const game = await sql(() => read(actor, id));
      if (game.bots) throw new ServiceError("This game did not start from a playtest.", 409);
      if (ended(game)) return { state: "not_now", reason: "game_over" };
      // A server on another build may not know this request.
      if (game.server && options.servers?.status(game.server).status === "update_required") throw new ServiceError("Your server is on an older version, which can't do this. Games started after it updates can.", 503);
      const native = adapterFor(game), away = () => new ServiceError("The game isn't answering right now. Try again in a minute.", 503);
      const fault = game.state === "paused" && game.pause === "rule_fault";
      if (closed || game.state !== "active" && !fault || !native?.lifecycle_qualified) throw away();
      if (!sameIdentity(game.identity, native.identity)) throw fault ? new ServiceError("The game server has updated since this game stopped, so its board can't be kept.", 409) : away();
      const { before, started, answer } = await call(signal => native.board(structuredClone(game), signal)).catch(() => { throw away(); });
      await sql(() => read(actor, id));
      return answer.state === "ready" ? { state: "ready", before, started, export: answer.export } : { state: "not_now", reason: answer.reason };
    },
    get: (actor: Actor, id: string) => sql(() => read(actor, id)),
    list: (actor: Actor) => sql(() => { authorize(actor); return (db.prepare("SELECT record_json FROM game_launches WHERE user_id=? ORDER BY rowid DESC LIMIT 100").all(actor.user_id) as { record_json: string }[]).map(row => JSON.parse(row.record_json) as GameRecord); }),
    tick: () => ticking ??= tick().finally(() => { ticking = undefined; }),
    start() { if (!timer && !closed) { timer = setInterval(() => { void this.tick().catch(() => {}); }, interval); timer.unref(); void this.tick().catch(() => {}); } },
    async close() {
      closed = true; clearInterval(timer); admissionCache.clear();
      const evicting = [...speculativeByOwner.values()].map(entry => evictSpeculative(entry));
      await ticking; await Promise.allSettled([...inflight.values(), ...evicting]);
      await Promise.allSettled([...owned.values()].map(record => {
        const native = adapterFor(record);
        return native && call(signal => native.stop(record, "shutdown", signal), timeout, { game_id: record.id, stage: "stop", phase: "shutdown" });
      }));
      await drainStopJobs();
    },
  };
}
