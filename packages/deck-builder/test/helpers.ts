import type { Database } from "../src/sqlite.ts";
import { openDb } from "../src/db.ts";
import { ingestCards } from "../src/ingest.ts";
import { OWNER, agent } from "./actors.ts";
import { type Change, applyChanges } from "../src/deck/membership.ts";
import { type DeckCategory, type Role, createDeck } from "../src/deck/service.ts";
import { FIXTURES } from "./fixtures.ts";

export const AGENT = agent("test-agent");

/** A fresh in-memory database with the fixture cards. */
export function testDb(): Database {
  const db = openDb(":memory:");
  ingestCards(db, FIXTURES);
  return db;
}

let n = 0;
export function newDeck(db: Database, category: DeckCategory = "paper", name?: string): number {
  return createDeck(db, OWNER, name ?? `Deck ${++n}`, { category });
}

/** The owner adding one card directly, as the UI does. */
export function add(
  db: Database,
  deckId: number,
  oracleId: string,
  opts: { slotId?: number | null; role?: Role; quantity?: number } = {},
): number | null {
  return applyChanges(
    db,
    OWNER,
    deckId,
    [{ action: "add", oracle_id: oracleId, slot_id: opts.slotId, role: opts.role, quantity: opts.quantity }],
    { kind: "edit" },
  );
}

export function cut(db: Database, deckId: number, oracleId: string, opts: Partial<Extract<Change, { action: "cut" }>> = {}) {
  return applyChanges(db, OWNER, deckId, [{ action: "cut", oracle_id: oracleId, ...opts }], {
    kind: "edit",
  });
}

/** Takes a file back to version 43, whose rounds and replays hung on the game; it must hold none. */
export function withoutGameRecords(db: Database): void {
  db.exec(`DROP TRIGGER game_records_left; DROP TRIGGER game_records_orphaned; DROP TABLE game_rounds; DROP TABLE game_replays; DROP TABLE game_records;
    ALTER TABLE game_launches ADD COLUMN title TEXT;
    CREATE TABLE game_rounds (game_id TEXT NOT NULL, round INTEGER NOT NULL, cursor TEXT NOT NULL, final INTEGER NOT NULL, seats TEXT NOT NULL, PRIMARY KEY(game_id, round));
    CREATE TABLE game_replays (game_id TEXT PRIMARY KEY, schema_version INTEGER NOT NULL, rounds TEXT NOT NULL, partial INTEGER NOT NULL, step_count INTEGER NOT NULL,
      last_cursor TEXT NOT NULL, choices_count INTEGER NOT NULL, byte_length INTEGER NOT NULL, payload BLOB NOT NULL, updated_at INTEGER NOT NULL);
    UPDATE meta SET value = '43' WHERE key = 'schema_version';`);
}

/** Takes a file back to version 41, whose decks had no sideboard. */
export function withoutSideboards(db: Database): void {
  withoutGameRecords(db);
  const triggers = db.prepare("SELECT name, sql FROM sqlite_master WHERE type = 'trigger' AND instr(sql, 'deck_cards')").all() as { name: string; sql: string }[];
  const columns = "deck_id, oracle_id, slot_id, role, maybe, maybe_note, quantity, added_at, printings";
  db.exec(`PRAGMA foreign_keys = OFF; ${triggers.map(({ name }) => `DROP TRIGGER ${name};`).join(" ")}
    CREATE TABLE old_cards (deck_id INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE, oracle_id TEXT NOT NULL REFERENCES cards(oracle_id),
      slot_id INTEGER REFERENCES slots(id) ON DELETE SET NULL, role TEXT NOT NULL DEFAULT 'card', maybe INTEGER NOT NULL DEFAULT 0, maybe_note TEXT NOT NULL DEFAULT '',
      quantity INTEGER NOT NULL DEFAULT 1 CHECK (quantity >= 1), added_at TEXT NOT NULL DEFAULT (datetime('now')), printings TEXT NOT NULL DEFAULT '[]', PRIMARY KEY (deck_id, oracle_id));
    INSERT INTO old_cards (${columns}) SELECT ${columns} FROM deck_cards;
    DROP TABLE deck_cards; ALTER TABLE old_cards RENAME TO deck_cards; CREATE INDEX idx_deck_cards_card ON deck_cards(oracle_id);
    ${triggers.map(({ sql }) => `${sql};`).join("\n")}
    ALTER TABLE game_lobbies DROP COLUMN rules;
    ALTER TABLE log_cards DROP COLUMN side; ALTER TABLE proposal_items DROP COLUMN side;
    DROP TRIGGER game_launches_immutable; DROP INDEX idx_game_launches_match;
    ALTER TABLE game_launches DROP COLUMN match_number; ALTER TABLE game_launches DROP COLUMN match_id; DROP TABLE game_matches;
    UPDATE meta SET value = '41' WHERE key = 'schema_version'; PRAGMA foreign_keys = ON;`);
}
