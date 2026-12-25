import { requireDeck } from "../deck/service.ts";
import type { Actor } from "../actor.ts";
import type { Database } from "../sqlite.ts";
import { ACCOUNT_QUERY_LIMITS, ANONYMOUS_QUERY_LIMITS, parse, nameText, SearchError, type Node } from "./parse.ts";
import { typedNames } from "../card-names.ts";
import { DEFAULT_FORMAT, formatOf, legalitySql, NEVER_LEGAL, type Format, type Legality } from "../formats.ts";
import { closestNames } from "./closest.ts";
import { compile } from "./compile.ts";
import { priceResolver, type ResolvedPrice } from "../prices.ts";

export { SearchError };

export interface SearchResult extends ResolvedPrice {
  oracle_id: string;
  name: string;
  mana_cost: string | null;
  cmc: number;
  type_line: string;
  oracle_text: string;
  power: string | null;
  toughness: string | null;
  loyalty: string | null;
  color_identity: string;
  /** In the deck's format, or the default one; null until its card data is loaded. */
  legality: Legality | null;
  is_commander: number;
  image_small: string | null;
  image_normal: string | null;
  image_art_crop: string | null;
  artist: string | null;
  retired: number;
  /** A token or emblem from the token catalog, not a card; only with `tokens`. */
  token?: 1;
}

const resultColumns = (format: Format) =>
  "oracle_id, name, mana_cost, cmc, type_line, oracle_text, power, toughness, loyalty, color_identity, " +
  `${legalitySql(format)} AS legality, is_commander, image_small, image_normal, image_art_crop, artist, retired`;

export interface SearchPage {
  cards: SearchResult[];
  /** Every match, including those past the limit. */
  total: number;
  /** No card has the typed name; these have the closest ones, best first. */
  closest?: true;
}

/** `match` puts the card named as typed first, then names starting with the text. */
export const SEARCH_SORTS = ["match", "name", "mana", "price", "cheap"] as const;
export type SearchSort = (typeof SEARCH_SORTS)[number];
/** The most one search returns. */
export const MAX_RESULTS = 500;

export interface SearchOptions {
  sort?: SearchSort;
  anonymousLimits?: boolean;
  limit?: number;
  // Bitmask of the deck's color identity. When set, cards outside this
  // identity are excluded before the query runs (contract §4.2).
  colorIdentityMask?: number;
  // Deck context: enables slot:/tag: filters, and (unless disabled) applies
  // the deck's own color identity as the pre-filter.
  deckId?: number;
  filterByDeckIdentity?: boolean;
  /** Also searches the token catalog; its matches come first. */
  tokens?: boolean;
}

const COLOR_MASK = ["W", "U", "B", "R", "G"].map((c, i) => `(instr(colors, '${c}') > 0) * ${1 << i}`).join(" + ");
const NUMERIC = (column: string) => `CASE WHEN ${column} GLOB '[0-9]*' OR ${column} GLOB '[+-][0-9]*' THEN CAST(${column} AS REAL) END`;
/** Tokens and emblems are not cards (ingest skips their layouts); the token
 * catalog keeps their facts (token-catalog.ts). The same compiled query runs
 * over those facts shaped as card columns: no mana cost or value, a token's
 * colours as its identity, never legal or a commander. */
const TOKEN_CARDS = `WITH facts AS (
    SELECT oracle_id, json_extract(facts_json, '$.name') AS name, json_extract(facts_json, '$.type_line') AS type_line,
      json_extract(facts_json, '$.oracle_text') AS oracle_text, json_extract(facts_json, '$.power') AS power,
      json_extract(facts_json, '$.toughness') AS toughness, json_extract(facts_json, '$.colors') AS colors,
      json_extract(facts_json, '$.image_small') AS image_small, json_extract(facts_json, '$.image_normal') AS image_normal,
      json_extract(facts_json, '$.image_art_crop') AS image_art_crop FROM token_catalog),
  cards AS (SELECT oracle_id, name, NULL AS mana_cost, 0 AS cmc, type_line, oracle_text, power, toughness, NULL AS loyalty,
      ${NUMERIC("power")} AS power_num, ${NUMERIC("toughness")} AS toughness_num, NULL AS loyalty_num,
      colors, colors AS color_identity, ${COLOR_MASK} AS colors_mask, ${COLOR_MASK} AS ci_mask,
      length(colors) AS colors_count, length(colors) AS ci_count, '${NEVER_LEGAL}' AS legalities, 0 AS is_commander,
      image_small, image_normal, image_art_crop, NULL AS artist, 0 AS retired, oracle_text AS search_text, oracle_text AS full_search_text,
      '|' || lower(replace(replace(replace(replace(name, '''', ''), ',', ''), ' // ', ' '), '-', ' ')) || '|' AS search_name FROM facts)`;

/** Card facts are global; a viewer without an account searches them too (§18.6),
 * priced USD/lowest. A deck context is the owner's. */
