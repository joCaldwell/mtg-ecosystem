// Server side of the relay (docs/self-hosted-server.md): dial the site, say
// hello, and perform the site's NativeGameAdapter requests with the local
// lifecycle on this machine. Losing the site stops every local game without
// ending it, so the site can resume it exactly after reconnecting.
import { gzipSync } from "node:zlib";
import type { BoardStart } from "@multiverse/game-server-sdk";
import type { GameStopTarget, HostGame, HostGameRef, NativeGameAdapter, NativeGameProxyRequest, NativeGameStatus, ReplayDecisionLocator, SeatCall } from "../shared/contracts.ts";
import { seatCall } from "./host-game.ts";
import { CLOSE, collectOpening, MissingMatch, OPERATIONS, parseRelease, RELAY_LIMITS, RELAY_VERSION, type RelayOperation, type ServerRelease, validSeatChange } from "./relay-protocol.ts";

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
  /** Host-side safety TTL (ms) for an unclaimed speculative match; defaults to
   * 150 s, safely above the site's 90 s speculative TTL. */
  speculative_ttl_ms?: number;
}
const SPECULATIVE_TTL_MS = 150_000;
interface SpeculativeSlot {
  target: GameStopTarget;
  timer: ReturnType<typeof setTimeout>;
  controller: AbortController;
  ready: boolean;
}
const STOP_REASONS = new Set(["consumer_failed", "rule_fault", "human_timeout", "native_unavailable", "identity_mismatch", "lifetime_exceeded", "owner_paused", "owner_ended", "person_gone", "completed", "shutdown", "owner_deleted"]);
const hexGameId = (value: unknown): value is string => typeof value === "string" && /^[a-f0-9]{32}$/.test(value);
/** A game standing at a table: nothing stopped it and nobody has won. */
const playing = (status: NativeGameStatus): boolean =>
  status.outcome === null && !status.people.some(person => person.clock_expired) && !status.rule_fault && status.consumers.every(c => c === "running");
const gameId = (value: unknown) => typeof value === "object" && value !== null && hexGameId((value as GameStopTarget).id);

