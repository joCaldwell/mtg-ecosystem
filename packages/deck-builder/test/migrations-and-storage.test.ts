import { gunzipSync, gzipSync } from "node:zlib";
import { search } from "../src/search/index.ts";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import assert from "node:assert/strict";
import { backupDatabase, restoreDatabase } from "../src/backups.ts";
import { openDb, SCHEMA_VERSION, SchemaError } from "../src/db.ts";
import { applyChanges } from "../src/deck/membership.ts";
import { createDeck, getDeck, listDecks } from "../src/deck/service.ts";
import { ownershipEvidence } from "../src/deck/sourcing.ts";
import { formatOf } from "../src/formats.ts";
import { ingestCards } from "../src/ingest.ts";
import { acquireProcessLock } from "../src/process-lock.ts";
import { Database } from "../src/sqlite.ts";
import { OWNER } from "./actors.ts";
import { withoutGameRecords, withoutSideboards } from "./helpers.ts";
import { FIXTURES } from "./fixtures.ts";

const dir = mkdtempSync(join(tmpdir(), "deck-builder-migrations-"));
after(() => rmSync(dir, { recursive: true, force: true }));

test("new DB, stranger/future schema refusal, and backup/restore/retention", async () => {
  const freshPath = join(dir, "new.db");
  openDb(freshPath).close();
  const db = openDb(freshPath);
  assert.equal((db.prepare("SELECT value FROM meta WHERE key = 'schema_version'").get() as { value: string }).value, String(SCHEMA_VERSION));
  db.close();

  // Stranger DB is refused and left byte-for-byte untouched
  const otherPath = join(dir, "other.db");
  const other = new Database(otherPath);
  other.exec("CREATE TABLE decks (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO decks (name) VALUES ('mine');");
  other.close();
  const before = readFileSync(otherPath);
  assert.throws(() => openDb(otherPath), (e: Error) => e instanceof SchemaError && /left untouched/.test(e.message));
  assert.deepEqual(readFileSync(otherPath), before);

  // Future schema refused
  const futurePath = join(dir, "future.db");
  openDb(futurePath).close();
  const future = new Database(futurePath);
  future.exec("UPDATE meta SET value = '99' WHERE key = 'schema_version'");
  future.close();
  assert.throws(() => openDb(futurePath), new RegExp(`reports schema 99; this version uses ${SCHEMA_VERSION}`));

  // Backup captures committed WAL, retains 14 files, and restores a verified snapshot
  const target = join(dir, "restore.db"), data = join(dir, "backups-test");
  const source = openDb(target); createDeck(source, OWNER, "Before backup");
  const { file } = await backupDatabase(source, data);
  createDeck(source, OWNER, "After backup"); source.close();
  const held = acquireProcessLock(`${target}.server-lock`);
  await assert.rejects(restoreDatabase(file, target), /running/); held();
  assert.deepEqual(await restoreDatabase(file, target), { decks: 1 });
  const corrupt = join(dir, "not-a-db"); writeFileSync(corrupt, "bad");
  await assert.rejects(restoreDatabase(corrupt, target));
  const stillThere = openDb(target);
  assert.equal((stillThere.prepare("SELECT name FROM decks").get() as { name: string }).name, "Before backup");
  for (let day = 1; day <= 16; day++) await backupDatabase(stillThere, data, new Date(Date.UTC(2026, 0, day)));
  stillThere.close();
  assert.equal(readdirSync(join(data, "backups")).filter(f => f.endsWith(".db")).length, 14);
});

