import { ServiceError, type ApplicationRequest, type LobbyRequests } from "@mtg-ecosystem/deck-builder/application";
import { DEFAULT_FORMAT, findFormat, FORMAT_IDS, playersFit, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { createGameCoordinator } from "./games.ts";
import { type GameLaunchResult, type Opponents, type SeatChoice, type SharedStart, type Sideboard, type StoredGame } from "../shared/contracts.ts";
import type { BoardStart } from "@multiverse/game-server-sdk";
import { gunzipSync, gzipSync } from "node:zlib";
import type { ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import { playableDecks, type PlayableList } from "./playable.ts";
import { preconPictures } from "./bot-decks.ts";
/** Gzip (RFC 9110 §8.4.1.3) when the client accepts it: a page of views shrinks many-fold. */
function gzipped(accept: string | undefined, body: string): Buffer | null {
  return body.length >= 1024 && acceptsGzip(accept) ? gzipSync(body, { level: 3 }) : null;
}
function acceptsGzip(accept: string | undefined): boolean {
  return String(accept ?? "").split(",").some(part => {
    const [coding, ...params] = part.trim().toLowerCase().split(";");
    return coding === "gzip" && !params.some(p => /^\s*q=0(\.0*)?\s*$/.test(p));
  });
}
function num(value: unknown, name = "number", min = 0): number {
  if ((typeof value !== "number" && typeof value !== "string") || String(value).trim() === "") throw new ServiceError(`${name} must be an integer`);
  const n = Number(value);
  if (!Number.isSafeInteger(n) || n < min) throw new ServiceError(`${name} must be an integer >= ${min}`);
  return n;
}
/** Optional self-hosted server; omitted or null means the site's own host. */
function server(value: unknown): string | undefined {
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "string" || !/^[a-f0-9]{32}$/.test(value)) throw new ServiceError("That server is no longer connected to your account.", 404);
  return value;
}
function boardPrintings(value: unknown): Record<string, string> | undefined {
  if (value === undefined) return;
  if (!value || typeof value !== "object" || Array.isArray(value)
      || Object.values(value).some(id => typeof id !== "string" || !/^[a-f0-9-]{36}$/.test(id)))
    throw new ServiceError("Invalid board printings.");
  return value as Record<string, string>;
}

/** The board itself is checked by the game server, which owns its shape. */
function board(value: unknown): BoardStart {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new ServiceError("That is not a board.");
  return value as BoardStart;
}
/** One mode for each seat but 0. */
function opponents(value: unknown): Opponents {
  if (!Array.isArray(value) || !playersFit(DEFAULT_FORMAT, value.length + 1) || !value.every(mode => mode === "bot" || mode === "passive")) throw new ServiceError("Choose how each opponent plays.");
  return value as Opponents;
}
/** The playtest's seat for each of a board's players, yours first. */
function boardSeats(value: unknown, players: number): number[] {
  if (!Array.isArray(value) || value.length !== players || value[0] !== 0
      || !value.every((seat, at) => Number.isSafeInteger(seat) && seat < 100 && (at === 0 || seat > value[at - 1]))) throw new ServiceError("Those are not the board's seats.");
  return value as number[];
}
function format(value: unknown): Format {
  const found = findFormat(value);
  if (!found) throw new ServiceError(`Choose a format: ${FORMAT_IDS.join(", ")}.`);
  return found;
}
/** Cards of a deck or a sideboard, each one once. */
function pile(value: unknown, name: string): Sideboard | undefined {
  if (value === undefined) return undefined;
  if (!Array.isArray(value) || value.length > 1000) throw new ServiceError(`${name} must be a list of cards.`);
  const cards = value.map(card => ({ oracle_id: String(card?.oracle_id), quantity: num(card?.quantity, "quantity", 1) }));
  if (new Set(cards.map(card => card.oracle_id)).size !== cards.length) throw new ServiceError(`${name} names a card twice.`);
  return cards.sort((a, b) => a.oracle_id < b.oracle_id ? -1 : 1);
}
/** Seat 0 is the human's deck; every other seat is an explicit bot seat. */
function seats(value: unknown, game: Format): SeatChoice[] {
  if (!Array.isArray(value) || !playersFit(game, value.length)) throw new ServiceError(`Choose a deck for each player of a ${game.name} game.`);
  return value.map((seat, index) => {
    const controller = index === 0 ? "human" as const : "bot" as const;
    if (!seat || typeof seat !== "object") throw new ServiceError(`Choose a deck for each player of a ${game.name} game.`);
    if ("precon" in seat) return { precon: num(seat.precon, "precon", 1), controller };
    return { deck_id: num(seat.deck_id, "deck_id", 1), revision: num(seat.expected_revision, "expected_revision"), controller };
  });
}
/** Only the lobby's host may ask. They name it and what they saw of it; its people and decks come from the site. */
function sharedStart(isHost: (lobby: string) => boolean, body: Record<string, unknown>): LobbyRequests["start"] {
  const { lobby_id, request_id } = body;
  if (typeof lobby_id !== "string" || !/^[a-f0-9]{32}$/.test(lobby_id) || !isHost(lobby_id)) throw new ServiceError("This table is no longer available.", 404);
  if (typeof request_id !== "string" || !/^[A-Za-z0-9_-]{16,128}$/.test(request_id)) throw new ServiceError("Use a stable launch request ID (16–128 letters, numbers, _ or -)");
  return { lobby_id, revision: num(body.revision, "revision"), request_id };
}
/** The offered release's playable list, and the ports its deck marks read. */
export interface PlayableRoutes { list: () => Promise<PlayableList | null>; ports: ApplicationPorts }
export async function handleGameRequest(games: ReturnType<typeof createGameCoordinator>, playable: PlayableRoutes, { req, res, url, actor, json, readJson, readRequestBody }: ApplicationRequest): Promise<void> {
  const view = async (game: StoredGame) => (await games.views(actor, [game]))[0]!;
  const launched = async <A,>({ admission, game, opening, match }: GameLaunchResult<A, StoredGame>): Promise<GameLaunchResult<A>> =>
    ({ admission, ...(game && { game: await view(game) }), ...(opening && { opening }), ...(match && { match }) });
  const nativePath = url.pathname.match(/^\/api\/games\/([a-f0-9]{32})\/native\/(client-config\.json|v1\/.*)$/);
  if (nativePath) {
    if (req.method !== "GET" && req.method !== "POST") return json(405, { error: "Native operation unavailable" });
    // Preserve exact validated UTF-8 bytes. Never JSON.parse/re-serialize a
    // journal body or hold the shared database gate over upstream I/O.
    if (req.method === "GET" && (req.headers["transfer-encoding"] || req.headers["content-length"] && req.headers["content-length"] !== "0")) return json(400, { error: "Unexpected native body" });
    if (req.method === "POST" && req.headers["content-type"] && req.headers["content-type"].split(";")[0].trim().toLowerCase() !== "application/json") return json(415, { error: "Content-Type must be application/json" });
    const raw = await readRequestBody(req);
    if (raw.length > 65_536) return json(413, { error: "Native body exceeds limit" });
    let body: string;
    try { body = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(raw); }
    catch { return json(400, { error: "Invalid native body encoding" }); }
    if (req.method === "GET" && body) return json(400, { error: "Unexpected native body" });
    const authorization = req.headers.authorization;
    const publicGet = req.method === "GET" && nativePath[2] === "client-config.json";
    if (!publicGet && (typeof authorization !== "string" || !/^Bearer [a-f0-9]{64}$/.test(authorization))) return json(401, { error: "Human seat authorization is required" });
    // Reject URL normalization/encoded aliases before passing the reviewed
    // path. The bootstrap cannot choose this app-owned endpoint.
    const path = `/${nativePath[2]}${url.search}`;
    const originalPath = (req.url ?? "").split("?")[0];
    if (!originalPath.startsWith("/") || originalPath.startsWith("//") || originalPath.includes("%") || originalPath.includes("\\") || /(^|\/)\.{1,2}(\/|$)/.test(originalPath)) return json(400, { error: "Invalid native path" });
    // A browser that leaves (reload, navigation) cancels its relayed request,
    // so a held long poll frees the seat's poll at once.
    const gone = new AbortController();
    res.once("close", () => { if (!res.writableFinished) gone.abort(); });
    const reply = await games.nativeProxy(actor, nativePath[1], { method: req.method, path, body, authorization: authorization ?? "" }, gone.signal);
    const packed = gzipped(req.headers["accept-encoding"], reply.body);
    res.writeHead(reply.status, { "Content-Type": "application/json", "Cache-Control": "no-store", Vary: "Accept-Encoding", ...(packed ? { "Content-Encoding": "gzip", "Content-Length": packed.length } : {}) });
    res.end(packed ?? reply.body); return;
  }
  const replayPath = url.pathname.match(/^\/api\/games\/([a-f0-9]{32})\/replay$/);
  if (replayPath) {
    if (req.method === "GET") {
      const replay = await games.getReplay(actor, replayPath[1]);
      const gzip = acceptsGzip(req.headers["accept-encoding"]);
      const body = gzip ? replay.gzipped : Buffer.from(replay.json, "utf8");
      res.writeHead(200, { "Content-Type": "application/json", "Cache-Control": "no-store", Vary: "Accept-Encoding", "Content-Length": body.length, ...(gzip ? { "Content-Encoding": "gzip" } : {}) });
      res.end(body); return;
    }
    if (req.method === "POST") {
      const encoding = String(req.headers["content-encoding"] ?? "").trim().toLowerCase();
      const contentType = String(req.headers["content-type"] ?? "").split(";")[0].trim().toLowerCase();
      const compressed = encoding === "gzip";
      if (encoding && encoding !== "gzip" && encoding !== "identity") return json(415, { error: "Unsupported replay encoding" });
      if (contentType !== "application/json") return json(415, { error: "Content-Type must be application/json" });
      const raw = await readRequestBody(req);
      return json(200, await games.saveReplay(actor, replayPath[1], raw, compressed));
    }
    return json(405, { error: "Replay operation unavailable" });
  }
  const body = req.method === "POST" ? await readJson(req) : {};
  const match = url.pathname.match(/^\/api\/games\/([a-f0-9]{32})(\/(resume|seat|end|leave|pass|say|report|recap|title|rounds|branch|board|board\/ready))?$/);
  if (req.method === "GET" && url.pathname === "/api/games/history") return json(200, { games: await games.history(actor) });
  const played = url.pathname.match(/^\/api\/games\/matches\/([a-f0-9]{32})(?:\/(games|end))?$/);
  if (req.method === "GET" && url.pathname === "/api/games/matches/open") return json(200, { match: await games.openMatch(actor) });
  if (played && req.method === "GET" && !played[2]) return json(200, { match: await games.match(actor, played[1]) });
  if (played && req.method === "POST" && played[2] === "end") return json(200, { match: await games.endMatch(actor, played[1]) });
  if (played && req.method === "POST" && played[2] === "games") {
    const { request_id, after, first } = body, deck = pile(body.deck, "deck"), sideboard = pile(body.sideboard, "sideboard");
    if (after !== null && typeof after !== "string" || first !== undefined && typeof first !== "boolean") throw new ServiceError("Name the game this one follows, and first as true or false.");
    return json(200, await launched(await games.matchGame(actor, played[1], { request_id, after, ...(deck && { deck }), ...(sideboard && { sideboard }), ...(first !== undefined && { first }) })));
  }
  if (match && req.method === "GET" && match[3] === "recap") return json(200, await games.recap(actor, match[1]));
  if (match && req.method === "POST" && match[3] === "title") return json(200, await games.renameGame(actor, match[1], body.title));
  if (match && req.method === "POST" && match[3] === "rounds") return json(200, await games.recordRounds(actor, match[1], body.rounds));
  if (match && req.method === "POST" && match[3] === "branch") return json(200, await launched(await games.branch(actor, match[1], body.cursor, body.decision_token, body.request_id)));
  const checksBoard = url.pathname === "/api/games/board/check";
  if (req.method === "POST" && (checksBoard || url.pathname === "/api/games/admission")) {
    const gone = new AbortController();
    res.once("close", () => { if (!res.writableFinished) gone.abort(); });
    const game = checksBoard ? DEFAULT_FORMAT : format(body.format);
    const admission = checksBoard
      ? await games.checkBoard(actor, board(body.board), server(body.server_id), gone.signal)
      : await games.admission(actor, game, seats(body.seats, game), server(body.server_id), gone.signal);
    if (!gone.signal.aborted) json(200, { admission });
    return;
  }
  if (req.method === "POST" && url.pathname === "/api/games" && body.board !== undefined) {
    const modes = opponents(body.opponents);
    return json(200, await launched(await games.launchBoard(actor, board(body.board), modes, boardSeats(body.board_seats, modes.length + 1), num(body.deck_id, "deck_id", 1), body.request_id, server(body.server_id), boardPrintings(body.printings))));
  }
  if (req.method === "POST" && url.pathname === "/api/games/shared") {
    playable.ports.authorizeHuman(actor);
    const started = await games.startShared(actor, await playable.ports.sql(() => sharedStart(lobby => playable.ports.lobbies.caller(actor, lobby) === "host", body)));
    return json(200, ("problem" in started ? started : { game: await view(started.game), ...(started.opening && { opening: started.opening }) }) satisfies SharedStart);
  }
  if (match && req.method === "POST" && match[3] === "leave") return json(200, { game: await games.leaveGame(actor, match[1]) });
  if (match && req.method === "POST" && match[3] === "pass") {
    // Whose game it is comes before what is wrong with the request.
    await games.get(actor, match[1]);
    return json(200, await games.passFor(actor, match[1], { seat: num(body.seat, "seat"), changes: num(body.changes, "changes") }));
  }
  if (match && req.method === "POST" && match[3] === "say") return json(200, await games.say(actor, match[1], body.say));
  if (req.method === "POST" && url.pathname === "/api/games" && body.again !== undefined) {
    if (typeof body.again !== "string" || !/^[a-f0-9]{32}$/.test(body.again)) throw new ServiceError("This game is no longer available.", 404);
    return json(200, await launched(await games.rematch(actor, body.again, body.request_id)));
  }
  if (req.method === "POST" && url.pathname === "/api/games") {
    const game = format(body.format), length = body.length === undefined ? 1 : num(body.length, "length", 1);
    if (length > 1) return json(200, await launched(await games.startMatch(actor, game, length, seats(body.seats, game), body.request_id, server(body.server_id), body.title)));
    return json(200, await launched(await games.launch(actor, game, seats(body.seats, game), body.request_id, server(body.server_id), body.title)));
  }
  if (req.method === "GET" && url.pathname === "/api/games/precons") return json(200, { precons: await games.precons(format(url.searchParams.get("format")), (await playable.list())?.ids) });
  const pictured = /^\/api\/games\/precons\/(\d{1,9})\/pictures$/.exec(url.pathname);
  if (req.method === "GET" && pictured) return json(200, { cards: await playable.ports.sql(() => preconPictures(playable.ports, Number(pictured[1]))) });
  // The deck builder's "playable now" marks: the list (revalidated by its
  // SHA-256 ETag, so a new release shows at once) and the owner's decks it admits or holds back.
  if (req.method === "GET" && (url.pathname === "/api/games/playable" || url.pathname === "/api/games/playable/decks")) {
    playable.ports.authorizeHuman(actor);
    const list = await playable.list();
    if (!list) return json(503, { error: "The playable card list is not available yet." });
    if (url.pathname.endsWith("/decks")) return json(200, { sha256: list.sha256, ...await playableDecks(playable.ports, actor, list) });
    const etag = `"${list.sha256}"`;
    const cache = { ETag: etag, "Cache-Control": "private, no-cache", Vary: "Accept-Encoding" };
    if (req.headers["if-none-match"] === etag) { res.writeHead(304, cache); res.end(); return; }
    const zipped = /\bgzip\b/.test(String(req.headers["accept-encoding"] ?? ""));
    const body = zipped ? list.body : gunzipSync(list.body);
    res.writeHead(200, { ...cache, "Content-Type": "application/json", "Content-Length": body.length, ...(zipped ? { "Content-Encoding": "gzip" } : {}) });
    res.end(body); return;
  }
  if (req.method === "GET" && url.pathname === "/api/games") return json(200, { games: await games.views(actor, await games.list(actor)) });
  // The owner's self-hosted servers: status and games; pause and restart.
  if (req.method === "GET" && url.pathname === "/api/games/servers") return json(200, await games.servers(actor));
  const serverAction = url.pathname.match(/^\/api\/games\/servers\/([a-f0-9]{32})\/(pause|restart)$/);
  if (serverAction && req.method === "POST") return json(200, serverAction[2] === "pause" ? await games.pauseServer(actor, serverAction[1]) : await games.restartServer(actor, serverAction[1]));
  if (match && req.method === "GET" && !match[2]) return json(200, { game: await view(await games.get(actor, match[1])) });
  if (match && req.method === "POST" && match[3] === "resume") return json(200, await launched(await games.resume(actor, match[1])));
  if (match && req.method === "POST" && match[3] === "seat") return json(200, await games.humanSeat(actor, match[1]));
  // The owner ends a game (no result), then removes it once ended.
  if (match && req.method === "POST" && match[3] === "end") return json(200, { game: await view(await games.endGame(actor, match[1])) });
  if (match && req.method === "POST" && match[3] === "report") return json(200, await games.report(actor, match[1], body.request_id, body.note));
  // The board shows every hand, so asking only whether it can be had leaves it out.
  if (match && req.method === "GET" && match[3]?.startsWith("board")) {
    const answer = await games.board(actor, match[1]);
    return json(200, match[3] === "board" ? { board: answer } : { not_now: answer.state === "not_now" ? answer.reason : null });
  }
  if (match && req.method === "DELETE" && !match[2]) return json(200, await games.removeGame(actor, match[1]));
  return json(404, { error: "Game operation not found" });
}
