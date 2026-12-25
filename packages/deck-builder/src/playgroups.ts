// Playgroups (contract §18.8, §19): small invite-only groups whose members
// read each other's Playgroups decks, see each other online and chat in a
// private group. Every action here is UI-only; agents read Playgroups decks
// through the ordinary deck reads (requireViewableDeck) and nothing else.

import { randomInt } from "node:crypto";
import type { Database } from "./sqlite.ts";
import { type Actor, requireUi } from "./actor.ts";
import { creditedArt, type CardArt } from "./art.ts";
import { avatar } from "./profile-art.ts";
import { withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";
import { containsSlur, reservedHandle } from "./handles.ts";
import { blockedEitherWay, isBlocked, sharedGroupSql, spendAction, withheldSql } from "./safety.ts";

export const MAX_MEMBERS = 20;
/** Invite link defaults and ceilings (Josh, 2026-12-08). */
export const LINK_DEFAULTS = { days: 7, uses: 5 };
const LINK_MAX = { days: 30, uses: MAX_MEMBERS };
export const POST_LENGTH = 1000;
const NAME_LENGTH = 40;
const BASE62 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/** 12 base62 characters, about 71 bits: a link is a bearer secret. */
export const LINK_CODE = /^[0-9A-Za-z]{12}$/;
const WINDOW_SIZE = 60;
const HIDDEN_NAME = "Playgroup";

type GroupRow = { id: number; user_id: number; name: string; banner_oracle_id: string | null; links_off: number; created_at: string };
type Person = { handle: string; avatar: CardArt | null };

// ---------- shared checks ----------

const notFound = () => new ServiceError("There is no playgroup of yours with that id", 404);

function requireMember(db: Database, actor: Actor, groupId: number): GroupRow {
  const group = db.prepare(`SELECT g.* FROM playgroups g JOIN playgroup_members m ON m.playgroup_id = g.id AND m.user_id = ? WHERE g.id = ?`)
    .get(actor.user_id, Number(groupId)) as GroupRow | undefined;
  if (!group) throw notFound();
  return group;
}
function requireOwner(db: Database, actor: Actor, groupId: number, what: string): GroupRow {
  const group = requireMember(db, actor, groupId);
  if (group.user_id !== actor.user_id) throw new ServiceError(`Only the playgroup's owner can ${what}`, 403);
  return group;
}

const memberIds = (db: Database, groupId: number) =>
  (db.prepare("SELECT user_id FROM playgroup_members WHERE playgroup_id = ? ORDER BY joined_at, user_id").all(groupId) as { user_id: number }[]).map(r => r.user_id);
const isMember = (db: Database, groupId: number, userId: number) =>
  !!db.prepare("SELECT 1 FROM playgroup_members WHERE playgroup_id = ? AND user_id = ?").get(groupId, userId);

/** True when the two people share a playgroup (§19.1: presence and suggestions). */
export function sharePlaygroup(db: Database, a: number, b: number): boolean {
  return (db.prepare(`SELECT ${sharedGroupSql("?", "?")} AS shared`).get(a, b) as { shared: number }).shared === 1;
}

/** The one authority on who may suggest changes to a deck (§19.1): a fellow
 * member of one of the owner's playgroups whom the owner has not blocked.
 * Suggestions (proposals.ts suggestChanges) are created only past this check. */
export function requireSuggester(db: Database, actor: Actor, deckId: number): void {
  const deck = db.prepare("SELECT user_id FROM decks WHERE id = ?").get(deckId) as { user_id: number } | undefined;
  if (!deck || deck.user_id === actor.user_id || !sharePlaygroup(db, actor.user_id, deck.user_id) || isBlocked(db, deck.user_id, actor.user_id))
    throw new ServiceError("Only members of the owner's playgroups can suggest changes to this deck", 403);
}

/** A name as §19.4 allows: 1–40 characters, no slur, no staff or brand name. */
function groupName(raw: unknown): string {
  const name = String(raw ?? "").trim().replace(/\s+/g, " ");
  if (!name) throw new ServiceError("Give the playgroup a name");
  if (name.length > NAME_LENGTH) throw new ServiceError(`Keep the name to ${NAME_LENGTH} characters`);
  if (containsSlur(name) || reservedHandle(name.replace(/\s+/g, ""))) throw new ServiceError("That name isn't allowed here. Choose another.");
  return name;
}
function banner(db: Database, oracleId: unknown): string | null {
  if (oracleId == null || oracleId === "") return null;
  const card = db.prepare("SELECT oracle_id, name, image_art_crop, artist FROM cards WHERE oracle_id = ?").get(String(oracleId)) as Parameters<typeof creditedArt>[0] | undefined;
  if (!card || !creditedArt(card)) throw new ServiceError("Choose a card with credited art for the banner");
  return card.oracle_id;
}
function art(db: Database, oracleId: string | null): CardArt | null {
  if (!oracleId) return null;
  const card = db.prepare("SELECT oracle_id, name, image_art_crop, artist FROM cards WHERE oracle_id = ?").get(oracleId) as Parameters<typeof creditedArt>[0] | undefined;
  return card ? creditedArt(card) : null;
}
/** A hidden name (§19.6) reads as "Playgroup" to everyone but its owner. */
function nameFor(db: Database, group: GroupRow, viewer: number): string {
  if (group.user_id === viewer) return group.name;
  return db.prepare("SELECT 1 FROM moderation_targets WHERE kind = 'playgroup' AND ref = ? AND hidden_at IS NOT NULL").get(group.id) ? HIDDEN_NAME : group.name;
}

/** Decks a playgroup reads: Playgroups and Public, not withheld (§19.6). */
const GROUP_DECKS = `d.visibility IN ('playgroups','public') AND d.slug IS NOT NULL AND NOT ${withheldSql("d", "u")}`;

/** Chosen avatar or the newest commander the group can read;
 * no art for someone `hidden` from the viewer by a block. */
function people(db: Database, ids: number[], hidden: Set<number>): Map<number, Person> {
  const handle = db.prepare("SELECT handle FROM users WHERE id = ?");
  return new Map(ids.map(id => [id, {
    handle: (handle.get(id) as { handle: string } | undefined)?.handle ?? "deleted_account",
    avatar: hidden.has(id) ? null : avatar(db, id, "playgroups"),
  }]));
}

// ---------- groups ----------

export function createPlaygroup(db: Database, actor: Actor, input: { name?: unknown; banner_oracle_id?: unknown }) {
  requireUi(actor, "start a playgroup");
  const name = groupName(input.name), oracleId = banner(db, input.banner_oracle_id);
  spendAction(db, actor, "playgroup");
  return withTransaction(db, () => {
    const id = Number(db.prepare("INSERT INTO playgroups(user_id, name, banner_oracle_id) VALUES (?, ?, ?)").run(actor.user_id, name, oracleId).lastInsertRowid);
    db.prepare("INSERT INTO playgroup_members(playgroup_id, user_id) VALUES (?, ?)").run(id, actor.user_id);
    return { id };
  });
}

/** The owner renames, changes the banner, or turns every invite link off or on. */
export function updatePlaygroup(db: Database, actor: Actor, groupId: number, input: { name?: unknown; banner_oracle_id?: unknown; links_off?: unknown }) {
  requireUi(actor, "change a playgroup");
  const group = requireOwner(db, actor, groupId, "change it");
  withTransaction(db, () => {
    if (input.name !== undefined) db.prepare("UPDATE playgroups SET name = ? WHERE id = ?").run(groupName(input.name), group.id);
    if (input.banner_oracle_id !== undefined) db.prepare("UPDATE playgroups SET banner_oracle_id = ? WHERE id = ?").run(banner(db, input.banner_oracle_id), group.id);
    if (input.links_off !== undefined) {
      if (typeof input.links_off !== "boolean") throw new ServiceError("links_off must be true or false");
      db.prepare("UPDATE playgroups SET links_off = ? WHERE id = ?").run(input.links_off ? 1 : 0, group.id);
      // Off ends every link for good; on lets members make new ones.
      if (input.links_off) db.prepare("UPDATE playgroup_links SET revoked_at = datetime('now') WHERE playgroup_id = ? AND revoked_at IS NULL").run(group.id);
    }
  });
  return { members: memberIds(db, group.id) };
}

/** Someone leaves: their posts, links and the mentions they would have read
 * go with them. An owner who leaves hands the group to the longest-standing
 * member; the last to leave ends it. */
function depart(db: Database, groupId: number, userId: number) {
  db.prepare("DELETE FROM playgroup_members WHERE playgroup_id = ? AND user_id = ?").run(groupId, userId);
  db.prepare("DELETE FROM playgroup_posts WHERE playgroup_id = ? AND user_id = ?").run(groupId, userId);
  db.prepare("DELETE FROM playgroup_links WHERE playgroup_id = ? AND created_by = ?").run(groupId, userId);
  db.prepare("DELETE FROM playgroup_invites WHERE playgroup_id = ? AND invited_by = ?").run(groupId, userId);
  db.prepare("DELETE FROM playgroup_mentions WHERE user_id = ? AND post_id IN (SELECT id FROM playgroup_posts WHERE playgroup_id = ?)").run(userId, groupId);
  const [heir] = memberIds(db, groupId);
  if (heir === undefined) db.prepare("DELETE FROM playgroups WHERE id = ?").run(groupId);
  else db.prepare("UPDATE playgroups SET user_id = ? WHERE id = ? AND user_id = ?").run(heir, groupId, userId);
}

export function leavePlaygroup(db: Database, actor: Actor, groupId: number) {
  requireUi(actor, "leave a playgroup");
  const group = requireMember(db, actor, groupId);
  const others = memberIds(db, group.id).filter(id => id !== actor.user_id);
  withTransaction(db, () => depart(db, group.id, actor.user_id));
  return { members: others };
}

export function removeMember(db: Database, actor: Actor, groupId: number, handle: string) {
  requireUi(actor, "remove someone from a playgroup");
  const group = requireOwner(db, actor, groupId, "remove members");
  const user = db.prepare("SELECT id FROM users WHERE handle = ?").get(String(handle)) as { id: number } | undefined;
  if (!user || !isMember(db, group.id, user.id)) throw new ServiceError("They aren't in this playgroup", 404);
  if (user.id === actor.user_id) throw new ServiceError("Leave the playgroup instead");
  const members = memberIds(db, group.id);
  withTransaction(db, () => {
    depart(db, group.id, user.id);
    // Links no longer admit them; only the owner's handle invite does (§18.8).
    db.prepare("INSERT OR IGNORE INTO playgroup_removed(playgroup_id, user_id) VALUES (?, ?)").run(group.id, user.id);
  });
  return { members };
}

/** Before an account is deleted (§19.8): each playgroup it owns passes to the
 * longest-standing other member; one it is alone in is deleted with it. */
export function handOverPlaygroups(db: Database, userId: number) {
  const owned = db.prepare("SELECT id FROM playgroups WHERE user_id = ?").all(userId) as { id: number }[];
  for (const { id } of owned) {
    const heir = memberIds(db, id).find(m => m !== userId);
    if (heir !== undefined) db.prepare("UPDATE playgroups SET user_id = ? WHERE id = ?").run(heir, id);
  }
}

// ---------- invite links ----------

type LinkRow = { id: number; playgroup_id: number; code: string; created_by: number; expires_at: string; max_uses: number; uses: number; revoked_at: string | null };
export type JoinState = "ok" | "member" | "full" | "expired" | "used" | "blocked";

const live = "revoked_at IS NULL AND expires_at > datetime('now') AND uses < max_uses";

/** Unpredictable code for a playgroup or lobby invite. */
export function newLinkCode(): string {
  let code = "";
  for (let i = 0; i < 12; i++) code += BASE62[randomInt(BASE62.length)];
  return code;
}
const linkView = (row: LinkRow) => ({ code: row.code, expires_at: row.expires_at, max_uses: row.max_uses, uses: row.uses });

/** Any member makes a link; it replaces the one they made before. */
export function createLink(db: Database, actor: Actor, groupId: number, input: { days?: unknown; uses?: unknown }) {
  requireUi(actor, "make an invite link");
  const group = requireMember(db, actor, groupId);
  if (group.links_off) throw new ServiceError("The owner has turned invite links off for this playgroup");
  const days = Number(input.days ?? LINK_DEFAULTS.days), uses = Number(input.uses ?? LINK_DEFAULTS.uses);
  if (!Number.isInteger(days) || days < 1 || days > LINK_MAX.days) throw new ServiceError(`A link lasts 1 to ${LINK_MAX.days} days`);
  if (!Number.isInteger(uses) || uses < 1 || uses > LINK_MAX.uses) throw new ServiceError(`A link admits 1 to ${LINK_MAX.uses} people`);
  spendAction(db, actor, "link");
  return withTransaction(db, () => {
    db.prepare(`UPDATE playgroup_links SET revoked_at = datetime('now') WHERE playgroup_id = ? AND created_by = ? AND revoked_at IS NULL`).run(group.id, actor.user_id);
    for (let attempt = 0; ; attempt++) {
      try {
        const id = db.prepare(`INSERT INTO playgroup_links(playgroup_id, code, created_by, expires_at, max_uses)
          VALUES (?, ?, ?, datetime('now', ?), ?)`).run(group.id, newLinkCode(), actor.user_id, `+${days} days`, uses).lastInsertRowid;
        return { link: linkView(db.prepare("SELECT * FROM playgroup_links WHERE id = ?").get(id) as LinkRow) };
      } catch (e) { if (attempt >= 3) throw e; }
    }
  });
}

/** What a link would do for this viewer. A member of the group who has
 * blocked the viewer makes the link read as expired, so a block is never
 * revealed; a block the viewer made is theirs to know about. */
function joinState(db: Database, link: LinkRow, group: GroupRow, viewer: number | null): JoinState {
  if (viewer !== null && isMember(db, group.id, viewer)) return "member";
  const members = memberIds(db, group.id);
  const hidden = !!db.prepare("SELECT 1 FROM moderation_targets WHERE kind = 'playgroup' AND ref = ? AND hidden_at IS NOT NULL").get(group.id);
  const creatorBanned = (db.prepare("SELECT standing FROM users WHERE id = ?").get(link.created_by) as { standing: string }).standing === "banned";
  if (link.revoked_at || group.links_off || hidden || creatorBanned || Date.parse(`${link.expires_at.replace(" ", "T")}Z`) <= Date.now()) return "expired";
  if (viewer !== null && (members.some(m => isBlocked(db, m, viewer)) || removed(db, group.id, viewer))) return "expired";
  if (link.uses >= link.max_uses) return "used";
  if (members.length >= MAX_MEMBERS) return "full";
  if (viewer !== null && members.some(m => isBlocked(db, viewer, m))) return "blocked";
  return "ok";
}

function linkByCode(db: Database, code: string): { link: LinkRow; group: GroupRow } {
  const link = LINK_CODE.test(code) ? db.prepare("SELECT * FROM playgroup_links WHERE code = ?").get(code) as LinkRow | undefined : undefined;
  if (!link) throw new ServiceError("There is no invite at that link", 404);
  return { link, group: db.prepare("SELECT * FROM playgroups WHERE id = ?").get(link.playgroup_id) as GroupRow };
}
/** True when a code names a link, so app.ts charges only guessed codes. */
export function linkExists(db: Database, code: unknown): boolean {
  return typeof code === "string" && LINK_CODE.test(code) && !!db.prepare("SELECT 1 FROM playgroup_links WHERE code = ?").get(code);
}

/** The join page (§18.8): shown signed out too. A link that no longer works
 * names only the group; a working one adds who sent it and its size. */
export function previewLink(db: Database, viewer: Actor | null, code: string) {
  const { link, group } = linkByCode(db, code);
  const state = joinState(db, link, group, viewer?.user_id ?? null);
  const name = nameFor(db, group, viewer?.user_id ?? 0);
  const base = { playgroup_id: state === "member" ? group.id : null, name, banner: art(db, group.banner_oracle_id), state };
  if (state === "expired" || state === "used") return { invite: { ...base, invited_by: null, members: null, decks: null } };
  const decks = (db.prepare(`SELECT COUNT(*) n FROM decks d JOIN users u ON u.id = d.user_id JOIN playgroup_members m ON m.user_id = d.user_id AND m.playgroup_id = ?
    WHERE ${GROUP_DECKS}`).get(group.id) as { n: number }).n;
  const by = db.prepare("SELECT handle FROM users WHERE id = ?").get(link.created_by) as { handle: string };
  return { invite: { ...base, invited_by: by.handle, members: memberIds(db, group.id).length, decks } };
}

function admit(db: Database, actor: Actor, groupId: number) {
  db.prepare("INSERT INTO playgroup_members(playgroup_id, user_id) VALUES (?, ?)").run(groupId, actor.user_id);
  db.prepare("DELETE FROM playgroup_invites WHERE playgroup_id = ? AND user_id = ?").run(groupId, actor.user_id);
  db.prepare("DELETE FROM playgroup_removed WHERE playgroup_id = ? AND user_id = ?").run(groupId, actor.user_id);
}
const removed = (db: Database, groupId: number, userId: number) =>
  !!db.prepare("SELECT 1 FROM playgroup_removed WHERE playgroup_id = ? AND user_id = ?").get(groupId, userId);
/** A handle invite still stands: no block either way with a member, the inviter not banned, and someone the owner removed invited back by the owner. */
function inviteStands(db: Database, groupId: number, userId: number, invitedBy: number): boolean {
  const group = db.prepare("SELECT user_id FROM playgroups WHERE id = ?").get(groupId) as { user_id: number };
  const inviter = db.prepare("SELECT standing FROM users WHERE id = ?").get(invitedBy) as { standing: string };
  return inviter.standing !== "banned" && !memberIds(db, groupId).some(m => blockedEitherWay(db, m, userId))
    && (invitedBy === group.user_id || !removed(db, groupId, userId));
}
const REFUSALS: Record<Exclude<JoinState, "ok" | "member">, string> = {
  expired: "This invite link no longer works. Ask a member for a new one.",
  used: "This invite link has been used as many times as it allows. Ask a member for a new one.",
  full: `This playgroup is full: it has ${MAX_MEMBERS} members.`,
  blocked: "You've blocked someone in this playgroup. Unblock them to join.",
};

export function joinByLink(db: Database, actor: Actor, code: string) {
  requireUi(actor, "join a playgroup");
  return withTransaction(db, () => {
    const { link, group } = linkByCode(db, String(code));
    const state = joinState(db, link, group, actor.user_id);
    if (state === "member") return { playgroup_id: group.id, members: [] as number[] };
    if (state !== "ok") throw new ServiceError(REFUSALS[state], 409);
    const members = memberIds(db, group.id);
    admit(db, actor, group.id);
    db.prepare("UPDATE playgroup_links SET uses = uses + 1 WHERE id = ?").run(link.id);
    return { playgroup_id: group.id, members };
  });
}

// ---------- invites by handle ----------

/** A member invites someone by handle; it waits in their Inbox. An invite the
 * block rules would refuse (§19.2) is dropped silently: the answer is the same. */
export function inviteByHandle(db: Database, actor: Actor, groupId: number, handle: string) {
  requireUi(actor, "invite someone");
  const group = requireMember(db, actor, groupId);
  const person = db.prepare("SELECT id, standing FROM users WHERE handle = ? AND deleted_at IS NULL AND id > 0").get(String(handle).replace(/^@/, "")) as { id: number; standing: string } | undefined;
  if (!person) throw new ServiceError("There is no one with that handle", 404);
  if (isMember(db, group.id, person.id)) throw new ServiceError("They're already in this playgroup");
  if (isBlocked(db, actor.user_id, person.id)) throw new ServiceError("You've blocked them. Unblock them to invite them.");
  const members = memberIds(db, group.id);
  if (members.length >= MAX_MEMBERS) throw new ServiceError(`This playgroup is full: it has ${MAX_MEMBERS} members.`);
  spendAction(db, actor, "invite");
  const refused = person.standing === "banned" || !inviteStands(db, group.id, person.id, actor.user_id);
  if (!refused) db.prepare("INSERT OR IGNORE INTO playgroup_invites(playgroup_id, user_id, invited_by) VALUES (?, ?, ?)").run(group.id, person.id, actor.user_id);
  return { invited: true, notify: refused ? null : person.id };
}

/** The invitee joins or declines. A block or a full group since the invite
 * turns Join into a plain refusal, and the invite goes either way. */
export function answerInvite(db: Database, actor: Actor, inviteId: number, join: boolean) {
  requireUi(actor, "answer an invite");
  return withTransaction(db, () => {
    const invite = db.prepare("SELECT * FROM playgroup_invites WHERE id = ? AND user_id = ?").get(Number(inviteId), actor.user_id) as { id: number; playgroup_id: number; invited_by: number } | undefined;
    if (!invite) throw new ServiceError("That invite is no longer waiting", 404);
    db.prepare("DELETE FROM playgroup_invites WHERE id = ?").run(invite.id);
    if (!join) return { playgroup_id: null, members: [] as number[] };
    const members = memberIds(db, invite.playgroup_id);
    if (members.length >= MAX_MEMBERS) throw new ServiceError(`This playgroup is full: it has ${MAX_MEMBERS} members.`, 409);
    if (!inviteStands(db, invite.playgroup_id, actor.user_id, invite.invited_by)) throw new ServiceError("This invite no longer works.", 409);
    admit(db, actor, invite.playgroup_id);
    return { playgroup_id: invite.playgroup_id, members };
  });
}

// ---------- posts ----------

/** §19.3 rules: plain text, at most 1,000 characters, @-mentions of members. */
export function createPost(db: Database, actor: Actor, groupId: number, raw: unknown) {
  requireUi(actor, "post to a playgroup");
  const group = requireMember(db, actor, groupId);
  const body = String(raw ?? "").trim();
  if (!body) throw new ServiceError("Write something to post");
  if (body.length > POST_LENGTH) throw new ServiceError(`Keep a post to ${POST_LENGTH.toLocaleString("en")} characters`);
  spendAction(db, actor, "post");
  return withTransaction(db, () => {
    const id = Number(db.prepare("INSERT INTO playgroup_posts(playgroup_id, user_id, body) VALUES (?, ?, ?)").run(group.id, actor.user_id, body).lastInsertRowid);
    const handles = [...new Set([...body.matchAll(/(?<![\w@])@([a-z0-9_-]{3,24})/gi)].map(m => m[1].toLowerCase()))];
    for (const handle of handles) {
      const user = db.prepare("SELECT id FROM users WHERE handle = ? AND deleted_at IS NULL").get(handle) as { id: number } | undefined;
      // Only members are told, and never by someone they blocked.
      if (!user || user.id === actor.user_id || !isMember(db, group.id, user.id) || blockedEitherWay(db, user.id, actor.user_id)) continue;
      db.prepare("INSERT OR IGNORE INTO playgroup_mentions(post_id, user_id) VALUES (?, ?)").run(id, user.id);
    }
    return { id, members: memberIds(db, group.id) };
  });
}

/** The poster and the playgroup's owner delete a post. */
export function deletePost(db: Database, actor: Actor, postId: number) {
  requireUi(actor, "delete a post");
  const post = db.prepare(`SELECT p.id, p.user_id, g.id AS playgroup_id, g.user_id AS owner FROM playgroup_posts p JOIN playgroups g ON g.id = p.playgroup_id
    JOIN playgroup_members m ON m.playgroup_id = g.id AND m.user_id = ? WHERE p.id = ?`).get(actor.user_id, Number(postId)) as { id: number; user_id: number; playgroup_id: number; owner: number } | undefined;
  if (!post) throw new ServiceError("There is no post with that id in your playgroups", 404);
  if (post.user_id !== actor.user_id && post.owner !== actor.user_id) throw new ServiceError("Only the poster and the playgroup's owner can delete a post", 403);
  db.prepare("DELETE FROM playgroup_posts WHERE id = ?").run(post.id);
  return { members: memberIds(db, post.playgroup_id) };
}

// ---------- reading ----------

type DeckRef = { slug: string; name: string; commander_art: CardArt[] };
type Message = { id: number; at: string; person: Person; body: string; can_delete: boolean; hidden: boolean };
export type FeedItem =
  | { kind: "joined"; at: string; person: Person }
  | { kind: "shared"; at: string; person: Person; deck: DeckRef & { format: string; card_count: number } }
  | { kind: "changed"; at: string; person: Person; deck: DeckRef; added: string[]; cut: string[] }
  | { kind: "comment"; at: string; person: Person; deck: DeckRef; excerpt: string };

/** Who the viewer sees in feeds: a block in either direction hides a person's
 * posts and events from the other (§19.2). */
function hiddenPeople(db: Database, viewer: number, members: number[]): Set<number> {
  return new Set(members.filter(m => m !== viewer && blockedEitherWay(db, viewer, m)));
}

function deckRefs(db: Database, ids: number[]): Map<number, DeckRef & { format: string; card_count: number }> {
  const out = new Map<number, DeckRef & { format: string; card_count: number }>();
  const unique = [...new Set(ids)];
  if (!unique.length) return out;
  const cmdByDeck = new Map<number, CardArt[]>();
  for (let i = 0; i < unique.length; i += 400) {
    const chunk = unique.slice(i, i + 400);
    const marks = chunk.map(() => "?").join(",");
    for (const c of db.prepare(
      `SELECT dc.deck_id, c.oracle_id, c.name, c.image_art_crop, c.artist FROM deck_cards dc JOIN cards c ON c.oracle_id = dc.oracle_id
       WHERE dc.deck_id IN (${marks}) AND dc.role = 'commander' AND dc.maybe = 0 ORDER BY dc.deck_id, c.name`,
    ).all(...chunk) as Array<Parameters<typeof creditedArt>[0] & { deck_id: number }>) {
      const list = cmdByDeck.get(c.deck_id) ?? [];
      const artItem = creditedArt(c);
      if (artItem) list.push(artItem);
      cmdByDeck.set(c.deck_id, list);
    }
    for (const d of db.prepare(
      `SELECT d.id, d.slug, d.name, d.format, (SELECT TOTAL(quantity) FROM deck_cards dc WHERE dc.deck_id = d.id AND dc.role != 'companion' AND dc.maybe = 0) AS card_count
       FROM decks d WHERE d.id IN (${marks})`,
    ).all(...chunk) as Array<{ id: number; slug: string; name: string; format: string; card_count: number }>) {
      out.set(d.id, { slug: d.slug, name: d.name, format: d.format, card_count: d.card_count, commander_art: cmdByDeck.get(d.id) ?? [] });
    }
  }
  return out;
}

function timeline(db: Database, viewer: number, group: GroupRow, shown: number[], who: Map<number, Person>, knownRefs: Map<number, DeckRef & { format: string; card_count: number }>) {
  const marks = shown.map(() => "?").join(",") || "NULL";
  const messages: Message[] = [];
  const posts = db.prepare(`SELECT p.id, p.user_id, p.body, p.created_at, u.standing,
      EXISTS (SELECT 1 FROM moderation_targets t WHERE t.kind = 'post' AND t.ref = p.id AND t.hidden_at IS NOT NULL) AS hidden
    FROM playgroup_posts p JOIN users u ON u.id = p.user_id WHERE p.playgroup_id = ? AND p.user_id IN (${marks}) ORDER BY p.id DESC LIMIT ${WINDOW_SIZE}`)
    .all(group.id, ...shown) as { id: number; user_id: number; body: string; created_at: string; standing: string; hidden: number }[];
  for (const p of posts) {
    // A hidden post and a banned poster's posts are withheld from everyone but the poster (§19.6).
    if ((p.hidden || p.standing === "banned") && p.user_id !== viewer) continue;
    messages.push({ id: p.id, at: p.created_at, person: who.get(p.user_id)!, body: p.body, hidden: !!p.hidden,
      can_delete: p.user_id === viewer || group.user_id === viewer });
  }
  const items: FeedItem[] = [];
  for (const m of db.prepare(`SELECT user_id, joined_at FROM playgroup_members WHERE playgroup_id = ? AND user_id IN (${marks})`).all(group.id, ...shown) as { user_id: number; joined_at: string }[])
    items.push({ kind: "joined", at: m.joined_at, person: who.get(m.user_id)! });
  // A deck counts as new to the group when it was shared after its owner joined; older ones are on the Decks tab.
  const decks = db.prepare(`SELECT d.id, d.user_id, s.at FROM decks d JOIN users u ON u.id = d.user_id JOIN group_since s ON s.deck_id = d.id
      JOIN playgroup_members m ON m.playgroup_id = ? AND m.user_id = d.user_id
    WHERE d.user_id IN (${marks}) AND ${GROUP_DECKS} AND s.at >= m.joined_at ORDER BY s.at DESC LIMIT ${WINDOW_SIZE}`).all(group.id, ...shown) as { id: number; user_id: number; at: string }[];
  // Changes since a deck reached the group and its owner joined, one line per deck per UTC day.
  const changes = db.prepare(`SELECT l.deck_id, d.user_id, date(l.ts) AS day, MAX(l.ts) AS at,
      json_group_array(json_object('action', lc.action, 'name', lc.card_name)) AS cards
    FROM log l JOIN log_cards lc ON lc.log_id = l.id JOIN decks d ON d.id = l.deck_id JOIN users u ON u.id = d.user_id JOIN group_since s ON s.deck_id = d.id
      JOIN playgroup_members m ON m.playgroup_id = ? AND m.user_id = d.user_id
    WHERE d.user_id IN (${marks}) AND ${GROUP_DECKS} AND l.kind != 'reject' AND l.hidden = 0
      AND NOT EXISTS (SELECT 1 FROM log original WHERE original.id = l.undo_of AND original.hidden = 1)
      AND l.ts > s.at AND l.ts > m.joined_at AND lc.action IN ('add','cut')
    GROUP BY l.deck_id, day ORDER BY at DESC LIMIT ${WINDOW_SIZE}`).all(group.id, ...shown) as { deck_id: number; user_id: number; at: string; cards: string }[];
  // Comments members left on each other's group decks since joining, as the deck page shows them (§19.3).
  const comments = db.prepare(`SELECT c.deck_id, c.user_id, c.body, c.created_at FROM deck_comments c JOIN decks d ON d.id = c.deck_id
      JOIN users u ON u.id = d.user_id JOIN users a ON a.id = c.user_id JOIN playgroup_members m ON m.playgroup_id = ? AND m.user_id = c.user_id
    WHERE c.user_id IN (${marks}) AND d.user_id IN (${marks}) AND ${GROUP_DECKS} AND c.created_at >= m.joined_at AND a.standing != 'banned'
      AND NOT EXISTS (SELECT 1 FROM comments_off o WHERE o.deck_id = d.id)
      AND NOT EXISTS (SELECT 1 FROM blocks b WHERE (b.user_id = c.user_id AND b.blocked_id = d.user_id) OR (b.user_id = d.user_id AND b.blocked_id = c.user_id))
      AND NOT EXISTS (SELECT 1 FROM moderation_targets t WHERE t.kind = 'comment' AND t.ref = c.id AND t.hidden_at IS NOT NULL)
    ORDER BY c.id DESC LIMIT ${WINDOW_SIZE}`).all(group.id, ...shown, ...shown) as { deck_id: number; user_id: number; body: string; created_at: string }[];

  const missingIds = [
    ...decks.map(d => d.id),
    ...changes.map(c => c.deck_id),
    ...comments.map(c => c.deck_id),
  ].filter(id => !knownRefs.has(id));
  for (const [id, ref] of deckRefs(db, missingIds)) knownRefs.set(id, ref);

  for (const d of decks) items.push({ kind: "shared", at: d.at, person: who.get(d.user_id)!, deck: knownRefs.get(d.id)! });
  for (const c of changes) {
    const cards = JSON.parse(c.cards) as { action: "add" | "cut"; name: string }[];
    const { card_count: _n, format: _f, ...deck } = knownRefs.get(c.deck_id)!;
    items.push({ kind: "changed", at: c.at, person: who.get(c.user_id)!, deck,
      added: [...new Set(cards.filter(x => x.action === "add").map(x => x.name))], cut: [...new Set(cards.filter(x => x.action === "cut").map(x => x.name))] });
  }
  for (const c of comments) {
    const { card_count: _n, format: _f, ...deck } = knownRefs.get(c.deck_id)!;
    items.push({ kind: "comment", at: c.created_at, person: who.get(c.user_id)!, deck, excerpt: c.body.length > 140 ? `${c.body.slice(0, 139)}…` : c.body });
  }
  return {
    messages: messages.reverse(),
    activity: items.sort((a, b) => a.at < b.at ? 1 : a.at > b.at ? -1 : 0).slice(0, WINDOW_SIZE),
  };
}

/** The playgroup page: members only. `online` answers whether someone has
 * the app open; it is shown only here, so only fellow members see it, and
 * never across a block (§19.1). */
export function playgroupPage(db: Database, actor: Actor, groupId: number, online: (userId: number) => boolean) {
  requireUi(actor, "read a playgroup");
  const group = requireMember(db, actor, groupId);
  const members = memberIds(db, group.id);
  const hidden = hiddenPeople(db, actor.user_id, members);
  const who = people(db, members, hidden);
  const marks = members.map(() => "?").join(",");
  const visibleDeckRows = (db.prepare(`SELECT d.id, d.user_id, d.color_identity FROM decks d JOIN users u ON u.id = d.user_id
    WHERE d.user_id IN (${marks}) AND ${GROUP_DECKS} ORDER BY COALESCE((SELECT MAX(ts) FROM log l WHERE l.deck_id = d.id), d.created_at) DESC`).all(...members) as { id: number; user_id: number; color_identity: string }[])
    .filter(d => !hidden.has(d.user_id) && !isBlocked(db, d.user_id, actor.user_id));
  const refs = deckRefs(db, visibleDeckRows.map(d => d.id));
  const decks = visibleDeckRows.map(d => ({ ...refs.get(d.id)!, color_identity: d.color_identity, owner: who.get(d.user_id)!.handle }));
  const mine = db.prepare(`SELECT * FROM playgroup_links WHERE playgroup_id = ? AND created_by = ? AND ${live} ORDER BY id DESC LIMIT 1`).get(group.id, actor.user_id) as LinkRow | undefined;
  const joined = db.prepare("SELECT user_id, joined_at FROM playgroup_members WHERE playgroup_id = ?");
  const since = new Map((joined.all(group.id) as { user_id: number; joined_at: string }[]).map(r => [r.user_id, r.joined_at]));
  return {
    playgroup: {
      id: group.id, name: nameFor(db, group, actor.user_id), banner: art(db, group.banner_oracle_id),
      owner: who.get(group.user_id)!.handle, is_owner: group.user_id === actor.user_id, links_off: !!group.links_off,
      full: members.length >= MAX_MEMBERS, max_members: MAX_MEMBERS,
      members: members.map(id => ({ ...who.get(id)!, owner: id === group.user_id, you: id === actor.user_id, joined_at: since.get(id)!,
        online: id !== actor.user_id && !hidden.has(id) && online(id) })),
      my_link: mine ? linkView(mine) : null,
      active_links: (db.prepare(`SELECT COUNT(*) n FROM playgroup_links WHERE playgroup_id = ? AND ${live}`).get(group.id) as { n: number }).n,
      decks,
      ...timeline(db, actor.user_id, group, members.filter(id => !hidden.has(id)), who, refs),
    },
  };
}

/** The viewer's playgroups and the invites waiting for them. */
export function myPlaygroups(db: Database, actor: Actor) {
  requireUi(actor, "list playgroups");
  const groups = db.prepare(`SELECT g.* FROM playgroups g JOIN playgroup_members m ON m.playgroup_id = g.id AND m.user_id = ? ORDER BY m.joined_at DESC`).all(actor.user_id) as GroupRow[];
  const count = db.prepare("SELECT COUNT(*) n FROM playgroup_members WHERE playgroup_id = ?");
  return {
    playgroups: groups.map(g => ({ id: g.id, name: nameFor(db, g, actor.user_id), banner: art(db, g.banner_oracle_id), members: (count.get(g.id) as { n: number }).n, is_owner: g.user_id === actor.user_id })),
    invites: invitesFor(db, actor),
  };
}

function invitesFor(db: Database, actor: Actor) {
  // An invite a later block, ban or removal undoes is not shown (§19.2).
  const rows = (db.prepare(`SELECT i.id, i.created_at, g.*, i.id AS invite_id, i.invited_by AS inviter, u.handle AS invited_by FROM playgroup_invites i JOIN playgroups g ON g.id = i.playgroup_id
    JOIN users u ON u.id = i.invited_by WHERE i.user_id = ? ORDER BY i.id DESC`).all(actor.user_id) as (GroupRow & { invite_id: number; inviter: number; invited_by: string })[])
    .filter(r => inviteStands(db, r.id, actor.user_id, r.inviter));
  const count = db.prepare("SELECT COUNT(*) n FROM playgroup_members WHERE playgroup_id = ?");
  return rows.map(r => ({ id: r.invite_id, playgroup: nameFor(db, r, actor.user_id), banner: art(db, r.banner_oracle_id), invited_by: r.invited_by,
    members: (count.get(r.id) as { n: number }).n, created_at: r.created_at }));
}

/** The Inbox's playgroup lines: invites, and posts that mention the viewer
 * and are still there for them to read. */
export function playgroupInbox(db: Database, actor: Actor) {
  const mentions = db.prepare(`SELECT p.id, p.playgroup_id, p.body, p.created_at, p.user_id, a.handle AS author, a.standing, g.user_id AS owner, g.name, g.id AS gid
    FROM playgroup_mentions n JOIN playgroup_posts p ON p.id = n.post_id JOIN users a ON a.id = p.user_id JOIN playgroups g ON g.id = p.playgroup_id
    JOIN playgroup_members m ON m.playgroup_id = g.id AND m.user_id = n.user_id
    WHERE n.user_id = ? AND n.seen_at IS NULL AND a.standing != 'banned'
      AND NOT EXISTS (SELECT 1 FROM moderation_targets t WHERE t.kind = 'post' AND t.ref = p.id AND t.hidden_at IS NOT NULL)
    ORDER BY p.id DESC`).all(actor.user_id) as { id: number; playgroup_id: number; body: string; created_at: string; user_id: number; author: string; owner: number; name: string; gid: number }[];
  return {
    invites: invitesFor(db, actor),
    mentions: mentions.filter(m => !blockedEitherWay(db, actor.user_id, m.user_id)).map(m => ({
      post_id: m.id, playgroup_id: m.playgroup_id, author: m.author, body: m.body, created_at: m.created_at,
      playgroup: nameFor(db, { id: m.gid, user_id: m.owner, name: m.name } as GroupRow, actor.user_id),
    })),
  };
}

/** Reading a playgroup's chat, or dismissing one mention, marks mentions read. */
export function markMentionsSeen(db: Database, actor: Actor, input: { playgroup_id?: unknown; post_id?: unknown }) {
  requireUi(actor, "mark mentions read");
  if (input.post_id != null) db.prepare("UPDATE playgroup_mentions SET seen_at = datetime('now') WHERE user_id = ? AND post_id = ? AND seen_at IS NULL").run(actor.user_id, Number(input.post_id));
  else db.prepare(`UPDATE playgroup_mentions SET seen_at = datetime('now') WHERE user_id = ? AND seen_at IS NULL
    AND post_id IN (SELECT id FROM playgroup_posts WHERE playgroup_id = ?)`).run(actor.user_id, Number(input.playgroup_id));
  return { ok: true };
}
