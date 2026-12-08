// Deck comments (contract §19.3): plain text on a deck, read by anyone who
// can read the deck and written by signed-in people in the app. Every write
// here is UI-only, and no agent read includes comments (§18.7).

import type { Database } from "./sqlite.ts";
import { type Actor, requireUi } from "./actor.ts";
import { creditedArt, type CardArt } from "./art.ts";
import { withTransaction } from "./db.ts";
import { requireViewableDeck } from "./deck/service.ts";
import { ServiceError } from "./errors.ts";
import { blockedEitherWay, isBlocked, linkReadableSql, requireWritable, spendAction, withheldSql } from "./safety.ts";

export const COMMENT_LENGTH = 1000;
/** Must match the playgroup post rule (playgroups.ts) and the web's PostBody. */
const MENTION = /(?<![\w@])@([a-z0-9_-]{3,24})/gi;
/** Why the composer is not offered; the page shows a line instead of failing. */
export type CommentRefusal = "signed_out" | "off" | "closed" | "suspended" | "agent";

type Row = { id: number; deck_id: number; user_id: number; body: string; created_at: string; handle: string; standing: string; hidden: number };

const isOff = (db: Database, deckId: number) => !!db.prepare("SELECT 1 FROM comments_off WHERE deck_id = ?").get(deckId);
const HIDDEN = (c: string) => `EXISTS (SELECT 1 FROM moderation_targets t WHERE t.kind = 'comment' AND t.ref = ${c}.id AND t.hidden_at IS NOT NULL)`;

/** A person's face on comments and their profile: commander art of their
 * newest Public deck, which anyone may already read; none for a deleted account. */
export function avatar(db: Database, userId: number): CardArt | null {
  const card = db.prepare(`SELECT c.oracle_id, c.name, c.image_art_crop, c.artist FROM decks d JOIN users u ON u.id = d.user_id
    JOIN deck_cards dc ON dc.deck_id = d.id AND dc.role = 'commander' AND dc.maybe = 0 JOIN cards c ON c.oracle_id = dc.oracle_id
    WHERE d.user_id = ? AND d.visibility = 'public' AND NOT ${withheldSql("d", "u")} ORDER BY d.id DESC, c.name LIMIT 1`).get(userId) as Parameters<typeof creditedArt>[0] | undefined;
  return card ? creditedArt(card) : null;
}

/** The comments one viewer sees (§19.2, §19.6): none while comments are off,
 * except to the owner; never a comment by someone the viewer blocked; a
 * hidden comment or a banned author's only to its author. */
function visible(db: Database, deck: { id: number; user_id: number }, viewer: number | null): Row[] {
  if (isOff(db, deck.id) && viewer !== deck.user_id) return [];
  const rows = db.prepare(`SELECT c.*, u.handle, u.standing, ${HIDDEN("c")} AS hidden FROM deck_comments c JOIN users u ON u.id = c.user_id
    WHERE c.deck_id = ? ORDER BY c.id`).all(deck.id) as Row[];
  return rows.filter(c => c.user_id === viewer
    || (!c.hidden && c.standing !== "banned" && (viewer === null || c.user_id === 0 || !isBlocked(db, viewer, c.user_id))));
}

/** How many comments the viewer would see; PublicDeckState carries it for the tab. */
export function commentSummary(db: Database, deck: { id: number; user_id: number }, viewer: Actor | null) {
  return { count: visible(db, deck, viewer?.user_id ?? null).length, off: isOff(db, deck.id) };
}

function refusal(db: Database, deck: { id: number; user_id: number }, viewer: Actor | null): CommentRefusal | null {
  if (!viewer) return "signed_out";
  if (viewer.via !== "ui") return "agent";
  if (isOff(db, deck.id)) return "off";
  // Said without naming the block (§19.2): the composer is closed to them.
  if (isBlocked(db, deck.user_id, viewer.user_id)) return "closed";
  const standing = db.prepare("SELECT standing FROM users WHERE id = ?").get(viewer.user_id) as { standing: string } | undefined;
  return standing && standing.standing !== "active" ? "suspended" : null;
}

