// Site side of the self-hosted server relay (docs/self-hosted-server.md).
// Each connected server becomes a remote NativeGameAdapter whose operations
// travel over that server's own outbound WebSocket. The browser never talks
// to the server, and the site runs no game logic.
import { gunzipSync } from "node:zlib";
import type { ApplicationPorts, ApplicationUpgrade } from "@mtg-ecosystem/deck-builder/application";
import type { GameIdentity, GameServerAdapters, NativeGameAdapter, NativeGameStream } from "../shared/contracts.ts";
import { acceptWebSocket, refuseUpgrade, type WebSocketPeer } from "./websocket.ts";
import { CLOSE, parseHello, RELAY_LIMITS, validRemoteSeat, type Hello, type RelayOperation, type ServerRelease } from "./relay-protocol.ts";

interface Connection {
  server: string;
  user: number;
  peer: WebSocketPeer;
  hello?: Hello;
  greeted?: boolean;
  adapter?: NativeGameAdapter;
  pending: Map<number, { resolve(value: unknown): void; reject(error: Error): void }>;
  /** Open seat streams by request id. */
  streams: Map<number, { push(page: string): void; end(): void }>;
  next: number;
  heard: number;
  tokens: number;
  refilled: number;
}
export interface ServerRelayOptions {
  /** Whether this site launches games on a server's exact build. */
  build_qualified(identity: GameIdentity, payload_sha256: string | null): boolean;
  /** The published download a server needs when this site launches no game
   * on its identity; null until one is published. */
  release?: ServerRelease | null;
  /** A server finished its hello; its games can resume. */
  online?(server: string): void;
  now?: () => number;
  limits?: Partial<Record<keyof typeof RELAY_LIMITS, number>>;
}
const failure = () => new Error("Self-hosted server unavailable");
/** A proxied body; the server gzips large ones for this hop (self-hosted-bridge.ts). */
function unpackBody(value: unknown): string {
  const { body, gzip } = (value ?? {}) as { body?: unknown; gzip?: unknown };
  if (typeof body === "string") return body;
  if (typeof gzip !== "string") throw failure();
  try { return gunzipSync(Buffer.from(gzip, "base64"), { maxOutputLength: 8 * 1024 * 1024 }).toString("utf8"); }
  catch { throw failure(); }
}
function unpack(reply: unknown): { status: number; body: string } {
  const status = (reply as { status?: unknown } | null)?.status;
  if (typeof status !== "number") throw failure();
  return { status, body: unpackBody(reply) };
}

