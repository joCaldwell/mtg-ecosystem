import { ServiceError, type ApplicationRequest } from "@mtg-ecosystem/deck-builder/application";
import type { createGameCoordinator } from "./games.ts";
import { once } from "node:events";
import { constants, createGzip, gzipSync } from "node:zlib";
import type { ServerResponse } from "node:http";
import type { NativeGameStream } from "../shared/contracts.ts";
/** Whether the client accepts gzip (RFC 9110 §12.5.3): a page of views shrinks many-fold. */
function acceptsGzip(accept: string | undefined): boolean {
  return String(accept ?? "").split(",").some(part => {
    const [coding, ...params] = part.trim().toLowerCase().split(";");
    return coding === "gzip" && !params.some(p => /^\s*q=0(\.0*)?\s*$/.test(p));
  });
}
function gzipped(accept: string | undefined, body: string): Buffer | null {
  return body.length >= 1024 && acceptsGzip(accept) ? gzipSync(body, { level: 3 }) : null;
}
/** A seat stream as server-sent events (https://html.spec.whatwg.org/multipage/server-sent-events.html),
 * one page per event; gzip flushes each event whole. A comment every 15 s
 * keeps idle proxies open and lets the reader tell a quiet stream from a dropped one. */
async function serveEvents(res: ServerResponse, accept: string | undefined, pages: AsyncIterable<string>): Promise<void> {
  const gzip = acceptsGzip(accept) ? createGzip({ level: 3 }) : null;
  res.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-store", "X-Accel-Buffering": "no", Vary: "Accept-Encoding", ...(gzip ? { "Content-Encoding": "gzip" } : {}) });
  gzip?.pipe(res);
  const out = gzip ?? res;
  const write = async (text: string) => {
    const room = out.write(text);
    gzip?.flush(constants.Z_SYNC_FLUSH);
    if (room || res.destroyed) return;
    const waited = new AbortController();
    await Promise.race([once(out, "drain", waited), once(res, "close", waited)]).finally(() => waited.abort());
  };
  const keepalive = setInterval(() => void write(":\n\n").catch(() => {}), 15_000);
  try { for await (const page of pages) { if (res.destroyed) break; await write(`data: ${page}\n\n`); } }
  catch { /* the stream dropped; the reader resumes from its cursor */ }
  finally { clearInterval(keepalive); out.end(); }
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
export async function handleGameRequest(games: ReturnType<typeof createGameCoordinator>, { req, res, url, actor, json, readJson, readRequestBody }: ApplicationRequest): Promise<void> {
  const nativePath = url.pathname.match(/^\/api\/games\/([a-f0-9]{32})\/native\/(client-config\.json|presentation\/[a-f0-9]{64}\.json|v1\/.*)$/);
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
    const publicGet = req.method === "GET" && (nativePath[2] === "client-config.json" || /^presentation\/[a-f0-9]{64}\.json$/.test(nativePath[2]));
    if (!publicGet && (typeof authorization !== "string" || !/^Bearer [a-f0-9]{64}$/.test(authorization))) return json(401, { error: "Human seat authorization is required" });
    // Reject URL normalization/encoded aliases before passing the reviewed
    // path. The bootstrap cannot choose this app-owned endpoint.
    const path = `/${nativePath[2]}${url.search}`;
    const originalPath = (req.url ?? "").split("?")[0];
    if (!originalPath.startsWith("/") || originalPath.startsWith("//") || originalPath.includes("%") || originalPath.includes("\\") || /(^|\/)\.{1,2}(\/|$)/.test(originalPath)) return json(400, { error: "Invalid native path" });
    // A browser that leaves (reload, navigation) cancels its relayed request
    // and ends its seat stream at once.
    const gone = new AbortController();
    res.once("close", () => { if (!res.writableFinished) gone.abort(); });
    if (req.method === "GET" && nativePath[2] === `v1/matches/${nativePath[1]}/events`) {
      const after = url.searchParams.get("after") ?? "";
      if ([...url.searchParams.keys()].join() !== "after" || !/^(?:0|[1-9][0-9]{0,19})$/.test(after)) return json(400, { error: "Invalid cursor" });
      const opened: NativeGameStream = await games.nativeStream(actor, nativePath[1], { after, authorization: authorization! }, gone.signal);
      if (opened.pages) return serveEvents(res, req.headers["accept-encoding"], opened.pages);
      res.writeHead(opened.status, { "Content-Type": "application/json", "Cache-Control": "no-store" });
      res.end(opened.body); return;
    }
    const reply = await games.nativeProxy(actor, nativePath[1], { method: req.method, path, body, authorization: authorization ?? "" }, gone.signal);
    const packed = gzipped(req.headers["accept-encoding"], reply.body);
    res.writeHead(reply.status, { "Content-Type": "application/json", "Cache-Control": "no-store", Vary: "Accept-Encoding", ...(packed ? { "Content-Encoding": "gzip", "Content-Length": packed.length } : {}) });
    res.end(packed ?? reply.body); return;
  }
  const body = req.method === "POST" ? await readJson(req) : {};
  const match = url.pathname.match(/^\/api\/games\/([a-f0-9]{32})(\/(resume|seat|end))?$/);
  if (req.method === "POST" && url.pathname === "/api/games/admission") return json(200, { admission: await games.admission(actor, num(body.deck_id, "deck_id", 1), num(body.expected_revision, "expected_revision"), server(body.server_id)) });
  if (req.method === "POST" && url.pathname === "/api/games") return json(200, await games.launch(actor, num(body.deck_id, "deck_id", 1), num(body.expected_revision, "expected_revision"), body.request_id, server(body.server_id)));
  if (req.method === "GET" && url.pathname === "/api/games") return json(200, { games: await games.list(actor) });
  // The owner's self-hosted servers: status and games; pause and restart.
  if (req.method === "GET" && url.pathname === "/api/games/servers") return json(200, await games.servers(actor));
  const serverAction = url.pathname.match(/^\/api\/games\/servers\/([a-f0-9]{32})\/(pause|restart)$/);
  if (serverAction && req.method === "POST") return json(200, serverAction[2] === "pause" ? await games.pauseServer(actor, serverAction[1]) : await games.restartServer(actor, serverAction[1]));
  if (match && req.method === "GET" && !match[2]) return json(200, { game: await games.get(actor, match[1]) });
  if (match && req.method === "POST" && match[3] === "resume") return json(200, await games.resume(actor, match[1]));
  if (match && req.method === "POST" && match[3] === "seat") return json(200, await games.humanSeat(actor, match[1]));
  // The owner ends a game (no result), then removes it once ended.
  if (match && req.method === "POST" && match[3] === "end") return json(200, { game: await games.endGame(actor, match[1]) });
  if (match && req.method === "DELETE" && !match[2]) return json(200, await games.removeGame(actor, match[1]));
  return json(404, { error: "Game operation not found" });
}
