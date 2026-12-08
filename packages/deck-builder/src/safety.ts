// Community safety (contract §19): blocking, reports, the admin queue and its
// actions, account standing and hourly action limits. Later social features
// (comments, invites, seating) call isBlocked, spendAction and report
// rather than adding their own. Every user action here is UI-only (§19.3).

import { createHash } from "node:crypto";
import type { Database } from "./sqlite.ts";
import { type Actor, PermissionError, requireAdmin, requireUi } from "./actor.ts";
import { withTransaction } from "./db.ts";
import { AppError, ServiceError } from "./errors.ts";

// ---------- standing ----------

export type Standing = "active" | "suspended" | "banned";

/** A suspended account reads, exports and deletes itself, and writes nothing else (§19.6). */
export function requireWritable(db: Database, actor: Actor): void {
  const row = db.prepare("SELECT standing FROM users WHERE id = ?").get(actor.user_id) as { standing: Standing } | undefined;
  if (row && row.standing !== "active")
    throw new PermissionError("Your account is read-only while it is suspended. You can still read, export and delete it. To appeal, write to the contact address in the privacy policy.");
}

// ---------- action limits (§19.5) ----------

const HOUR = 3_600_000, DAY = 86_400_000;
/** Per account per hour: [established, under 24 hours old]. */
export const ACTION_LIMITS = {
  report: { name: "reports", caps: [10, 3] },
  block: { name: "blocks", caps: [30, 10] },
  deck: { name: "new decks", caps: [100, 20] },
  publish: { name: "decks shared", caps: [60, 10] },
  playgroup: { name: "new playgroups", caps: [10, 2] },
  post: { name: "posts", caps: [60, 10] },
  comment: { name: "comments", caps: [60, 10] },
  suggestion: { name: "suggestions", caps: [20, 3] },
  invite: { name: "invites", caps: [30, 5] },
  link: { name: "invite links", caps: [20, 3] },
} as const;
export type ActionKind = keyof typeof ACTION_LIMITS;

export class ActionLimitError extends AppError {
  readonly retryAfter: number;
  constructor(message: string, retryAfter: number) { super(message, 429); this.retryAfter = retryAfter; }
}

// In memory, like ratelimit.ts: one service instance, reset at restart.
const spent = new WeakMap<Database, Map<string, number[]>>();
/** Counts one action against the account's hourly cap, or refuses it in plain words. */
export function spendAction(db: Database, actor: Actor, kind: ActionKind, now = Date.now()): void {
  const created = db.prepare("SELECT created_at FROM users WHERE id = ?").get(actor.user_id) as { created_at: string } | undefined;
  const young = !created || now - Date.parse(`${created.created_at.replace(" ", "T")}Z`) < DAY;
  const { name, caps } = ACTION_LIMITS[kind], cap = caps[young ? 1 : 0];
  const store = spent.get(db) ?? new Map<string, number[]>(); spent.set(db, store);
  const key = `${kind}:${actor.user_id}`, hits = (store.get(key) ?? []).filter(t => t > now - HOUR);
  store.set(key, hits);
  if (hits.length >= cap) {
    const wait = Math.max(1, Math.ceil((hits[0] + HOUR - now) / 60_000));
    throw new ActionLimitError(`You've reached the limit of ${cap} ${name} an hour${young ? " for accounts less than a day old" : ""}. Try again in ${wait} minute${wait === 1 ? "" : "s"}.`, wait * 60);
  }
  hits.push(now);
}

// ---------- blocking (§19.2) ----------

/** True when `blocker` has blocked `other`. One-way: comments on the
 * blocker's decks and invites to the blocker check this. */
export function isBlocked(db: Database, blocker: number, other: number): boolean {
  return !!db.prepare("SELECT 1 FROM blocks WHERE user_id = ? AND blocked_id = ?").get(blocker, other);
}
/** Seating checks both directions: neither sits with someone they blocked or who blocked them. */
export function blockedEitherWay(db: Database, a: number, b: number): boolean {
  return isBlocked(db, a, b) || isBlocked(db, b, a);
}

function personByHandle(db: Database, handle: string): { id: number; handle: string } {
  const user = db.prepare("SELECT id, handle FROM users WHERE handle = ? AND deleted_at IS NULL AND id > 0").get(String(handle)) as { id: number; handle: string } | undefined;
  if (!user) throw new ServiceError("There is no one with that handle", 404);
  return user;
}

