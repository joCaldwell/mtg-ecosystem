import { spawn } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import { displayAuthor } from "../src/actor.ts";
import { backupDatabase, restoreDatabase } from "../src/backups.ts";
import { openDb, PKG_ROOT, SCHEMA_VERSION, SchemaError } from "../src/db.ts";
import { getLogEntry } from "../src/deck/log.ts";
import { undo } from "../src/deck/membership.ts";
import { getPower, parseTarget, recordPowerAssessment, setPowerTarget } from "../src/deck/power.ts";
import { createProposal } from "../src/deck/proposals.ts";
import { createDeck, createSlot, createTag, getDeck, listDecks, organizeCard, setDeckCategory, shortlistCard } from "../src/deck/service.ts";
import { ownershipEvidence } from "../src/deck/sourcing.ts";
import { getProfile, listDocumentEdits, proposeDocumentEdit, setProfile } from "../src/documents.ts";
import { getFocus, setFocus } from "../src/focus.ts";
import { ingestCards, type ScryfallCard } from "../src/ingest.ts";
import { getBudgets, getMemory, listMemories, remember, setBudgets } from "../src/memory.ts";
import { getPlaytest, startPlaytest } from "../src/playtest/service.ts";
import { cheapestPrintings, getPriceSource, ingestPrices } from "../src/prices.ts";
import { acquireProcessLock } from "../src/process-lock.ts";
import { Database } from "../src/sqlite.ts";
import { deckState } from "../src/state.ts";
import { tokenStatus } from "../src/token-catalog.ts";
import { OWNER } from "./actors.ts";
import { FIXTURES } from "./fixtures.ts";
import { AGENT, add, cut } from "./helpers.ts";
import { legacyDb, removeCommands, removeIdentity, removePriceSources } from "./legacy-db.ts";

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

