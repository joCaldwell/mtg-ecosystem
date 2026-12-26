import type { Actor } from "../actor.ts";
import type { Database } from "../sqlite.ts";
import { requireDeck, type Role } from "./service.ts";
import { tokenStatus, type TokenFacts } from "../token-catalog.ts";
import { ServiceError } from "../errors.ts";

export interface TokenProducer { oracle_id: string; name: string; quantity: number; role: Role }
export interface DeckToken extends TokenFacts { made_by: TokenProducer[]; producer_count: number }

/** One indexed join over the deck's non-maybe membership. No oracle parsing,
 * remote calls, full-catalog scan or per-card query on the serving path. */
export function deckTokens(db: Database, actor: Actor, deckId: number) {
  requireDeck(db, actor, deckId);
  const rows = db.prepare(`SELECT t.facts_json, c.oracle_id, c.name, dc.quantity, dc.role
    FROM deck_cards dc JOIN card_token_links l ON l.oracle_id = dc.oracle_id
    JOIN token_catalog t ON t.oracle_id = l.token_oracle_id
    JOIN cards c ON c.oracle_id = dc.oracle_id
    WHERE dc.deck_id = ? AND dc.maybe = 0 AND dc.quantity > 0 ORDER BY c.name, c.oracle_id`).all(deckId) as unknown as Array<TokenProducer & {facts_json: string}>;
  const tokens = new Map<string, DeckToken>();
  for (const { facts_json, ...producer } of rows) {
    const facts = JSON.parse(facts_json) as TokenFacts;
    let token = tokens.get(facts.oracle_id);
    if (!token) { token = { ...facts, made_by: [], producer_count: 0 }; tokens.set(facts.oracle_id, token); }
    token.made_by.push(producer);
    token.producer_count++;
  }
  const compare = (a: string, b: string) => a < b ? -1 : a > b ? 1 : 0;
  return { tokens: [...tokens.values()].sort((a, b) => compare(a.name, b.name) || compare(a.type_line, b.type_line) || compare(a.power ?? "", b.power ?? "") || compare(a.toughness ?? "", b.toughness ?? "") || compare(a.oracle_id, b.oracle_id)),
    tokens_status: tokenStatus(db) };
}

/** Creators per token-printings read: a live table asks for the cards whose
 * tokens it shows, never the whole catalog. */
export const TOKEN_PRINTINGS_LIMIT = 100;
const ORACLE_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
export type TokenPrinting = Pick<TokenFacts, "oracle_id" | "name" | "type_line" | "oracle_text" | "power" | "toughness" | "colors" | "keywords" | "image_normal" | "image_back">;

/** Each creator's tokens (Scryfall Related Card Objects, resolved by
 * printing id in `token-catalog.ts`), as token facts only: no deck or user
 * data. A creator with no tokens is left out. */
export function tokenPrintings(db: Database, creators: readonly string[]): { creators: Record<string, TokenPrinting[]> } {
  const ids = [...new Set(creators)];
  if (!ids.length || ids.length > TOKEN_PRINTINGS_LIMIT || !ids.every(id => ORACLE_ID.test(id)))
    throw new ServiceError(`made_by takes 1 to ${TOKEN_PRINTINGS_LIMIT} Oracle IDs`);
  const rows = db.prepare(`SELECT l.oracle_id AS creator, t.facts_json FROM card_token_links l
    JOIN token_catalog t ON t.oracle_id = l.token_oracle_id
    WHERE l.oracle_id IN (${ids.map(() => "?").join(",")}) ORDER BY l.oracle_id, t.oracle_id`).all(...ids) as unknown as Array<{ creator: string; facts_json: string }>;
  const out: Record<string, TokenPrinting[]> = {};
  for (const { creator, facts_json } of rows) (out[creator] ??= []).push(printing(facts_json));
  return { creators: out };
}
function printing(factsJson: string): TokenPrinting {
  const { oracle_id, name, type_line, oracle_text, power, toughness, colors, keywords, image_normal, image_back } = JSON.parse(factsJson) as TokenFacts;
  return { oracle_id, name, type_line, oracle_text, power, toughness, colors, keywords, image_normal, ...(image_back ? { image_back } : {}) };
}

/** A token's facts and every card known to make exactly it, by the same links. */
export type KnownToken = TokenPrinting & { makers: string[] };
/** The catalog tokens among these oracle ids;
 * an id that is no token (a card a copy is of) is left out. */
export function knownTokens(db: Database, tokens: readonly string[]): { tokens: Record<string, KnownToken> } {
  const ids = [...new Set(tokens)];
  if (!ids.length || ids.length > TOKEN_PRINTINGS_LIMIT || !ids.every(id => ORACLE_ID.test(id)))
    throw new ServiceError(`ids takes 1 to ${TOKEN_PRINTINGS_LIMIT} Oracle IDs`);
  const facts = db.prepare(`SELECT oracle_id, facts_json FROM token_catalog WHERE oracle_id IN (${ids.map(() => "?").join(",")})`)
    .all(...ids) as unknown as Array<{ oracle_id: string; facts_json: string }>;
  const makers = db.prepare("SELECT oracle_id FROM card_token_links WHERE token_oracle_id = ? ORDER BY oracle_id");
  return { tokens: Object.fromEntries(facts.map((row) => [row.oracle_id, { ...printing(row.facts_json),
    makers: (makers.all(row.oracle_id) as { oracle_id: string }[]).map((maker) => maker.oracle_id) }])) };
}
