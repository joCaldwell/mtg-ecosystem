// Site side of the self-hosted server relay (docs/self-hosted-server.md).
// Each connected server becomes a remote NativeGameAdapter whose operations
// travel over that server's own outbound WebSocket. The browser never talks
// to the server, and the site runs no game logic.
import { gunzipSync } from "node:zlib";
import type { ApplicationPorts, ApplicationUpgrade } from "@mtg-ecosystem/deck-builder/application";
import type { GameIdentity, GameOpening, GameServerAdapters, HumanSeatResult, NativeBoard, NativeGameAdapter, NativeGameStatus } from "../shared/contracts.ts";
import { heldPoll } from "./native-routes.ts";
import { acceptWebSocket, refuseUpgrade, type WebSocketPeer } from "./websocket.ts";
import { CLOSE, MissingMatch, parseHello, RELAY_LIMITS, seatChanged, validOpeningReads, validRemoteSeat, type Hello, type RelayOperation, type ServerRelease, type SiteMessage } from "./relay-protocol.ts";

interface Connection {
  server: string;
  user: number;
  peer: WebSocketPeer;
  hello?: Hello;
  greeted?: boolean;
  adapter?: NativeGameAdapter;
  pending: Map<number, { op: RelayOperation; speculative?: boolean; held: boolean; resolve(value: unknown): void; reject(error: Error): void }>;
  next: number;
  heard: number;
  tokens: number;
  refilled: number;
  /** Data frames of the message being received, charged once it is read. */
  fragments: number;
  /** Cancelled requests whose replies are still owed; each holds its slot. The value: a held poll's. */
  cancelled: Map<number, boolean>;
}
export interface ServerRelayOptions {
  /** Whether this site launches games on a server's exact build. */
  build_qualified(identity: GameIdentity, payload_sha256: string | null): boolean;
  /** The published download a server needs when this site launches no game
   * on its identity; null until one is published. */
  release?: ServerRelease | null;
  /** Read this host's persisted live games under the site SQL reservation. */
  updateBlocked(server: string, user: number): boolean;
  /** A server finished its hello; its games can resume. */
  online?(server: string): void;
  now?: () => number;
  limits?: Partial<Record<keyof typeof RELAY_LIMITS, number>>;
}
const failure = () => new Error("Self-hosted server unavailable");
/** A proxied reply; the server gzips large bodies for this hop (self-hosted-bridge.ts). */
function unpack(reply: unknown): { status: number; body: string } {
  const { status, body, gzip } = (reply ?? {}) as { status?: unknown; body?: unknown; gzip?: unknown };
  if (typeof status !== "number") throw failure();
  if (typeof body === "string") return { status, body };
  if (typeof gzip !== "string") throw failure();
  try { return { status, body: gunzipSync(Buffer.from(gzip, "base64"), { maxOutputLength: 8 * 1024 * 1024 }).toString("utf8") }; }
  catch { throw failure(); }
}
/** A structured relay reply, gzipped when large (self-hosted-bridge.ts). */
function unpackJson(reply: unknown): unknown {
  if (reply && typeof reply === "object" && typeof (reply as { gzip?: unknown }).gzip === "string") {
    try { return JSON.parse(gunzipSync(Buffer.from((reply as { gzip: string }).gzip, "base64"), { maxOutputLength: 8 * 1024 * 1024 }).toString("utf8")); }
    catch { throw failure(); }
  }
  return reply;
}