/** A deck's comments, oldest first, as the viewer may read them; signed out too. */
export function deckComments(db: Database, viewer: Actor | null, slug: string) {
  const deck = requireViewableDeck(db, viewer, slug);
  const me = viewer?.user_id ?? null, owner = me === deck.user_id;
  const faces = new Map<number, CardArt | null>();
  const face = (id: number) => { if (!faces.has(id)) faces.set(id, avatar(db, id)); return faces.get(id)!; };
  const why = refusal(db, deck, viewer);
  return {
    off: isOff(db, deck.id),
    is_owner: owner,
    can_post: why === null,
    refusal: why,
    max_length: COMMENT_LENGTH,
    /** The composer's face: the poster's own avatar, as their comments show it. */
    avatar: why === null && me ? face(me) : null,
    comments: visible(db, deck, me).map(c => ({
      id: c.id,
      // A deleted account's replied-to comment keeps its place and nothing else (§19.8).
      author: c.user_id === 0 ? null : { handle: c.handle, avatar: face(c.user_id), owner: c.user_id === deck.user_id },
      body: c.user_id === 0 ? "" : c.body,
      created_at: c.created_at,
      mine: c.user_id === me,
      hidden: !!c.hidden,
      can_delete: c.user_id === me || owner,
    })),
  };
}

/** Post a comment. Mentions of people who can be told go to their Inbox, and
 * the deck's owner hears of every comment; a block either way tells no one. */
export function postComment(db: Database, actor: Actor, slug: string, raw: unknown) {
  requireUi(actor, "comment on a deck");
  requireWritable(db, actor);
  const deck = requireViewableDeck(db, actor, slug);
  const body = String(raw ?? "").trim();
  if (!body) throw new ServiceError("Write something to comment");
  if (body.length > COMMENT_LENGTH) throw new ServiceError(`Keep a comment to ${COMMENT_LENGTH.toLocaleString("en")} characters`);
  if (isOff(db, deck.id)) throw new ServiceError("The owner has turned comments off for this deck", 409);
  if (isBlocked(db, deck.user_id, actor.user_id)) throw new ServiceError("You can't comment on this deck", 403);
  spendAction(db, actor, "comment");
  return withTransaction(db, () => {
    const id = Number(db.prepare("INSERT INTO deck_comments(deck_id, user_id, body) VALUES (?, ?, ?)").run(deck.id, actor.user_id, body).lastInsertRowid);
    const notice = db.prepare("INSERT OR IGNORE INTO comment_notices(comment_id, user_id, mention) VALUES (?, ?, ?)");
    const told: number[] = [];
    const handles = [...new Set([...body.matchAll(MENTION)].map(m => m[1].toLowerCase()))];
    for (const handle of handles) {
      const user = db.prepare("SELECT id FROM users WHERE handle = ? AND deleted_at IS NULL AND id > 0").get(handle) as { id: number } | undefined;
      if (!user || user.id === actor.user_id || blockedEitherWay(db, user.id, actor.user_id)) continue;
      notice.run(id, user.id, 1);
      told.push(user.id);
    }
    if (deck.user_id !== actor.user_id && !blockedEitherWay(db, deck.user_id, actor.user_id)) {
      notice.run(id, deck.user_id, 0);
      if (!told.includes(deck.user_id)) told.push(deck.user_id);
    }
    // Fellow members of a playgroup holding both people see it in that feed (playgroups.ts feed).
    const feed = (deck.visibility === "playgroups" || deck.visibility === "public") && !blockedEitherWay(db, deck.user_id, actor.user_id)
      ? (db.prepare(`SELECT DISTINCT y.user_id FROM playgroup_members x JOIN playgroup_members o ON o.playgroup_id = x.playgroup_id
          JOIN playgroup_members y ON y.playgroup_id = x.playgroup_id WHERE x.user_id = ? AND o.user_id = ? AND y.user_id != ?`)
          .all(actor.user_id, deck.user_id, actor.user_id) as { user_id: number }[]).map(r => r.user_id).filter(u => !blockedEitherWay(db, u, actor.user_id)) : [];
    // Only people who can read the deck are told now; commentInbox checks again when read.
    return { id, notify: told.filter(u => u === deck.user_id || readable(db, deck.id, u)), feed };
  });
}

const readable = (db: Database, deckId: number, userId: number) =>
  !!db.prepare(`SELECT 1 FROM decks d JOIN users u ON u.id = d.user_id WHERE d.id = :deck AND (d.user_id = :me OR (${linkReadableSql("d", ":me")} AND NOT ${withheldSql("d", "u")}))`)
    .get({ deck: deckId, me: userId });

/** Its author or the deck's owner deletes a comment (§19.3). */
export function deleteComment(db: Database, actor: Actor, commentId: number) {
  requireUi(actor, "delete a comment");
  const row = db.prepare(`SELECT c.id, c.user_id, d.user_id AS owner FROM deck_comments c JOIN decks d ON d.id = c.deck_id WHERE c.id = ?`)
    .get(Number(commentId)) as { id: number; user_id: number; owner: number } | undefined;
  if (!row || (row.user_id !== actor.user_id && row.owner !== actor.user_id)) throw new ServiceError("There is no comment of yours, or on your deck, with that id", 404);
  db.prepare("DELETE FROM deck_comments WHERE id = ?").run(row.id);
  return { ok: true };
}

