import { createHash } from "node:crypto";
import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import { commandersFit, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { BoardStart } from "@multiverse/game-server-sdk";
import { playerCount } from "../shared/contracts.ts";
import type { AdmissionDeck, AdmittedDeck, BoardAdmission, GameAdmission, GameCards, GameCoordinatorOptions, GameDeck, GameDiagnosticEvent, GameIdentity, GameOpening, StoredGame, NativeGameAdapter, NativeGameStatus, SeatDeck, Sideboard } from "../shared/contracts.ts";
import { seatCall } from "./host-game.ts";
import { limitStop } from "./native-status.ts";
import { validOpeningReads, validSeatPlayer } from "./relay-protocol.ts";

export type DiagnosticContext = Omit<Extract<GameDiagnosticEvent, { source: "coordinator" }>, "source" | "cause">;
export type CallFn = <T>(work: (signal: AbortSignal) => Promise<T>, deadline?: number, context?: DiagnosticContext, caller?: AbortSignal) => Promise<T>;

/** A deck as its game's record has it: what is beside it stays out. */
export function atTable<D extends SeatDeck>(deck: D): D {
  const { sideboard: _, side_looks: __, ...rest } = deck as SeatDeck & GameDeck;
  return rest as unknown as D;
}
/** Freeze each filled deck, by default every precon, as admitted, including the host's basic land substitutions. */
export function playedDecks(seats: readonly SeatDeck[], played: readonly AdmittedDeck[], filled: readonly boolean[] = seats.map(deck => "precon" in deck)): [SeatDeck, ...SeatDeck[]] {
  return seats.map((deck, i) => {
    if (!filled[i]) return deck;
    const { sideboard: _, ...own } = deck, { cards } = played[i]!, looks = "deck_looks" in deck && deck.deck_looks ? { deck_looks: Object.fromEntries(Object.entries(deck.deck_looks).filter(([id]) => cards.some(card => card.oracle_id === id))) } : {};
    return { ...own, ...played[i]!, sha256: hash(cards), ...looks } as SeatDeck;
  }) as [SeatDeck, ...SeatDeck[]];
}

export const hash = (value: unknown) => createHash("sha256").update(JSON.stringify(value)).digest("hex");
export function identityMismatch(a: GameIdentity, b: GameIdentity) {
  if (a.catalog_sha256 !== b.catalog_sha256) return "catalog_changed";
  if (a.profile !== b.profile) return "profile_changed";
  if (a.engine_build_id !== b.engine_build_id) return "engine_changed";
  if (a.server_build_id !== b.server_build_id) return "server_changed";
  return null;
}
export const sameIdentity = (a: GameIdentity, b: GameIdentity) => identityMismatch(a, b) === null;
export const publicIdentity = (i: GameIdentity): GameIdentity => ({ catalog_sha256: i.catalog_sha256, profile: i.profile, engine_build_id: i.engine_build_id, server_build_id: i.server_build_id });
export const validIdentity = (i: GameIdentity) => i && /^[a-f0-9]{64}$/.test(i.catalog_sha256) && [i.profile, i.engine_build_id, i.server_build_id].every(v => typeof v === "string" && v.length > 0 && v.length <= 256);
export const unavailable = (reason: Extract<GameAdmission, { state: "unavailable" }>["reason"]): Extract<GameAdmission, { state: "unavailable" }> => ({ state: "unavailable", reason });
export const ended = (game: StoredGame) => game.state === "completed" || game.state === "interrupted";

/** Cards only beside a bot's deck are never named: nobody is told of its sideboard. */
const shownGaps = (a: Extract<GameAdmission, { state: "unsupported" }>, deck: SeatDeck): typeof a =>
  a.seat && "precon" in deck && a.unplayable ? { ...a, unplayable: a.unplayable.filter(c => deck.cards.some(card => card.oracle_id === c.oracle_id)) } : a;
/** Allowlisted copy of an adapter's per-card failures, bounded to a deck;
 * `name` is the site's own card name. */
export const unplayable = (a: Extract<GameAdmission, { state: "unsupported" }>, name: (oracleId: string) => string | undefined) => ({
  ...(a.unplayable ? { unplayable: a.unplayable.slice(0, 100).map(c => {
    const named = name(String(c.oracle_id));
    return { oracle_id: String(c.oracle_id), ...(named ? { name: named } : {}), reasons: c.reasons.slice(0, 16).map(String) };
  }) } : {}),
  ...(a.deck_issues ? { deck_issues: a.deck_issues.slice(0, 16).map(String) } : {}),
});

export function validateOpening(native: NativeGameAdapter, record: StoredGame, candidate: GameOpening | undefined): GameOpening | undefined {
  if (!candidate || typeof candidate.bootstrap_file !== "string" || candidate.bootstrap_file.length === 0 || Buffer.byteLength(candidate.bootstrap_file) > 4096) return undefined;
  if (!validOpeningReads(candidate) || native.validateHumanBootstrap(candidate.bootstrap_file, seatCall(record, 0)) !== true) return undefined;
  return {
    bootstrap_file: candidate.bootstrap_file,
    client_config: candidate.client_config,
    resume: candidate.resume,
  };
}

const seatOf = (seat: number, players: number) => Number.isInteger(seat) && seat >= 0 && seat < players;
export function statusValid(status: NativeGameStatus, game: StoredGame, now: () => number): boolean {
  const remote = !!game.server, players = playerCount(game), people = Array.isArray(status?.people) ? status.people : [];
  // A server's clock is its own, so only the site's host is held to `now()`.
  return !!status && validIdentity(status.identity) && /^[a-f0-9]{64}$/.test(status.catalog_sha256) && Array.isArray(status.consumers) && status.consumers.length === game.modes.filter(mode => mode !== "person").length && status.consumers.every(v => ["running", "failed", "stopped"].includes(v)) &&
    (status.departures === undefined || Array.isArray(status.departures) && status.departures.every(d => d && seatOf(d.seat, players) && (d.round === undefined || Number.isSafeInteger(d.round) && d.round >= 0))) &&
    typeof status.rule_fault === "boolean" && limitStop(status.limit_stop) &&
    JSON.stringify(people?.map(person => person.seat)) === JSON.stringify(game.modes.flatMap((mode, seat) => mode === "person" ? [seat] : [])) &&
    people.every(({ waiting_since: since, clock_expired, out, handed }) => (handed === undefined || validSeatPlayer(handed)) && typeof clock_expired === "boolean" && typeof out === "boolean" && (since === null || Number.isSafeInteger(since) && since >= 0 && (remote || since <= now()))) &&
    (status.outcome === null || status.outcome.kind === "draw" || status.outcome.kind === "win" && seatOf(status.outcome.winner, players));
}

const sorted = ({ cards, sideboard = [] }: AdmittedDeck) => JSON.stringify([cards.map(c => [c.oracle_id, c.role === "commander", c.quantity]).sort(), sideboard.map(c => [c.oracle_id, c.quantity]).sort()]);
const admissionKey = (format: Format, server: string | undefined, identity: GameIdentity, request: readonly AdmissionDeck[]) =>
  hash([format.id, server ?? "", identity.catalog_sha256, identity.profile, identity.engine_build_id, identity.server_build_id,
    request.map(r => [r.fill, sorted(r)])]);

export interface AdmissionContext {
  ports: ApplicationPorts;
  options: GameCoordinatorOptions;
  timeout: number;
  sql: <T>(work: () => T) => Promise<T>;
  authorize: ApplicationPorts["authorizeHuman"];
  owns: (actor: Actor, server: string | undefined) => void;
  adapterFor: (game: { server?: string }) => NativeGameAdapter | undefined;
  browserQualified: (game: { server?: string }, adapter: NativeGameAdapter) => boolean;
  call: CallFn;
}

export function createAdmissionChecker(ctx: AdmissionContext) {
  const { ports, options, timeout, sql, authorize, owns, adapterFor, browserQualified, call } = ctx;
  // Admission slots per adapter: an unresponsive server only exhausts its own.
  const admissionCalls = new Map<NativeGameAdapter, number>();
  // Bounded site admission cache keyed on exact deck content + server identity
  // (never deck IDs), expired per server on hello/reconnect/disconnect.
  const MAX_ADMISSION_SERVERS = 64, MAX_ADMISSION_ENTRIES = 64;
  const admissionCache = new Map<string, Map<string, { adapter: NativeGameAdapter; decks: AdmittedDeck[] }>>();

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
   * host replaces; a game's recorded decks are already filled. In a shared
   * game each seat says for itself. */
  async function check(format: Format, decks: readonly SeatDeck[], server: string | undefined, fill: boolean | readonly boolean[], useCache = false, caller?: AbortSignal): Promise<{ admission: GameAdmission; decks?: AdmittedDeck[] }> {
    const native = adapterFor({ server });
    if (!native) return { admission: unavailable(server ? "server_offline" : "native_unconfigured") };
    // A server on another build may judge by other rules, or not know the format.
    if (server && options.servers?.status(server).status === "update_required") return { admission: unavailable("update_required") };
    if (!validIdentity(native.identity)) return { admission: unavailable("identity_mismatch") };
    const request = decks.map((deck, seat) => ({ cards: deck.cards, ...(deck.sideboard?.length && { sideboard: deck.sideboard }), fill: typeof fill === "boolean" ? fill && "precon" in deck : fill[seat] === true }));
    const serverKey = server ?? "", cacheKey = admissionKey(format, server, native.identity, request);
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
      const answer = await ask(native, signal => native.admit(format.id, structuredClone(request), signal), caller);
      if (!answer) return { admission: unavailable("native_unavailable") };
      if (answer.state === "supported") {
        if (!validIdentity(answer.identity) || !sameIdentity(answer.identity, native.identity) || !Array.isArray(answer.decks) || answer.decks.length !== decks.length) return { admission: unavailable("identity_mismatch") };
        // Construct an allowlist: adapter fields and credentials never enter JSON.
        const admitted = answer.decks.map((deck): AdmittedDeck => {
          const sideboard = Array.isArray(deck?.sideboard) ? deck.sideboard.map((c: Sideboard[number]) => ({ oracle_id: String(c?.oracle_id), quantity: Number(c?.quantity) })) : [];
          return { cards: Array.isArray(deck?.cards) ? deck.cards.map((c: GameCards[number]) => ({ oracle_id: String(c?.oracle_id), role: c?.role === "commander" ? "commander" as const : "card" as const, quantity: Number(c?.quantity) })) : [], ...(sideboard.length && { sideboard }) };
        });
        // A server's admitted deck is the one stored and replayed: the
        // format's commanders, whole counts, and a seat not filled comes back as sent.
        if (admitted.some(({ cards, sideboard = [] }, i) => [...cards, ...sideboard].some(c => !Number.isSafeInteger(c.quantity) || c.quantity < 1)
          || !commandersFit(format, cards.filter(c => c.role === "commander").length) || !request[i]!.fill && sorted(admitted[i]!) !== sorted(request[i]!)))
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
      if (answer.state === "unsupported" && ["deck", "companion", "catalog"].includes(answer.code) && seatOf(answer.seat, decks.length)) return { admission: { state: "unsupported", format: format.id, code: answer.code, seat: answer.seat, ...await sql(() => unplayable(shownGaps(answer, decks[answer.seat]!), ports.cardName)) } };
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

  return {
    check,
    checkBoard,
    evictServer: (server: string) => { admissionCache.delete(server); },
    clear: () => { admissionCache.clear(); },
  };
}