export function blockUser(db: Database, actor: Actor, handle: string) {
  requireUi(actor, "block someone");
  const other = personByHandle(db, handle);
  if (other.id === actor.user_id) throw new ServiceError("You can't block yourself");
  if (!isBlocked(db, actor.user_id, other.id)) {
    spendAction(db, actor, "block");
    db.prepare("INSERT OR IGNORE INTO blocks(user_id, blocked_id) VALUES (?, ?)").run(actor.user_id, other.id);
  }
  return { blocked: listBlocked(db, actor) };
}

export function unblockUser(db: Database, actor: Actor, handle: string) {
  requireUi(actor, "unblock someone");
  db.prepare("DELETE FROM blocks WHERE user_id = ? AND blocked_id = (SELECT id FROM users WHERE handle = ?)").run(actor.user_id, String(handle));
  return { blocked: listBlocked(db, actor) };
}

// Handles only: a display name is often a provider's real name, which a
// profile shows only once its owner shares a deck (§18.3).
export function listBlocked(db: Database, actor: Actor): Array<{ handle: string; since: string }> {
  requireUi(actor, "see who you blocked");
  return db.prepare(`SELECT u.handle, b.created_at AS since FROM blocks b JOIN users u ON u.id = b.blocked_id
    WHERE b.user_id = ? ORDER BY b.created_at DESC, u.handle`).all(actor.user_id) as Array<{ handle: string; since: string }>;
}

// ---------- reports (§19.6) ----------

/** What a report can name. The kind is checked here, not by the schema, so
 * player (after a game) adds a line, not a migration. */
export const REPORT_KINDS = ["deck", "profile", "post", "playgroup", "comment"] as const;
export type ReportKind = (typeof REPORT_KINDS)[number];
export const REPORT_REASONS = ["hate", "harassment", "sexual", "spam", "other"] as const;
/** Distinct reporters whose open reports hide content until an admin reviews it. */
export const HIDE_THRESHOLD = 3;

/** SQL true when a deck is withheld from everyone but its owner and admins:
 * the deck or its owner's profile is hidden, or the owner is banned. */
export function withheldSql(deck: string, user: string): string {
  return `(${user}.standing = 'banned' OR EXISTS (SELECT 1 FROM moderation_targets m WHERE m.hidden_at IS NOT NULL
    AND ((m.kind = 'deck' AND m.ref = ${deck}.id) OR (m.kind = 'profile' AND m.ref = ${user}.id))))`;
}
/** A profile withheld from everyone but its owner and admins. */
export function profileWithheld(db: Database, userId: number): boolean {
  return !!db.prepare(`SELECT 1 FROM users u WHERE u.id = ? AND (u.standing = 'banned'
    OR EXISTS (SELECT 1 FROM moderation_targets m WHERE m.kind = 'profile' AND m.ref = u.id AND m.hidden_at IS NOT NULL))`).get(userId);
}
export function deckWithheld(db: Database, deckId: number): boolean {
  return !!db.prepare(`SELECT 1 FROM decks d JOIN users u ON u.id = d.user_id WHERE d.id = ? AND ${withheldSql("d", "u")}`).get(deckId);
}
/** SQL true when users `a` and `b` (SQL expressions) share a playgroup. */
export function sharedGroupSql(a: string, b: string): string {
  return `EXISTS (SELECT 1 FROM playgroup_members x JOIN playgroup_members y ON y.playgroup_id = x.playgroup_id WHERE x.user_id = ${a} AND y.user_id = ${b})`;
}
/** SQL true when someone other than the owner may read deck `deck` by its
 * link (§18.2): Unlisted and Public decks, and Playgroups decks for a viewer
 * who shares a playgroup with the owner and whom the owner has not blocked.
 * `viewer` is a user id expression, or NULL when signed out. */
export function linkReadableSql(deck: string, viewer: string): string {
  return `(${deck}.visibility IN ('unlisted','public') OR (${deck}.visibility = 'playgroups' AND ${sharedGroupSql(viewer, `${deck}.user_id`)}
    AND NOT EXISTS (SELECT 1 FROM blocks k WHERE k.user_id = ${deck}.user_id AND k.blocked_id = ${viewer})))`;
}
export function isAdmin(db: Database, actor: Actor | null): boolean {
  return !!actor && !!db.prepare("SELECT 1 FROM users WHERE id = ? AND is_admin = 1 AND deleted_at IS NULL").get(actor.user_id);
}

type Target = { kind: ReportKind; ref: number; user_id: number };
/** A report names a deck by its link, a person by handle, or a playgroup or
 * one of its posts by id; each must be someone else's and readable by the reporter. */