export function createServerRelay(ports: ApplicationPorts, options: ServerRelayOptions) {
  const limits = { ...RELAY_LIMITS, ...options.limits };
  // The site launches games only on a qualified lifecycle and build.
  const qualified = (hello: Hello) => hello.lifecycle_qualified && options.build_qualified(hello.identity, hello.payload_sha256);
  const now = options.now ?? Date.now;
  const connections = new Set<Connection>();
  const online = new Map<string, Connection>();
  let closed = false;
  const drop = (connection: Connection) => {
    connections.delete(connection);
    if (online.get(connection.server) === connection) {
      online.delete(connection.server);
      // Offline servers show when they were last seen.
      void ports.sql(() => ports.servers.disconnected(connection.server)).catch(() => {});
    }
    for (const waiter of connection.pending.values()) waiter.reject(failure());
    connection.pending.clear();
    for (const stream of connection.streams.values()) stream.end();
    connection.streams.clear();
  };
  const heartbeat = setInterval(() => void (async () => {
    for (const connection of [...connections]) {
      if (now() - connection.heard > limits.silence_ms) { connection.peer.close(1001, "silent"); continue; }
      // Removing a server revokes its key; an open connection learns it here.
      if (connection.hello && !await ports.sql(() => ports.servers.exists(connection.server))) { connection.peer.close(CLOSE.revoked, "removed"); continue; }
      connection.peer.send(JSON.stringify({ type: "ping" }));
    }
  })().catch(() => {}), limits.heartbeat_ms);
  heartbeat.unref();

  function request(connection: Connection, op: RelayOperation, args: Record<string, unknown>, signal: AbortSignal, sent?: (id: number) => void): Promise<unknown> {
    if (!connection.peer.open || online.get(connection.server) !== connection) return Promise.reject(failure());
    if (connection.pending.size + connection.streams.size >= limits.pending) return Promise.reject(failure());
    signal.throwIfAborted();
    const id = connection.next++;
    sent?.(id);
    return new Promise<unknown>((resolve, reject) => {
      const abort = () => {
        if (connection.pending.delete(id)) connection.peer.send(JSON.stringify({ type: "cancel", id }));
        reject(failure());
      };
      signal.addEventListener("abort", abort, { once: true });
      const settle = <T>(done: (value: T) => void) => (value: T) => { signal.removeEventListener("abort", abort); connection.pending.delete(id); done(value); };
      connection.pending.set(id, { resolve: settle(resolve), reject: settle(reject) });
      if (!connection.peer.send(JSON.stringify({ type: "request", id, op, args }))) connection.pending.get(id)?.reject(failure());
    });
  }
  /** A seat stream: events queue here until the site's reader takes them. */
  async function stream(connection: Connection, args: Record<string, unknown>, signal: AbortSignal): Promise<NativeGameStream> {
    const queue: string[] = [];
    let id = -1, done = false, wake: (() => void) | undefined;
    const finish = () => { done = true; wake?.(); };
    const stop = () => { if (connection.streams.delete(id)) connection.peer.send(JSON.stringify({ type: "cancel", id })); finish(); };
    // A browser this far behind reads again from its own cursor.
    const sink = { push: (page: string) => { if (queue.length >= limits.stream_backlog) return stop(); queue.push(page); wake?.(); }, end: finish };
    let reply: unknown;
    try { reply = await request(connection, "stream", args, signal, sent => { id = sent; connection.streams.set(id, sink); }); }
    catch (error) { connection.streams.delete(id); throw error; }
    if ((reply as { stream?: unknown } | null)?.stream !== true) { connection.streams.delete(id); return unpack(reply); }
    if (signal.aborted) { stop(); throw failure(); }
    signal.addEventListener("abort", stop, { once: true });
    async function* pages(): AsyncGenerator<string> {
      try {
        for (;;) {
          while (queue.length) yield queue.shift()!;
          if (done) return;
          await new Promise<void>(resolve => { wake = resolve; });
          wake = undefined;
        }
      } finally { signal.removeEventListener("abort", stop); stop(); }
    }
    return { status: 200, pages: pages() };
  }
  function adapter(connection: Connection, hello: Hello): NativeGameAdapter {
    const call = (op: RelayOperation, args: Record<string, unknown>, signal: AbortSignal) => request(connection, op, args, signal);
    return {
      identity: hello.identity,
      // The server reports whether its native lifecycle is the qualified one.
      lifecycle_qualified: hello.lifecycle_qualified,
      admit: async (deck, signal) => await call("admit", { deck }, signal) as Awaited<ReturnType<NativeGameAdapter["admit"]>>,
      ensure: async (game, signal) => { await call("ensure", { game }, signal); },
      status: async (game, signal) => await call("status", { game }, signal) as Awaited<ReturnType<NativeGameAdapter["status"]>>,
      stop: async (game, reason, signal) => { await call("stop", { game: { id: game.id, identity: game.identity }, reason }, signal); },
      proxy: async (game, proxied, signal) => unpack(await call("proxy", { game, request: proxied }, signal)),
      stream: (game, streamed, signal) => stream(connection, { game, request: streamed }, signal),
      humanBootstrap: async (game, signal) => {
        const bytes = await call("bootstrap", { game }, signal);
        if (typeof bytes !== "string") throw failure();
        return bytes;
      },
      validateHumanBootstrap: (bytes, game) => validRemoteSeat(bytes, game, hello.human_origin),
    };
  }
  /** Token bucket charged per inbound frame (control and continuation frames
   * included): replies are bounded by pending requests, but nothing else may
   * let one server spend the site's time. */
  function charge(connection: Connection) {
    const time = now();
    connection.tokens = Math.min(limits.frames_per_second, connection.tokens + (time - connection.refilled) * limits.frames_per_second / 1000);
    connection.refilled = time;
    if (connection.tokens < 1) return connection.peer.close(CLOSE.limit, "rate");
    connection.tokens--;
  }
  function receive(connection: Connection, text: string) {
    connection.heard = now();
    let message: { type?: unknown; id?: unknown; ok?: unknown; result?: unknown };
    try { message = JSON.parse(text); } catch { return connection.peer.close(CLOSE.protocol, "json"); }
    if (!connection.hello) {
      if (connection.greeted) return message.type === "pong" ? undefined : connection.peer.close(CLOSE.protocol, "early");
      connection.greeted = true;
      const hello = parseHello(message);
      if (!hello) return connection.peer.close(CLOSE.protocol, "hello");
      return void ports.sql(() => { ports.servers.connected(connection.server, hello.server_version); return ports.servers.exists(connection.server); }).then(exists => {
        if (!exists) return connection.peer.close(CLOSE.revoked, "removed");
        if (!connection.peer.open) return;
        const others = [...online.values()].filter(c => c.user === connection.user && c.server !== connection.server).length;
        if (others >= limits.servers_per_owner) return connection.peer.close(CLOSE.limit, "servers");
        // One connection per server: the newest replaces the older one.
        const previous = online.get(connection.server);
        connection.hello = hello; connection.adapter = adapter(connection, hello);
        online.set(connection.server, connection);
        if (previous) { previous.peer.close(CLOSE.replaced, "replaced"); drop(previous); }
        // The Servers page reads Update required from this same build; a
        // server forgets any offer it saved when told none is required.
        const required = !qualified(hello);
        connection.peer.send(JSON.stringify({ type: "update", required, release: required ? options.release ?? null : null }));
        options.online?.(connection.server);
      }, () => connection.peer.close(1011, "unavailable"));
    }
    if (message.type === "pong") return;
    if ((message.type === "event" || message.type === "end") && typeof message.id === "number") {
      // Events may arrive after the site cancelled their stream.
      const open = connection.streams.get(message.id);
      if (!open) return;
      if (message.type === "end") { connection.streams.delete(message.id); return open.end(); }
      let page: string;
      try { page = unpackBody(message); } catch { return connection.peer.close(CLOSE.protocol, "event"); }
      return open.push(page);
    }
    if (message.type !== "response" || typeof message.id !== "number") return connection.peer.close(CLOSE.protocol, "message");
    const waiter = connection.pending.get(message.id);
    // A reply may legitimately arrive after the site cancelled its request.
    if (!waiter) return;
    if (message.ok === true) waiter.resolve(message.result); else waiter.reject(failure());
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
        frame: () => { if (connection) charge(connection); },
      });
      if (!peer) return;
      connection = { server: principal.server_id, user: principal.user_id, peer, pending: new Map(), streams: new Map(), next: 1, heard: now(), tokens: limits.frames_per_second, refilled: now() };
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
