import { randomBytes, createHash } from "node:crypto";
import type { Database } from "./sqlite.ts";
import { type Actor, requireUi, requireAdmin, PermissionError } from "./actor.ts";
import { withTransaction } from "./db.ts";
import { ServiceError, isUniqueViolation } from "./errors.ts";
import { handleProblem } from "./handles.ts";
import { chosenArt, deckAvatar } from "./profile-art.ts";
import { exportDeck } from "./deck/interop.ts";
import { handOverPlaygroups } from "./playgroups.ts";
import { tombstoneComments } from "./comments.ts";

export function accountInfo(db: Database, actor: Actor) {
  requireUi(actor, "manage your account");
  const row = (db.prepare("SELECT id,handle,display_name,name_chosen,is_admin,needs_handle,standing,created_at FROM users WHERE id=? AND deleted_at IS NULL").get(actor.user_id) ?? {}) as { id: number; handle: string; display_name: string; name_chosen: number; is_admin: number; needs_handle: number; standing: "active" | "suspended" | "banned"; created_at: string };
  if (!row.id) throw new ServiceError("Account not found", 404);
  const admins = (db.prepare("SELECT count(*) n FROM users WHERE is_admin=1 AND deleted_at IS NULL").get() as { n: number }).n;
  return {
    ...row,
    banner: chosenArt(db, row.id, "banner"),
    avatar: chosenArt(db, row.id, "avatar"),
    default_avatar: deckAvatar(db, row.id),
    can_delete: !row.is_admin || admins > 1,
    deletion_reason: row.is_admin && admins === 1 ? "The last administrator cannot delete their account: someone must remain to manage invites and jobs." : null,
  };
}
export function chooseHandle(db: Database, actor: Actor, handle: string) {
  requireUi(actor, "choose your handle");
  if (!accountInfo(db,actor).needs_handle) throw new PermissionError("Handles can only be chosen during first-run setup");
  const problem = handleProblem(handle);
  if (problem) throw new ServiceError(problem);
  try { db.prepare("UPDATE users SET handle=?,needs_handle=0 WHERE id=?").run(handle, actor.user_id); }
  catch (e) { if (isUniqueViolation(e)) throw new ServiceError("That handle is already taken.", 409); throw e; }
  return accountInfo(db, actor);
}
export function createInvite(db: Database, actor: Actor) {
  requireUi(actor, "create invites"); requireAdmin(db, actor, "create invites");
  const code = randomBytes(24).toString("base64url");
  db.prepare("INSERT INTO invites(code,created_by) VALUES(?,?)").run(code, actor.user_id);
  return { code };
}
export function adminInfo(db: Database, actor: Actor) {
  requireUi(actor, "manage this service"); requireAdmin(db, actor, "manage this service");
  return {
    invites: db.prepare("SELECT code,created_at,used_at FROM invites WHERE created_by=? ORDER BY created_at DESC").all(actor.user_id) as { code: string; created_at: string; used_at: string | null }[],
    users: (db.prepare("SELECT count(*) n FROM users WHERE deleted_at IS NULL").get() as { n: number }).n,
    open_reports: (db.prepare("SELECT count(DISTINCT target_id) n FROM reports WHERE resolved_at IS NULL").get() as { n: number }).n,
    database_bytes: (db.prepare("PRAGMA page_count").get() as { page_count: number }).page_count * (db.prepare("PRAGMA page_size").get() as { page_size: number }).page_size,
  };
}

const quote = (s: string) => `"${s.replaceAll('"', '""')}"`;
// All global tables are explicit. Unknown tables must lead to a tenant root
// through a real FK or known principal column; otherwise lifecycle fails closed.
const globals = new Set(["cards", "printing_catalog", "card_names", "token_catalog", "card_token_links", "card_prices", "card_prices_staging", "meta", "jwks", "oauthResource", "oauthClientAssertion", "signup_intents", "sqlite_sequence", "game_stop_jobs", "game_server_pairings",
  // Moderation records (§19.6) outlive the accounts they name; banned sign-ins are digests only.
  "moderation_log", "banned_identities", "moderation_targets"]);
const isIndex = (name: string) => /^(cards_fts|memories_fts)(_|$)/.test(name);
const secretColumns = new Set(["token", "token_hash", "clientSecret", "password", "accessToken", "refreshToken", "idToken", "privateKey", "rotationReplayResponse", "key_hash", "code_hash",
  // A reader's salted hash in deck_views: the same all day across decks, so an export would link one reader's visits.
  "viewer",
  // A game's other seats: a hash of every deck in it, and a board with every hand.
  "input_hash", "board_json"]);