test("legacy schema migrations v2, v3, v4, v5, v7, v8, v9 preserve data and enforce constraints", () => {
  // v2 -> current
  {
    const path = join(dir, "v2.db"), old = legacyDb(path);
    ingestCards(old, FIXTURES);
    const id = createDeck(old, OWNER, "Existing deck", { category: "paper" });
    add(old, id, "id-solring");
    const before = getDeck(old, OWNER, id);
    old.exec("ALTER TABLE decks DROP COLUMN category; UPDATE meta SET value = '2' WHERE key = 'schema_version'");
    removeIdentity(old); old.close();
    const migrated = openDb(path);
    assert.equal(getDeck(migrated, OWNER, id).deck.category, "theorycrafted");
    assert.deepEqual(getDeck(migrated, OWNER, id).cards, before.cards);
    assert.throws(() => migrated.prepare("UPDATE decks SET category = 'unknown' WHERE id = ?").run(id), /CHECK/);
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    setDeckCategory(migrated, OWNER, id, "archived");
    migrated.close();
    const reopened = openDb(path);
    assert.equal(getDeck(reopened, OWNER, id).deck.category, "archived");
    assert.deepEqual(reopened.prepare("PRAGMA foreign_key_check").all(), []);
    reopened.close();
  }

  // v3 -> current + invalid legacy tag link rollback
  {
    const path = join(dir, "v3.db"), old = legacyDb(path);
    ingestCards(old, FIXTURES);
    const deck = createDeck(old, OWNER, "Tagged deck"), other = createDeck(old, OWNER, "Other deck");
    const tag = createTag(old, OWNER, deck, "Engine"), foreign = createTag(old, OWNER, other, "Engine");
    add(old, deck, "id-solring"); organizeCard(old, OWNER, deck, "id-solring", { tagIds: [tag] });
    const before = getDeck(old, OWNER, deck);
    old.exec(`CREATE TABLE legacy_tags (deck_id INTEGER NOT NULL, oracle_id TEXT NOT NULL, tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE, PRIMARY KEY (deck_id, oracle_id, tag_id), FOREIGN KEY (deck_id, oracle_id) REFERENCES deck_cards(deck_id, oracle_id) ON DELETE CASCADE);
      INSERT INTO legacy_tags SELECT * FROM deck_card_tags; DROP TABLE deck_card_tags; ALTER TABLE legacy_tags RENAME TO deck_card_tags; DROP INDEX idx_tags_deck_id; UPDATE meta SET value = '3' WHERE key = 'schema_version';`);
    removeIdentity(old); old.close();
    const migrated = openDb(path);
    assert.deepEqual(getDeck(migrated, OWNER, deck), before);
    assert.throws(() => migrated.prepare("INSERT INTO deck_card_tags VALUES (?, ?, ?)").run(deck, "id-solring", foreign), /FOREIGN KEY/);
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    migrated.close();
    const reopened = openDb(path);
    assert.deepEqual(getDeck(reopened, OWNER, deck), before);
    reopened.prepare("DELETE FROM tags WHERE id = ?").run(tag);
    assert.deepEqual(getDeck(reopened, OWNER, deck).cards[0].tag_ids, []);
    reopened.close();

    const badPath = join(dir, "v3-bad.db"), bad = legacyDb(badPath);
    ingestCards(bad, FIXTURES);
    const bd = createDeck(bad, OWNER, "Bad"), bo = createDeck(bad, OWNER, "Other");
    const bt = createTag(bad, OWNER, bo, "Engine"); add(bad, bd, "id-solring");
    bad.exec(`DROP TABLE deck_card_tags; CREATE TABLE deck_card_tags (deck_id INTEGER NOT NULL, oracle_id TEXT NOT NULL, tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE, PRIMARY KEY (deck_id, oracle_id, tag_id), FOREIGN KEY (deck_id, oracle_id) REFERENCES deck_cards(deck_id, oracle_id) ON DELETE CASCADE); UPDATE meta SET value = '3' WHERE key = 'schema_version';`);
    bad.prepare("INSERT INTO deck_card_tags VALUES (?, ?, ?)").run(bd, "id-solring", bt);
    removeIdentity(bad); bad.close();
    assert.throws(() => openDb(badPath), /FOREIGN KEY/);
    const unchanged = new Database(badPath);
    assert.equal((unchanged.prepare("SELECT value FROM meta WHERE key = 'schema_version'").get() as { value: string }).value, "3");
    assert.equal((unchanged.prepare("SELECT tag_id FROM deck_card_tags WHERE deck_id = ? AND oracle_id = ?").get(bd, "id-solring") as { tag_id: number }).tag_id, bt);
    assert.equal(unchanged.prepare("SELECT 1 FROM sqlite_master WHERE name = 'deck_card_tags_v4'").get(), undefined);
    unchanged.close();
  }

  // v4 -> current (document edits & unknown Game Changer metadata)
  {
    const path = join(dir, "v4.db"), old = legacyDb(path);
    ingestCards(old, FIXTURES);
    const id = createDeck(old, OWNER, "Power migration", { category: "paper" });
    add(old, id, "id-solring");
    const edit = proposeDocumentEdit(old, AGENT, id, "thesis", { content: "Existing thesis" }, "Owner requested it.");
    old.exec("UPDATE sqlite_sequence SET seq = 100 WHERE name = 'document_edits'; ALTER TABLE cards DROP COLUMN game_changer; DROP TABLE power_assessments; DROP TABLE power_targets; UPDATE meta SET value = '4' WHERE key = 'schema_version'");
    removeIdentity(old); old.close();
    const migrated = openDb(path);
    assert.equal(getPower(migrated, OWNER, id).game_changers.unknown_cards, 1);
    assert.equal(listDocumentEdits(migrated, OWNER, { deckId: id })[0].id, edit.edit_id);
    assert.equal(proposeDocumentEdit(migrated, AGENT, id, "power_target", { target: parseTarget({ profile: {} }) }, "Set.").edit_id, 101);
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    migrated.close();
    const reopened = openDb(path);
    assert.equal(listDocumentEdits(reopened, OWNER, { deckId: id }).length, 2);
    reopened.close();
  }

  // v5 -> current (discards in_paper, preserves cards/tags/undo, creates no replacement tag)
  {
    const path = join(dir, "v5.db"), old = legacyDb(path);
    ingestCards(old, FIXTURES);
    const deck = createDeck(old, OWNER, "Assembled", { category: "paper" });
    const slot = createSlot(old, OWNER, deck, "Ramp"), tag = createTag(old, OWNER, deck, "Need to get");
    add(old, deck, "id-solring", { slotId: slot }); organizeCard(old, OWNER, deck, "id-solring", { tagIds: [tag] });
    shortlistCard(old, OWNER, deck, "id-counterspell", "Later.");
    const entry = cut(old, deck, "id-solring")!;
    old.exec("ALTER TABLE deck_cards ADD COLUMN in_paper INTEGER NOT NULL DEFAULT 0");
    old.prepare("UPDATE deck_cards SET in_paper = 1 WHERE deck_id = ?").run(deck);
    old.prepare("UPDATE log_cards SET before_json = json_set(before_json, '$.in_paper', 1) WHERE log_id = ?").run(entry);
    old.exec("UPDATE meta SET value = '5' WHERE key = 'schema_version'");
    const before = getDeck(old, OWNER, deck);
    removeIdentity(old); old.close();
    const migrated = openDb(path);
    assert.deepEqual(getDeck(migrated, OWNER, deck), before);
    assert.ok(!migrated.prepare("PRAGMA table_info(deck_cards)").all().some((c: any) => c.name === "in_paper"));
    const snapshot = migrated.prepare("SELECT before_json FROM log_cards WHERE log_id = ?").get(entry) as { before_json: string };
    assert.ok(!snapshot.before_json.includes("in_paper"), "before_json drops in_paper");
    undo(migrated, OWNER, entry);
    const restored = getDeck(migrated, OWNER, deck).cards.find(c => c.oracle_id === "id-solring")!;
    assert.deepEqual([restored.slot_id, restored.tag_ids], [slot, [tag]]);
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    migrated.close();
    const reopened = openDb(path);
    assert.deepEqual(getDeck(reopened, OWNER, deck).tags.map(t => ({ ...t })), [{ id: tag, name: "Need to get" }], "migration creates no replacement tag");
    assert.equal(getDeck(reopened, OWNER, deck).cards.length, 2);
    reopened.close();
  }

  // v7 -> current (secondary purposes & historical undo preserves slots and tags)
  {
    const path = join(dir, "v7.db"), old = legacyDb(path);
    ingestCards(old, FIXTURES);
    const deck = createDeck(old, OWNER, "Purposes"), primary = createSlot(old, OWNER, deck, "Ramp", 1, 2);
    const tag = createTag(old, OWNER, deck, "Owned");
    add(old, deck, "id-solring", { slotId: primary }); organizeCard(old, OWNER, deck, "id-solring", { tagIds: [tag] });
    const cutId = cut(old, deck, "id-solring")!;
    old.prepare("UPDATE log_cards SET before_json = json_remove(before_json, '$.secondary_slot_ids') WHERE log_id = ?").run(cutId);
    old.exec("DROP TRIGGER primary_slot_not_secondary; DROP TABLE deck_card_secondary_slots; ALTER TABLE proposal_items DROP COLUMN secondary_slot_ids_json; UPDATE meta SET value = '7' WHERE key = 'schema_version'");
    removeIdentity(old); old.close();
    const migrated = openDb(path);
    undo(migrated, OWNER, cutId);
    const restored = getDeck(migrated, OWNER, deck).cards[0];
    assert.deepEqual([restored.slot_id, restored.tag_ids, restored.secondary_slot_ids], [primary, [tag], []]);
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    migrated.close();
    const reopened = openDb(path);
    assert.deepEqual(getDeck(reopened, OWNER, deck).cards[0].tag_ids, [tag]);
    reopened.close();
  }

  // v8 -> current (drops Draft/Active status, preserves slots/tags/cards)
  {
    const path = join(dir, "v8.db"), old = legacyDb(path);
    ingestCards(old, FIXTURES);
    const ids = (["paper", "theorycrafted", "archived"] as const).map((cat, i) => {
      const id = createDeck(old, OWNER, `Lifecycle ${i}`);
      const slot = createSlot(old, OWNER, id, "Ramp"), tag = createTag(old, OWNER, id, "Have");
      add(old, id, "id-solring", { slotId: slot }); organizeCard(old, OWNER, id, "id-solring", { tagIds: [tag] });
      setDeckCategory(old, OWNER, id, cat); return id;
    });
    const before = ids.map(id => getDeck(old, OWNER, id));
    old.exec("ALTER TABLE decks ADD COLUMN status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('draft', 'active')); UPDATE meta SET value = '8' WHERE key = 'schema_version'");
    old.prepare("UPDATE decks SET status = 'draft' WHERE id = ?").run(ids[0]);
    removeIdentity(old); old.close();
    const migrated = openDb(path);
    assert.deepEqual(ids.map(id => getDeck(migrated, OWNER, id)), before);
    assert.ok(!migrated.prepare("PRAGMA table_info(decks)").all().some((c: any) => c.name === "status"));
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    migrated.close();
    const reopened = openDb(path);
    assert.deepEqual(ids.map(id => getDeck(reopened, OWNER, id)), before);
    reopened.close();
  }

  // v9 -> current (Have evidence & proposal bases)
  {
    const path = join(dir, "v9.db"), old = legacyDb(path);
    ingestCards(old, FIXTURES);
    const id = createDeck(old, OWNER, "Sourcing"); add(old, id, "id-solring");
    organizeCard(old, OWNER, id, "id-solring", { tagIds: [createTag(old, OWNER, id, "Have")] });
    const editId = proposeDocumentEdit(old, AGENT, id, "thesis", { content: "Plan" }, "Req").edit_id;
    const before = getDeck(old, OWNER, id);
    old.exec("DROP TABLE ownership_evidence; ALTER TABLE proposals DROP COLUMN base_revision; ALTER TABLE proposals DROP COLUMN disposition; ALTER TABLE proposals DROP COLUMN superseded_by; ALTER TABLE document_edits DROP COLUMN base_revision; ALTER TABLE document_edits DROP COLUMN disposition; ALTER TABLE document_edits DROP COLUMN superseded_by; ALTER TABLE document_edits DROP COLUMN group_id; UPDATE meta SET value = '9' WHERE key = 'schema_version'");
    removeIdentity(old); old.close();
    const migrated = openDb(path);
    assert.deepEqual(getDeck(migrated, OWNER, id), before);
    const ev = migrated.prepare("SELECT status, quantity FROM ownership_evidence").all() as any[];
    assert.deepEqual(ev.map(r => ({ ...r })), [{ status: "owned", quantity: null }]);
    assert.equal(listDocumentEdits(migrated, OWNER, { deckId: id })[0].id, editId);
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    migrated.close();
    const reopened = openDb(path);
    assert.deepEqual(reopened.prepare("SELECT status, quantity FROM ownership_evidence").all().map((r: any) => ({ ...r })), [{ status: "owned", quantity: null }]);
    reopened.close();
  }
});

