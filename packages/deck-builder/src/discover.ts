// Discovering Public decks (contract §18.6) and counting views (§19.7).
// A Browse tile is a subset of PublicDeckState's allowlist (§18.3); only
// Public decks are listed, never Unlisted or Private ones.

import { createHmac, randomBytes } from "node:crypto";
import type { Actor } from "./actor.ts";
import { creditedArt, type CardArt } from "./art.ts";
import { mapBracket, parseTarget } from "./deck/power.ts";
import type { DeckCategory } from "./deck/service.ts";
import { ServiceError } from "./errors.ts";
import { FORMATS, formatOf, sizeFits } from "./formats.ts";
import { priceResolver } from "./prices.ts";
import { withheldSql } from "./safety.ts";
import type { Database } from "./sqlite.ts";

/** Most viewed, and every view count shown, covers this many UTC days. */
export const VIEW_WINDOW_DAYS = 30;
export const SORTS = ["views", "copies", "new", "name", "price", "size", "bracket"] as const;
export type PublicDeckSort = (typeof SORTS)[number];

export interface PublicDeckTile {
  slug: string;
  name: string;
  category: DeckCategory;
  format: string;
  owner_handle: string;
  color_identity: string;
  commanders: string[];
  commander_art: CardArt[];
  card_count: number;
  price: { cents: number; currency: string; unpriced: number };
  /** The owner's power target as a bracket, if they set one. */
  bracket: { number: number; name: string } | null;
  views: number;
  copies: number;
  public_since: string;
}

export interface PublicDeckQuery {
  /** Deck name, a card in the deck (commanders included) or the owner's handle. */
  q?: string;
  name?: string;
  creator?: string;
  /** Exact card names selected from the catalog, including commanders but never Maybes. */
  include?: string[];
  exclude?: string[];
  complete?: boolean;
  /** Exact colour identity as WUBRG letters; "C" alone is colourless. */
  colors?: string;
  /** Price at most this, in the viewer's currency's minor unit. */
  max_cents?: number;
  bracket?: number;
  /** A commander's oracle id: decks led by that card. */
  commander?: string;
  sort?: PublicDeckSort;
  page?: number;
  limit?: number;
}

const utcDay = (at: Date) => at.toISOString().slice(0, 10);
const windowStart = (at: Date) => utcDay(new Date(at.getTime() - (VIEW_WINDOW_DAYS - 1) * 86_400_000));

/** Colours are a commander's identity, so only its formats have them (CR 903.4f). */
const LED = JSON.stringify(FORMATS.filter((format) => format.commanders).map((format) => format.id));
/** Copies are the people who forked it across owners (§18.4); a fork keeps its parent's slug. */
const COPIES = "(SELECT COUNT(DISTINCT f.user_id) FROM decks f WHERE f.parent_slug = d.slug AND f.user_id != d.user_id)";
const VIEWS = "(SELECT COUNT(*) FROM deck_views v WHERE v.deck_id = d.id AND v.day >= :since)";

export function viewsAndCopies(db: Database, deckId: number, now = new Date()): { views: number; copies: number } {
  return db.prepare(`SELECT ${VIEWS} AS views, ${COPIES} AS copies FROM decks d WHERE d.id = :id`)
    .get({ id: deckId, since: windowStart(now) }) as { views: number; copies: number };
}

