// Messages between the site and a self-hosted server over the relay
// WebSocket (docs/self-hosted-server.md). Every message is one JSON text
// frame. The site asks; the server performs NativeGameAdapter operations on
// its own machine and answers. The site runs no game logic.
import { parseSeatBootstrap } from "@multiverse/game-server-sdk";
import type { GameIdentity, GameRecord } from "../shared/contracts.ts";

export const RELAY_VERSION = 1;
export const RELAY_LIMITS = {
  /** Largest message either side accepts. A proxy reply carries at most
   * 8 MiB of native JSON, which JSON string escaping can grow. */
  message_bytes: 20 * 1024 * 1024,
  /** Requests the site may have outstanding on one connection. */
  pending: 32,
  /** Inbound frames per second the site accepts from one connection. */
  frames_per_second: 100,
  /** The site pings this often and drops a connection silent this long. */
  heartbeat_ms: 15_000,
  silence_ms: 45_000,
  /** A server must say hello this soon after connecting. */
  hello_ms: 10_000,
  /** Connected servers per account and connections per site process. */
  servers_per_owner: 5,
  connections: 64,
  /** Open connections, including those still owing hello, per account and per
   * server key (two lets a reconnect replace a connection the site still holds). */
  connections_per_owner: 10,
  connections_per_server: 2,
} as const;
/** WebSocket close codes in the private 4000–4999 range (RFC 6455 §7.4.2). */
/** `restart`: the owner asked the server to restart; it reconnects at once. */
export const CLOSE = { protocol: 4400, revoked: 4401, replaced: 4409, limit: 4429, restart: 4503 } as const;
export type RelayOperation = "admit" | "ensure" | "status" | "stop" | "proxy" | "bootstrap";
export const OPERATIONS: readonly RelayOperation[] = ["admit", "ensure", "status", "stop", "proxy", "bootstrap"];

export interface Hello {
  type: "hello";
  version: typeof RELAY_VERSION;
  server_version: string;
  platform: string;
  identity: GameIdentity;
  /** The loopback origin native seats are bound to on the server machine. */
  human_origin: string;
  lifecycle_qualified: boolean;
}
export type SiteMessage =
  | { type: "request"; id: number; op: RelayOperation; args: Record<string, unknown> }
  | { type: "cancel"; id: number }
  | { type: "ping" };
export type ServerMessage =
  | Hello
  | { type: "response"; id: number; ok: true; result: unknown }
  | { type: "response"; id: number; ok: false }
  | { type: "pong" };

const text = (value: unknown, max: number) => typeof value === "string" && value.length > 0 && value.length <= max && !/[\u0000-\u001f\u007f]/.test(value);
export const validIdentity = (i: unknown): i is GameIdentity => !!i && typeof i === "object"
  && /^[a-f0-9]{64}$/.test(String((i as GameIdentity).catalog_sha256))
  && [(i as GameIdentity).profile, (i as GameIdentity).engine_build_id, (i as GameIdentity).server_build_id].every(v => text(v, 256));
/** Native human origins are numeric loopback, as for the site's own host. */
export const loopbackOrigin = (value: unknown): value is string => typeof value === "string" && /^http:\/\/(?:127\.0\.0\.1|\[::1\]):[1-9][0-9]{0,4}$/.test(value);

export function parseHello(value: unknown): Hello | null {
  const h = value as Hello;
  if (!h || typeof h !== "object" || h.type !== "hello" || h.version !== RELAY_VERSION || !text(h.server_version, 32) || !text(h.platform, 32)
    || !validIdentity(h.identity) || !loopbackOrigin(h.human_origin) || typeof h.lifecycle_qualified !== "boolean") return null;
  const { catalog_sha256, profile, engine_build_id, server_build_id } = h.identity;
  return { type: "hello", version: RELAY_VERSION, server_version: h.server_version, platform: h.platform,
    identity: { catalog_sha256, profile, engine_build_id, server_build_id }, human_origin: h.human_origin, lifecycle_qualified: h.lifecycle_qualified };
}

/** The site cannot read the server's private seat files, so it checks every
 * public binding; the server compared the capability with its private copy
 * before sending the bytes. */
export function validRemoteSeat(bytes: string, game: GameRecord, humanOrigin: string): boolean {
  try {
    const seat = parseSeatBootstrap(bytes);
    return seat.viewer === 0 && seat.match_id === game.id && seat.server_origin === humanOrigin && seat.engine_build_id === game.identity.engine_build_id
      && seat.server_build_id === game.identity.server_build_id && seat.catalog_sha256 === game.identity.catalog_sha256;
  } catch { return false; }
}