function resolveTarget(db: Database, actor: Actor, input: { kind?: unknown; slug?: unknown; handle?: unknown; id?: unknown }): Target {
  if (input.kind === "deck") {
    const deck = db.prepare(`SELECT d.id, d.user_id FROM decks d JOIN users u ON u.id = d.user_id
      WHERE d.slug = :slug AND ${linkReadableSql("d", ":viewer")} AND u.deleted_at IS NULL AND NOT ${withheldSql("d", "u")}`).get({ slug: String(input.slug ?? ""), viewer: actor.user_id }) as { id: number; user_id: number } | undefined;
    if (!deck) throw new ServiceError("There is no shared deck at that link", 404);
    return { kind: "deck", ref: deck.id, user_id: deck.user_id };
  }
  if (input.kind === "profile") {
    const user = personByHandle(db, String(input.handle ?? ""));
    return { kind: "profile", ref: user.id, user_id: user.id };
  }
  // Only members read a playgroup's name and posts, so only they report them.
  if (input.kind === "playgroup") {
    const group = db.prepare(`SELECT g.id, g.user_id FROM playgroups g JOIN playgroup_members m ON m.playgroup_id = g.id AND m.user_id = ?
      WHERE g.id = ?`).get(actor.user_id, Number(input.id)) as { id: number; user_id: number } | undefined;
    if (!group) throw new ServiceError("There is no playgroup of yours with that id", 404);
    return { kind: "playgroup", ref: group.id, user_id: group.user_id };
  }
  if (input.kind === "post") {
    const post = db.prepare(`SELECT p.id, p.user_id FROM playgroup_posts p JOIN playgroup_members m ON m.playgroup_id = p.playgroup_id AND m.user_id = ?
      WHERE p.id = ?`).get(actor.user_id, Number(input.id)) as { id: number; user_id: number } | undefined;
    if (!post) throw new ServiceError("There is no post with that id in your playgroups", 404);
    return { kind: "post", ref: post.id, user_id: post.user_id };
  }
  // A comment is reported by someone who reads it: on a deck they own or read by its link.
  if (input.kind === "comment") {
    const comment = db.prepare(`SELECT c.id, c.user_id FROM deck_comments c JOIN decks d ON d.id = c.deck_id JOIN users u ON u.id = d.user_id
      WHERE c.id = :id AND c.user_id > 0 AND (d.user_id = :viewer OR (${linkReadableSql("d", ":viewer")} AND u.deleted_at IS NULL AND NOT ${withheldSql("d", "u")}
        AND NOT EXISTS (SELECT 1 FROM comments_off o WHERE o.deck_id = d.id)))`).get({ id: Number(input.id), viewer: actor.user_id }) as { id: number; user_id: number } | undefined;
    if (!comment) throw new ServiceError("There is no comment with that id on a deck you can read", 404);
    return { kind: "comment", ref: comment.id, user_id: comment.user_id };
  }
  throw new ServiceError(`A report names a ${REPORT_KINDS.join(" or ")}`);
}

/** One report per person per target. Reports from HIDE_THRESHOLD different
 * people hide the target until an admin reviews it. */
export function report(db: Database, actor: Actor, input: { kind?: unknown; slug?: unknown; handle?: unknown; id?: unknown; reason?: unknown; note?: unknown }) {
  requireUi(actor, "report something");
  const target = resolveTarget(db, actor, input);
  if (target.user_id === actor.user_id) throw new ServiceError("You can't report your own deck, profile, playgroup, post or comment");
  if (!REPORT_REASONS.includes(input.reason as never)) throw new ServiceError(`Choose a reason: ${REPORT_REASONS.join(", ")}`);
  const note = String(input.note ?? "").trim();
  if (note.length > 500) throw new ServiceError("Keep the note under 500 characters");
  return withTransaction(db, () => {
    db.prepare("INSERT INTO moderation_targets(kind, ref, user_id) VALUES (?, ?, ?) ON CONFLICT(kind, ref) DO NOTHING").run(target.kind, target.ref, target.user_id);
    const { id } = db.prepare("SELECT id FROM moderation_targets WHERE kind = ? AND ref = ?").get(target.kind, target.ref) as { id: number };
    if (db.prepare("SELECT 1 FROM reports WHERE target_id = ? AND user_id = ?").get(id, actor.user_id)) return { reported: true };
    spendAction(db, actor, "report");
    db.prepare("INSERT INTO reports(target_id, user_id, reason, note) VALUES (?, ?, ?, ?)").run(id, actor.user_id, input.reason as string, note);
    const reporters = (db.prepare("SELECT COUNT(DISTINCT user_id) n FROM reports WHERE target_id = ? AND resolved_at IS NULL AND user_id IS NOT NULL").get(id) as { n: number }).n;
    if (reporters >= HIDE_THRESHOLD) db.prepare("UPDATE moderation_targets SET hidden_at = datetime('now') WHERE id = ? AND hidden_at IS NULL").run(id);
    return { reported: true };
  });
}