export function createServerRelay(ports: ApplicationPorts, options: ServerRelayOptions) {
  const limits = { ...RELAY_LIMITS, ...options.limits };
  // The site launches games only on a qualified lifecycle and build.
  const qualified = (hello: Hello) => hello.lifecycle_qualified && options.build_qualified(hello.identity, hello.payload_sha256);
  const now = options.now ?? Date.now;
  const connections = new Set<Connection>();
  const online = new Map<string, Connection>();
  const changeListeners = new Set<(server: string) => void>();
  const notifyChange = (server: string) => { for (const listener of changeListeners) listener(server); };
  let closed = false;
  const drop = (connection: Connection) => {
    connections.delete(connection);
    if (online.get(connection.server) === connection) {
      online.delete(connection.server);
      notifyChange(connection.server);
      // Offline servers show when they were last seen.
      void ports.sql(() => ports.servers.disconnected(connection.server)).catch(() => {});
    }
    for (const waiter of connection.pending.values()) waiter.reject(failure());
    connection.pending.clear(); connection.cancelled.clear();
  };
  // Recovery may not have sent any ensure yet. The saved records and
  // outstanding operations together cover both sides of a launch or stop.
  function offer(connection: Connection, hello: Hello): SiteMessage {
    const required = !qualified(hello);
    const waiting_for_games = required && !!options.release && (options.updateBlocked(connection.server, connection.user)
      || [...connection.pending.values()].some(({ op, speculative }) => op === "admit" || op === "check_board" || op === "branch" || op === "claim" || (op === "ensure" && !speculative) || op === "stop"));
    return { type: "update", required, waiting_for_games, release: required && !waiting_for_games ? options.release ?? null : null };
  }
  const heartbeat = setInterval(() => void (async () => {
    for (const connection of [...connections]) {
      if (now() - connection.heard > limits.silence_ms) { connection.peer.close(1001, "silent"); continue; }
      // A ban or server removal revokes even an already connected host.
      const hello = connection.hello;
      if (hello) {
        const update = await ports.sql(() => !ports.servers.exists(connection.server) ? false :
          !qualified(hello) && options.release ? offer(connection, hello) : null);
        if (update === false) { connection.peer.close(CLOSE.revoked, "removed"); continue; }
        if (update) connection.peer.send(JSON.stringify(update));
      }
      connection.peer.send(JSON.stringify({ type: "ping" }));
    }
  })().catch(() => {}), limits.heartbeat_ms);
  heartbeat.unref();

  function request(connection: Connection, op: RelayOperation, args: Record<string, unknown>, signal: AbortSignal): Promise<unknown> {
    if (!connection.peer.open || online.get(connection.server) !== connection) return Promise.reject(failure());
    const held = op === "proxy" && heldPoll((args.request as { path: string }).path);
    const waiting = [...[...connection.pending.values()].map(call => call.held), ...connection.cancelled.values()].filter(poll => poll === held).length;
    if (waiting >= (held ? limits.held : limits.pending)) return Promise.reject(failure());
    signal.throwIfAborted();
    const id = connection.next++;
    return new Promise<unknown>((resolve, reject) => {
      const abort = () => {
        if (connection.pending.delete(id)) { connection.cancelled.set(id, held); connection.peer.send(JSON.stringify({ type: "cancel", id })); }
        reject(failure());
      };
      signal.addEventListener("abort", abort, { once: true });
      const settle = <T>(done: (value: T) => void) => (value: T) => { signal.removeEventListener("abort", abort); connection.pending.delete(id); done(value); };
      connection.pending.set(id, { op, held, ...(op === "ensure" && args.speculative === true ? { speculative: true } : {}), resolve: settle(resolve), reject: settle(reject) });
      if (!connection.peer.send(JSON.stringify({ type: "request", id, op, args }))) connection.pending.get(id)?.reject(failure());
    });
  }
  function adapter(connection: Connection, hello: Hello): NativeGameAdapter {
    const call = (op: RelayOperation, args: Record<string, unknown>, signal: AbortSignal) => request(connection, op, args, signal);
    return {
      identity: hello.identity,
      // The server reports whether its native lifecycle is the qualified one.
      lifecycle_qualified: hello.lifecycle_qualified,
      admit: async (format, decks, signal) => await call("admit", { format, decks }, signal) as Awaited<ReturnType<NativeGameAdapter["admit"]>>,
      checkBoard: async (board, signal) => await call("check_board", { board }, signal) as Awaited<ReturnType<NativeGameAdapter["checkBoard"]>>,
      branch: async (source, target, locator, signal) => {
        const result = await call("branch", { source, target, locator }, signal) as { catalog_sha256?: unknown; initial_boundary?: unknown } | null;
        if (!result || typeof result !== "object" || typeof result.catalog_sha256 !== "string" || !/^[a-f0-9]{64}$/.test(result.catalog_sha256)
          || typeof result.initial_boundary !== "number" || !Number.isSafeInteger(result.initial_boundary) || result.initial_boundary < 1) throw failure();
        return { catalog_sha256: result.catalog_sha256, initial_boundary: result.initial_boundary };
      },
      ensure: async (game, signal, board) => { await call("ensure", { game, board }, signal); },
      status: async (game, signal) => await call("status", { game }, signal) as Awaited<ReturnType<NativeGameAdapter["status"]>>,
      ensureWithStatus: async (game, opts, signal) => {
        const result = unpackJson(await call("ensure", { game, with_status: true, opening: opts.opening, ...(opts.speculative ? { speculative: true } : {}), board: opts.board }, signal)) as { status?: NativeGameStatus; opening?: GameOpening };
        if (!result || typeof result !== "object" || !result.status) throw failure();
        return { status: result.status, ...(result.opening ? { opening: result.opening } : {}) };
      },
      claim: async (id, signal) => {
        const result = await call("claim", { id }, signal) as { claimed?: unknown } | null;
        if (!result || typeof result !== "object" || typeof result.claimed !== "boolean") throw failure();
        return result.claimed;
      },
      stop: async (game, reason, signal) => { await call("stop", { game: { id: game.id, identity: game.identity }, reason }, signal); },
      board: async (game, fault, signal) => {
        const result = unpackJson(await call("board", { game, fault }, signal)) as NativeBoard | null;
        if (!result?.answer || !result.started) throw failure();
        return result;
      },
      changeSeat: async ({ change, ...game }, signal) => seatChanged(await call("seat", { game, change }, signal)),
      lastAnswer: async (game, signal) => await call("last_answer", { game }, signal) as number,
      proxy: async ({ request, ...game }, signal) => unpack(await call("proxy", { game, request }, signal)),
      humanBootstrap: async (game, signal) => {
        const bytes = await call("bootstrap", { game }, signal);
        if (typeof bytes !== "string") throw failure();
        return bytes;
      },
      humanOpening: async (game, signal) => {
        const result = unpackJson(await call("open", { game }, signal)) as HumanSeatResult;
        if (!result || typeof result !== "object" || typeof result.bootstrap_file !== "string") throw failure();
        return { bootstrap_file: result.bootstrap_file, ...(validOpeningReads(result.opening) ? { opening: result.opening } : {}) };
      },
      validateHumanBootstrap: (bytes, game) => validRemoteSeat(bytes, game, hello.human_origin),
    };
  }
  /** Token bucket charged per inbound frame the server starts (control and
   * continuation frames included). A reply to one of the site's own pending
   * or cancelled requests is free: `pending` bounds those, and the
   * browser-facing per-user limits bound what the site asks. Returns false once it closed the peer. */
  function charge(connection: Connection, frames = 1): boolean {
    const time = now();
    connection.tokens = Math.min(limits.frames_per_second, connection.tokens + (time - connection.refilled) * limits.frames_per_second / 1000);
    connection.refilled = time;
    if (connection.tokens < frames) { connection.peer.close(CLOSE.limit, "rate"); return false; }
    connection.tokens -= frames;
    return true;
  }
  function receive(connection: Connection, text: string) {
    connection.heard = now();
    const frames = connection.fragments; connection.fragments = 0;
    let message: { type?: unknown; id?: unknown; ok?: unknown; result?: unknown };
    try { message = JSON.parse(text); } catch { return connection.peer.close(CLOSE.protocol, "json"); }
    // A cancelled request is still answered, once, and its slot frees then.
    const reply = message.type === "response" && typeof message.id === "number" && (connection.pending.has(message.id) || connection.cancelled.delete(message.id));
    if (!reply && !charge(connection, frames)) return;
    if (!connection.hello) {
      if (connection.greeted) return message.type === "pong" ? undefined : connection.peer.close(CLOSE.protocol, "early");
      connection.greeted = true;
      const hello = parseHello(message);
      if (!hello) return connection.peer.close(CLOSE.protocol, "hello");
      return void ports.sql(() => { ports.servers.connected(connection.server, hello.server_version); return ports.servers.exists(connection.server) ? offer(connection, hello) : null; }).then(update => {
        if (!update) return connection.peer.close(CLOSE.revoked, "removed");
        if (!connection.peer.open) return;
        const others = [...online.values()].filter(c => c.user === connection.user && c.server !== connection.server).length;
        if (others >= limits.servers_per_owner) return connection.peer.close(CLOSE.limit, "servers");
        // One connection per server: the newest replaces the older one.
        const previous = online.get(connection.server);
        connection.hello = hello; connection.adapter = adapter(connection, hello);
        online.set(connection.server, connection);
        if (previous) { previous.peer.close(CLOSE.replaced, "replaced"); drop(previous); }
        notifyChange(connection.server);
        // The Servers page reads Update required from this same build; a
        // server forgets any offer it saved when told none is required.
        connection.peer.send(JSON.stringify(update));
        options.online?.(connection.server);
      }, () => connection.peer.close(1011, "unavailable"));
    }
    if (message.type === "pong") return;
    if (message.type !== "response" || typeof message.id !== "number") return connection.peer.close(CLOSE.protocol, "message");
    const waiter = connection.pending.get(message.id);
    // A reply may legitimately arrive after the site cancelled its request.
    if (!waiter) return;
    if (message.ok === true) waiter.resolve(message.result);
    else if (waiter.op === "ensure" && message.ok === false && message.result === "missing_match") waiter.reject(new MissingMatch());
    else waiter.reject(failure());
  }
  return {
    /** The host checked Host, refused any Origin and verified the key. */
    upgrade({ req, socket, head, principal }: ApplicationUpgrade) {
      if (closed || connections.size >= limits.connections) return refuseUpgrade(socket, "503 Service Unavailable");
      // Count before hello too, so one account or key cannot hold every slot.
      let owner = 0, same = 0;
      for (const c of connections) { if (c.user === principal.user_id) owner++; if (c.server === principal.server_id) same++; }
      if (owner >= limits.connections_per_owner || same >= limits.connections_per_server) return refuseUpgrade(socket, "429 Too Many Requests");
      let connection: Connection | undefined;
      const peer = acceptWebSocket(req, socket, head, limits.message_bytes, {
        message: text => { if (connection) receive(connection, text); },
        closed: () => { if (connection) drop(connection); },
        frame: control => { if (!connection) return; if (control) charge(connection); else connection.fragments++; },
      });
      if (!peer) return;
      connection = { server: principal.server_id, user: principal.user_id, peer, pending: new Map(), next: 1, heard: now(), tokens: limits.frames_per_second, refilled: now(), fragments: 0, cancelled: new Map() };
      connections.add(connection);
      const helloTimer = setTimeout(() => { if (!connection!.hello) peer.close(CLOSE.protocol, "hello"); }, limits.hello_ms);
      helloTimer.unref();
    },
    adapters: {
      adapter: server => online.get(server)?.adapter,
      browser_session_qualified: server => { const hello = online.get(server)?.hello; return !!hello && qualified(hello); },
      status: server => {
        const hello = online.get(server)?.hello;
        if (!hello) return { status: "offline", engine_build_id: null, needed_version: null };
        const ready = qualified(hello);
        return { status: ready ? "online" : "update_required", engine_build_id: hello.identity.engine_build_id, needed_version: ready ? null : options.release?.build.slice(0, 12) ?? null };
      },
      restart: server => {
        const connection = online.get(server);
        if (!connection) return false;
        connection.peer.close(CLOSE.restart, "restart"); drop(connection);
        return true;
      },
      onServerChange: listener => { changeListeners.add(listener); },
    } satisfies GameServerAdapters,
    online: (server: string) => online.has(server),
    /** The server was removed; any connection it has open ends now. */
    revoke(server: string) {
      for (const connection of [...connections]) if (connection.server === server) { connection.peer.close(CLOSE.revoked, "removed"); drop(connection); }
    },
    close() {
      closed = true; clearInterval(heartbeat);
      for (const connection of [...connections]) { connection.peer.close(1001, "restart"); drop(connection); }
    },
  };
}
