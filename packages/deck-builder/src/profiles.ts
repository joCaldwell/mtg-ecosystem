// Public profiles (contract §18.5): `/u/<handle>` shows a person's chosen name,
// avatar and banner, their Public decks and their comments on Public decks. Nothing
// else of theirs: no playgroups, no presence (§19.1), no Unlisted or
// Playgroups decks. They edit their profile in the app.

import type { Database } from "./sqlite.ts";
import { type Actor, requireUi } from "./actor.ts";
import { creditedArt, isScryfallArtCrop, type CardArt } from "./art.ts";
import { accountInfo } from "./accounts.ts";
import { imageKey } from "./image-source.ts";
import { avatar, chosenArt } from "./profile-art.ts";
import { withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";
import { containsSlur, reservedHandle } from "./handles.ts";
import { isAdmin, isBlocked, profileWithheld, withheldSql } from "./safety.ts";
import { publicParent } from "./sharing.ts";
import type { DeckCategory } from "./deck/service.ts";

export interface ProfileComment {
  id: number;
  body: string;
  created_at: string;
  deck: { slug: string; name: string; owner_handle: string; commander_art: CardArt[] };
}

export interface PublicProfile {
  handle: string;
  display_name: string;
  /** The month the account was made, `YYYY-MM`, and no closer. */
  joined: string;
  banner: CardArt | null;
  avatar: CardArt | null;
  decks: Array<{
    slug: string;
    name: string;
    category: DeckCategory;
    color_identity: string;
    commanders: string[];
    commander_art: CardArt[];
    card_count: number;
    parent: { owner_handle: string; slug: string | null; name: string } | null;
  }>;
  /** Their comments on Public decks, newest first; null for an agent, which reads no comments (§18.7). */
  comments: ProfileComment[] | null;
}

const COMMENT_LIMIT = 100;
const PUBLIC_DECK = (d: string, u: string) => `${d}.visibility = 'public' AND ${d}.slug IS NOT NULL AND ${u}.deleted_at IS NULL`;

/** `/u/<handle>`, signed out too. Unknown, deleted, hidden and banned people
 * answer 404, except a hidden one to themselves and anyone to an admin (§19.6). */
export function publicProfile(db: Database, viewer: Actor | null, handle: string): PublicProfile {
  const user = db.prepare(`SELECT id, handle, display_name, name_chosen, created_at FROM users
    WHERE handle = ? AND deleted_at IS NULL AND id > 0`).get(String(handle)) as
    { id: number; handle: string; display_name: string; name_chosen: number; created_at: string } | undefined;
  const insider = !!user && (viewer?.user_id === user.id || isAdmin(db, viewer));
  if (!user || (!insider && profileWithheld(db, user.id))) throw new ServiceError("There is no one with that handle", 404);
  const listed = insider ? "1" : `NOT ${withheldSql("d", "u")}`;
  const decks = db.prepare(
    `SELECT d.id, d.slug, d.name, d.category, d.color_identity, d.parent_owner_handle, d.parent_slug, d.parent_name,
            COALESCE((SELECT SUM(quantity) FROM deck_cards dc WHERE dc.deck_id = d.id AND dc.role != 'companion' AND dc.maybe = 0), 0) AS card_count
     FROM decks d JOIN users u ON u.id = d.user_id WHERE d.user_id = ? AND ${PUBLIC_DECK("d", "u")} AND ${listed} ORDER BY d.name`,
  ).all(user.id) as unknown as Array<{ id: number; slug: string; name: string; category: DeckCategory; color_identity: string; card_count: number; parent_owner_handle: string | null; parent_slug: string | null; parent_name: string | null }>;
  const commanders = db.prepare(
    `SELECT c.oracle_id, c.name, c.image_art_crop, c.artist FROM deck_cards dc JOIN cards c ON c.oracle_id = dc.oracle_id
     WHERE dc.deck_id = ? AND dc.role = 'commander' AND dc.maybe = 0 ORDER BY c.name`,
  );
  const art = (deckId: number) => (commanders.all(deckId) as unknown as CardArt[]);
  return {
    handle: user.handle,
    // A provider's name (often a real one) shows only where the person already
    // shows it, on a Public deck's byline, or once they choose a name (§18.5).
    display_name: insider || user.name_chosen || decks.length ? user.display_name : user.handle,
    joined: user.created_at.slice(0, 7),
    banner: chosenArt(db, user.id, "banner"),
    avatar: avatar(db, user.id),
    decks: decks.map(d => {
      const cards = art(d.id);
      return {
        slug: d.slug, name: d.name, category: d.category, color_identity: d.color_identity, card_count: d.card_count,
        commanders: cards.map(c => c.name),
        commander_art: cards.map(creditedArt).filter((c): c is CardArt => c !== null),
        parent: publicParent(db, d.parent_slug && d.parent_owner_handle ? { owner_handle: d.parent_owner_handle, slug: d.parent_slug, name: d.parent_name ?? "" } : null),
      };
    }),
    comments: viewer?.via === "agent" ? null : profileComments(db, viewer, user.id, art),
  };
}

/** Their comments that anyone may read on a Public deck: not hidden by
 * reports, not on a deck with comments off, a hidden deck or a withheld
 * owner's. None for a viewer who blocked them (§19.2). */
function profileComments(db: Database, viewer: Actor | null, userId: number, art: (deckId: number) => CardArt[]): ProfileComment[] {
  if (viewer && isBlocked(db, viewer.user_id, userId)) return [];
  const rows = db.prepare(`SELECT c.id, c.body, c.created_at, d.id AS deck_id, d.slug, d.name, u.handle AS owner_handle
    FROM deck_comments c JOIN decks d ON d.id = c.deck_id JOIN users u ON u.id = d.user_id
    WHERE c.user_id = ? AND ${PUBLIC_DECK("d", "u")} AND NOT ${withheldSql("d", "u")}
      AND NOT EXISTS (SELECT 1 FROM comments_off o WHERE o.deck_id = d.id)
      AND NOT EXISTS (SELECT 1 FROM moderation_targets t WHERE t.kind = 'comment' AND t.ref = c.id AND t.hidden_at IS NOT NULL)
    ORDER BY c.id DESC LIMIT ${COMMENT_LIMIT}`).all(userId) as Array<{ id: number; body: string; created_at: string; deck_id: number; slug: string; name: string; owner_handle: string }>;
  const arts = new Map<number, CardArt[]>();
  return rows.map(r => {
    if (!arts.has(r.deck_id)) arts.set(r.deck_id, art(r.deck_id).map(creditedArt).filter((c): c is CardArt => c !== null));
    return { id: r.id, body: r.body, created_at: r.created_at, deck: { slug: r.slug, name: r.name, owner_handle: r.owner_handle, commander_art: arts.get(r.deck_id)! } };
  });
}

// ---------- editing (Settings ▸ Public profile) ----------

export const DISPLAY_NAME_LENGTH = 40;

/** Why a chosen display name is refused (§19.4), in plain words; null when it is fine. */
export function displayNameProblem(name: string): string | null {
  if (!name) return "Write a name.";
  if (name.length > DISPLAY_NAME_LENGTH) return `Keep the name to ${DISPLAY_NAME_LENGTH} characters.`;
  if (/\p{C}/u.test(name)) return "Use letters, digits, spaces and punctuation only.";
  // Staff and brand names, read without spaces or punctuation ("Multiverse Support").
  if (reservedHandle(name.normalize("NFKD").toLowerCase().replace(/[^a-z0-9]/g, ""))) return "That name is reserved. Choose another.";
  if (containsSlur(name)) return "That name isn't allowed here. Choose another.";
  return null;
}

/** One printing's art as Scryfall describes it. */
export interface ArtPrinting {
  id: string;
  oracle_id: string;
  set: string;
  set_name: string;
  collector_number: string;
  released_at: string;
  image_art_crop: string;
  artist: string;
}

type Fetch = (input: string, init: RequestInit) => Promise<Response>;
type ScryfallCard = {
  id?: string; oracle_id?: string; set?: string; set_name?: string; collector_number?: string; released_at?: string; artist?: string | null;
  image_uris?: { art_crop?: string }; card_faces?: Array<{ oracle_id?: string; artist?: string | null; image_uris?: { art_crop?: string } }>;
};
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const CACHE_MS = 24 * 3600_000, CACHE_CARDS = 500;

/** Every distinct artwork of one card, newest first, from Scryfall's search:
 * `oracleid:` names the card and `unique=art` keeps one printing per artwork
 * (https://scryfall.com/docs/api/cards/search, https://scryfall.com/docs/syntax,
 * read 2026-12-08; one page holds 175 cards). Answers are kept a day, as
 * Scryfall asks (https://scryfall.com/docs/api/rate-limits), and profile art can
 * only be one of the printings this lookup returned. The lookup runs outside
 * the database gate; saving reads only the cache. */
export function createArtPrintings(fetchImpl: Fetch = fetch) {
  const cache = new Map<string, { at: number; printings: ArtPrinting[] }>();
  return {
    async lookup(account: number, oracleId: string): Promise<ArtPrinting[]> {
      if (!UUID.test(oracleId)) throw new ServiceError("That is not a card id", 400);
      const key = account + "/" + oracleId;
      const hit = cache.get(key);
      if (hit && Date.now() - hit.at < CACHE_MS) return hit.printings;
      const url = `https://api.scryfall.com/cards/search?${new URLSearchParams({ q: `oracleid:${oracleId}`, unique: "art", order: "released", dir: "desc" })}`;
      const down = () => new ServiceError("Scryfall didn't answer. Try again in a moment.", 502);
      let data: ScryfallCard[];
      try {
        const res = await fetchImpl(url, { headers: { "User-Agent": "mtg-ecosystem-deckbuilder/0.1", Accept: "application/json" }, signal: AbortSignal.timeout(10_000) });
        // Scryfall answers a search that matches nothing with 404.
        if (!res.ok && res.status !== 404) throw down();
        data = res.ok ? ((await res.json()) as { data?: ScryfallCard[] }).data ?? [] : [];
      } catch (e) { throw e instanceof ServiceError ? e : down(); }
      const printings = data.flatMap((c): ArtPrinting[] => {
        const face = c.card_faces?.[0];
        const crop = c.image_uris?.art_crop ?? face?.image_uris?.art_crop;
        const artist = (c.image_uris ? c.artist : face?.artist ?? c.artist)?.trim();
        if ((c.oracle_id ?? face?.oracle_id) !== oracleId || !c.id || !UUID.test(c.id) || !artist || !isScryfallArtCrop(crop) || !imageKey(crop)?.startsWith("art/front/" + c.id + "@")) return [];
        return [{ id: c.id, oracle_id: oracleId, set: String(c.set ?? ""), set_name: String(c.set_name ?? ""), collector_number: String(c.collector_number ?? ""), released_at: String(c.released_at ?? ""), image_art_crop: crop, artist }];
      });
      cache.delete(key);
      cache.set(key, { at: Date.now(), printings });
      if (cache.size > CACHE_CARDS) cache.delete(cache.keys().next().value!);
      return printings;
    },
    offered(account: number, source: string) {
      for (const [key, hit] of cache) {
        if (key.startsWith(account + "/") && Date.now() - hit.at < CACHE_MS &&
            hit.printings.some(p => p.image_art_crop === source)) return true;
      }
      return false;
    },
    cached(account: number, oracleId: string): ArtPrinting[] | null {
      const key = account + "/" + oracleId;
      const hit = cache.get(key);
      return hit && Date.now() - hit.at < CACHE_MS ? hit.printings : null;
    },
  };
}

/** Saving either picture uses only a credited printing offered for the chosen card. */
export function updateProfile(db: Database, actor: Actor, input: { display_name?: unknown; banner?: unknown; avatar?: unknown }, printings: (oracleId: string) => ArtPrinting[] | null) {
  requireUi(actor, "change your profile");
  return withTransaction(db, () => {
    if (input.display_name !== undefined) {
      const name = String(input.display_name ?? "").trim().replace(/\s+/g, " ");
      const problem = displayNameProblem(name);
      if (problem) throw new ServiceError(problem);
      db.prepare("UPDATE users SET display_name = ?, name_chosen = 1 WHERE id = ?").run(name, actor.user_id);
    }
    for (const slot of ["banner", "avatar"] as const) {
      const choice = input[slot];
      if (choice === undefined) continue;
      let printing: ArtPrinting | undefined;
      if (choice !== null) {
        const { oracle_id, printing_id } = choice as { oracle_id?: unknown; printing_id?: unknown };
        if (!db.prepare("SELECT 1 FROM cards WHERE oracle_id = ?").get(String(oracle_id ?? ""))) throw new ServiceError("There is no card with that id", 404);
        printing = printings(String(oracle_id))?.find(p => p.id === printing_id);
        if (!printing) throw new ServiceError("That art is no longer on offer. Choose it again.", 409);
      }
      db.prepare(`UPDATE users SET ${slot}_oracle_id = ?, ${slot}_printing_id = ?, ${slot}_art_crop = ?, ${slot}_artist = ? WHERE id = ?`)
        .run(printing?.oracle_id ?? null, printing?.id ?? null, printing?.image_art_crop ?? null, printing?.artist ?? null, actor.user_id);
    }
    return accountInfo(db, actor);
  });
}
