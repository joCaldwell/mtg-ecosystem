// Server side of the relay (docs/self-hosted-server.md): dial the site, say
// hello, and perform the site's NativeGameAdapter requests with the local
// lifecycle on this machine. Losing the site stops every local game without
// ending it, so the site can resume it exactly after reconnecting.
import { gzipSync } from "node:zlib";
import type { GameRecord, GameStopTarget, NativeGameAdapter, NativeGameProxyRequest } from "../shared/contracts.ts";
import { CLOSE, collectOpening, OPERATIONS, parseRelease, RELAY_LIMITS, RELAY_VERSION, type RelayOperation, type ServerRelease } from "./relay-protocol.ts";

export interface BridgeOptions {
  /** wss://… (or ws://127.0.0.1… for a local site) relay URL. */
  relay: URL;
  key: string;
  adapter: NativeGameAdapter;
  human_origin: string;
  server_version: string;
  platform: string;
  /** payloadDigest of the download this runs from; null from a checkout. */
  payload_sha256: string | null;
  log(line: string): void;
  /** The site refused the key; returns true when it was removed for good. */
  revoked(): Promise<boolean>;
  /** The first offer acknowledges hello. Later offers retry or withdraw it. */
  update?(required: boolean, release: ServerRelease | null, waiting: boolean): void;
  withdraw?(): void;
}
const STOP_REASONS = new Set(["consumer_failed", "human_timeout", "native_unavailable", "identity_mismatch", "lifetime_exceeded", "owner_paused", "owner_ended", "completed", "shutdown", "owner_deleted"]);
const gameId = (value: unknown) => typeof value === "object" && value !== null && typeof (value as GameStopTarget).id === "string" && /^[a-f0-9]{32}$/.test((value as GameStopTarget).id);

/** Runs until the key is revoked or `signal` aborts; reconnects otherwise. */
export async function runBridge(options: BridgeOptions, signal: AbortSignal): Promise<"revoked" | "stopped"> {
  const games = new Map<string, GameStopTarget>();
  let failures = 0;
  // Stop, not end: "shutdown" keeps each game's generation so ensure resumes
  // the same match when the site asks again.
  const stopAll = async () => {
    const stopping = [...games.values()];
    games.clear();
    await Promise.allSettled(stopping.map(game => options.adapter.stop(game, "shutdown", AbortSignal.timeout(30_000))));
  };
  try {
    while (!signal.aborted) {
      const outcome = await session(options, games, signal, () => { failures = 0; });
      await stopAll();
      if (signal.aborted) break;
      // The owner restarted this server: every seat stopped; connect again now.
      if (outcome === "restart") { options.log("Restarting…"); continue; }
      if (outcome === "revoked" || await options.revoked().catch(() => false)) return "revoked";
      failures++;
      // Jittered exponential backoff, 1–30 s, keeps a site restart from being
      // met by every server at the same instant.
      const delay = Math.min(30_000, 1000 * 2 ** Math.min(failures - 1, 5)) * (0.5 + Math.random() / 2);
      options.log(outcome === "connected" ? "Lost the connection to the site. Reconnecting…" : "Can't reach the site. Retrying…");
      await new Promise<void>(resolve => { const t = setTimeout(resolve, delay); signal.addEventListener("abort", () => { clearTimeout(t); resolve(); }, { once: true }); });
    }
    return "stopped";
  } finally { await stopAll(); }
}