/** What the signed-in viewer has done about a shared deck's owner or a profile,
 * so the page offers Unblock and shows Reported instead of asking again. */
export function relations(db: Database, actor: Actor, input: { slug?: string | null; handle?: string | null }) {
  requireUi(actor, "see who you blocked or reported");
  // A deck reads here as it does everywhere: private or withheld ones only for their owner.
  const deck = input.slug ? db.prepare(`SELECT d.id, d.user_id FROM decks d JOIN users u ON u.id = d.user_id
    WHERE d.slug = :slug AND (d.user_id = :viewer OR (${linkReadableSql("d", ":viewer")} AND NOT ${withheldSql("d", "u")}))`).get({ slug: input.slug, viewer: actor.user_id }) as { id: number; user_id: number } | undefined : undefined;
  const person = deck ? deck.user_id : input.handle ? (db.prepare("SELECT id FROM users WHERE handle = ? AND deleted_at IS NULL").get(input.handle) as { id: number } | undefined)?.id : undefined;
  if (person === undefined) throw new ServiceError("There is no one there", 404);
  const reported = (kind: ReportKind, ref: number) => !!db.prepare(`SELECT 1 FROM reports r JOIN moderation_targets m ON m.id = r.target_id
    WHERE m.kind = ? AND m.ref = ? AND r.user_id = ?`).get(kind, ref, actor.user_id);
  return {
    self: person === actor.user_id,
    blocked: isBlocked(db, actor.user_id, person),
    reported_profile: reported("profile", person),
    reported_deck: deck ? reported("deck", deck.id) : false,
  };
}

// ---------- the admin queue and actions (§19.6) ----------

export const MODERATION_ACTIONS = ["dismiss", "hide", "suspend", "ban"] as const;
export type ModerationAction = (typeof MODERATION_ACTIONS)[number];

/** Open reports grouped by what they name, with the reported text itself
 * (an admin reviews it, hidden or not), newest report first. */
export function moderationQueue(db: Database, actor: Actor) {
  requireUi(actor, "review reports"); requireAdmin(db, actor, "review reports");
  const targets = db.prepare(`SELECT m.id, m.kind, m.ref, m.hidden_at, u.handle, u.display_name, u.standing, MAX(r.created_at) AS last_at
    FROM moderation_targets m JOIN reports r ON r.target_id = m.id AND r.resolved_at IS NULL JOIN users u ON u.id = m.user_id
    GROUP BY m.id ORDER BY last_at DESC, m.id DESC`).all() as Array<{ id: number; kind: ReportKind; ref: number; hidden_at: string | null; handle: string; display_name: string; standing: Standing; last_at: string }>;
  const reports = db.prepare(`SELECT r.reason, r.note, r.created_at, COALESCE(u.handle, 'name filter') AS reporter FROM reports r LEFT JOIN users u ON u.id = r.user_id
    WHERE r.target_id = ? AND r.resolved_at IS NULL ORDER BY r.created_at DESC`);
  const deck = db.prepare("SELECT d.name, d.slug, d.visibility, b.thesis FROM decks d LEFT JOIN briefs b ON b.deck_id = d.id WHERE d.id = ?");
  const post = db.prepare("SELECT p.body, g.name AS playgroup FROM playgroup_posts p JOIN playgroups g ON g.id = p.playgroup_id WHERE p.id = ?");
  const group = db.prepare("SELECT name FROM playgroups WHERE id = ?");
  const comment = db.prepare("SELECT c.body, d.name AS deck FROM deck_comments c JOIN decks d ON d.id = c.deck_id WHERE c.id = ?");
  return {
    threshold: HIDE_THRESHOLD,
    targets: targets.map(t => {
      const d = t.kind === "deck" ? deck.get(t.ref) as { name: string; slug: string | null; visibility: string; thesis: string | null } | undefined : undefined;
      return {
        id: t.id, kind: t.kind, hidden: t.hidden_at !== null,
        owner: { handle: t.handle, display_name: t.display_name, standing: t.standing },
        // The reported words; a deleted deck has none left to act on.
        deck: t.kind === "deck" ? d ? { name: d.name, slug: ["unlisted", "public"].includes(d.visibility) ? d.slug : null, thesis: d.thesis ?? "" } : null : undefined,
        // A deleted post or playgroup has none left to act on.
        post: t.kind === "post" ? (post.get(t.ref) as { body: string; playgroup: string } | undefined) ?? null : undefined,
        playgroup: t.kind === "playgroup" ? (group.get(t.ref) as { name: string } | undefined) ?? null : undefined,
        comment: t.kind === "comment" ? (comment.get(t.ref) as { body: string; deck: string } | undefined) ?? null : undefined,
        reports: reports.all(t.id) as Array<{ reason: string; note: string; created_at: string; reporter: string }>,
      };
    }),
  };
}

