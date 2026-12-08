// Sharing (contract §18): who may read a deck through its link. The owner
// decides, in the app: publishing is outward-facing, so no agent can do it.
// What a viewer then sees is publicDeckState() in state.ts.

import { randomInt } from "node:crypto";
import type { Database } from "./sqlite.ts";
import { type Actor, requireDeckOwner, requireUi } from "./actor.ts";
import { withTransaction } from "./db.ts";
import { isUniqueViolation, ServiceError } from "./errors.ts";
import { withheldSql } from "./safety.ts";
import type { Visibility } from "./deck/service.ts";

const VISIBILITIES: readonly Visibility[] = ["private", "playgroups", "unlisted", "public"];
/** What the owner's playgroups read (§18.8): their feeds list these decks. */
const GROUP_READ: readonly Visibility[] = ["playgroups", "public"];
const BASE62 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
export const SLUG_LENGTH = 10;
/** A slug as the app issues it; anything else is not a link to a deck. */
export const SLUG_PATTERN = /^[0-9A-Za-z]{10}$/;

/** 10 base62 characters, about 59.5 bits from the CSPRNG. */
export function newSlug(): string {
  let slug = "";
  for (let i = 0; i < SLUG_LENGTH; i++) slug += BASE62[randomInt(BASE62.length)];
  return slug;
}

/** A pasted slug, `/d/<slug>` path or full link, reduced to the slug; null if it is none. */
export function slugFrom(text: string): string | null {
  // As pasted: "<https://host/d/AbC…>", or ending a sentence with a full stop.
  const cleaned = text.trim().replace(/^<(.*)>$/, "$1").replace(/[.,;)]+$/, "");
  if (/^[0-9A-Za-z]{10}$/.test(cleaned)) return cleaned;
  // A link or path must be a deck link: /d/<slug>, nothing else.
  const match = cleaned.match(/^(?:https?:\/\/[^/\s]+)?\/d\/([0-9A-Za-z]{10})\/?(?:[?#]\S*)?$/i);
  return match ? match[1] : null;
}

export interface Sharing {
  visibility: Visibility;
  slug: string | null;
  publish_decisions: boolean;
}

/** Owner, in the app (§18.2). Works on Archived decks: sharing is not an edit.
 * The slug is issued the first time the deck leaves private and never changes. */
export function setVisibility(db: Database, actor: Actor, deckId: number, visibility: Visibility): Sharing {
  const deck = requireDeckOwner(db, actor, deckId, "change who can see this deck");
  requireUi(actor, "change who can see a deck");
  if (!VISIBILITIES.includes(visibility))
    throw new ServiceError("Visibility must be 'private', 'playgroups', 'unlisted' or 'public'");
  return withTransaction(db, () => {
    if (visibility !== "private" && !deck.slug) {
      for (let attempt = 0; ; attempt++) {
        try {
          db.prepare("UPDATE decks SET slug = ? WHERE id = ? AND slug IS NULL").run(newSlug(), deckId);
          break;
        } catch (e) {
          if (!isUniqueViolation(e) || attempt >= 5) throw e;
        }
      }
    }
    db.prepare("UPDATE decks SET visibility = ? WHERE id = ?").run(visibility, deckId);
    // Newest on Browse means newly Public; staying Public keeps the date.
    if (visibility !== "public") db.prepare("DELETE FROM public_since WHERE deck_id = ?").run(deckId);
    else if (deck.visibility !== "public") db.prepare("INSERT OR REPLACE INTO public_since(deck_id) VALUES (?)").run(deckId);
    // A playgroup feed shows a deck as shared when it first becomes readable there.
    if (!GROUP_READ.includes(visibility)) db.prepare("DELETE FROM group_since WHERE deck_id = ?").run(deckId);
    else if (!GROUP_READ.includes(deck.visibility)) db.prepare("INSERT OR REPLACE INTO group_since(deck_id) VALUES (?)").run(deckId);
    return sharingOf(db, actor, deckId);
  });
}

/** Owner, in the app. Publishing the decisions log is off by default. */
export function setPublishDecisions(db: Database, actor: Actor, deckId: number, publish: boolean): Sharing {
  requireDeckOwner(db, actor, deckId, "change what this deck publishes");
  requireUi(actor, "change what a deck publishes");
  if (typeof publish !== "boolean") throw new ServiceError("publish_decisions must be true or false");
  db.prepare("UPDATE decks SET publish_decisions = ? WHERE id = ?").run(publish ? 1 : 0, deckId);
  return sharingOf(db, actor, deckId);
}

export function sharingOf(db: Database, actor: Actor, deckId: number): Sharing {
  const deck = requireDeckOwner(db, actor, deckId);
  return { visibility: deck.visibility, slug: deck.slug, publish_decisions: !!deck.publish_decisions };
}

/** A fork's parent as a viewer may see it (§18.4), looked up live: linked
 * while the parent is public, named without its link while unlisted (the
 * link is its owner's to give out), and absent once private, Playgroups-only or gone. The
 * forker's own deck keeps the full snapshot. */
export function publicParent(db: Database, snapshot: { owner_handle: string; slug: string; name: string } | null): { owner_handle: string; slug: string | null; name: string } | null {
  if (!snapshot) return null;
  const parent = db.prepare(`SELECT d.name, d.visibility, u.handle FROM decks d JOIN users u ON u.id = d.user_id WHERE d.slug = ? AND u.deleted_at IS NULL AND NOT ${withheldSql("d", "u")}`)
    .get(snapshot.slug) as { name: string; visibility: string; handle: string } | undefined;
  if (!parent || !["unlisted", "public"].includes(parent.visibility)) return null;
  return { owner_handle: parent.handle, slug: parent.visibility === "public" ? snapshot.slug : null, name: parent.name };
}

/** How many of the principal's decks are shared, for start_session (§18.7). */
export function sharedCounts(db: Database, actor: Actor): { public: number; unlisted: number } {
  const row = db.prepare(
    "SELECT SUM(visibility = 'public') AS public, SUM(visibility = 'unlisted') AS unlisted FROM decks WHERE user_id = ?",
  ).get(actor.user_id) as { public: number | null; unlisted: number | null };
  return { public: row.public ?? 0, unlisted: row.unlisted ?? 0 };
}