/** The owner turns comments off or on for one deck. Off also hides the
 * comments already there from everyone but the owner. */
export function setCommentsOff(db: Database, actor: Actor, slug: string, off: unknown) {
  requireUi(actor, "turn comments off or on");
  if (typeof off !== "boolean") throw new ServiceError("off must be true or false");
  const deck = db.prepare("SELECT id FROM decks WHERE slug = ? AND user_id = ?").get(String(slug), actor.user_id) as { id: number } | undefined;
  if (!deck) throw new ServiceError("There is no deck of yours at that link", 404);
  if (off) db.prepare("INSERT OR IGNORE INTO comments_off(deck_id) VALUES (?)").run(deck.id);
  else db.prepare("DELETE FROM comments_off WHERE deck_id = ?").run(deck.id);
  return { off };
}

/** The Inbox's comment lines: comments on the viewer's decks and mentions of
 * them, unread, still there for them to read, and never across a block. */
export function commentInbox(db: Database, actor: Actor) {
  const rows = db.prepare(`SELECT c.id, c.user_id, c.body, c.created_at, n.mention, d.id AS deck_id, d.slug, d.name AS deck, d.user_id AS owner, a.handle AS author
    FROM comment_notices n JOIN deck_comments c ON c.id = n.comment_id JOIN decks d ON d.id = c.deck_id JOIN users a ON a.id = c.user_id JOIN users u ON u.id = d.user_id
    WHERE n.user_id = :me AND n.seen_at IS NULL AND c.user_id > 0 AND a.standing != 'banned' AND NOT ${HIDDEN("c")} AND d.slug IS NOT NULL
      AND (d.user_id = :me OR (${linkReadableSql("d", ":me")} AND NOT ${withheldSql("d", "u")} AND NOT EXISTS (SELECT 1 FROM comments_off o WHERE o.deck_id = d.id)))
    ORDER BY c.id DESC LIMIT 100`).all({ me: actor.user_id }) as { id: number; user_id: number; body: string; created_at: string; mention: number; slug: string; deck: string; owner: number; author: string }[];
  return rows.filter(r => !blockedEitherWay(db, actor.user_id, r.user_id)).map(r => ({
    comment_id: r.id, slug: r.slug, deck: r.deck, author: r.author, body: r.body, created_at: r.created_at,
    mention: !!r.mention, own_deck: r.owner === actor.user_id,
  }));
}

/** Opening a deck's comments, or dismissing one line, marks them read. */
export function markCommentsSeen(db: Database, actor: Actor, input: { slug?: unknown; comment_id?: unknown }) {
  requireUi(actor, "mark comments read");
  if (input.comment_id != null) db.prepare("UPDATE comment_notices SET seen_at = datetime('now') WHERE user_id = ? AND comment_id = ? AND seen_at IS NULL").run(actor.user_id, Number(input.comment_id));
  else db.prepare(`UPDATE comment_notices SET seen_at = datetime('now') WHERE user_id = ? AND seen_at IS NULL
    AND comment_id IN (SELECT c.id FROM deck_comments c JOIN decks d ON d.id = c.deck_id WHERE d.slug = ?)`).run(actor.user_id, String(input.slug ?? ""));
  return { ok: true };
}

/** Before an account is deleted (§19.8): a comment someone else later replied
 * to (mentioned its author below it on the same deck) stays as a user-0
 * placeholder without its words; the rest go with the account. */
export function tombstoneComments(db: Database, userId: number) {
  const user = db.prepare("SELECT handle FROM users WHERE id = ?").get(userId) as { handle: string } | undefined;
  if (!user) return;
  const mentions = (body: string) => [...body.matchAll(MENTION)].some(m => m[1].toLowerCase() === user.handle.toLowerCase());
  const own = db.prepare("SELECT id, deck_id FROM deck_comments WHERE user_id = ?").all(userId) as { id: number; deck_id: number }[];
  const later = db.prepare("SELECT body FROM deck_comments WHERE deck_id = ? AND id > ? AND user_id NOT IN (?, 0)");
  const replied = own.filter(c => (later.all(c.deck_id, c.id, userId) as { body: string }[]).some(r => mentions(r.body)));
  if (!replied.length) return;
  db.prepare("INSERT OR IGNORE INTO users(id,handle,display_name,deleted_at) VALUES(0,'deleted_account','Deleted account',datetime('now'))").run();
  for (const { id } of replied) {
    db.prepare("UPDATE deck_comments SET user_id = 0, body = '' WHERE id = ?").run(id);
    db.prepare("DELETE FROM comment_notices WHERE comment_id = ?").run(id);
  }
}