const master = (db: Database) => db.prepare("SELECT type,name,tbl_name,sql FROM sqlite_master ORDER BY type,name").all();
const rows = (db: Database, table: string) => db.prepare(`SELECT * FROM ${table}`).all().map(r => ({ ...r }));
const v21Schema = readFileSync(new URL("./schema/v21.sql", import.meta.url), "utf8");
/** A file as the last schema-21 build made it (test/schema/v21.sql). */
const v21Db = (path: string) => { const db = new Database(path, { timeout: 5000 }); db.exec(v21Schema); return db; };
const identity = { catalog_sha256: "a".repeat(64), profile: "synthetic", engine_build_id: "e", server_build_id: "s" };
test("a version 21 file with appended columns upgrades to a new file's exact shape and keeps its rows; older versions are refused untouched", () => {
  const path = join(dir, "v21.db"), old = v21Db(path);
  // Earlier installations gained these columns by ALTER, after resolved_at.
  old.exec(`ALTER TABLE proposal_items DROP COLUMN secondary_slot_ids_json;
    ALTER TABLE proposal_items DROP COLUMN to_maybe;
    ALTER TABLE proposal_items ADD COLUMN to_maybe INTEGER NOT NULL DEFAULT 0 CHECK (to_maybe IN (0, 1));
    ALTER TABLE proposal_items ADD COLUMN secondary_slot_ids_json TEXT;
    ALTER TABLE log_cards DROP COLUMN quantity;
    ALTER TABLE log_cards ADD COLUMN quantity INTEGER NOT NULL DEFAULT 1;
    INSERT INTO cards(oracle_id,name,cmc,type_line,oracle_text,colors,color_identity,colors_mask,ci_mask,colors_count,ci_count,commander_legality,is_commander,layout,search_text,full_search_text)
      VALUES ('id-forest','Urza''s Forest',0,'Land','','','',0,0,0,0,'legal',0,'normal','','');
    INSERT INTO decks(id,user_id,name,category) VALUES (7,1,'Kept deck','paper');
    INSERT INTO proposals(id,deck_id,author) VALUES (1,7,'owner');
    INSERT INTO proposal_items(proposal_id,action,oracle_id,reason,group_id,to_maybe,secondary_slot_ids_json)
      VALUES (1,'cut','id-forest','Adjust lands','swap',1,'[]');
    INSERT INTO log(id,deck_id,kind,author) VALUES (1,7,'edit','owner');
    INSERT INTO log_cards(log_id,deck_id,oracle_id,card_name,action,quantity,reason)
      VALUES (1,7,'id-forest','Forest','add',3,'Add lands');
    UPDATE sqlite_sequence SET seq=100 WHERE name='decks';
    INSERT INTO deck_cards(deck_id,oracle_id,quantity) VALUES (7,'id-forest',3);
    INSERT INTO ownership_evidence(oracle_id,status,basis,author,author_label) VALUES ('id-forest','owned','Have tag','migration','migration');`);
  const record = { id: "kept-match", identity, consumers_stopped: false, state: "completed", outcome: { kind: "draw" }, updated_at: 9 };
  const played = { bots: null, opponents: ["passive", "bot"], human_waiting_since: 5, host_waiting_since: 7 };
  old.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES(?,?,?,?,?)").run(record.id, 1, "req", "in", JSON.stringify({ ...record, ...played }));
  const before = { decks: rows(old, "decks").map(row => ({ ...row, format: "commander", cover_oracle_id: null })), cards: rows(old, "deck_cards").map(row => ({ ...row, printings: "[]", side: 0, side_printings: "[]" })), launches: rows(old, "game_launches").map(row => ({ ...row, shared: 0, match_id: null, match_number: null,
    record_json: JSON.stringify({ ...record, others: null, modes: ["person", "passive", "bot"], waits: [{ seat: 0, since: 5, host_since: 7 }], format: "commander" }) })) };
  const items = rows(old, "proposal_items").map(row => ({ ...row, printings: null, side: 0 }));
  const history = rows(old, "log_cards").map(row => ({ ...row, side: 0 }));
  old.close();

  const upgraded = openDb(path), fresh = openDb(":memory:");
  try {
    assert.deepEqual(master(upgraded), master(fresh));
    assert.deepEqual(rows(upgraded, "proposal_items"), items);
    assert.deepEqual(rows(upgraded, "log_cards"), history);
    assert.equal((upgraded.prepare("SELECT value FROM meta WHERE key='schema_version'").get() as { value: string }).value, String(SCHEMA_VERSION));
    assert.deepEqual({ decks: rows(upgraded, "decks"), cards: rows(upgraded, "deck_cards"), launches: rows(upgraded, "game_launches") }, before);
    assert.ok(listDecks(upgraded, OWNER).some(d => d.name === "Kept deck"));
    assert.equal(ownershipEvidence(upgraded, OWNER, "id-forest")[0]!.author_display, "System migration");
    assert.equal(search(upgraded, OWNER, "urzas").total, 1);
    // Only Commander's legality was kept, so a deck of another format waits for the next refresh.
    const list = () => getDeck(upgraded, OWNER, 7).computed.problems.map(p => p.code);
    assert.deepEqual(list(), ["size", "commanders", "copies"]);
    applyChanges(upgraded, OWNER, 7, [], { kind: "edit", format: formatOf("pioneer") });
    assert.deepEqual(list(), ["size", "legality_unknown"]);
    assert.ok(createDeck(upgraded, OWNER, "Next list") > 100);
    upgraded.prepare("DELETE FROM game_launches WHERE id=?").run(record.id);
    assert.deepEqual(JSON.parse((upgraded.prepare("SELECT target_json FROM game_stop_jobs WHERE id=?").get(record.id) as { target_json: string }).target_json), { id: record.id, identity });
    assert.deepEqual(upgraded.prepare("PRAGMA foreign_key_check").all(), []);
    // Version 41 had no sideboards: every row and what refers to it survives the rebuild, and no deck counts as edited.
    upgraded.exec(`INSERT INTO slots(id,deck_id,name) VALUES (1,7,'Lands'),(2,7,'Ramp'); INSERT INTO tags(id,deck_id,name) VALUES (1,7,'mine');
      CREATE TEMP TABLE one AS SELECT * FROM cards WHERE oracle_id='id-forest'; UPDATE one SET oracle_id='id-lead'; INSERT INTO cards SELECT * FROM one;
      UPDATE one SET oracle_id='id-maybe'; INSERT INTO cards SELECT * FROM one; DROP TABLE one;
      UPDATE deck_cards SET slot_id=1, added_at='2026-01-02 03:04:05', printings='[{"id":"p","set":"TST","number":"1","finish":"foil","quantity":2}]' WHERE oracle_id='id-forest';
      INSERT INTO deck_cards(deck_id,oracle_id,role) VALUES (7,'id-lead','commander'); INSERT INTO deck_cards(deck_id,oracle_id,maybe,maybe_note) VALUES (7,'id-maybe',1,'later');
      INSERT INTO deck_card_secondary_slots VALUES (7,'id-forest',2); INSERT INTO deck_card_tags VALUES (7,'id-forest',1),(7,'id-maybe',1);`);
    const kinds = ["decks", "deck_cards", "deck_card_secondary_slots", "deck_card_tags", "log_cards", "proposal_items"];
    const whole = kinds.map(table => rows(upgraded, table));
    withoutSideboards(upgraded);
    const again = openDb(path);
    assert.deepEqual([master(again), kinds.map(table => rows(again, table))], [master(fresh), whole]);
    again.close();
    withoutSideboards(upgraded);
    // Version 36 kept every deck's cards in a saved replay.
    const face = { name: "Seen", image_url: null }, card = (oracle_id: string) => ({ oracle_id, printing_id: "p", source_sha256: "s", ability_mapping: "unavailable", faces: [{ face_index: 0, ...face }] });
    const replay = { schema_version: 2, read: { match_id: "m", catalog_sha256: "c" }, metadata: { catalog_sha256: "c", cards: [card("seen"), card("revealed"), card("in-hand"), card("never-seen")] }, steps: [{ oracle_id: "seen", text: "never-seen", events: [{ cards: ["revealed"] }], view: { known_searched_hand: [[1, "in-hand"]] } }] };
    upgraded.exec(`PRAGMA foreign_keys = OFF; UPDATE meta SET value='36' WHERE key='schema_version';
      DROP VIEW game_grants; DROP TRIGGER blocks_part_people; DROP TRIGGER users_banned; DROP TRIGGER game_launches_stays_shared;
      DROP TABLE lobby_seats; DROP TABLE lobby_removed; DROP TABLE game_people; DROP TABLE game_lobbies; ALTER TABLE game_launches DROP COLUMN shared;
      DROP TRIGGER edit_version_decks; ALTER TABLE decks DROP COLUMN format; ALTER TABLE decks DROP COLUMN cover_oracle_id; ALTER TABLE log DROP COLUMN format_json;
      CREATE TRIGGER edit_version_decks AFTER UPDATE OF name ON decks BEGIN SELECT 1; END;
      ALTER TABLE cards ADD COLUMN commander_legality TEXT NOT NULL DEFAULT 'legal'; ALTER TABLE cards DROP COLUMN legalities; ALTER TABLE cards DROP COLUMN rarity`);
    for (const id of ["m", "unreadable", "malformed", "empty"]) upgraded.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES(?,1,?,'h',?)").run(id, id, JSON.stringify({ ...record, ...played, id }));
    upgraded.prepare("INSERT INTO game_replays VALUES('m',2,'[]',0,1,'1',0,1,?,0)").run(gzipSync(JSON.stringify(replay)));
    for (const [id, bytes] of [["unreadable", gzipSync(JSON.stringify(replay)).subarray(0, -8)], ["malformed", gzipSync('{"metadata":{"cards":{}}}')], ["empty", gzipSync("null")]] as const)
      upgraded.prepare("INSERT INTO game_replays VALUES(?,2,'[]',0,1,'1',0,1,?,0)").run(id, bytes);
    const next = openDb(path);
    const kept = next.prepare("SELECT payload, byte_length FROM game_replays").all() as { payload: Uint8Array; byte_length: number }[];
    next.close();
    assert.equal(kept.length, 1);
    const { payload, byte_length } = kept[0]!;
    assert.equal(byte_length, payload.length);
    assert.deepEqual(JSON.parse(gunzipSync(payload).toString()), { schema_version: 2, read: { match_id: "m" }, steps: replay.steps, cards: ["seen", "revealed", "in-hand"].map(oracle_id => ({ oracle_id, faces: [face] })) });
  } finally { upgraded.close(); fresh.close(); }
  openDb(path).close();

  for (const version of ["20", "10", "2"]) {
    const older = join(dir, `v${version}.db`), db = v21Db(older);
    db.prepare("UPDATE meta SET value=? WHERE key='schema_version'").run(version); db.close();
    const bytes = readFileSync(older);
    assert.throws(() => openDb(older), (e: Error) => e instanceof SchemaError && e.message.includes(`reports schema ${version}; this version uses ${SCHEMA_VERSION}`) && /left untouched/.test(e.message));
    assert.deepEqual(readFileSync(older), bytes);
  }
});