function session(options: BridgeOptions, games: Map<string, GameStopTarget>, signal: AbortSignal, connected: () => void): Promise<"revoked" | "restart" | "connected" | "failed"> {
  return new Promise(resolve => {
    // Node's WebSocket client (undici) sends the key as a header, never in the
    // URL: https://nodejs.org/api/globals.html#class-websocket
    const socket = new WebSocket(options.relay, { headers: { Authorization: `Bearer ${options.key}` } } as unknown as string[]);
    const inflight = new Map<number, AbortController>();
    let changing = 0;
    let opened = false, silence: ReturnType<typeof setTimeout> | undefined;
    const quiet = () => { clearTimeout(silence); silence = setTimeout(() => socket.close(4000, "silent"), RELAY_LIMITS.silence_ms); };
    const abort = () => socket.close(1000, "stopping");
    signal.addEventListener("abort", abort, { once: true });
    const sendText = (text: string) => { if (socket.readyState === WebSocket.OPEN) socket.send(text); };
    const send = (value: unknown) => sendText(JSON.stringify(value));
    socket.addEventListener("open", () => {
      opened = true; connected(); quiet();
      send({ type: "hello", version: RELAY_VERSION, server_version: options.server_version, platform: options.platform,
        identity: options.adapter.identity, human_origin: options.human_origin, lifecycle_qualified: options.adapter.lifecycle_qualified,
        payload_sha256: options.payload_sha256 });
      options.log("Connected.");
    });
    socket.addEventListener("message", event => {
      quiet();
      let message: { type?: unknown; id?: unknown; op?: unknown; args?: unknown };
      try { message = JSON.parse(String(event.data)); } catch { return socket.close(CLOSE.protocol, "json"); }
      if (message.type === "ping") return send({ type: "pong" });
      if (message.type === "cancel" && typeof message.id === "number") return inflight.get(message.id)?.abort();
      if (message.type === "update") {
        const { required, release, waiting_for_games } = message as Record<string, unknown>;
        if (typeof required !== "boolean" || typeof waiting_for_games !== "boolean") return socket.close(CLOSE.protocol, "update");
        const waiting = waiting_for_games || games.size > 0 || changing > 0;
        return options.update?.(required, required && !waiting ? parseRelease(release) : null, waiting);
      }
      if (message.type !== "request" || typeof message.id !== "number" || !OPERATIONS.includes(message.op as RelayOperation) || typeof message.args !== "object" || message.args === null) return socket.close(CLOSE.protocol, "request");
      const id = message.id, controller = new AbortController();
      const changesGames = message.op === "ensure" || message.op === "stop" || message.op === "admit";
      if (changesGames) { changing++; options.withdraw?.(); }
      inflight.set(id, controller);
      void perform(options.adapter, games, message.op as RelayOperation, message.args as Record<string, unknown>, controller.signal).then(
        result => {
          const reply = JSON.stringify({ type: "response", id, ok: true, result: result ?? null });
          // The site refuses oversized messages; answer with a failure instead.
          if (Buffer.byteLength(reply) <= RELAY_LIMITS.message_bytes) sendText(reply); else send({ type: "response", id, ok: false });
        },
        () => send({ type: "response", id, ok: false }),
      ).finally(() => { if (changesGames) changing--; inflight.delete(id); });
    });
    socket.addEventListener("close", event => {
      options.withdraw?.();
      clearTimeout(silence); signal.removeEventListener("abort", abort);
      for (const controller of inflight.values()) controller.abort();
      resolve(event.code === CLOSE.revoked ? "revoked" : event.code === CLOSE.restart ? "restart" : opened ? "connected" : "failed");
    });
    socket.addEventListener("error", () => { /* close follows */ });
  });
}

/** Gzip large structured relay payloads (server-relay.ts unpacks). */
function packJson(value: unknown): unknown {
  const encoded = JSON.stringify(value);
  return encoded.length < 1024 ? value : { gzip: gzipSync(encoded, { level: 3 }).toString("base64") };
}

async function perform(adapter: NativeGameAdapter, games: Map<string, GameStopTarget>, op: RelayOperation, args: Record<string, unknown>, signal: AbortSignal): Promise<unknown> {
  if (op === "admit") return adapter.admit(args.decks as Parameters<NativeGameAdapter["admit"]>[0], signal);
  if (!gameId(args.game)) throw new Error("Invalid game");
  const game = args.game as GameRecord;
  switch (op) {
    case "ensure": {
      games.set(game.id, { id: game.id, identity: game.identity });
      await adapter.ensure(game, signal);
      if (args.with_status !== true) return null;
      const status = await adapter.status(game, signal);
      if (args.opening === true && status.outcome === null && !status.human_clock_expired && status.consumers.every(c => c === "running")) {
        const collected = await collectOpening(adapter, { ...game, catalog_sha256: status.catalog_sha256 }, signal).catch(() => undefined);
        if (collected?.opening) return packJson({ status, opening: { bootstrap_file: collected.bootstrap_file, ...collected.opening } });
      }
      return { status };
    }
    case "status": return adapter.status(game, signal);
    case "stop": {
      if (!STOP_REASONS.has(String(args.reason))) throw new Error("Invalid stop");
      await adapter.stop({ id: game.id, identity: game.identity }, args.reason as Parameters<NativeGameAdapter["stop"]>[1], signal);
      games.delete(game.id); return null;
    }
    case "proxy": {
      if (!adapter.proxy) throw new Error("No proxy");
      const request = args.request as NativeGameProxyRequest;
      if (!request || !["GET", "POST"].includes(request.method) || typeof request.path !== "string" || typeof request.body !== "string" || typeof request.authorization !== "string") throw new Error("Invalid request");
      const reply = await adapter.proxy(game, { method: request.method, path: request.path, body: request.body, authorization: request.authorization }, signal);
      // The relay hop carries large bodies gzipped (server-relay.ts unpacks).
      return reply.body.length < 1024 ? reply : { status: reply.status, gzip: gzipSync(reply.body, { level: 3 }).toString("base64") };
    }
    case "bootstrap": return adapter.humanBootstrap(game, signal);
    case "open": return packJson(await collectOpening(adapter, game, signal));
  }
}