export function listPublicDecks(db: Database, viewer: Actor | null, query: PublicDeckQuery, now = new Date()) {
  const sort = query.sort ?? "views";
  if (!SORTS.includes(sort)) throw new ServiceError("Unknown deck sort");
  const limit = Math.min(Math.max(query.limit ?? 24, 1), 48), page = Math.max(query.page ?? 1, 1);
  const text = (query.q ?? "").trim().slice(0, 100);
  const colors = query.colors?.toUpperCase() ?? null;
  if (colors !== null && !/^(C|W?U?B?R?G?)$/.test(colors)) throw new ServiceError("colors must be WUBRG letters in that order, or C");
  const prices = priceResolver(db, viewer);
  const where = ["d.visibility = 'public'", "d.slug IS NOT NULL", "u.deleted_at IS NULL", "u.id > 0", `NOT ${withheldSql("d", "u")}`];
  const params: Record<string, string | number> = { since: windowStart(now) };
  if (text) {
    // SQLite's lower() folds ASCII only, so both sides fold the same way: "Æther" finds Æther Vial.
    where.push(`(instr(lower(d.name), lower(:text)) OR instr(lower(u.handle), lower(:text)) OR EXISTS (SELECT 1 FROM deck_cards dc JOIN cards c ON c.oracle_id = dc.oracle_id
      WHERE dc.deck_id = d.id AND dc.maybe = 0 AND instr(lower(c.name), lower(:text))))`);
    params.text = text;
  }
  const name = query.name?.trim(), creator = query.creator?.trim().replace(/^@/, "");
  if (name) { where.push("instr(lower(d.name), lower(:name))"); params.name = name; }
  if (creator) { where.push("instr(lower(u.handle), lower(:creator))"); params.creator = creator; }
  for (const kind of ["include", "exclude"] as const) {
    const names = query[kind] ?? [];
    if (names.length > 10) throw new ServiceError("Choose up to ten cards per filter");
    names.forEach((card, i) => {
      const key = kind + i;
      params[key] = card;
      where.push(`${kind === "exclude" ? "NOT " : ""}EXISTS (
        SELECT 1 FROM deck_cards dc JOIN cards c ON c.oracle_id = dc.oracle_id
        WHERE dc.deck_id = d.id AND dc.maybe = 0 AND c.name = :${key} COLLATE NOCASE)`);
    });
  }
  if (colors !== null) { where.push("d.color_identity = :colors AND d.format IN (SELECT value FROM json_each(:led))"); params.led = LED; params.colors = colors === "C" ? "" : colors; }
  if (query.commander) {
    where.push("EXISTS (SELECT 1 FROM deck_cards dc WHERE dc.deck_id = d.id AND dc.role = 'commander' AND dc.maybe = 0 AND dc.oracle_id = :commander)");
    params.commander = query.commander;
  }
  const needPrice = sort === "price" || query.max_cents != null;
  const needCount = sort === "size" || !!query.complete;
  const needBracket = sort === "bracket" || query.bracket != null;

  const batchDeckPrices = (ids: number[]) => {
    const out = new Map<number, { cents: number; unpriced: number }>();
    if (!ids.length) return out;
    const storeList = prices.stores.map(s => `'${s}'`).join(",");
    const priceJoin = prices.stores.length === 1
      ? `LEFT JOIN card_prices cp ON cp.oracle_id = dc.oracle_id AND cp.currency = '${prices.currency}' AND cp.store = '${prices.stores[0]}'`
      : `LEFT JOIN (SELECT oracle_id, MIN(cents) AS cents FROM card_prices WHERE currency = '${prices.currency}' AND store IN (${storeList}) GROUP BY oracle_id) cp ON cp.oracle_id = dc.oracle_id`;
    for (let i = 0; i < ids.length; i += 400) {
      const chunk = ids.slice(i, i + 400);
      const marks = chunk.map(() => "?").join(",");
      const stats = db.prepare(
        `SELECT dc.deck_id,
                TOTAL(dc.quantity * cp.cents) AS cents,
                SUM(CASE WHEN cp.cents IS NULL THEN 1 ELSE 0 END) AS unpriced
         FROM deck_cards dc ${priceJoin}
         WHERE dc.deck_id IN (${marks}) AND dc.maybe = 0
         GROUP BY dc.deck_id`,
      ).all(...chunk) as Array<{ deck_id: number; cents: number; unpriced: number }>;
      for (const s of stats) out.set(s.deck_id, { cents: s.cents, unpriced: s.unpriced });
    }
    return out;
  };

  const rows = db.prepare(
    `SELECT d.id, d.slug, d.name, d.category, d.format, d.color_identity, u.handle AS owner_handle,
       s.at AS public_since, ${VIEWS} AS views, ${COPIES} AS copies${needBracket ? ", (SELECT target_json FROM power_targets t WHERE t.deck_id = d.id) AS target_json" : ""}${needCount ? ", (SELECT TOTAL(quantity) FROM deck_cards dc WHERE dc.deck_id = d.id AND dc.role != 'companion' AND dc.maybe = 0) AS card_count" : ""}
     FROM decks d JOIN users u ON u.id = d.user_id JOIN public_since s ON s.deck_id = d.id
     WHERE ${where.join(" AND ")}`,
  ).all(params) as unknown as Array<Omit<PublicDeckTile, "commanders" | "commander_art" | "price" | "bracket" | "card_count"> & { id: number; target_json?: string | null; card_count?: number }>;

  const allPrices = needPrice ? batchDeckPrices(rows.map(r => r.id)) : null;
  const parseBracket = (json: string | null | undefined) => {
    const target = json ? parseTarget(JSON.parse(json)) : null;
    const mapping = target ? mapBracket(target.profile, target.game_changers_max, { target: true }) : null;
    return mapping?.bracket != null ? { number: mapping.bracket, name: mapping.name! } : null;
  };

  const tiles = rows.map(r => {
    const p = allPrices?.get(r.id) ?? { cents: 0, unpriced: 0 };
    return {
      ...r,
      card_count: r.card_count ?? 0,
      cents: p.cents,
      unpriced: p.unpriced,
      bracket: needBracket ? parseBracket(r.target_json) : null,
    };
  }).filter(r => (!query.complete || sizeFits(formatOf(r.format), r.card_count)) && (query.max_cents == null || r.cents <= query.max_cents) && (query.bracket == null || r.bracket?.number === query.bracket));

  const order = {
    views: ["views", "copies", "public_since"], copies: ["copies", "views", "public_since"], new: ["public_since", "views", "copies"],
    name: [], price: [], size: ["card_count"], bracket: [],
  } as const;
  const byName = new Intl.Collator("en", { sensitivity: "base", numeric: true });
  tiles.sort((a, b) => {
    const diff = sort === "name" ? byName.compare(a.name, b.name)
      : sort === "price" ? a.cents - b.cents
      : sort === "bracket" ? (b.bracket?.number ?? 0) - (a.bracket?.number ?? 0) : 0;
    if (diff) return diff;
    for (const key of order[sort]) if (a[key] !== b[key]) return a[key]! < b[key]! ? 1 : -1;
    return a.slug < b.slug ? -1 : 1;
  });

  const shown = tiles.slice((page - 1) * limit, page * limit);
  const shownIds = shown.map(t => t.id);
  const shownPrices = allPrices ?? batchDeckPrices(shownIds);
  const shownCounts = new Map<number, number>();
  const shownTargets = new Map<number, string | null>();
  const shownCommanders = new Map<number, CardArt[]>();
  if (shownIds.length) {
    const marks = shownIds.map(() => "?").join(",");
    if (!needCount) {
      for (const r of db.prepare(
        `SELECT deck_id, TOTAL(quantity) AS card_count FROM deck_cards
         WHERE deck_id IN (${marks}) AND role != 'companion' AND maybe = 0 GROUP BY deck_id`,
      ).all(...shownIds) as Array<{ deck_id: number; card_count: number }>) {
        shownCounts.set(r.deck_id, r.card_count);
      }
    }
    if (!needBracket) {
      for (const r of db.prepare(
        `SELECT deck_id, target_json FROM power_targets WHERE deck_id IN (${marks})`,
      ).all(...shownIds) as Array<{ deck_id: number; target_json: string }>) {
        shownTargets.set(r.deck_id, r.target_json);
      }
    }
    for (const r of db.prepare(
      `SELECT dc.deck_id, c.oracle_id, c.name, c.image_art_crop, c.artist
       FROM deck_cards dc JOIN cards c ON c.oracle_id = dc.oracle_id
       WHERE dc.deck_id IN (${marks}) AND dc.role = 'commander' AND dc.maybe = 0 ORDER BY dc.deck_id, c.name`,
    ).all(...shownIds) as unknown as Array<CardArt & { deck_id: number }>) {
      const list = shownCommanders.get(r.deck_id) ?? [];
      list.push(r);
      shownCommanders.set(r.deck_id, list);
    }
  }

  return {
    decks: shown.map(({ id, target_json: _t, cents: _c, unpriced: _u, ...tile }): PublicDeckTile => {
      const cards = shownCommanders.get(id) ?? [];
      const p = shownPrices.get(id) ?? { cents: 0, unpriced: 0 };
      const card_count = needCount ? tile.card_count : (shownCounts.get(id) ?? 0);
      const bracket = needBracket ? tile.bracket : parseBracket(shownTargets.get(id));
      return {
        ...tile,
        card_count,
        bracket,
        commanders: cards.map(c => c.name),
        commander_art: cards.map(creditedArt).filter((c): c is CardArt => c !== null),
        price: { cents: p.cents, currency: prices.currency, unpriced: p.unpriced },
      };
    }),
    total: tiles.length,
    currency: prices.currency,
    /** The `commander` filter's card, so a page can name it with no deck listed. */
    commander: query.commander
      ? (db.prepare("SELECT oracle_id, name FROM cards WHERE oracle_id = ?").get(query.commander) as { oracle_id: string; name: string } | undefined) ?? null
      : null,
    next_page: page * limit < tiles.length ? page + 1 : null,
  };
}