test("v10 identity, v12 prices, v16 tokens and v18/v20 game-stop + playtest_unreadable migrations", async () => {
  // v10 identity migration + legacy FK rollback
  {
    const path = join(dir, "v10.db"), old = legacyDb(path);
    ingestCards(old, FIXTURES);
    const deck = createDeck(old, OWNER, "Tenant deck", { category: "paper" });
    add(old, deck, "id-forest", { quantity: 7 });
    organizeCard(old, OWNER, deck, "id-forest", { tagIds: [createTag(old, OWNER, deck, "Have")] });
    setProfile(old, OWNER, "Profile"); setBudgets(old, OWNER, { global: 1234 }); setFocus(old, OWNER, deck);
    remember(old, OWNER, { scope: "global", text: "Global pref" });
    remember(old, AGENT, { scope: "deck", deck_id: deck, text: "Deck pref" });
    proposeDocumentEdit(old, AGENT, null, "profile", { content: "Prop" }, "Req");
    createProposal(old, AGENT, deck, { items: [{ action: "add", oracle_id: "id-solring", reason: "Req" }] });
    setPowerTarget(old, OWNER, deck, { profile: {} });
    recordPowerAssessment(old, AGENT, deck, { profile: {}, revision: 1, evidence: "list", confidence: "tentative", notes: "Note" });
    const session = startPlaytest(old, OWNER, deck, { mode: "practice" });
    const before = { deck: getDeck(old, OWNER, deck), profile: getProfile(old, OWNER), memories: listMemories(old, OWNER, { status: "any" }) };
    removeIdentity(old);
    old.exec("UPDATE meta SET value = '10' WHERE key = 'schema_version'; UPDATE sqlite_sequence SET seq = 100 WHERE name = 'decks'");
    assert.equal(old.prepare("SELECT 1 FROM sqlite_master WHERE name = 'users'").get(), undefined, "fixture is truly v10");
    old.close();
    const db = openDb(path);
    try {
      assert.deepEqual(getDeck(db, OWNER, deck), before.deck);
      assert.deepEqual(getProfile(db, OWNER), before.profile);
      assert.deepEqual(listMemories(db, OWNER, { status: "any" }), before.memories);
      assert.equal(getBudgets(db, OWNER).global, 1234); assert.equal(getFocus(db, OWNER)!.deck_id, deck);
      assert.deepEqual(getPlaytest(db, OWNER, deck), session);
      assert.equal((db.prepare("SELECT COUNT(*) n FROM meta WHERE key LIKE 'setting:%'").get() as { n: number }).n, 0);
      for (const table of ["decks", "memories", "document_edits", "log", "activity", "ownership_evidence", "profile", "playtest_sessions"]) {
        assert.equal((db.prepare(`SELECT COUNT(*) n FROM ${table} WHERE user_id != 1`).get() as { n: number }).n, 0, table);
      }
      for (const table of ["memories", "document_edits", "log", "ownership_evidence", "proposals", "power_targets", "power_assessments"]) {
        const rows = db.prepare(`SELECT author, author_user_id, author_via, author_label FROM ${table}`).all() as any[];
        assert.ok(rows.length, table);
        for (const row of rows) assert.deepEqual({ ...row }, { author: row.author, author_user_id: 1, author_via: row.author === "owner" ? "ui" : "agent", author_label: row.author === "owner" ? "ui" : row.author });
      }
      const columns = db.prepare("PRAGMA table_info(playtest_sessions)").all() as { name: string; pk: number }[];
      assert.deepEqual(columns.filter(c => c.pk).map(c => c.name), ["deck_id", "user_id"]);
      assert.ok(createDeck(db, OWNER, "Monotonic") > 100);
      db.exec("INSERT INTO users (id,handle,display_name) VALUES (2,'second','Second')");
      const second = { ...OWNER, user_id: 2 };
      createDeck(db, second, "Tenant deck");
      assert.equal(listDecks(db, second).length, 1);
      assert.equal(listMemories(db, second).length, 0);
      assert.equal(getProfile(db, second).body_md, "");
      setProfile(db, second, "Second profile");
      assert.equal(getProfile(db, OWNER).body_md, before.profile.body_md);
      assert.deepEqual(db.prepare("PRAGMA foreign_key_check").all(), []);
    } finally { db.close(); }
    openDb(path).close();

    // v10 legacy FK failure rolls back identity tables and preserves original row
    const badPath = join(dir, "v10-bad.db"), bad = legacyDb(badPath);
    removeIdentity(bad);
    bad.exec("PRAGMA foreign_keys = OFF; UPDATE meta SET value = '10' WHERE key = 'schema_version'; INSERT INTO memories(text,scope,deck_id,basis,author) VALUES ('Broken link','deck',999,'inferred','agent')");
    bad.close();
    assert.throws(() => openDb(badPath), /FOREIGN KEY/);
    const unchanged = new Database(badPath);
    assert.equal((unchanged.prepare("SELECT value FROM meta WHERE key='schema_version'").get() as { value: string }).value, "10");
    assert.equal(unchanged.prepare("SELECT 1 FROM sqlite_master WHERE name = 'users'").get(), undefined);
    assert.ok(!(unchanged.prepare("PRAGMA table_info(memories)").all() as { name: string }[]).some(c => c.name === "user_id"));
    assert.equal((unchanged.prepare("SELECT deck_id FROM memories").get() as { deck_id: number }).deck_id, 999);
    unchanged.close();
  }

  // v12 prices -> current
  {
    const file = join(dir, "v12.db"), db = legacyDb(file);
    ingestCards(db, FIXTURES);
    const deck = createDeck(db, OWNER, "Price deck"); add(db, deck, "id-solring");
    await ingestPrices(db, await cheapestPrintings([{ oracle_id: "id-solring", set: "test", collector_number: "1", games: ["paper"], prices: { usd: "1.19" } }]), "2026-10-25T00:00:00Z");
    const before = getDeck(db, OWNER, deck);
    removePriceSources(db); db.exec("UPDATE meta SET value='12' WHERE key='schema_version'"); db.close();
    const migrated = openDb(file);
    assert.deepEqual(getDeck(migrated, OWNER, deck), before);
    assert.deepEqual(getPriceSource(migrated, OWNER), { currency: "USD", store: "lowest" });
    assert.deepEqual({ ...migrated.prepare("SELECT * FROM card_prices").get() }, { oracle_id: "id-solring", store: "tcgplayer", currency: "USD", cents: 119, set_code: "test", collector_number: "1", finish: "nonfoil" });
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    migrated.close();
    const reopened = openDb(file);
    assert.deepEqual(getDeck(reopened, OWNER, deck), before);
    reopened.close();
  }

  // v15 -> v16 tokens catalog (preserves raw decks row & FKs)
  {
    const fixture = JSON.parse(readFileSync(new URL("./fixtures/deck-tokens.json", import.meta.url), "utf8")) as { producers: ScryfallCard[] };
    const path = join(dir, "v15.db"), old = legacyDb(path);
    ingestCards(old, fixture.producers);
    const deck = createDeck(old, OWNER, "Hosted"); add(old, deck, fixture.producers[2]!.oracle_id!, { role: "commander" });
    const rawBefore = { ...(old.prepare("SELECT * FROM decks WHERE id = ?").get(deck) as Record<string, unknown>) };
    old.exec("DROP TABLE card_token_links; DROP TABLE token_catalog; UPDATE meta SET value = '15' WHERE key = 'schema_version'");
    removeCommands(old); old.close();
    const migrated = openDb(path);
    assert.deepEqual({ ...(migrated.prepare("SELECT * FROM decks WHERE id = ?").get(deck) as Record<string, unknown>) }, rawBefore);
    assert.equal(deckState(migrated, OWNER, deck).cards[0]!.oracle_id, fixture.producers[2]!.oracle_id);
    assert.deepEqual(tokenStatus(migrated), { ready: false, as_of: null, source: "Scryfall" });
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    migrated.close();
    const reopened = openDb(path);
    assert.deepEqual({ ...(reopened.prepare("SELECT * FROM decks WHERE id = ?").get(deck) as Record<string, unknown>) }, rawBefore);
    reopened.close();
  }

  // v18 -> current (game_stop_jobs + playtest_unreadable, preserves game_launches.record_json)
  {
    const path = join(dir, "v18.db"), old = openDb(path);
    const deck = createDeck(old, OWNER, "v18 deck"), before = getDeck(old, OWNER, deck);
    const identity = { catalog_sha256: "a".repeat(64), profile: "synthetic", engine_build_id: "e", server_build_id: "s" };
    const record = { id: "synthetic-match", identity, consumers_stopped: false };
    old.exec("DROP TRIGGER game_launches_stop_handoff; DROP TABLE game_stop_jobs; UPDATE meta SET value='18' WHERE key='schema_version'");
    old.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES(?,?,?,?,?)").run(record.id, OWNER.user_id, "req", "in", JSON.stringify(record));
    old.close();
    const upgraded = openDb(path);
    assert.equal((upgraded.prepare("SELECT value FROM meta WHERE key='schema_version'").get() as { value: string }).value, String(SCHEMA_VERSION));
    assert.equal((upgraded.prepare("SELECT record_json FROM game_launches WHERE id=?").get(record.id) as { record_json: string }).record_json, JSON.stringify(record));
    assert.deepEqual(getDeck(upgraded, OWNER, deck), before);
    assert.ok(upgraded.prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='playtest_unreadable'").get());
    upgraded.prepare("DELETE FROM game_launches WHERE id=?").run(record.id);
    assert.deepEqual(JSON.parse((upgraded.prepare("SELECT target_json FROM game_stop_jobs WHERE id=?").get(record.id) as { target_json: string }).target_json), { id: record.id, identity });
    assert.deepEqual(upgraded.prepare("PRAGMA foreign_key_check").all(), []);
    upgraded.close();
    const reopened = openDb(path);
    assert.ok(reopened.prepare("SELECT id FROM game_stop_jobs WHERE id=?").get(record.id));
    assert.deepEqual(getDeck(reopened, OWNER, deck), before);
    reopened.close();
  }
});

const frozenV10Schema = readFileSync(new URL("./schema/v10.sql", import.meta.url), "utf8");
const v10Db = (path: string) => { const db = new Database(path, { timeout: 5000 }); db.exec(frozenV10Schema); return db; };
const master = (db: Database) => db.prepare("SELECT type,name,tbl_name,sql FROM sqlite_master ORDER BY type,name").all();

test("frozen main v10 schema matches fresh sqlite_master, rolls back FK failures, and serializes concurrent openers", { timeout: 15_000 }, async () => {
  // Exact sqlite_master parity + historical author display
  const path = join(dir, "frozen-v10.db"), old = v10Db(path);
  old.exec("ALTER TABLE cards ADD COLUMN artist TEXT");
  ingestCards(old, FIXTURES);
  old.exec(`INSERT INTO decks(id,name,category) VALUES (7,'Previous deck','paper');
    UPDATE sqlite_sequence SET seq=100 WHERE name='decks';
    INSERT INTO log(deck_id,kind,author) VALUES (7,'edit','owner (from v1)');
    INSERT INTO memories(text,scope,basis,author,owner_touched) VALUES ('Historical human preference','global','stated','owner (from v1)',1);
    INSERT INTO ownership_evidence(oracle_id,status,basis,author) VALUES ('id-forest','owned','Migrated explicit Have tag','migration');`);
  old.close();
  const migrated = openDb(path), fresh = openDb(":memory:");
  try {
    assert.deepEqual(master(migrated), master(fresh));
    for (const row of [getMemory(migrated, OWNER, 1), getLogEntry(migrated, OWNER, 1)!]) {
      assert.equal(row.author_display, "owner"); assert.equal(row.author_via, "ui");
    }
    assert.equal(ownershipEvidence(migrated, OWNER, "id-forest")[0].author_display, "System migration");
    assert.equal(displayAuthor(migrated, { author_user_id: 1, author_via: "agent", author_label: "migration" }), "owner via migration");
    assert.ok(createDeck(migrated, OWNER, "Next list") > 100);
    assert.deepEqual(migrated.prepare("PRAGMA foreign_key_check").all(), []);
    assert.deepEqual(migrated.prepare("PRAGMA integrity_check").all().map((r: any) => r.integrity_check), ["ok"]);
  } finally { migrated.close(); fresh.close(); }

  // FK failure rolls back schema/data and reports bounded rows
  const fkPath = join(dir, "fk-v10.db"), fkOld = v10Db(fkPath);
  fkOld.exec("PRAGMA foreign_keys=OFF");
  const ins = fkOld.prepare("INSERT INTO memories(text,scope,deck_id,basis,author) VALUES (?,'deck',999,'inferred','agent')");
  for (let i = 0; i < 6; i++) ins.run(`Broken ${i}`);
  fkOld.close();
  assert.throws(() => openDb(fkPath), (e: any) =>
    /first 5 of 6/.test(e.message) && e.message.includes('"table":"memories"') && e.message.includes('"rowid":1') && e.message.includes('"parent":"decks"') && !e.message.includes('"rowid":6'));
  const unchanged = new Database(fkPath, { readOnly: true });
  assert.equal((unchanged.prepare("SELECT value FROM meta WHERE key='schema_version'").get() as { value: string }).value, "10");
  assert.equal(unchanged.prepare("SELECT name FROM sqlite_master WHERE name='users'").get(), undefined);
  assert.equal((unchanged.prepare("SELECT count(*) n FROM memories").get() as { n: number }).n, 6);
  unchanged.close();

  // Concurrent openers wait on BEGIN IMMEDIATE and migrate once
  const concPath = join(dir, "conc-v10.db"), parent = v10Db(concPath);
  parent.exec("PRAGMA journal_mode=WAL; BEGIN IMMEDIATE");
  const children = Array.from({ length: 2 }, () => {
    const code = `import {openDb} from ${JSON.stringify(pathToFileURL(join(PKG_ROOT, "src/db.ts")).href)};
      process.send('opening');const db=openDb(${JSON.stringify(concPath)});
      console.log(JSON.stringify(db.prepare("SELECT value FROM meta WHERE key='schema_version'").get()));db.close();`;
    const child = spawn(process.execPath, ["--input-type=module", "-e", code], { stdio: ["ignore", "pipe", "pipe", "ipc"] });
    let stdout = "", stderr = ""; child.stdout!.on("data", c => stdout += c); child.stderr!.on("data", c => stderr += c);
    const started = new Promise<void>((res, rej) => { child.once("message", () => res()); child.once("error", rej); child.once("exit", c => { if (c !== 0) rej(new Error(stderr)); }); });
    const done = new Promise<void>((res, rej) => { child.once("error", rej); child.once("close", c => c === 0 ? res() : rej(new Error(stderr))); });
    return { child, started, done, result: () => JSON.parse(stdout) };
  });
  let released = false;
  try {
    await Promise.all(children.map(c => c.started)); await delay(40);
    assert.ok(children.every(c => c.child.exitCode === null));
    parent.exec("COMMIT"); released = true;
    await Promise.all(children.map(c => c.done));
    for (const c of children) assert.deepEqual(c.result(), { value: String(SCHEMA_VERSION) });
    const check = openDb(concPath);
    try { assert.equal((check.prepare("SELECT count(*) n FROM users").get() as { n: number }).n, 1); } finally { check.close(); }
  } finally {
    if (!released) parent.exec("ROLLBACK"); parent.close();
    for (const c of children) if (c.child.exitCode === null) c.child.kill();
    await Promise.allSettled(children.map(c => c.done));
  }
});