test("step 44 gives everybody their own record of a saved game, with nothing of anybody else's deck, and moves the owner's title, rounds and replay", () => {
  const path = join(dir, "records.db"), old = openDb(path);
  const [host, maya, gone] = ["host", "maya", "gone"].map(handle => Number(old.prepare("INSERT INTO users(handle,display_name) VALUES(?,?)").run(handle, handle).lastInsertRowid)) as [number, number, number];
  const deck = (id: string, own: object) => ({ ...own, sha256: "hash", cards: [{ oracle_id: `${id}-leads`, role: "commander", quantity: 1 }, { oracle_id: `${id}-secret`, role: "card", quantity: 1 }] });
  const bot = { id: "bot", format: "commander", identity, created_at: 1, updated_at: 5, completed_at: 4, state: "completed", pause: null, outcome: { kind: "win", winner: 1 }, modes: ["person", "bot"], deck: deck("mine", { deck_id: 7, revision: 2 }), others: [deck("other", { precon: 3, name: "Precon" })] };
  const friends = { ...bot, id: "friends", shared: true, server: "home", completed_at: undefined, state: "interrupted", pause: "owner_ended", outcome: null, out: [1], modes: ["person", "person", "person"], others: [deck("maya", { deck_id: 8, revision: 1 }), deck("gone", { deck_id: 9, revision: 1 })] };
  withoutGameRecords(old);
  const put = old.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json,title) VALUES(?,?,?,'h',?,?)");
  put.run("bot", host, "bot", JSON.stringify(bot), "Friday"); put.run("friends", host, "friends", JSON.stringify(friends), null); put.run("practice", host, "practice", JSON.stringify({ ...bot, id: "practice", practice: {} }), null);
  [host, maya, null].forEach((who, seat) => old.prepare("INSERT INTO game_people(game_id,seat,user_id,handle) VALUES('friends',?,?,'x')").run(seat, who));
  old.exec("INSERT INTO game_rounds VALUES('bot',3,'9',1,'[]'); INSERT INTO game_replays VALUES('bot',2,'[3]',0,2,'9',0,3,x'0102ff',6)");
  const before = [rows(old, "game_rounds"), rows(old, "game_replays")];
  old.close();
  const db = openDb(path);
  try {
    assert.deepEqual([rows(db, "game_rounds"), rows(db, "game_replays")], before.map(kept => kept.map(row => ({ user_id: host, ...row }))));
    const records = rows(db, "game_records") as Record<string, string | number | null>[];
    assert.deepEqual(records.map(r => [r.game_id, r.user_id, r.seat, r.title, r.fate, r.done_at, JSON.parse(String(r.result)).outcome]),
      [["bot", host, 0, "Friday", null, 4, { kind: "win", winner: 1 }], ["friends", host, 0, null, null, 5, null], ["friends", maya, 1, null, "out", 5, null]]);
    const hers = JSON.parse(String(records[2]!.facts));
    assert.deepEqual([hers.deck, hers.server, hers.seats], [{ deck_id: 8, revision: 1, cards: friends.others[0]!.cards }, undefined,
      [{ person: host, commanders: ["mine-leads"] }, { person: maya, commanders: ["maya-leads"] }, { person: null, commanders: ["gone-leads"] }]]);
    assert.deepEqual(db.prepare("PRAGMA foreign_key_check").all(), []);
  } finally { db.close(); }
});
