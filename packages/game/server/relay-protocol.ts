// Messages between the site and a self-hosted server over the relay
// WebSocket (docs/self-hosted-server.md). Every message is one JSON text
// frame. The site asks; the server performs NativeGameAdapter operations on
// its own machine and answers. The site runs no game logic.
import { parseSeatBootstrap } from "@multiverse/game-server-sdk";
import type { GameIdentity, GameOpeningReads, HumanSeatResult, NativeGameAdapter, SeatCall, SeatChange, SeatChanged, SeatMode, SeatPlayer } from "../shared/contracts.ts";

export const RELAY_VERSION = 1;
export const RELAY_LIMITS = {
  /** Largest message either side accepts. A proxy reply carries at most
   * 8 MiB of native JSON, which JSON string escaping can grow. */
  message_bytes: 20 * 1024 * 1024,
  /** Requests the site may have outstanding on one connection, and beside them
   * browsers' held polls: everybody at a table keeps one open. */
  pending: 32,
  held: 32,
  /** Inbound frames per second the site accepts from one connection,
   * replies to its own pending requests excepted (server-relay.ts). */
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
export type RelayOperation = "admit" | "check_board" | "branch" | "ensure" | "claim" | "status" | "stop" | "proxy" | "bootstrap" | "open" | "board" | "last_answer" | "seat";
export const OPERATIONS: readonly RelayOperation[] = ["admit", "check_board", "branch", "ensure", "claim", "status", "stop", "proxy", "bootstrap", "open", "board", "last_answer", "seat"];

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
  /** After hello and on retry: `required` when this site launches no game on the
   * server's exact build; `release` is then the download it offers, if any. */
  | { type: "update"; required: boolean; release: ServerRelease | null; waiting_for_games: boolean };
/** Recovery cannot create a new match in place of a missing one. */
export class MissingMatch extends Error {}
export type ServerMessage =
  | Hello
  | { type: "response"; id: number; ok: true; result: unknown }
  | { type: "response"; id: number; ok: false; result?: "missing_match" }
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
export function validRemoteSeat(bytes: string, game: SeatCall, humanOrigin: string): boolean {
  try {
    const seat = parseSeatBootstrap(bytes);
    return seat.viewer === game.seat && seat.match_id === game.id && seat.server_origin === humanOrigin && seat.engine_build_id === game.identity.engine_build_id
      && seat.server_build_id === game.identity.server_build_id;
  } catch { return false; }
}

const PLAYERS: readonly unknown[] = ["person", "bot", "passive"] satisfies SeatMode[];
export const validSeatPlayer = (value: unknown): value is SeatPlayer => {
  const seat = value as SeatPlayer | null;
  return typeof seat === "object" && seat !== null && PLAYERS.includes(seat.player) && Number.isSafeInteger(seat.changes) && seat.changes >= 0;
};
export function validSeatChange(value: unknown): value is SeatChange {
  const change = value as SeatChange | null;
  return typeof change === "object" && change !== null && validSeatPlayer({ player: change.to, changes: change.changes })
    && (change.waiting_since === null || Number.isSafeInteger(change.waiting_since) && change.waiting_since >= 0);
}
/** What a host answered to a change; anything else says nothing about the seat. */
export function seatChanged(value: unknown): SeatChanged {
  const { state, player, changes } = (value ?? {}) as SeatChanged;
  if (!["changed", "stale", "out", "over", "stopped"].includes(state) || !validSeatPlayer({ player, changes })) throw new Error("Invalid seat answer");
  return { state, player, changes };
}

/** Size-bounded check of raw opening wire payloads before site release. */
export function validOpeningReads(value: unknown): value is GameOpeningReads {
  if (!value || typeof value !== "object") return false;
  const v = value as GameOpeningReads;
  if (typeof v.client_config !== "string" || v.client_config.length === 0 || Buffer.byteLength(v.client_config) > 4096) return false;
  // A resume carries the facts of every card on the table; one past this is read from the host instead.
  return typeof v.resume === "string" && v.resume.length > 0 && Buffer.byteLength(v.resume) <= 2 * 1024 * 1024;
}

/** Collect one seat's bootstrap and, when proxy reads are available on the
 * host, the initial session wire payloads at loopback speed. Falls back to
 * bootstrap alone when any opening read is unavailable. */
export async function collectOpening(adapter: NativeGameAdapter, game: SeatCall, signal: AbortSignal): Promise<HumanSeatResult> {
  const bootstrap_file = await adapter.humanBootstrap(game, signal);
  if (!adapter.proxy) return { bootstrap_file };
  let seat: ReturnType<typeof parseSeatBootstrap>;
  try { seat = parseSeatBootstrap(bootstrap_file); } catch { return { bootstrap_file }; }
  if (seat.viewer !== game.seat || seat.match_id !== game.id) return { bootstrap_file };
  const authorization = `Bearer ${seat.capability}`;
  const openingSignal = AbortSignal.any([signal, AbortSignal.timeout(1_500)]);
  try {
    const [configReply, resumeReply] = await Promise.all([
      adapter.proxy({ ...game, request: { method: "GET", path: "/client-config.json", body: "", authorization: "" } }, openingSignal),
      adapter.proxy({ ...game, request: { method: "GET", path: `/v1/matches/${game.id}/resume`, body: "", authorization } }, openingSignal),
    ]);
    if (configReply.status !== 200 || resumeReply.status !== 200) return { bootstrap_file };
    let resumeBody = resumeReply.body;
    try {
      const parsedResume = JSON.parse(resumeBody) as { state?: { status?: unknown }; next?: unknown };
      if (parsedResume?.state?.status === "pending" && typeof parsedResume.next === "string" && /^\d+$/.test(parsedResume.next)) {
        const page = await adapter.proxy({ ...game, request: { method: "GET", path: `/v1/matches/${game.id}/events?after=${parsedResume.next}&limit=32&wait_ms=1000`, body: "", authorization } }, openingSignal);
        if (page.status === 200) {
          const refreshed = await adapter.proxy({ ...game, request: { method: "GET", path: `/v1/matches/${game.id}/resume`, body: "", authorization } }, openingSignal);
          if (refreshed.status === 200) resumeBody = refreshed.body;
        }
      }
    } catch { /* fall back to original resume payload */ }
    const opening: GameOpeningReads = { client_config: configReply.body, resume: resumeBody };
    return validOpeningReads(opening) ? { bootstrap_file, opening } : { bootstrap_file };
  } catch {
    return { bootstrap_file };
  }
}
