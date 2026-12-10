// Server side of the relay (docs/self-hosted-server.md): dial the site, say
// hello, and perform the site's NativeGameAdapter requests with the local
// lifecycle on this machine. Losing the site stops every local game without
// ending it, so the site can resume it exactly after reconnecting.
import { gzipSync } from "node:zlib";
import type { GameRecord, GameStopTarget, NativeGameAdapter, NativeGameProxyRequest, NativeGameStreamRequest } from "../shared/contracts.ts";
import { CLOSE, OPERATIONS, parseRelease, RELAY_LIMITS, RELAY_VERSION, type RelayOperation, type ServerRelease } from "./relay-protocol.ts";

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
  /** After each hello: whether the site needs another build, and the
   * download it offers then. */
  update?(required: boolean, release: ServerRelease | null): void;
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
    let opened = false, silence: ReturnType<typeof setTimeout> | undefined;
    const quiet = () => { clearTimeout(silence); silence = setTimeout(() => socket.close(4000, "silent"), RELAY_LIMITS.silence_ms); };
    const abort = () => socket.close(1000, "stopping");
    signal.addEventListener("abort", abort, { once: true });
    const sendText = (text: string) => { if (socket.readyState === WebSocket.OPEN) socket.send(text); };
    const send = (value: unknown) => sendText(JSON.stringify(value));
    // Stream events share one pace below the site's frame limit; a waiting
    // event holds its stream's read, so the native host coalesces pages.
    let paced = 0;
    const pace = async () => {
      const at = Math.max(performance.now(), paced);
      paced = at + 1000 / RELAY_LIMITS.events_per_second;
      if (at > performance.now()) await new Promise(resolve => setTimeout(resolve, at - performance.now()));
    };
    const relay = async (id: number, pages: AsyncIterable<string>, signal: AbortSignal) => {
      try {
        for await (const page of pages) {
          await pace();
          if (signal.aborted || socket.readyState !== WebSocket.OPEN) return;
          const event = JSON.stringify({ type: "event", id, ...packed(page) });
          if (Buffer.byteLength(event) > RELAY_LIMITS.message_bytes) return;
          sendText(event);
        }
      } catch { /* the stream dropped */ } finally { send({ type: "end", id }); }
    };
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
        const { required, release } = message as { required?: unknown; release?: unknown };
        return options.update?.(required === true, required === true ? parseRelease(release) : null);
      }
      if (message.type !== "request" || typeof message.id !== "number" || !OPERATIONS.includes(message.op as RelayOperation) || typeof message.args !== "object" || message.args === null) return socket.close(CLOSE.protocol, "request");
      const id = message.id, controller = new AbortController();
      inflight.set(id, controller);
      void perform(options.adapter, games, message.op as RelayOperation, message.args as Record<string, unknown>, controller.signal).then(
        async result => {
          if (result instanceof Streamed) {
            send({ type: "response", id, ok: true, result: { status: 200, stream: true } });
            return relay(id, result.pages, controller.signal);
          }
          const reply = JSON.stringify({ type: "response", id, ok: true, result: result ?? null });
          // The site refuses oversized messages; answer with a failure instead.
          if (Buffer.byteLength(reply) <= RELAY_LIMITS.message_bytes) sendText(reply); else send({ type: "response", id, ok: false });
        },
        () => send({ type: "response", id, ok: false }),
      ).finally(() => inflight.delete(id));
    });
    socket.addEventListener("close", event => {
      clearTimeout(silence); signal.removeEventListener("abort", abort);
      for (const controller of inflight.values()) controller.abort();
      resolve(event.code === CLOSE.revoked ? "revoked" : event.code === CLOSE.restart ? "restart" : opened ? "connected" : "failed");
    });
    socket.addEventListener("error", () => { /* close follows */ });
  });
}

/** A large body crosses the relay gzipped (server-relay.ts unpacks). */
const packed = (body: string) => body.length < 1024 ? { body } : { gzip: gzipSync(body, { level: 3 }).toString("base64") };
/** An open seat stream; its pages follow the response as events. */
class Streamed { readonly pages: AsyncIterable<string>; constructor(pages: AsyncIterable<string>) { this.pages = pages; } }

async function perform(adapter: NativeGameAdapter, games: Map<string, GameStopTarget>, op: RelayOperation, args: Record<string, unknown>, signal: AbortSignal): Promise<unknown> {
  if (op === "admit") return adapter.admit(args.deck as Parameters<NativeGameAdapter["admit"]>[0], signal);
  if (!gameId(args.game)) throw new Error("Invalid game");
  const game = args.game as GameRecord;
  switch (op) {
    case "ensure":
      games.set(game.id, { id: game.id, identity: game.identity });
      return adapter.ensure(game, signal);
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
      return { status: reply.status, ...packed(reply.body) };
    }
    case "stream": {
      if (!adapter.stream) throw new Error("No stream");
      const request = args.request as NativeGameStreamRequest;
      if (!request || typeof request.after !== "string" || typeof request.authorization !== "string") throw new Error("Invalid request");
      const opened = await adapter.stream(game, { after: request.after, authorization: request.authorization }, signal);
      return opened.pages ? new Streamed(opened.pages) : { status: opened.status, ...packed(opened.body) };
    }
    case "bootstrap": return adapter.humanBootstrap(game, signal);
  }
}