export function search(db: Database, actor: Actor | null, query: string, opts: SearchOptions = {}): SearchPage {
  const format = opts.deckId === undefined ? DEFAULT_FORMAT : formatOf(requireDeck(db, actor!, opts.deckId).format);
  const allowed = `coalesce(${legalitySql(format)} IN ('legal', 'restricted'), 0)`, RESULT_COLUMNS = resultColumns(format);
  const prices = priceResolver(db, actor);
  const parsed = parse(query, actor && !opts.anonymousLimits ? ACCOUNT_QUERY_LIMITS : ANONYMOUS_QUERY_LIMITS);
  const context = { deckId: opts.deckId, prices: { USD: priceResolver(db, actor, "USD").sql("cards.oracle_id"), EUR: priceResolver(db, actor, "EUR").sql("cards.oracle_id") } };
  const { sql, params } = compile(parsed, context);
  const scope = [opts.deckId === undefined ? "retired = 0" :
    "(retired = 0 OR oracle_id IN (SELECT oracle_id FROM deck_cards WHERE deck_id = ?))"];
  const scopeParams = opts.deckId === undefined ? [] : [opts.deckId];
  let ciMask = opts.colorIdentityMask;
  if (ciMask === undefined && opts.deckId !== undefined && opts.filterByDeckIdentity !== false) {
    const deck = db.prepare("SELECT ci_mask FROM decks WHERE id = ?").get(opts.deckId) as
      | { ci_mask: number | null }
      | undefined;
    if (deck?.ci_mask != null) ciMask = deck.ci_mask;
  }
  if (ciMask !== undefined) {
    scope.push(`(ci_mask & ~${ciMask}) = 0`);
  }
  const limit = opts.limit ?? 50;
  /** For a name no card has: the cards with the closest names that meet the
   * rest of the search. A real name the rest rules out finds nothing. */
  const closest = (query: Node): SearchResult[] => {
    const terms = query.kind === "and" ? query.children : [query];
    const names = terms.filter((term) => term.kind === "name"), rest = terms.filter((term) => term.kind !== "name");
    if (!names.length) return [];
    const sources = opts.tokens ? [TOKEN_CARDS, ""] : [""];
    const named = compile({ kind: "and", children: names }, context);
    if (sources.some((source) => db.prepare(`${source} SELECT 1 FROM cards WHERE ${named.sql} LIMIT 1`).get(...named.params))) return [];
    const filter = rest.length ? compile({ kind: "and", children: rest }, context) : { sql: "1", params: [] };
    const rows = sources.flatMap((source) => db.prepare(`${source} SELECT oracle_id, search_name, ${allowed} AS legal
      FROM cards WHERE ${[filter.sql, ...scope].join(" AND ")}`).all(...filter.params, ...scopeParams) as unknown as Array<{ oracle_id: string; search_name: string; legal: number }>);
    const ids = closestNames(names.map((term) => term.value).join(" "), rows), marks = ids.map(() => "?").join(", ");
    const found = new Map(sources.flatMap((source) => db.prepare(`${source} SELECT ${RESULT_COLUMNS}${source && ", 1 AS token"} FROM cards WHERE oracle_id IN (${marks})`)
      .all(...ids) as unknown as SearchResult[]).map((card) => [card.oracle_id, card]));
    return ids.map((id) => found.get(id)!);
  };
  try {
    // SQLite reports an oversized expression when preparing, so both are inside.
    const where = `WHERE ${[sql, ...scope].join(" AND ")}`;
    params.push(...scopeParams);
    // The token named as typed (Treasure), then names starting with it, then
    // plain tokens before the two-sided ones that join their names.
    const typed = query.trim();
    const tokens = opts.tokens ? (db.prepare(`${TOKEN_CARDS} SELECT ${RESULT_COLUMNS}, 1 AS token FROM cards ${where}
      ORDER BY name = ? COLLATE NOCASE DESC, name LIKE ? || '%' DESC, instr(name, ' // ') > 0, name LIMIT ?`)
      .all(...params, typed, typed, limit) as unknown as SearchResult[]) : [];
    // Cards the format does not allow follow the rest, unless named exactly.
    const text = nameText(parsed), typedText = typedNames(text)[0] ?? "", price = prices.sql("cards.oracle_id");
    const orders: Record<SearchSort, [order: string, ...named: string[]]> = {
      match: [`search_name LIKE ? DESC, oracle_id IN (SELECT oracle_id FROM card_names WHERE name_norm = ?) DESC,
        ${allowed} DESC, search_name LIKE ? DESC`, `%|${typedText}|%`, text.toLowerCase().normalize("NFC"), `%|${typedText}%`],
      name: [`${allowed} DESC`],
      mana: [`${allowed} DESC, cmc`],
      price: [`${allowed} DESC, ${price} DESC NULLS LAST`],
      cheap: [`${allowed} DESC, ${price} ASC NULLS LAST`],
    };
    const [order, ...named] = orders[opts.sort ?? "match"];
    const room = limit - tokens.length;
    const cards = room > 0 ? db.prepare(`SELECT ${RESULT_COLUMNS} FROM cards ${where} ORDER BY ${order}, name COLLATE NOCASE LIMIT ?`)
      .all(...params, ...named, room) as unknown as SearchResult[] : [];
    // A list shorter than its limit is all there is; only a full one needs counting.
    const count = (source = "") => (db.prepare(`${source} SELECT count(*) AS n FROM cards ${where}`).get(...params) as { n: number }).n;
    const total = (opts.tokens && tokens.length === limit ? count(TOKEN_CARDS) : tokens.length)
      + (cards.length < room ? cards.length : count());
    if (total === 0) {
      const near = closest(parsed);
      if (near.length) return { cards: prices.resolve(near.slice(0, limit)), total: near.length, closest: true };
    }
    return { cards: prices.resolve([...tokens, ...cards]), total };
  } catch (e) {
    // The limits above should keep SQLite inside its own; if not, it is still the query's fault.
    if (e instanceof Error && /Expression tree is too large|too many terms|LIKE or GLOB pattern too complex/i.test(e.message))
      throw new SearchError("The search is too complex. Make several narrower searches.");
    throw e;
  }
}