/** Runs until the key is revoked or `signal` aborts; reconnects otherwise. */
export async function runBridge(options: BridgeOptions, signal: AbortSignal): Promise<"revoked" | "stopped"> {
  const games = new Map<string, GameStopTarget>();
  const speculative = new Map<string, SpeculativeSlot>();
  const speculativeTtl = options.speculative_ttl_ms ?? SPECULATIVE_TTL_MS;
  const evictSpeculative = async (id?: string) => {
    const entries = id ? (speculative.has(id) ? [speculative.get(id)!] : []) : [...speculative.values()];
    for (const entry of entries) {
      speculative.delete(entry.target.id);
      clearTimeout(entry.timer);
      entry.controller.abort();
    }
    await Promise.allSettled(entries.map(entry => options.adapter.stop(entry.target, "owner_deleted", AbortSignal.timeout(30_000))));
  };
  let failures = 0;
  // Stop, not end: "shutdown" keeps each real game's generation so ensure
  // resumes the same match when the site asks again. Unclaimed speculative
  // matches are deleted on disconnect.
  const stopAll = async () => {
    const stopping = [...games.values()];
    games.clear();
    await Promise.allSettled([
      ...stopping.map(game => options.adapter.stop(game, "shutdown", AbortSignal.timeout(30_000))),
      evictSpeculative(),
    ]);
  };
  try {
    while (!signal.aborted) {
      const outcome = await session(options, games, speculative, evictSpeculative, speculativeTtl, signal, () => { failures = 0; });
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

function session(
  options: BridgeOptions,
  games: Map<string, GameStopTarget>,
  speculative: Map<string, SpeculativeSlot>,
  evictSpeculative: (id?: string) => Promise<void>,
  speculativeTtl: number,
  signal: AbortSignal,
  connected: () => void,
): Promise<"revoked" | "restart" | "connected" | "failed"> {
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
        if (required && !waiting) void evictSpeculative();
        return options.update?.(required, required && !waiting ? parseRelease(release) : null, waiting);
      }
      if (message.type !== "request" || typeof message.id !== "number" || !OPERATIONS.includes(message.op as RelayOperation) || typeof message.args !== "object" || message.args === null) return socket.close(CLOSE.protocol, "request");
      const id = message.id, controller = new AbortController();
      const args = message.args as Record<string, unknown>;
      const isSpeculative = message.op === "ensure" && args.speculative === true;
      const changesGames = (!isSpeculative && message.op === "ensure") || message.op === "branch" || message.op === "claim" || message.op === "stop" || message.op === "admit" || message.op === "check_board";
      if (changesGames) { changing++; options.withdraw?.(); }
      inflight.set(id, controller);
      void perform(options.adapter, games, speculative, evictSpeculative, speculativeTtl, message.op as RelayOperation, args, controller.signal).then(
        result => {
          const reply = JSON.stringify({ type: "response", id, ok: true, result: result ?? null });
          // The site refuses oversized messages; answer with a failure instead.
          if (Buffer.byteLength(reply) <= RELAY_LIMITS.message_bytes) sendText(reply); else send({ type: "response", id, ok: false });
        },
        error => send({ type: "response", id, ok: false, ...(error instanceof MissingMatch && { result: "missing_match" }) }),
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

async function perform(
  adapter: NativeGameAdapter,
  games: Map<string, GameStopTarget>,
  speculative: Map<string, SpeculativeSlot>,
  evictSpeculative: (id?: string) => Promise<void>,
  speculativeTtl: number,
  op: RelayOperation,
  args: Record<string, unknown>,
  signal: AbortSignal,
): Promise<unknown> {
  if (op === "admit") return adapter.admit(String(args.format), args.decks as Parameters<NativeGameAdapter["admit"]>[1], signal);
  const board = args.board as BoardStart | undefined;
  if (op === "check_board") {
    if (!board) throw new Error("Invalid board");
    return adapter.checkBoard(board, signal);
  }
  if (op === "branch") {
    if (!adapter.branch || !gameId(args.source) || !gameId(args.target) || !args.locator || typeof args.locator !== "object") throw new Error("Invalid branch");
    const locator = args.locator as ReplayDecisionLocator;
    if (!hexGameId(locator.game_id) || typeof locator.cursor !== "string" || typeof locator.decision_token !== "string") throw new Error("Invalid branch");
    return adapter.branch(args.source as HostGameRef, args.target as HostGameRef, locator, signal);
  }
  if (op === "claim") {
    if (!hexGameId(args.id)) throw new Error("Invalid game");
    // Runs synchronously before any await so FIFO follow-ups (proxy/update) see
    // the promoted real game immediately.
    if (games.has(args.id)) return { claimed: true };
    const slot = speculative.get(args.id);
    if (!slot || !slot.ready) return { claimed: false };
    clearTimeout(slot.timer);
    speculative.delete(args.id);
    games.set(args.id, slot.target);
    return { claimed: true };
  }
  if (!gameId(args.game)) throw new Error("Invalid game");
  const game = args.game as HostGame;
  const seat = (): SeatCall => {
    const call = args.game as SeatCall;
    if (!Number.isSafeInteger(call.seat) || call.seat < 0) throw new Error("Invalid seat");
    return call;
  };
  switch (op) {
    case "ensure": {
      if (args.speculative === true) {
        if (games.size > 0 || args.with_status !== true || args.opening !== true) throw new Error("Speculative match unavailable");
        const target: GameStopTarget = { id: game.id, identity: game.identity };
        const slotController = new AbortController();
        const prior = [...speculative.values()];
        speculative.clear();
        for (const old of prior) { clearTimeout(old.timer); old.controller.abort(); }
        const slot: SpeculativeSlot = {
          target,
          controller: slotController,
          ready: false,
          timer: setTimeout(() => { if (speculative.get(game.id) === slot) void evictSpeculative(game.id); }, speculativeTtl),
        };
        slot.timer.unref?.();
        speculative.set(game.id, slot);
        const combined = AbortSignal.any([signal, slotController.signal]);
        try {
          if (prior.length > 0) await Promise.allSettled(prior.map(old => adapter.stop(old.target, "owner_deleted", AbortSignal.timeout(30_000))));
          if (combined.aborted || games.size > 0 || speculative.get(game.id) !== slot) throw new Error("Speculative match cancelled");
          await adapter.ensure(game, combined);
          if (combined.aborted || games.size > 0 || speculative.get(game.id) !== slot) throw new Error("Speculative match cancelled");
          const status = await adapter.status(game, combined);
          if (combined.aborted || games.size > 0 || speculative.get(game.id) !== slot) throw new Error("Speculative match cancelled");
          if (!playing(status)) throw new Error("Speculative match not ready");
          const collected = await collectOpening(adapter, seatCall({ ...game, catalog_sha256: status.catalog_sha256 }, 0), combined);
          if (combined.aborted || games.size > 0 || speculative.get(game.id) !== slot || !collected?.opening) throw new Error("Speculative opening unavailable");
          slot.ready = true;
          return packJson({ status, opening: { bootstrap_file: collected.bootstrap_file, ...collected.opening } });
        } catch (error) {
          if (!games.has(game.id)) {
            if (speculative.get(game.id) === slot) { speculative.delete(game.id); clearTimeout(slot.timer); }
            void adapter.stop(target, "owner_deleted", AbortSignal.timeout(30_000)).catch(() => {});
          }
          throw error;
        }
      }
      // If a ready speculative slot already holds this exact match (e.g. a
      // prior claim frame was lost), promote it in place instead of evicting
      // and re-dealing a fresh seed under the same id.
      const promoted = speculative.get(game.id);
      if (promoted && promoted.ready) {
        clearTimeout(promoted.timer);
        speculative.delete(game.id);
        games.set(game.id, promoted.target);
      }
      if (speculative.size > 0) await evictSpeculative();
      games.set(game.id, { id: game.id, identity: game.identity });
      await adapter.ensure(game, signal, board);
      if (args.with_status !== true) return null;
      const status = await adapter.status(game, signal);
      if (args.opening === true && playing(status)) {
        const collected = await collectOpening(adapter, seatCall({ ...game, catalog_sha256: status.catalog_sha256 }, 0), signal).catch(() => undefined);
        if (collected?.opening) return packJson({ status, opening: { bootstrap_file: collected.bootstrap_file, ...collected.opening } });
      }
      return { status };
    }
    case "status": return adapter.status(game, signal);
    case "board": return packJson(await adapter.board(game, args.fault === true, signal));
    case "seat": {
      if (!validSeatChange(args.change)) throw new Error("Invalid seat change");
      return adapter.changeSeat({ ...seat(), change: args.change }, signal);
    }
    case "last_answer": return adapter.lastAnswer(game, signal);
    case "stop": {
      if (!STOP_REASONS.has(String(args.reason))) throw new Error("Invalid stop");
      const slot = speculative.get(game.id);
      if (slot) { speculative.delete(game.id); clearTimeout(slot.timer); slot.controller.abort(); }
      await adapter.stop({ id: game.id, identity: game.identity }, args.reason as Parameters<NativeGameAdapter["stop"]>[1], signal);
      games.delete(game.id); return null;
    }
    case "proxy": {
      if (!adapter.proxy) throw new Error("No proxy");
      const request = args.request as NativeGameProxyRequest;
      if (!request || !["GET", "POST"].includes(request.method) || typeof request.path !== "string" || typeof request.body !== "string" || typeof request.authorization !== "string") throw new Error("Invalid request");
      const reply = await adapter.proxy({ ...seat(), request: { method: request.method, path: request.path, body: request.body, authorization: request.authorization } }, signal);
      // The relay hop carries large bodies gzipped (server-relay.ts unpacks).
      return reply.body.length < 1024 ? reply : { status: reply.status, gzip: gzipSync(reply.body, { level: 3 }).toString("base64") };
    }
    case "bootstrap": return adapter.humanBootstrap(seat(), signal);
    case "open": return packJson(await collectOpening(adapter, seat(), signal));
  }
}
