// Self-hosted game server records and host keys (docs/self-hosted-server.md).
// A key is generated on the server machine and only its SHA-256 reaches this
// service. It authorizes hosting for its owner and nothing else: it never
// resolves to an Actor, so no deck, account or MCP route accepts it.
import { PUBLIC_NAME } from "./handles.ts";
import { createHash, randomBytes, randomInt } from "node:crypto";
import type { Database } from "./sqlite.ts";
import { type Actor, requireUi } from "./actor.ts";
import { withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";

export const SERVER_KEY_PREFIX = "mvh_";
/** `mvh_` + 43 base64url characters (32 random bytes). */
export const SERVER_KEY = /^mvh_[A-Za-z0-9_-]{43}$/;
export interface GameServerRecord { id: string; name: string; platform: string; version: string; created_at: string; last_seen_at: string | null }
export interface GameServerPrincipal { server_id: string; user_id: number }
const PAIRING_MS = 10 * 60_000, MAX_PAIRINGS = 500, MAX_REQUESTER_PAIRINGS = 3, MAX_SERVERS = 10;
// RFC 8628 §6.1: a base-20 consonant user code avoids vowels and look-alikes.
const ALPHABET = "BCDFGHJKLMNPQRSTVWXZ";
const digest = (value: string) => createHash("sha256").update(value).digest("hex");
const columns = "id, name, platform, version, created_at, last_seen_at";

function text(value: unknown, name: string, max: number): string {
  const result = typeof value === "string" ? value.trim() : "";
  if (!result || result.length > max || /[\u0000-\u001f\u007f]/.test(result)) throw new ServiceError(`${name} must contain 1–${max} printable characters`);
  return result;
}
/** "KXRT-4QPM", "kxrt4qpm" and "KXRT 4QPM" name the same pairing. */
export function normalizePairingCode(code: unknown): string | null {
  const value = typeof code === "string" ? code.toUpperCase().replace(/[\s-]/g, "") : "";
  return value.length === 8 && [...value].every(c => ALPHABET.includes(c)) ? `${value.slice(0, 4)}-${value.slice(4)}` : null;
}

/** Unauthenticated: the server machine offers its key hash for approval.
 * `requester` is the caller's network bucket (stored hashed), so one address
 * cannot hold the site-wide pending limit. */
export function createPairing(db: Database, input: { key_sha256: unknown; name: unknown; platform: unknown; version: unknown }, requester: string, now = Date.now()) {
  const keyHash = typeof input.key_sha256 === "string" && /^[a-f0-9]{64}$/.test(input.key_sha256) ? input.key_sha256 : null;
  if (!keyHash) throw new ServiceError("key_sha256 must be a SHA-256 hex digest");
  const name = text(input.name, "Name", 60), platform = text(input.platform, "Platform", 32), version = text(input.version, "Version", 32);
  return withTransaction(db, () => {
    db.prepare("DELETE FROM game_server_pairings WHERE expires_at <= ?").run(now);
    if (db.prepare("SELECT 1 FROM game_servers WHERE key_hash = ?").get(keyHash)) throw new ServiceError("This server is already connected", 409);
    db.prepare("DELETE FROM game_server_pairings WHERE key_hash = ?").run(keyHash);
    const from = digest(requester);
    if ((db.prepare("SELECT count(*) n FROM game_server_pairings WHERE requester = ?").get(from) as { n: number }).n >= MAX_REQUESTER_PAIRINGS) throw new ServiceError("Too many servers are connecting from here. Try again in a few minutes.", 429);
    if ((db.prepare("SELECT count(*) n FROM game_server_pairings").get() as { n: number }).n >= MAX_PAIRINGS) throw new ServiceError("Too many servers are connecting. Try again in a few minutes.", 503);
    for (;;) {
      const raw = Array.from({ length: 8 }, () => ALPHABET[randomInt(ALPHABET.length)]).join("");
      const code = `${raw.slice(0, 4)}-${raw.slice(4)}`;
      if (db.prepare("SELECT 1 FROM game_server_pairings WHERE code_hash = ?").get(digest(code))) continue;
      db.prepare("INSERT INTO game_server_pairings (code_hash, key_hash, name, platform, version, expires_at, requester) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .run(digest(code), keyHash, name, platform, version, now + PAIRING_MS, from);
      return { code, expires_at: now + PAIRING_MS };
    }
  });
}

function pending(db: Database, code: unknown, now: number) {
  const normalized = normalizePairingCode(code);
  const row = normalized ? db.prepare("SELECT code_hash, key_hash, name, platform, version FROM game_server_pairings WHERE code_hash = ? AND expires_at > ?")
    .get(digest(normalized), now) as { code_hash: string; key_hash: string; name: string; platform: string; version: string } | undefined : undefined;
  if (!row) throw new ServiceError("This code has expired or does not exist. Run the server again for a new one.", 404);
  return { ...row, code: normalized! };
}
/** Whether a code names a live pairing; wrong guesses are rate limited. */
export function pairingPending(db: Database, code: unknown, now = Date.now()): boolean {
  const normalized = normalizePairingCode(code);
  return !!normalized && !!db.prepare("SELECT 1 FROM game_server_pairings WHERE code_hash = ? AND expires_at > ?").get(digest(normalized), now);
}
/** What the connect page shows before the owner approves. */
export function pairingDetails(db: Database, actor: Actor, code: unknown, now = Date.now()) {
  requireUi(actor, "connect a server");
  const { name, platform, version, code: normalized } = pending(db, code, now);
  return { code: normalized, name, platform, version, provider: signInProvider(db, actor) };
}
export type PairingDetails = ReturnType<typeof pairingDetails>;
/** The provider the owner signs in with, so the page can say whose account
 * this is. Local mode has no provider accounts. */
function signInProvider(db: Database, actor: Actor): "google" | "discord" | null {
  try {
    const row = db.prepare(`SELECT a.providerId FROM account a JOIN users u ON u.auth_id = a.userId
      WHERE u.id = ? AND a.providerId IN ('google','discord') ORDER BY a.updatedAt DESC LIMIT 1`).get(actor.user_id) as { providerId: "google" | "discord" } | undefined;
    return row?.providerId ?? null;
  } catch { return null; }
}
/** The owner's signed-in UI session approves; the pairing becomes a server. */
export function approvePairing(db: Database, actor: Actor, code: unknown, name: unknown, now = Date.now()): GameServerRecord {
  requireUi(actor, "connect a server");
  const label = text(name, "Name", 60);
  return withTransaction(db, () => {
    const row = pending(db, code, now);
    if ((db.prepare("SELECT count(*) n FROM game_servers WHERE user_id = ?").get(actor.user_id) as { n: number }).n >= MAX_SERVERS)
      throw new ServiceError(`An account can connect at most ${MAX_SERVERS} servers. Remove one first.`, 409);
    const id = randomBytes(16).toString("hex");
    db.prepare("DELETE FROM game_server_pairings WHERE code_hash = ?").run(row.code_hash);
    db.prepare("INSERT INTO game_servers (id, user_id, name, key_hash, platform, version) VALUES (?, ?, ?, ?, ?, ?)")
      .run(id, actor.user_id, label, row.key_hash, row.platform, row.version);
    return db.prepare(`SELECT ${columns} FROM game_servers WHERE id = ?`).get(id) as unknown as GameServerRecord;
  });
}

// Check the owner on both the initial host key exchange and every relay heartbeat.
const eligibleServers = `FROM game_servers s JOIN users u ON u.id = s.user_id
  WHERE u.deleted_at IS NULL AND u.standing != 'banned'`;

/** Host key → principal. Deleted or banned accounts and removed servers fail. */
export function verifyServerKey(db: Database, key: string | undefined): GameServerPrincipal | null {
  if (!key || !SERVER_KEY.test(key)) return null;
  const row = db.prepare(`SELECT s.id, s.user_id ${eligibleServers} AND s.key_hash = ?`)
    .get(digest(key)) as { id: string; user_id: number } | undefined;
  return row ? { server_id: row.id, user_id: row.user_id } : null;
}

/** An existing relay connection loses its authority when the owner is banned. */
export function serverExists(db: Database, id: string): boolean {
  return !!db.prepare(`SELECT 1 ${eligibleServers} AND s.id = ?`).get(id);
}

/** The server machine polls with its key while the owner decides. */
export function pairingState(db: Database, key: string | undefined, now = Date.now()) {
  if (!key || !SERVER_KEY.test(key)) return null;
  const principal = verifyServerKey(db, key);
  if (principal) {
    const row = db.prepare(`SELECT s.name, ${PUBLIC_NAME} AS display_name FROM game_servers s JOIN users u ON u.id = s.user_id WHERE s.id = ?`).get(principal.server_id) as { name: string; display_name: string };
    return { state: "connected" as const, server: { id: principal.server_id, name: row.name }, owner: { display_name: row.display_name } };
  }
  return db.prepare("SELECT 1 FROM game_server_pairings WHERE key_hash = ? AND expires_at > ?").get(digest(key), now) ? { state: "pending" as const } : null;
}
/** Reported on each authenticated connection. */
export function recordServerConnection(db: Database, serverId: string, version: string, now = Date.now()): void {
  db.prepare("UPDATE game_servers SET version = ?, last_seen_at = ? WHERE id = ?").run(version.slice(0, 32), new Date(now).toISOString(), serverId);
}

/** The connection ended; offline servers show when they were last seen. */
export function recordServerDisconnection(db: Database, serverId: string, now = Date.now()): void {
  db.prepare("UPDATE game_servers SET last_seen_at = ? WHERE id = ?").run(new Date(now).toISOString(), serverId);
}

export function listServers(db: Database, actor: Actor): GameServerRecord[] {
  requireUi(actor, "manage servers");
  return db.prepare(`SELECT ${columns} FROM game_servers WHERE user_id = ? ORDER BY created_at, id`).all(actor.user_id) as unknown as GameServerRecord[];
}
/** Only the owner hosts on, renames or removes a server; others see 404. */
export function requireOwnedServer(db: Database, actor: Actor, id: unknown): GameServerRecord {
  requireUi(actor, "use a server");
  const row = typeof id === "string" && /^[a-f0-9]{32}$/.test(id)
    ? db.prepare(`SELECT ${columns} FROM game_servers WHERE id = ? AND user_id = ?`).get(id, actor.user_id) as unknown as GameServerRecord | undefined : undefined;
  if (!row) throw new ServiceError("That server is no longer connected to your account.", 404);
  return row;
}
export function renameServer(db: Database, actor: Actor, id: unknown, name: unknown): GameServerRecord {
  const server = requireOwnedServer(db, actor, id), label = text(name, "Name", 60);
  db.prepare("UPDATE game_servers SET name = ? WHERE id = ? AND user_id = ?").run(label, server.id, actor.user_id);
  return { ...server, name: label };
}
/** Revokes the key with the record. Games on it can no longer be hosted. */
export function removeServer(db: Database, actor: Actor, id: unknown): void {
  const server = requireOwnedServer(db, actor, id);
  db.prepare("DELETE FROM game_servers WHERE id = ? AND user_id = ?").run(server.id, actor.user_id);
}
