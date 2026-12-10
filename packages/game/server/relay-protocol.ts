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
  /** Stream events per second a server sends on one connection, leaving the
   * rest for replies; a slower read lets the native host coalesce pages. */
  events_per_second: 50,
  /** Events the site holds for one slow browser before ending its stream. */
  stream_backlog: 64,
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
export type RelayOperation = "admit" | "ensure" | "status" | "stop" | "proxy" | "stream" | "bootstrap";
export const OPERATIONS: readonly RelayOperation[] = ["admit", "ensure", "status", "stop", "proxy", "stream", "bootstrap"];

export interface Hello {
  type: "hello";
  version: typeof RELAY_VERSION;
  server_version: string;
  platform: string;
  identity: GameIdentity;
  /** The loopback origin native seats are bound to on the server machine. */
  human_origin: string;
  lifecycle_qualified: boolean;
  /** A download's payload digest (self-hosted-update.ts payloadDigest), which
   * the server computes from its own files; null when run from a checkout. */
  payload_sha256: string | null;
}
/** A published `multiverse-server` download (`server/release.json`, written
 * by `scripts/server-release.mjs publish`). `build` is the commit it was built
 * from and `release` its PackagedBuild.release; the server installs only a
 * newer release, after checking the download against `sha256`. */
export interface ServerRelease {
  build: string;
  release: number;
  url: string;
  sha256: string;
  bytes: number;
}
export type SiteMessage =
  | { type: "request"; id: number; op: RelayOperation; args: Record<string, unknown> }
  | { type: "cancel"; id: number }
  | { type: "ping" }
  /** After every hello: `required` when this site launches no game on the
   * server's exact build; `release` is then the download it offers, if any. */
  | { type: "update"; required: boolean; release: ServerRelease | null };
export type ServerMessage =
  | Hello
  | { type: "response"; id: number; ok: true; result: unknown }
  | { type: "response"; id: number; ok: false }
  /** An open `stream` request (its response says `stream: true`) sends each
   * page as an event, `body` or gzipped `gzip`, then `end`. A site `cancel` stops it. */
  | { type: "event"; id: number; body?: string; gzip?: string }
  | { type: "end"; id: number }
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
    || !validIdentity(h.identity) || !loopbackOrigin(h.human_origin) || typeof h.lifecycle_qualified !== "boolean"
    || !(h.payload_sha256 === null || /^[a-f0-9]{64}$/.test(String(h.payload_sha256)))) return null;
  const { catalog_sha256, profile, engine_build_id, server_build_id } = h.identity;
  return { type: "hello", version: RELAY_VERSION, server_version: h.server_version, platform: h.platform,
    identity: { catalog_sha256, profile, engine_build_id, server_build_id }, human_origin: h.human_origin, lifecycle_qualified: h.lifecycle_qualified,
    payload_sha256: h.payload_sha256 };
}

export const RELEASE_ASSET = "multiverse-server-linux-x64.tar.gz";
/** Downloads come only from this repository's GitHub Releases, over HTTPS. */
const RELEASE_URL = /^https:\/\/github\.com\/joCaldwell\/mtg-ecosystem\/releases\/download\/server-([a-f0-9]{12})\/multiverse-server-linux-x64\.tar\.gz$/;
export function parseRelease(value: unknown): ServerRelease | null {
  const r = value as ServerRelease;
  if (!r || typeof r !== "object" || !/^[a-f0-9]{40}$/.test(String(r.build)) || !/^[a-f0-9]{64}$/.test(String(r.sha256))
    || !Number.isSafeInteger(r.bytes) || r.bytes <= 0 || r.bytes > 512 * 1024 * 1024 || !Number.isSafeInteger(r.release) || r.release <= 0) return null;
  const tag = RELEASE_URL.exec(String(r.url));
  if (!tag || tag[1] !== r.build.slice(0, 12)) return null;
  return { build: r.build, release: r.release, url: r.url, sha256: r.sha256, bytes: r.bytes };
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