// Crawlers and link unfurlers name themselves; a request naming nothing is not a reader either.
const BOT = /bot\b|bot\/|crawl|spider|slurp|preview|facebookexternalhit|embedly|whatsapp|telegram|discord|slack|skype|vkshare|pinterest|bitly|quora link|outbrain|nuzzel|w3c_validator|lighthouse|headless|curl|wget|python|go-http|okhttp|java\/|axios|node-fetch|undici|httpclient|feed|monitor|uptime|scan/i;
export function isBot(userAgent: string | undefined): boolean {
  return !userAgent?.trim() || BOT.test(userAgent);
}

// One salt per database for the current UTC day, kept only in memory: once the
// day ends no stored hash can be tied to an address or account again.
const salts = new WeakMap<Database, { day: string; key: Buffer }>();
function daySalt(db: Database, day: string): Buffer {
  const held = salts.get(db);
  if (held?.day === day) return held.key;
  const key = randomBytes(32);
  salts.set(db, { day, key });
  db.prepare("DELETE FROM deck_views WHERE day < ?").run(windowStart(new Date(`${day}T00:00:00Z`)));
  return key;
}

/** Counts one read of a shared deck's page (§19.7): once per viewer per UTC
 * day, never the owner's own, a bot's or a Playgroups deck's. `address` is the client's IP bucket
 * (mode.ts clientIp); only its salted hash is stored. The user agent is not
 * part of the key: changing it must not make a new viewer. */
export function recordView(db: Database, deck: { id: number; user_id: number; visibility: string }, viewer: Actor | null,
  client: { address: string; userAgent: string | undefined }, now = new Date()): void {
  // A Playgroups deck is read among friends, not counted (§18.8).
  if (viewer?.user_id === deck.user_id || deck.visibility === "playgroups" || isBot(client.userAgent)) return;
  const day = utcDay(now);
  const who = viewer ? `user:${viewer.user_id}` : `anon:${client.address}`;
  const hash = createHmac("sha256", daySalt(db, day)).update(who).digest("base64url");
  db.prepare("INSERT OR IGNORE INTO deck_views(deck_id, day, viewer) VALUES (?, ?, ?)").run(deck.id, day, hash);
}