/** Secrets under a name other tables use for something exportable. */
const secretIn: Record<string, readonly string[]> = { game_lobbies: ["code"] };
/** Others still see this seat, so its own foreign key and trigger clear it (db.ts). */
const clearedByKey = new Set(["game_people"]);

type Scope = { table: string; where: string };
/** Inventory derived from sqlite_master/FKs, also used by lifecycle tests.
 * Binds :uid and :aid, never interpolates a principal into SQL. */
export function accountScopes(db: Database): Scope[] {
  const names = (db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as { name: string }[]).map(x => x.name).filter(x => !globals.has(x) && !isIndex(x));
  const scopes = new Map<string, string>([["users", "id=:uid"], ["user", "id=:aid"], ["verification", "0"],
    // Playing together: one's own lobbies and seats. Who was removed from a lobby is nobody's to read.
    ["game_lobbies", "user_id=:uid"], ["lobby_seats", "user_id=:uid"], ["game_people", "user_id=:uid"], ["lobby_removed", "0"]]);
  const visit = (name: string, visiting = new Set<string>()): string | undefined => {
    if (scopes.has(name)) return scopes.get(name);
    if (visiting.has(name) || globals.has(name) || isIndex(name)) return undefined;
    const next = new Set(visiting).add(name);
    const columns = db.prepare(`PRAGMA table_info(${quote(name)})`).all() as { name: string }[];
    const owner = columns.find(c=>c.name === "user_id") ?? columns.find(c=>c.name === "created_by");
    const parts = owner ? [`${quote(owner.name)}=:uid`] : [];
    if (columns.some(c => c.name === "userId")) parts.push('"userId"=:aid');
    // A direct tenant key is authoritative. Tables without one inherit through
    // their FK (deck children, OAuth client-resource links, memory card links).
    if (!parts.length) {
      const groups = new Map<number, { id:number; seq:number; table:string; from:string; to:string }[]>();
      for (const fk of db.prepare(`PRAGMA foreign_key_list(${quote(name)})`).all() as { id:number; seq:number; table:string; from:string; to:string }[]) {
        const group=groups.get(fk.id) ?? []; group.push(fk); groups.set(fk.id,group);
      }
      for (const group of groups.values()) {
        // Attribution FKs (including author_token_id) never confer ownership.
        if(group.some(f=>/^(author_|actor_)/.test(f.from) || f.from === "used_by"))continue;
        group.sort((a,b)=>a.seq-b.seq);
        const parent=visit(group[0].table,next);
        // Composite FKs are one relation. Matching their columns separately
        // would select other tenants who happen to use the same oracle_id.
        if(parent && group[0].table !== "users") parts.push(`(${group.map(f=>quote(f.from)).join(",")}) IN (SELECT ${group.map(f=>quote(f.to)).join(",")} FROM ${quote(group[0].table)} WHERE ${parent})`);
      }
    }
    if (!parts.length) return undefined;
    const where = parts.map(p => `(${p})`).join(" OR "); scopes.set(name, where); return where;
  };
  return names.map(table => {
    const where = visit(table);
    if (!where) throw new Error(`Account lifecycle has no classification for table ${table}`);
    return { table, where };
  });
}
function relatedVerification(db: Database, authId: string) {
  const contains = (v: unknown): boolean => v === authId || (v !== null && typeof v === "object" && Object.values(v).some(contains));
  return (db.prepare("SELECT id,identifier,value FROM verification").all() as { id: string; identifier: string; value: string }[]).filter(r => {
    if (r.identifier === authId) return true;
    try { return contains(JSON.parse(r.value)); } catch { return false; }
  });
}
function ownedRows(db: Database, actor: Actor) {
  const user = db.prepare("SELECT auth_id FROM users WHERE id=?").get(actor.user_id) as { auth_id: string | null };
  const params = { uid: actor.user_id, aid: user.auth_id ?? "" };
  // SQLite permits extra named params only when explicitly configured.
  const rows = Object.fromEntries(accountScopes(db).map(({ table, where }) => {
    const q = db.prepare(`SELECT * FROM ${quote(table)} WHERE ${where}`); q.setAllowUnknownNamedParameters(true);
    return [table, q.all(params) as Record<string, any>[]];
  }));
  rows.verification = user.auth_id ? relatedVerification(db, user.auth_id) : [];
  rows.memories_fts = db.prepare("SELECT rowid,* FROM memories_fts WHERE memory_id IN (SELECT id FROM memories WHERE user_id=?)").all(actor.user_id) as Record<string, any>[];
  return rows;
}
/** `sharedGame`: the owner's view of a game with other people in it, which is all of it that leaves the site. */
export function exportAccount(db: Database, actor: Actor, sharedGame?: (actor: Actor, id: string) => unknown) {
  accountInfo(db, actor);
  const rows = ownedRows(db, actor);
  const tables = Object.fromEntries(Object.entries(rows).map(([table, data]) => [table, data.map(row => Object.fromEntries(
    Object.entries(row).filter(([key]) => !secretColumns.has(key) && !secretIn[table]?.includes(key))
      .map(([key, value]) => [key, value instanceof Uint8Array ? Buffer.from(value).toString("base64") : value]),
  ))]));
  // Verification payloads are opaque OAuth codes/state and may contain tokens.
  tables.verification = rows.verification.map(({ id, identifier }) => ({ id, identifier }));
  // A game's record holds every deck in it; its player takes away their own.
  tables.game_launches = tables.game_launches!.map(row => {
    if (row.shared) return { id: row.id, user_id: row.user_id, title: row.title, shared: 1, game: sharedGame?.(actor, String(row.id)) ?? null };
    const { deck, state, outcome, created_at, updated_at, completed_at } = JSON.parse(String(row.record_json));
    // Asking to launch again with a request's id would confirm a guessed lineup.
    const { request_id: _, ...rest } = row;
    return { ...rest, record_json: JSON.stringify({ deck, state, outcome, created_at, updated_at, completed_at }) };
  });
  // One's own record of a game, without the account numbers its other seats are looked up by.
  const finishedGames = new Set(tables.game_records!.filter(row => row.done_at !== null).map(row => row.game_id));
  tables.game_replays = tables.game_replays!.filter(row => finishedGames.has(row.game_id));
  tables.game_records = tables.game_records!.map(row => ({ ...row, facts: JSON.stringify(JSON.parse(String(row.facts)), (key, value) => key === "person" ? undefined : value) }));
  // As do a match's registered decks.
  tables.game_matches = tables.game_matches!.map(({ request_id: _, registered, ...row }) => ({ ...row, registered: JSON.stringify(JSON.parse(String(registered)).slice(0, 1)) }));
  return { exported_at: new Date().toISOString(), tables, decks: (db.prepare("SELECT id,name FROM decks WHERE user_id=?").all(actor.user_id) as { id: number; name: string }[]).map(d => ({ ...d, archidekt: exportDeck(db, actor, d.id, { includeMaybe: true }).text })) };
}
export function deleteAccount(db: Database, actor: Actor, handle: string): void {
  const info = accountInfo(db, actor);
  if (handle !== info.handle) throw new ServiceError("Type your handle to confirm deletion");
  if (!info.can_delete) throw new PermissionError(info.deletion_reason!);
  withTransaction(db, () => {
    // A playgroup outlives its owner when anyone else is in it (§19.8).
    handOverPlaygroups(db, actor.user_id);
    tombstoneComments(db, actor.user_id);
    const rows = ownedRows(db, actor);
    // Authorship is not ownership. Preserve other tenants' records and spent
    // invites, replacing deleted principals with a non-login tombstone.
    for(const {table} of accountScopes(db)) {
      const columns=db.prepare(`PRAGMA table_info(${quote(table)})`).all() as {name:string}[];
      for(const column of ["author_user_id","actor_user_id","used_by"])if(columns.some(c=>c.name===column) && db.prepare(`SELECT 1 FROM ${quote(table)} WHERE ${quote(column)}=?`).get(actor.user_id)) {
        db.prepare("INSERT OR IGNORE INTO users(id,handle,display_name,deleted_at) VALUES(0,'deleted_account','Deleted account',datetime('now'))").run();
        const labelColumns=column==="author_user_id"?["author","author_label"]:column==="actor_user_id"?["actor","actor_label"]:[];
        const anonymize=columns.filter(c=>labelColumns.includes(c.name)).map(c=>`,${quote(c.name)}='Deleted account'`).join("");
        const extra=anonymize+columns.filter(c=>["author_token_id","author_oauth_client_id"].includes(c.name)).map(c=>`,${quote(c.name)}=NULL`).join("");
        db.prepare(`UPDATE ${quote(table)} SET ${quote(column)}=0${extra} WHERE ${quote(column)}=?`).run(actor.user_id);
      }
    }
    // Other users' forks keep their lineage (§18.4), but no longer name the
    // deleted account or its deck; their link already answers 404.
    const forks = `SELECT id FROM decks WHERE user_id!=? AND (parent_owner_handle=? COLLATE NOCASE
      OR parent_slug IN (SELECT slug FROM decks WHERE user_id=? AND slug IS NOT NULL))`;
    const source = [actor.user_id, info.handle, actor.user_id] as const;
    db.prepare(`UPDATE log SET summary='Forked from a deleted deck'
      WHERE deck_id IN (${forks}) AND kind='edit' AND revision=0
        AND summary=(SELECT 'Forked from ' || parent_owner_handle || '/' || parent_name FROM decks WHERE id=log.deck_id)`).run(...source);
    // Old command responses can contain both the byline and the original log.
    // Keep the retry key so a replay cannot accidentally create another fork.
    db.prepare(`WITH copies AS (SELECT id, user_id, parent_owner_handle FROM decks WHERE id IN (${forks}))
      UPDATE command_receipts SET result_json=NULL
      WHERE user_id IN (SELECT user_id FROM copies) AND result_json IS NOT NULL AND EXISTS (
        SELECT 1 FROM json_each(result_json, '$.command.deck_ids') affected
        JOIN copies d ON d.id = affected.value AND d.user_id = command_receipts.user_id
        WHERE instr(result_json, d.parent_owner_handle) > 0
      )`).run(...source);
    db.prepare(`UPDATE decks SET parent_owner_handle='deleted_account', parent_name='a deleted deck'
      WHERE id IN (${forks})`).run(...source);
    // Remove referencing rows before parents, handling self references through
    // deferred FK checking inside this transaction. Never disable FK checks.
    db.exec("PRAGMA defer_foreign_keys=ON");
    for (const row of rows.memories_fts) db.prepare("DELETE FROM memories_fts WHERE rowid=?").run(row.rowid);
    const tables = Object.keys(rows).filter(t => t !== "memories_fts" && !clearedByKey.has(t));
    // Snapshot PKs first: parent cascades must not change later predicates.
    for (const table of tables) {
      const keys = (db.prepare(`PRAGMA table_info(${quote(table)})`).all() as { name: string; pk: number }[]).filter(x => x.pk).sort((a,b) => a.pk - b.pk);
      for (const row of rows[table]) db.prepare(`DELETE FROM ${quote(table)} WHERE ${keys.map(k => `${quote(k.name)}=?`).join(" AND ")}`).run(...keys.map(k => row[k.name]));
    }
    // Clear intents for an invite removed by this deletion, without storing
    // the plaintext code in the ticket table.
    for (const invite of rows.invites) db.prepare("DELETE FROM signup_intents WHERE code_hash=?").run(createHash("sha256").update(invite.code).digest("hex"));
    if (db.prepare("PRAGMA foreign_key_check").get()) throw new Error("Account deletion left a foreign key reference");
  });
}

