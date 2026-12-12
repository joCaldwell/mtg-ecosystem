import type { Database } from "./sqlite.ts";
import { creditedArt, type CardArt } from "./art.ts";
import { profileWithheld, withheldSql } from "./safety.ts";

/** A profile picture keeps the chosen printing's crop and artist across catalogue refreshes. */
export function chosenArt(db: Database, id: number, slot: "avatar" | "banner"): CardArt | null {
  const row = db.prepare(`SELECT c.oracle_id, c.name, u.${slot}_art_crop AS image_art_crop, u.${slot}_artist AS artist
    FROM users u JOIN cards c ON c.oracle_id = u.${slot}_oracle_id WHERE u.id = ? AND u.deleted_at IS NULL`).get(id) as CardArt | undefined;
  return row ? creditedArt(row) : null;
}

/** Automatic avatars use the newest public commander, or a group-visible one inside a playgroup. */
export function deckAvatar(db: Database, id: number, scope: "public" | "playgroups" = "public"): CardArt | null {
  const card = db.prepare(`SELECT c.oracle_id, c.name, c.image_art_crop, c.artist FROM decks d JOIN users u ON u.id = d.user_id
    JOIN deck_cards dc ON dc.deck_id = d.id AND dc.role = 'commander' AND dc.maybe = 0 JOIN cards c ON c.oracle_id = dc.oracle_id
    WHERE d.user_id = ? AND d.visibility IN ('public', ?) AND d.slug IS NOT NULL AND NOT ${withheldSql("d", "u")}
    ORDER BY d.id DESC, c.name LIMIT 1`).get(id, scope) as CardArt | undefined;
  return card ? creditedArt(card) : null;
}

/** Never surface a withheld profile's picture beside a post or comment. */
export function avatar(db: Database, id: number, scope: "public" | "playgroups" = "public"): CardArt | null {
  return profileWithheld(db, id) ? null : chosenArt(db, id, "avatar") ?? deckAvatar(db, id, scope);
}