/** Each action closes the target's open reports and is logged with actor,
 * target, reason and time. Dismiss also lifts an automatic hide. A ban is
 * final here: a later suspend leaves it in place. */
export function moderate(db: Database, actor: Actor, targetId: number, action: ModerationAction, reason: string) {
  requireUi(actor, "act on reports"); requireAdmin(db, actor, "act on reports");
  if (!MODERATION_ACTIONS.includes(action)) throw new ServiceError(`An action is ${MODERATION_ACTIONS.join(", ")}`);
  const why = String(reason ?? "").trim();
  if (!why) throw new ServiceError("Say why, for the log");
  const target = db.prepare("SELECT id, kind, ref, user_id FROM moderation_targets WHERE id = ?").get(targetId) as (Target & { id: number }) | undefined;
  if (!target) throw new ServiceError("That report is no longer open", 404);
  if (target.user_id === actor.user_id && action !== "dismiss") throw new ServiceError("You can't act against your own account");
  withTransaction(db, () => {
    // Dismiss lifts an automatic hide, never one an admin chose earlier.
    if (action === "dismiss") db.prepare(`UPDATE moderation_targets SET hidden_at = NULL WHERE id = ? AND NOT EXISTS (SELECT 1 FROM moderation_log l
      WHERE l.action = 'hide' AND l.target_kind = ? AND l.target_ref = ?)`).run(target.id, target.kind, target.ref);
    if (action === "hide") db.prepare("UPDATE moderation_targets SET hidden_at = COALESCE(hidden_at, datetime('now')) WHERE id = ?").run(target.id);
    if (action === "suspend") setStanding(db, target.user_id, "suspended");
    if (action === "ban") banAccount(db, target.user_id);
    db.prepare("UPDATE reports SET resolved_at = datetime('now') WHERE target_id = ? AND resolved_at IS NULL").run(target.id);
    db.prepare("INSERT INTO moderation_log(actor_user_id, action, target_kind, target_ref, target_user_id, reason) VALUES (?, ?, ?, ?, ?, ?)")
      .run(actor.user_id, action, target.kind, target.ref, target.user_id, why);
  });
  return moderationQueue(db, actor);
}

function setStanding(db: Database, userId: number, standing: Standing) {
  const row = db.prepare("SELECT is_admin FROM users WHERE id = ?").get(userId) as { is_admin: number } | undefined;
  if (!row) throw new ServiceError("That account no longer exists", 404);
  if (row.is_admin) throw new PermissionError("An administrator can't be suspended or banned here");
  db.prepare("UPDATE users SET standing = ? WHERE id = ? AND standing != 'banned'").run(standing, userId);
}

// A banned account's every linked sign-in and its email are remembered as
// digests only, so neither signs in nor makes a new account (§19.6).
export const identityKey = (kind: "account" | "email", value: string) => createHash("sha256").update(`${kind}:${value.toLowerCase()}`).digest("hex");
export const accountKey = (providerId: string, accountId: string) => identityKey("account", `${providerId}:${accountId}`);
export function identityBanned(db: Database, keys: string[]): boolean {
  return keys.some(key => !!db.prepare("SELECT 1 FROM banned_identities WHERE key_hash = ?").get(key));
}
function banAccount(db: Database, userId: number) {
  setStanding(db, userId, "banned");
  const authId = (db.prepare("SELECT auth_id FROM users WHERE id = ?").get(userId) as { auth_id: string | null }).auth_id;
  db.prepare("UPDATE agent_tokens SET revoked_at = datetime('now') WHERE user_id = ? AND revoked_at IS NULL").run(userId);
  if (!authId) return;
  const keys = [
    ...(db.prepare('SELECT "providerId" p, "accountId" a FROM account WHERE "userId" = ?').all(authId) as { p: string; a: string }[]).map(r => accountKey(r.p, r.a)),
    ...(db.prepare('SELECT email FROM "user" WHERE id = ?').all(authId) as { email: string }[]).map(r => identityKey("email", r.email)),
  ];
  for (const key of keys) db.prepare("INSERT OR IGNORE INTO banned_identities(key_hash) VALUES (?)").run(key);
  for (const table of ["session", "oauthAccessToken", "oauthRefreshToken", "oauthConsent"]) db.prepare(`DELETE FROM "${table}" WHERE "userId" = ?`).run(authId);
}