/** Connected grants, including clients that have not made their first tool call. */
export function connectedClients(db:Database,actor:Actor) {
  requireUi(actor,"manage OAuth connections");
  return db.prepare(`SELECT c.clientId client_id,c.name label,u.last_used_at FROM oauthConsent g JOIN users p ON p.auth_id=g.userId JOIN oauthClient c ON c.clientId=g.clientId LEFT JOIN oauth_usage u ON u.user_id=p.id AND u.client_id=c.clientId WHERE p.id=?`).all(actor.user_id) as {client_id:string;label:string|null;last_used_at:string|null}[];
}
export function disconnectClient(db:Database,actor:Actor,clientId:string) {
  requireUi(actor,"disconnect OAuth clients");
  const principal=db.prepare("SELECT auth_id FROM users WHERE id=? AND deleted_at IS NULL").get(actor.user_id) as {auth_id:string}|undefined;
  if(!principal || !connectedClients(db,actor).some(c=>c.client_id===clientId))throw new ServiceError("Connection not found",404);
  withTransaction(db,()=>{
    for(const table of ["oauthConsent","oauthRefreshToken","oauthAccessToken"])db.prepare(`DELETE FROM ${quote(table)} WHERE userId=? AND clientId=?`).run(principal.auth_id,clientId);
    for(const row of relatedVerification(db,principal.auth_id)) {
      const contains=(v:unknown):boolean=>v===clientId || (v!==null && typeof v==="object" && Object.values(v).some(contains));
      try{if(contains(JSON.parse(row.value)))db.prepare("DELETE FROM verification WHERE id=?").run(row.id);}catch{}
    }
    db.prepare("INSERT INTO user_settings(user_id,key,value) VALUES(?,?,?) ON CONFLICT(user_id,key) DO UPDATE SET value=excluded.value").run(actor.user_id,"oauth:revoked:"+clientId,String(Math.floor(Date.now()/1000)));
    db.prepare("DELETE FROM oauth_usage WHERE user_id=? AND client_id=?").run(actor.user_id,clientId);
  });
  return {ok:true};
}
