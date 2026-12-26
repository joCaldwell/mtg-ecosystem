import { gameHistory, gameTitle } from "./history.ts";
import { randomBytes } from "node:crypto";
import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import { DEFAULT_FORMAT, formatOf, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { BoardStart } from "@multiverse/game-server-sdk";
import type { Departure, BoardAdmission, GameAdmission, GameBoard, GameCoordinatorOptions, GameDiagnosticEvent, GameDeck, GameIdentity, GameOpening, SeatChoice, SeatDeck, GameLaunchResult, StoredGame, GameServersView, GameStopTarget, HostedHumanSeat, HumanSeatResult, MatchGameRequest, NativeGameAdapter, Opponents, NativeGameProxyRequest, NativeGameProxyResponse, ReplayDecisionLocator, SeatGrant } from "../shared/contracts.ts";
import { openGame, REPORT_NOTE_MAX } from "../shared/open-game.ts";
import { hostRef, seatCall } from "./host-game.ts";
import { gameViews, reportable, savedGameView, seatGrant, type Table } from "./game-view.ts";
import { atTable, createAdmissionChecker, ended, hash, playedDecks, identityMismatch, publicIdentity, sameIdentity, unavailable, type DiagnosticContext } from "./games-admission.ts";
import { createSpeculativeManager, deckKeyOf, seatsInputHash } from "./games-speculative.ts";
import { createSharedGames } from "./games-shared.ts";
import { createMatches } from "./matches.ts";
import { leaveMatch, matchSummary, settleMatch } from "./match-score.ts";
import { createGameSupervisor, interrupt } from "./games-supervision.ts";
import { beginRecords, followGame, ownRecord } from "./game-records.ts";
import { precon, precons } from "./bot-decks.ts";
import { concedes, heldPoll, nativeRequestAllowed, readDepartures } from "./native-routes.ts";
import { createPresence } from "./presence.ts";
import { createFinalReads } from "./final-reads.ts";
import { createSignals } from "./signals.ts";
import { playerOf, rememberDepartures } from "./seat-players.ts";
import { collectOpening, validOpeningReads } from "./relay-protocol.ts";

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
  const awayPass = options.away_pass_ms ?? 2 * 60_000;
  const interval = options.supervision_interval_ms ?? 5_000;
  const speculativeTtl = options.speculative_ttl_ms ?? 90_000;
  for (const n of [timeout, thinkTime, awayPass, lifetime, interval, speculativeTtl]) if (!Number.isSafeInteger(n) || n < 1) throw new Error("Invalid game coordinator limits");

  let closed = false, timer: ReturnType<typeof setInterval> | undefined, ticking: Promise<void> | undefined;
  const isClosed = () => closed;
  const inflight = new Map<string, Promise<StoredGame>>();
  const owned = new Map<string, StoredGame>();
  const presence = createPresence(now);
  const signals = createSignals(now);
  const reads = createFinalReads(now);
  const table: Table = {
    away: (game, seat) => presence.away(game, seat),
    passable: (game, seat) => game.state === "active" && !game.out?.includes(seat) && playerOf(game, seat).player === "person" && (presence.away(game, seat) ?? 0) >= awayPass,
    waited(game, seat) {
      const wait = game.state === "active" ? game.waits.find(wait => wait.seat === seat && !wait.hidden) : undefined;
      return wait && Math.max(0, now() - wait.since);
    },
    signals: (game, seat, gone) => signals.forSeat(game.id, seat, gone),
    readable: game => supervisor.finalReads(game),
  };
  /** Reports kept per game, and forms opened on it but not sent. */
  const MAX_REPORTS = 20, MAX_OPEN_REPORTS = 8;
  const sql = <T>(work: () => T) => ports.sql(work);
  type Stale = Extract<GameAdmission, { state: "stale_revision" }>;
  function capture(actor: Actor, deckId: number, revision: number): { format: string; deck: GameDeck } | Stale {
    const body = ports.captureOwnedDeck(actor, deckId, revision);
    if ("state" in body) return body;
    const { format, name: _, ...deck } = body;
    // Nothing that goes on to the host is made of what is beside the deck.
    return { format, deck: { ...deck, sha256: hash(atTable(deck as GameDeck)) } };
  }
  const ownDeck = (user_id: number, deckId: number, revision: number): GameDeck | null => {
    try {
      const own = capture({ user_id, via: "ui", label: "ui" }, deckId, revision);
      return "state" in own || own.format !== DEFAULT_FORMAT.id ? null : own.deck;
    } catch (error) { if (error instanceof ServiceError) return null; throw error; }
  };
  /** Each seat's deck as it is now: the owner's decks at their revisions,
   * precons as listed. Every one must be of the game's format. */
  function seatDecks(actor: Actor, format: Format, seats: readonly SeatChoice[]): SeatDeck[] | Stale {
    const decks: SeatDeck[] = [];
    for (const seat of seats) {
      if ("precon" in seat) {
        const deck = precon(seat.precon, format);
        if (!deck) throw new ServiceError("That precon is not available.", 404);
        decks.push(deck);
        continue;
      }
      const own = capture(actor, seat.deck_id, seat.revision);
      if ("state" in own) return own;
      if (own.format !== format.id) throw new ServiceError(`A ${formatOf(own.format).name} deck can't play in a ${format.name} game.`, 409);
      decks.push(own.deck);
    }
    return decks;
  }
  /** A board stands on its own, so its deck is only named, at whatever revision it has. */
  function currentDeck(actor: Actor, deckId: number): Exclude<ReturnType<typeof capture>, Stale> {
    const deck = capture(actor, deckId, 0);
    return "state" in deck ? capture(actor, deckId, deck.current_revision) as Exclude<ReturnType<typeof capture>, Stale> : deck;
  }
  type SavedRow = { record_json: string };
  const read = (actor: Actor, id: string): StoredGame => {
    authorize(actor);
    const row = db.prepare("SELECT record_json FROM game_launches WHERE id=? AND user_id=?").get(id, actor.user_id) as SavedRow | undefined;
    if (!row) throw new ServiceError("This game is no longer available.", 404);
    return JSON.parse(row.record_json);
  };
  /** Anybody's own seat in a game and the game (`seatGrant`). With `left` the seat is no longer theirs. */
  const seated = (actor: Actor, id: string): { grant: SeatGrant; game: StoredGame } => {
    const grant = seatGrant(ports, actor, id);
    return { grant, game: JSON.parse((db.prepare("SELECT record_json FROM game_launches WHERE id=?").get(id) as unknown as SavedRow).record_json) };
  };
  /** `seated` for what only somebody still at the table may do. */
  const sitting = (actor: Actor, id: string) => {
    const seat = seated(actor, id);
    if (seat.grant.left) throw new ServiceError("This game is no longer available.", 404);
    return seat;
  };
  /** `sitting`, and whether the game's host answers: a finished game's still does its seats' reads until they have its end. */
  const reading = (actor: Actor, id: string, reads = true) => sql(() => {
    const at = sitting(actor, id);
    return { ...at, readable: at.game.state === "active" || reads && supervisor.finalReads(at.game) };
  });
  /** For what shows or keeps every hand, or assumes one player: nobody's once a game is shared. */
  const solo = (actor: Actor, id: string): StoredGame => {
    if (seated(actor, id).game.shared) throw new ServiceError("This isn't available for a game with other people in it.", 409);
    return read(actor, id);
  };
  /** Only the owner hosts on a server; anyone else sees 404. */
  const owns = (actor: Actor, server: string | undefined) => { if (server !== undefined) ports.servers.requireOwned(actor, server); };
  function writeRecord(record: StoredGame): boolean {
    record.updated_at = now();
    // The site keeps a board only until the host holds the match, or it is over.
    if (!record.others && (record.catalog_sha256 !== undefined || ended(record))) db.prepare("DELETE FROM game_boards WHERE game_id=?").run(record.id);
    // Its lobby hears of the end however it came; hearing it twice is harmless.
    if (record.shared && ended(record)) ports.lobbies.ended(record.id);
    // Everyone at the table reads this. One saved earlier may hold its owner's private title.
    const saved = db.prepare("UPDATE game_launches SET record_json=? WHERE id=?").run(JSON.stringify({ ...record, title: undefined }), record.id).changes > 0;
    if (saved) followGame(db, record, record.updated_at);
    if (saved && (ended(record) || record.pause === "rule_fault")) settleMatch(db, record);
    return saved;
  }
  const save = (record: StoredGame): Promise<boolean> => sql(() => transaction(() => writeRecord(record)));
  /** Serialize new losses with sweeps and Leave before releasing the read. The caller checks the grant again afterwards. */
  async function recordDepartures(actor: Actor, snapshot: StoredGame, departures: Departure[]) {
    if (!rememberDepartures(snapshot, departures)) return;
    await supervisor.exclusive(snapshot.id, snapshot, () => sql(() => transaction(() => {
      const { game } = sitting(actor, snapshot.id);
      if (rememberDepartures(game, departures)) writeRecord(game);
    })));
  }
  function validLaunch(requestId: string, server: string | undefined): void {
    if (typeof requestId !== "string" || !/^[A-Za-z0-9_-]{16,128}$/.test(requestId)) throw new ServiceError("Use a stable launch request ID (16–128 letters, numbers, _ or -)");
    if (server !== undefined && (typeof server !== "string" || !/^[a-f0-9]{32}$/.test(server))) throw new ServiceError("That server is no longer connected to your account.", 404);
  }
  /** The game this request already started. */
  function launched(actor: Actor, requestId: string, inputHash: string): StoredGame | null {
    authorize(actor);
    const row = db.prepare("SELECT record_json,input_hash FROM game_launches WHERE user_id=? AND request_id=?").get(actor.user_id, requestId) as { record_json: string; input_hash: string } | undefined;
    if (row && row.input_hash !== inputHash) throw new ServiceError("This start request was already used for another deck. Reload the page and try again.", 409);
    return row ? JSON.parse(row.record_json) as StoredGame : null;
  }
  // No more than one live or uncertain match per owner. A failed create
  // must be reconciled with its exact key, never replaced by a new match.
  /** A guest's seat in somebody else's game counts until they are out or that game is over;
   * the owner's own counts to its end, as their server runs it. */
  function occupied(user: number): boolean {
    const records = (rows: unknown[]) => (rows as { record_json: string }[]).map(r => JSON.parse(r.record_json) as StoredGame);
    return openGame(records(db.prepare("SELECT record_json FROM game_launches WHERE user_id=?").all(user))) !== undefined
      || (db.prepare("SELECT l.record_json, g.seat FROM game_launches l JOIN game_grants g ON g.game_id=l.id WHERE l.user_id<>? AND g.user_id=?").all(user, user) as { record_json: string; seat: number }[])
        .some(({ record_json, seat }) => { const game: StoredGame = JSON.parse(record_json); return !ended(game) && !game.out?.includes(seat); });
  }
  function requireNoOpenGame(actor: Actor): void {
    if (ports.lobbies.busy([actor.user_id]).length) throw new ServiceError("The game at your table is starting. Try again in a minute.", 409);
    if (occupied(actor.user_id)) throw new ServiceError("You already have a game in progress. Resume or end it first.", 409);
  }
  function insertLaunch(actor: Actor, requestId: string, inputHash: string, record: StoredGame, title: string | null = null): void {
    if (!record.match) leaveMatch(db, actor.user_id);
    db.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json,match_id,match_number) VALUES(?,?,?,?,?,?,?)")
      .run(record.id, actor.user_id, requestId, inputHash, JSON.stringify(record), record.match?.id ?? null, record.match?.number ?? null);
    // Practice leaves nothing behind, and a shared game's people sit down after this.
    if (!record.practice && !record.shared) beginRecords(db, record, [{ seat: 0, user_id: actor.user_id }], title);
  }
  const newRecord = (format: string, deck: SeatDeck, others: SeatDeck[], identity: GameIdentity, server: string | undefined, at = now()): StoredGame =>
    ({ id: randomBytes(16).toString("hex"), format, modes: ["person", ...others.map(() => "bot" as const)], deck: atTable(deck), others: others.map(atTable), identity, state: "provisioning", pause: null, outcome: null, created_at: at, updated_at: at, waits: [], consumers_stopped: false, ...(server ? { server } : {}) });
  const diagnostic = (event: GameDiagnosticEvent) => {
    if (!/^[a-f0-9]{32}$/.test(event.game_id)) return;
    try { void Promise.resolve(options.diagnostic?.(event)).catch(() => {}); } catch { /* observations cannot affect operations */ }
  };
  async function call<T>(work: (signal: AbortSignal) => Promise<T>, deadline = timeout, context?: DiagnosticContext, caller?: AbortSignal): Promise<T> {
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

  const admissions = createAdmissionChecker({ ports, options, timeout, sql, authorize, owns, adapterFor, browserQualified, call });
  const speculative = createSpeculativeManager({ db, transaction, sql, now, timeout, speculativeTtl, isClosed, adapterFor, browserQualified, call, newRecord, insertLaunch, writeRecord, save, owned, inflight });
  const supervisor = createGameSupervisor({ ports, options, sql, now, timeout, thinkTime, lifetime, isClosed, adapterFor, browserQualified, call, diagnostic, read, writeRecord, save, owned, inflight, presence, signals, reads });
  const shared = createSharedGames({ ports, options, sql, isClosed, adapterFor, browserQualified, owns, now, table, sitting, occupied, ownDeck, launched, newRecord, insertLaunch, writeRecord, dropPrepared: user => void speculative.evictOwnerSpeculative(user), admissions, supervisor, signals });
  const matches = createMatches({ ports, options, sql, now, adapterFor, browserQualified, owns, requireNoOpenGame, launched, newRecord, insertLaunch, dropPrepared: user => void speculative.evictOwnerSpeculative(user), resume: (actor, id) => resume(actor, id), endGame: (actor, id) => endGame(actor, id), ownRefusal: admission => ownRefusal(admission), admissions, supervisor });
  options.servers?.onServerChange(server => { admissions.evictServer(server); speculative.evictServerSpeculative(server); supervisor.changed.set(server, now()); });

  async function admission(actor: Actor, format: Format, seats: readonly SeatChoice[], server?: string, signal?: AbortSignal): Promise<GameAdmission> {
    const decks = await sql(() => transaction(() => { owns(actor, server); return seatDecks(actor, format, seats); }));
    if ("state" in decks) { void speculative.evictOwnerSpeculative(actor.user_id); return decks; }
    if (signal?.aborted) return unavailable("native_unavailable");
    const result = await admissions.check(format, decks, server, true, false, signal);
    if (signal?.aborted) return result.admission;
    const final = await sql(() => {
      const latest = seatDecks(actor, format, seats);
      if ("state" in latest) return { admission: latest as GameAdmission, latest: null, open: true };
      const open = occupied(actor.user_id) || ports.lobbies.busy([actor.user_id]).length > 0;
      return { admission: result.admission, latest, open };
    });
    if (final.latest && !final.open && final.admission.state === "supported" && final.admission.launch_ready && result.decks) {
      speculative.startSpeculation(actor, format, seats, server, final.latest, final.admission.identity, result.decks);
    } else {
      void speculative.evictOwnerSpeculative(actor.user_id);
    }
    return final.admission;
  }

  /** Resolve only physical cards in the admitted board, never a token or an arbitrary URL. */
  function boardLooks(board: BoardStart, ids: Record<string, string>) {
    const looks: Record<string, string> = Object.create(null);
    const add = (handle: string, oracle: string) => {
      if (!Object.hasOwn(ids, handle)) return;
      const look = ports.cardLook(oracle, ids[handle]!);
      if (look) looks[handle] = look;
    };
    for (const player of board.seats) {
      for (const zone of ["command", "library", "hand", "graveyard", "exile"] as const)
        for (const card of player[zone]) add(card.handle, card.oracle_id);
    }
    for (const permanent of board.battlefield) {
      for (const { handle, kind } of [permanent, ...permanent.merged ?? []]) {
        if ("card" in kind) add(handle, kind.card.oracle_id);
        if ("copy" in kind && kind.copy.card) add(handle, kind.copy.card);
      }
    }
    return Object.keys(looks).length ? looks : undefined;
  }

  /** Starts a game from a board, `opponents` in every seat but 0 and `seats` the
   * playtest's seat for each. `deckId` is the deck
   * whose playtest the board came from. */
  async function launchBoard(actor: Actor, board: BoardStart, opponents: Opponents, seats: number[], deckId: number, requestId: string, server?: string, printings?: Record<string, string>): Promise<GameLaunchResult<BoardAdmission, StoredGame>> {
    if (closed) return { admission: unavailable("native_unavailable") };
    validLaunch(requestId, server);
    const inputHash = hash([{ board, opponents, seats, deck_id: deckId, printings }, server ?? null]);
    const previous = await sql(() => launched(actor, requestId, inputHash));
    // Resuming a board game never answers for a deck.
    if (previous) return resume(actor, previous.id) as Promise<GameLaunchResult<BoardAdmission, StoredGame>>;
    await sql(() => currentDeck(actor, deckId));
    void speculative.evictOwnerSpeculative(actor.user_id);
    const admission = await admissions.checkBoard(actor, board, server);
    if (admission.state !== "supported" || !admission.launch_ready) return { admission };
    const record = await sql(() => transaction(() => {
      owns(actor, server);
      const { format, deck } = currentDeck(actor, deckId), existing = launched(actor, requestId, inputHash);
      if (existing) return existing;
      const host = adapterFor({ server });
      if (!host || !browserQualified({ server }, host) || !sameIdentity(admission.identity, host.identity)) return null;
      requireNoOpenGame(actor);
      const fresh: StoredGame = { ...newRecord(format, deck, [], admission.identity, server), others: null, modes: ["person", ...opponents], board_seats: seats };
      if (printings) {
        const looks = boardLooks(board, printings);
        if (looks) fresh.board_looks = looks;
      }
      insertLaunch(actor, requestId, inputHash, fresh);
      db.prepare("INSERT INTO game_boards(game_id,board_json) VALUES(?,?)").run(fresh.id, JSON.stringify(board));
      return fresh;
    }));
    if (!record) return { admission: { ...admission, launch_ready: false } };
    // A check that finished meanwhile may have started another one.
    void speculative.evictOwnerSpeculative(actor.user_id);
    return { admission, ...await supervisor.runOpened(actor, record) };
  }

  async function launch(actor: Actor, format: Format, seats: readonly SeatChoice[], requestId: string, server?: string, title: unknown = "", inputHash = seatsInputHash(format, seats, server)): Promise<GameLaunchResult<GameAdmission, StoredGame>> {
    if (closed) return { admission: unavailable("native_unavailable") };
    validLaunch(requestId, server);
    const name = gameTitle(title);
    const previous = await sql(() => launched(actor, requestId, inputHash));
    if (previous) { void speculative.evictOwnerSpeculative(actor.user_id); return resume(actor, previous.id); }
    const decks = await sql(() => transaction(() => { owns(actor, server); return seatDecks(actor, format, seats); }));
    if ("state" in decks) { void speculative.evictOwnerSpeculative(actor.user_id); return { admission: decks }; }
    const { admission: admitted, decks: played } = await admissions.check(format, decks, server, true, true);
    const hostBeforeSql = adapterFor({ server });
    const expectedDeckKey = deckKeyOf(decks);
    const candidate = await speculative.prepareCandidate(actor.user_id, admitted, inputHash, expectedDeckKey, server, hostBeforeSql);
    // Recheck owner/revision even if native reported unavailable/unsupported.
    type CapturedLaunch =
      | Stale
      | { kind: "existing"; record: StoredGame }
      | { kind: "fresh"; record: StoredGame }
      | { kind: "claimed"; record: StoredGame; opening: GameOpening; adapter: NativeGameAdapter }
      | null;
    let captured: CapturedLaunch;
    try {
      captured = await sql(() => transaction((): CapturedLaunch => {
        owns(actor, server);
        const latest = seatDecks(actor, format, seats);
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
        const claimed = speculative.claimInSql(candidate, actor, requestId, inputHash, server, latest, admitted, host);
        // Name only a newly inserted game. Retrying a launch must never undo a rename.
        if (claimed) {
          if (name) db.prepare("UPDATE game_records SET title=? WHERE game_id=? AND user_id=?").run(name, claimed.record.id, actor.user_id);
          return claimed;
        }
        const [player, ...others] = playedDecks(latest, played);
        const record = newRecord(format.id, player, others, admitted.identity, server);
        insertLaunch(actor, requestId, inputHash, record, name);
        return { kind: "fresh", record };
      }));
    } catch (error) {
      if (candidate) void speculative.evictSpeculative(candidate);
      void speculative.evictOwnerSpeculative(actor.user_id);
      throw error;
    }
    if (captured && "current_revision" in captured) { void speculative.evictOwnerSpeculative(actor.user_id); return { admission: captured }; }
    if (!captured) { void speculative.evictOwnerSpeculative(actor.user_id); return { admission: admitted }; }
    if (captured.kind === "claimed") {
      speculative.settleClaim(captured.record, captured.adapter);
      const safeOpening = !closed ? captured.opening : undefined;
      return { admission: admitted, game: captured.record, ...(safeOpening ? { opening: safeOpening } : {}) };
    }
    void speculative.evictOwnerSpeculative(actor.user_id);
    return { admission: admitted, ...await supervisor.runOpened(actor, captured.record) };
  }

  /** Best of `length`: the match and, unless its player has to choose first, its first game. */
  async function startMatch(actor: Actor, format: Format, length: number, seats: readonly SeatChoice[], requestId: string, server?: string, title: unknown = ""): Promise<GameLaunchResult<GameAdmission, StoredGame>> {
    if (closed) return { admission: unavailable("native_unavailable") };
    validLaunch(requestId, server);
    return matches.start(actor, { format, length, requestId, inputHash: hash(["match", length, seatsInputHash(format, seats, server)]), server, title: gameTitle(title), fill: true, capture: () => seatDecks(actor, format, seats) });
  }
  async function matchGame(actor: Actor, id: string, request: MatchGameRequest): Promise<GameLaunchResult<GameAdmission, StoredGame>> {
    if (closed) return { admission: unavailable("native_unavailable") };
    validLaunch(request.request_id, undefined);
    return matches.next(actor, id, request);
  }

  /** The decks a game was started with, as seat choices; null once one has changed or gone. */
  function sameLineup(actor: Actor, game: StoredGame): SeatChoice[] | null {
    if (!game.others || game.practice || game.shared) return null;
    const seats = [game.deck, ...game.others].map((deck): SeatChoice => "precon" in deck ? { precon: deck.precon } : { deck_id: deck.deck_id, revision: deck.revision });
    try { return "state" in seatDecks(actor, formatOf(game.format), seats) ? null : seats; } catch { return null; }
  }
  /** A refusal names cards of the player's own deck only, unless their request chose the other decks. */
  const ownRefusal = (admission: GameAdmission): GameAdmission =>
    admission.state === "unsupported" && admission.seat !== 0 ? { state: "unsupported", format: admission.format, code: admission.code, seat: admission.seat,
      ...(admission.deck_issues?.includes("outside_with_sideboard") && { deck_issues: ["outside_with_sideboard"] }) } : admission;

  /** Plays a finished game's lineup again on the same server. The browser names
   * only the game; its decks come from the site's own record. */
  async function rematch(actor: Actor, sourceId: string, requestId: string): Promise<GameLaunchResult<GameAdmission, StoredGame>> {
    if (closed) return { admission: unavailable("native_unavailable") };
    validLaunch(requestId, undefined);
    const inputHash = hash(["again", sourceId]);
    const { match } = await sql(() => solo(actor, sourceId));
    if (match) return matches.again(actor, match.id, requestId, inputHash);
    // A repeated request finds its game before anything asks whether the decks changed since.
    const previous = await sql(() => launched(actor, requestId, inputHash));
    if (previous) { void speculative.evictOwnerSpeculative(actor.user_id); return resume(actor, previous.id); }
    const changed = () => new ServiceError("The original lineup changed. Set up a new game with your current decks.", 409);
    const { format, seats, server } = await sql(() => { const game = solo(actor, sourceId); return { format: formatOf(game.format), seats: sameLineup(actor, game), server: game.server }; });
    if (!seats) throw changed();
    const result = await launch(actor, format, seats, requestId, server, "", inputHash).catch(async error => {
      // A deck deleted meanwhile is named in the error, and may be an opponent's.
      throw await sql(() => sameLineup(actor, read(actor, sourceId))) ? error : changed();
    });
    if (result.admission.state === "stale_revision") throw changed();
    return { ...result, admission: ownRefusal(result.admission) };
  }

  /** Starts an isolated practice game from a verified recorded seat-0 decision
   * of a finished single-human match. Source history, result and seat stay intact. */
  async function branch(actor: Actor, sourceId: string, cursor: unknown, decisionToken: unknown, requestId: string): Promise<GameLaunchResult<GameAdmission, StoredGame>> {
    if (closed) return { admission: unavailable("native_unavailable") };
    validLaunch(requestId, undefined);
    if (typeof cursor !== "string" || !/^[1-9]\d{0,19}$/.test(cursor)) throw new ServiceError("Choose a recorded decision to play from.", 400);
    if (typeof decisionToken !== "string" || decisionToken.length === 0 || decisionToken.length > 128 || /[\u0000-\u001f\u007f]/.test(decisionToken)) {
      throw new ServiceError("Choose a recorded decision to play from.", 400);
    }
    const inputHash = hash(["branch", sourceId, cursor, decisionToken]);
    const previous = await sql(() => launched(actor, requestId, inputHash));
    if (previous) { void speculative.evictOwnerSpeculative(actor.user_id); return resume(actor, previous.id); }
    const source = await sql(() => transaction(() => {
      const current = solo(actor, sourceId);
      if (current.practice) throw new ServiceError("Practice games can't be branched again.", 409);
      if (current.state !== "completed") throw new ServiceError("Only finished games can be branched to practice.", 409);
      if (!reportable(current)) throw new ServiceError("Only single-player games against bots can be branched to practice.", 409);
      requireNoOpenGame(actor);
      return current;
    }));
    const native = adapterFor(source);
    if (source.server && !native) return { admission: unavailable("server_offline") };
    if (!source.server && !native) return { admission: unavailable("native_unconfigured") };
    if (source.server && options.servers?.status(source.server).status === "update_required") return { admission: unavailable("update_required") };
    if (closed || !native?.lifecycle_qualified || !native.branch || !browserQualified(source, native)) return { admission: unavailable("session_incomplete") };
    const mismatch = identityMismatch(source.identity, native.identity);
    if (mismatch) return { admission: unavailable(mismatch) };
    void speculative.evictOwnerSpeculative(actor.user_id);
    // A source that still answers reads holds its worker lock, which read-only copying needs.
    if (!source.consumers_stopped) await supervisor.release(source);
    const locator: ReplayDecisionLocator = { game_id: source.id, cursor, decision_token: decisionToken };
    const candidate: StoredGame = {
      ...newRecord(source.format, source.deck, [], source.identity, source.server),
      others: source.others, modes: source.modes,
      ...(source.board_looks && { board_looks: source.board_looks }),
      ...(source.starting_player !== undefined && { starting_player: source.starting_player }),
      ...(source.board_seats && { board_seats: source.board_seats }),
      practice: locator,
    };
    const cleanupCandidate = () => {
      void call(signal => native.stop({ id: candidate.id, identity: candidate.identity, ...(candidate.server ? { server: candidate.server } : {}) }, "owner_deleted", signal), timeout).catch(() => {});
    };
    let branched: { catalog_sha256: string; initial_boundary: number };
    try {
      branched = await call(signal => native.branch!(hostRef(source), hostRef(candidate), locator, signal), 30_000);
    } catch {
      cleanupCandidate();
      throw new ServiceError("Couldn't start practice from that decision.", 409);
    }
    candidate.catalog_sha256 = branched.catalog_sha256;
    let saved: { kind: "existing" | "fresh"; record: StoredGame } | null = null;
    try {
      saved = await sql(() => transaction(() => {
        const current = read(actor, source.id);
        if (current.practice || current.state !== "completed" || !reportable(current)) {
          throw new ServiceError("This game can't be branched to practice.", 409);
        }
        const existing = launched(actor, requestId, inputHash);
        if (existing) return { kind: "existing" as const, record: existing };
        const host = adapterFor(current);
        if (!host || host !== native || !browserQualified(current, host) || !sameIdentity(current.identity, host.identity)) return null;
        requireNoOpenGame(actor);
        insertLaunch(actor, requestId, inputHash, candidate);
        return { kind: "fresh" as const, record: candidate };
      }));
    } catch (error) {
      cleanupCandidate();
      throw error;
    }
    if (!saved) {
      cleanupCandidate();
      return { admission: unavailable("native_unavailable") };
    }
    if (saved.kind === "existing") {
      cleanupCandidate();
      return resume(actor, saved.record.id);
    }
    const admitted: GameAdmission = { state: "supported", identity: publicIdentity(native.identity), launch_ready: true };
    return { admission: admitted, ...await supervisor.runOpened(actor, saved.record) };
  }

  async function resume(actor: Actor, id: string): Promise<GameLaunchResult<GameAdmission, StoredGame>> {
    void speculative.evictOwnerSpeculative(actor.user_id);
    const initial = await sql(() => read(actor, id));
    const native = adapterFor(initial);
    // A removed server's game ends here even if its removal never finished.
    if (initial.server && !native && !closed) return { admission: unavailable("server_offline"), game: await supervisor.run(initial) };
    if (!initial.server && !native && !closed) return { admission: unavailable("native_unconfigured"), game: initial };
    if (initial.server && options.servers?.status(initial.server).status === "update_required")
      return { admission: unavailable("update_required"), game: initial };
    if (closed || !native?.lifecycle_qualified || !browserQualified(initial, native)) return { admission: unavailable("session_incomplete"), game: initial };
    // Reconcile the immutable game deck, never the mutable library deck.
    // A board game's host holds and checks its board; only the build can differ.
    const { admission: admitted }: { admission: GameAdmission } = initial.others
      ? await admissions.check(formatOf(initial.format), [initial.deck, ...initial.others], initial.server, false, true)
      : { admission: { state: "supported", identity: publicIdentity(native.identity), launch_ready: true } };
    const game = await sql(() => read(actor, id));
    if (admitted.state !== "supported") return { admission: ownRefusal(admitted), game };
    const mismatch = identityMismatch(game.identity, admitted.identity);
    if (mismatch) return { admission: unavailable(mismatch), game };
    return { admission: admitted, ...await supervisor.runOpened(actor, game, actor) };
  }

  const ownedOn = (actor: Actor, server: string) => sql(() => {
    owns(actor, server);
    return (db.prepare("SELECT record_json FROM game_launches WHERE user_id=? ORDER BY rowid DESC").all(actor.user_id) as { record_json: string }[])
      .map(row => JSON.parse(row.record_json) as StoredGame).filter(game => game.server === server);
  });

  /** Before the host stops a game: a result its server already has, and the
   * site has not read yet, stands. Callers hold the game's slot. */
  async function settle(actor: Actor, id: string): Promise<void> {
    const game = await sql(() => read(actor, id));
    if (game.state === "active") await supervisor.reconcile(game);
  }

  /** The owner pauses every game on one server. Like absence, the pause counts
   * toward neither lifetime nor think time; Resume restarts the same match. */
  async function pauseServer(actor: Actor, server: string): Promise<{ paused: number }> {
    let paused = 0;
    const gamesOnServer = await ownedOn(actor, server);
    speculative.evictServerSpeculative(server);
    for (const game of gamesOnServer.filter(game => !ended(game) && game.pause !== "owner_paused")) {
      // Queue behind this game's supervision, and hold its slot so a sweep
      // cannot reconcile a stale snapshot over the pause.
      const existing = inflight.get(game.id);
      const task = (async () => {
        await existing?.catch(() => {});
        await settle(actor, game.id);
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
          try { await supervisor.pause(native, record, "owner_paused"); } catch { /* retried */ }
        }
        return record;
      })().finally(() => { if (inflight.get(game.id) === task) inflight.delete(game.id); });
      inflight.set(game.id, task);
      await task;
    }
    return { paused };
  }

  /** The owner ends a starting, live or paused game: it is interrupted with no
   * result and its seats stop. An away server stops it when it reconnects. */
  async function endGame(actor: Actor, id: string): Promise<StoredGame> {
    void speculative.evictOwnerSpeculative(actor.user_id);
    return supervisor.exclusive(id, await sql(() => read(actor, id)), async () => {
      await settle(actor, id);
      const record = await sql(() => transaction(() => {
        const current = read(actor, id);
        if (ended(current)) throw new ServiceError("This game has already ended.", 409);
        interrupt(current, "owner_ended");
        writeRecord(current);
        return current;
      }));
      await supervisor.stopEnded(record, "owner_ended");
      return record;
    });
  }

  /** The owner removes an ended game, or a match that is over. Its host stops anything left and deletes
   * the game's stored data, at once or when it next connects; a reported game's
   * data stays until the account goes. */
  async function removeGame(actor: Actor, id: string): Promise<{ removed: true }> {
    if (await sql(() => forget(actor, id))) return { removed: true };
    void speculative.evictOwnerSpeculative(actor.user_id);
    const game = await sql(() => read(actor, id));
    // The match's unfinished games refuse below.
    const all = await sql(() => (game.match ? matchSummary(db, game.match.id).games : [game]).map(({ id }) => read(actor, id)));
    await Promise.all(all.map(supervisor.release));
    return supervisor.exclusive(id, game, async () => {
      await sql(() => transaction(() => {
        const { match } = read(actor, id);
        const all = match ? matchSummary(db, match.id) : null;
        if (all && !all.closed) throw new ServiceError("End this match before removing it.", 409);
        for (const game of all?.games ?? [{ id }]) remove(actor, game.id);
        // A match goes with all its games.
        if (match) db.prepare("DELETE FROM game_matches WHERE id=?").run(match.id);
      }));
      return { removed: true as const };
    });
  }
  /** Somebody else's game, or one that is gone: only one's own record goes. */
  function forget(actor: Actor, id: string): boolean {
    // Practice has no record, so ask the game itself whose it is.
    if (db.prepare("SELECT 1 FROM game_launches WHERE id=? AND user_id=?").get(id, actor.user_id)) return false;
    if (ownRecord(ports, actor, id).done_at === null) throw new ServiceError("End this game before removing it.", 409);
    db.prepare("DELETE FROM game_records WHERE game_id=? AND user_id=?").run(id, actor.user_id);
    return true;
  }
  function remove(actor: Actor, id: string): void {
    const current = read(actor, id);
    if (!ended(current)) throw new ServiceError("End this game before removing it.", 409);
    // Removal never orphans running seats: the delete job may wait for an
    // approved build, so only a stopped game (or one whose server is gone) goes.
    if (!current.consumers_stopped && !(current.server && !ports.servers.exists(current.server))) throw new ServiceError("This game is still stopping. Try again in a moment.", 409);
    // The delete trigger queues the host's own delete.
    db.prepare("DELETE FROM game_launches WHERE id=? AND user_id=?").run(id, actor.user_id);
    // The others keep theirs.
    db.prepare("DELETE FROM game_records WHERE game_id=? AND user_id=?").run(id, actor.user_id);
    db.prepare("DELETE FROM game_reports WHERE game_id=? AND sent_at IS NULL").run(id);
    if (reports(id)) db.prepare("DELETE FROM game_stop_jobs WHERE id=?").run(id);
    owned.delete(id);
    signals.forget(id);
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
      const game = solo(actor, id);
      if (!reportable(game)) throw new ServiceError("A practice game can't be reported.", 409);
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
      answer = await call(signal => native.lastAnswer(hostRef(game), signal)).catch(() => { throw away(); });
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
    speculative.evictServerSpeculative(server);
    const games = await sql(() => (db.prepare("SELECT record_json FROM game_launches").all() as { record_json: string }[])
      .map(row => JSON.parse(row.record_json) as StoredGame).filter(game => game.server === server && !ended(game)));
    await sql(() => db.prepare("UPDATE game_matches SET closed_reason='native_unavailable' WHERE server=? AND closed_reason IS NULL").run(server));
    await Promise.allSettled(games.map(async game => { await inflight.get(game.id)?.catch(() => {}); await supervisor.run(game); }));
  }

  /** The owner's servers with their status and games, ended ones until removed. */
  async function servers(actor: Actor): Promise<GameServersView> {
    const { records, games } = await sql(() => {
      authorize(actor);
      const view = gameViews(ports, actor, table);
      const games = (db.prepare("SELECT record_json FROM game_launches WHERE user_id=? ORDER BY rowid DESC").all(actor.user_id) as { record_json: string }[])
        .map(row => JSON.parse(row.record_json) as StoredGame).filter(game => game.server);
      return { records: ports.servers.list(actor), games: games.map(game => view(game)) };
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
    speculative.evictServerSpeculative(server);
    return { restarted: options.servers?.restart(server) ?? false };
  }

  return {
    // Called inside the relay's SQL reservation, before the first recovery
    // sweep. An absent game can still carry its old unacknowledged lease.
    updateBlocked(server: string, user: number) {
      const rows = db.prepare("SELECT record_json FROM game_launches WHERE user_id=?").all(user) as { record_json: string }[];
      return rows.some(row => {
        const game = JSON.parse(row.record_json) as StoredGame;
        return game.server === server && game.state !== "paused" && (!ended(game) || !game.consumers_stopped);
      });
    },
    ...gameHistory(ports, { reconcile: id => { const row = db.prepare("SELECT record_json FROM game_launches WHERE id=?").get(id) as { record_json: string } | undefined, game = row && JSON.parse(row.record_json) as StoredGame; return game?.state === "active" ? () => supervisor.run(game) : undefined; }, now, rematch: (actor, id) => { const game = read(actor, id); return game.match ? matchSummary(db, game.match.id).closed !== null : sameLineup(actor, game) !== null; } }),
    admission, launch, startMatch, matchGame, match: matches.get, openMatch: matches.open, endMatch: matches.end, rematch, branch, checkBoard: admissions.checkBoard, launchBoard, resume, precons: (format: Format, playable?: ReadonlySet<string>) => sql(() => precons(ports, format, playable)), servers, pauseServer, restartServer, serverRemoved, endGame, removeGame, report, startShared: shared.start, leaveGame: shared.leave, passFor: shared.pass, say: shared.say,
    async nativeProxy(actor: Actor, id: string, request: NativeGameProxyRequest, disconnected?: AbortSignal): Promise<NativeGameProxyResponse> {
      const readOnly = request.method === "GET", { game, grant, readable } = await reading(actor, id, readOnly);
      if (game.shared) presence.seen(id, grant.seat);
      const native = adapterFor(game);
      if (closed || !native?.lifecycle_qualified || !browserQualified(game, native) || !native.proxy || !readable || !sameIdentity(game.identity, native.identity)) throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      if (!["GET", "POST"].includes(request.method) || typeof request.path !== "string" || request.path.length > 2048 || typeof request.body !== "string" || Buffer.byteLength(request.body) > 65_536 || typeof request.authorization !== "string" || request.authorization.length > 4096 || !nativeRequestAllowed(id, request.method, request.path)) throw new ServiceError("This game request was not valid. Reload the page and try again.", 400);
      if (readOnly) reads.asked(id, grant.seat, request.path);
      let response: NativeGameProxyResponse;
      // A removed person's open poll ends at the next sweep, not at its own.
      const poll = game.shared && heldPoll(request.path) ? presence.open(id, grant.seat) : undefined;
      try {
        // The bridge independently validates exact routes and human authority.
        // Keep the original body bytes and never hold SQLite during native I/O.
        const captured = { method: request.method, path: request.path, body: request.body, authorization: request.authorization };
        response = await call(signal => native.proxy!({ ...seatCall(game, grant.seat), request: captured }, disconnected ? AbortSignal.any([signal, disconnected]) : signal), 25_000, undefined, poll?.cut);
        if (!Number.isInteger(response.status) || response.status < 200 || response.status > 599 || typeof response.body !== "string" || Buffer.byteLength(response.body) > 8 * 1024 * 1024) throw Error("Invalid native reply");
      } catch {
        // Whoever was removed meanwhile learns nothing else.
        await sql(() => sitting(actor, id));
        throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      } finally { poll?.close(); }
      if (response.status === 200) {
        const route = request.path.split("?")[0];
        if (route.endsWith("/resume") || route.endsWith("/events")) reads.answered(id, grant.seat, response.body);
        if (route.endsWith("/resume") || route.endsWith("/events")) await recordDepartures(actor, game, readDepartures(response.body, route.endsWith("/events")));
        else if (concedes(request, response)) await recordDepartures(actor, game, [{ seat: grant.seat }]);
      }
      const { game: current, readable: still } = await reading(actor, id, readOnly);
      if (closed || !still || adapterFor(current) !== native || !sameIdentity(current.identity, game.identity) || !sameIdentity(current.identity, native.identity)) throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      return { status: response.status, body: response.body };
    },
    async humanSeat(actor: Actor, id: string): Promise<HostedHumanSeat> {
      const before = await sql(() => sitting(actor, id));
      let back_from: HostedHumanSeat["back_from"];
      if (before.game.shared) {
        presence.seen(id, before.grant.seat);
        try { back_from = await shared.back(actor, id); }
        catch { await sql(() => sitting(actor, id)); throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503); }
      }
      // Whoever comes back to a finished game that still answers sees its end from their seat.
      const { game, grant, readable } = await reading(actor, id), seat = seatCall(game, grant.seat);
      const native = adapterFor(game);
      if (closed || !native?.lifecycle_qualified || !browserQualified(game, native) || !readable || !sameIdentity(game.identity, native.identity)) throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      let delivered: HumanSeatResult;
      try {
        delivered = await call(signal => native.humanOpening ? native.humanOpening(seat, signal) : collectOpening(native, seat, signal));
        const bytes = delivered.bootstrap_file;
        if (typeof bytes !== "string" || Buffer.byteLength(bytes) > 4096 || bytes.length === 0 || native.validateHumanBootstrap(bytes, seat) !== true) throw new Error("Invalid seat delivery");
      } catch { await sql(() => sitting(actor, id)); throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503); }
      if (validOpeningReads(delivered.opening)) {
        reads.answered(id, grant.seat, delivered.opening.resume);
        await recordDepartures(actor, game, readDepartures(delivered.opening.resume));
      }
      // Native adapter must validate generated SeatBootstrap and exact human
      // binding. Recheck ownership after I/O before releasing any capability.
      const { game: current, readable: still } = await reading(actor, id);
      if (!still || adapterFor(current) !== native) throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      const deck = current.others ? [current.deck, ...current.others][grant.seat]! : current.deck;
      return { ...(back_from && { back_from }), ...("deck_id" in deck ? { deck_id: deck.deck_id } : {}), bootstrap_file: delivered.bootstrap_file, ...(validOpeningReads(delivered.opening) ? { opening: delivered.opening } : {}) };
    },
    /** The owner's board game as a board, or why not now: stopped by a rules
     * error or at a limit, the last one before it. Changes nothing. */
    async board(actor: Actor, id: string): Promise<GameBoard> {
      const game = await sql(() => solo(actor, id));
      if (game.others) throw new ServiceError("This game did not start from a playtest.", 409);
      if (ended(game)) return { state: "not_now", reason: "game_over" };
      // A server on another build may not know this request.
      if (game.server && options.servers?.status(game.server).status === "update_required") throw new ServiceError("Your server is on an older version, which can't do this. Games started after it updates can.", 503);
      const native = adapterFor(game), away = () => new ServiceError("The game isn't answering right now. Try again in a minute.", 503);
      const fault = game.state === "paused" && game.pause === "rule_fault";
      if (closed || game.state !== "active" && !fault || !native?.lifecycle_qualified) throw away();
      if (!sameIdentity(game.identity, native.identity)) throw fault ? new ServiceError("The game server has updated since this game stopped, so its board can't be kept.", 409) : away();
      const { before, started, answer } = await call(signal => native.board(hostRef(game), fault, signal)).catch(() => { throw away(); });
      await sql(() => solo(actor, id));
      return answer.state === "ready" ? { state: "ready", before, started, export: answer.export, seats: game.board_seats! } : { state: "not_now", reason: answer.reason };
    },
    /** Turns records into what this account's browser may know of them. */
    views: (actor: Actor, games: readonly StoredGame[]) => sql(() => { const view = gameViews(ports, actor, table); return games.map(game => view(game)); }),
    savedView: (actor: Actor, id: string) => savedGameView(ports, actor, id, table),
    get: (actor: Actor, id: string) => sql(() => seated(actor, id).game),
    list: (actor: Actor) => sql(() => {
      authorize(actor);
      const rows = db.prepare(`SELECT record_json FROM game_launches WHERE user_id=? OR id IN (SELECT game_id FROM game_grants WHERE user_id=?) ORDER BY rowid DESC LIMIT 100`).all(actor.user_id, actor.user_id) as SavedRow[];
      return rows.map((row): StoredGame => JSON.parse(row.record_json));
    }),
    tick: () => ticking ??= supervisor.tick().finally(() => { ticking = undefined; }),
    start() { if (!timer && !closed) { timer = setInterval(() => { void this.tick().catch(() => {}); }, interval); timer.unref(); void this.tick().catch(() => {}); } },
    async close() {
      closed = true; clearInterval(timer); admissions.clear();
      const evicting = speculative.evictAll();
      await ticking; await Promise.allSettled([...inflight.values(), ...evicting]);
      await Promise.allSettled([...owned.values()].map(record => {
        const native = adapterFor(record);
        return native && call(signal => native.stop(record, "shutdown", signal), timeout, { game_id: record.id, stage: "stop", phase: "shutdown" });
      }));
      await supervisor.drainStopJobs();
    },
  };
}
