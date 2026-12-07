import { spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import { createApp } from "../src/app.ts";
import { backupDatabase, restoreDatabase } from "../src/backups.ts";
import { openDb, PKG_ROOT, SCHEMA_VERSION, SchemaError } from "../src/db.ts";
import { createDeck, listDecks } from "../src/deck/service.ts";
import { ownershipEvidence } from "../src/deck/sourcing.ts";
import { ingestCards } from "../src/ingest.ts";
import { acquireProcessLock } from "../src/process-lock.ts";
import { Database } from "../src/sqlite.ts";
import { createToken } from "../src/tokens.ts";
import { OWNER } from "./actors.ts";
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
const files = (path: string) => [path, `${path}-wal`].map(f => existsSync(f) ? readFileSync(f) : null);
const v21Schema = readFileSync(new URL("./schema/v21.sql", import.meta.url), "utf8");
/** A file as the last schema-21 build made it (test/schema/v21.sql). */
const v21Db = (path: string) => { const db = new Database(path, { timeout: 5000 }); db.exec(v21Schema); return db; };
const identity = { catalog_sha256: "a".repeat(64), profile: "synthetic", engine_build_id: "e", server_build_id: "s" };

test("a new file has the current shape and owner rows, reopens without writing, and keeps its game-stop triggers", () => {
  const path = join(dir, "new-shape.db");
  openDb(path).close();
  const before = files(path);
  openDb(path).close();
  assert.deepEqual(files(path), before, "reopening a current file writes nothing");
  const db = openDb(path);
  try {
    assert.deepEqual(rows(db, "meta"), [{ key: "schema_version", value: String(SCHEMA_VERSION) }]);
    assert.deepEqual(rows(db, "users").map(({ created_at, ...u }) => u),
      [{ id: 1, handle: "owner", display_name: "Owner", auth_id: null, is_admin: 1, deleted_at: null, needs_handle: 0 }]);
    assert.deepEqual(rows(db, "profile").map(p => [p.user_id, p.body_md]), [[1, ""]]);
    // Every other table starts empty (virtual-table internals aside).
    const tables = (db.prepare("SELECT name FROM sqlite_master WHERE type='table' AND sql NOT LIKE 'CREATE VIRTUAL%'").all() as { name: string }[])
      .map(t => t.name).filter(n => !/^(meta|users|profile|sqlite_sequence)$|_fts_/.test(n));
    for (const table of tables) assert.equal(rows(db, table).length, 0, table);
    assert.deepEqual(db.prepare("PRAGMA foreign_key_check").all(), []);

    const record = { id: "synthetic-match", identity, server: "srv", consumers_stopped: false };
    db.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES(?,?,?,?,?)").run(record.id, OWNER.user_id, "req", "in", JSON.stringify(record));
    assert.throws(() => db.prepare("UPDATE game_launches SET record_json=json_set(record_json,'$.server','other') WHERE id=?").run(record.id), /immutable/);
    db.prepare("DELETE FROM game_launches WHERE id=?").run(record.id);
    assert.deepEqual(JSON.parse((db.prepare("SELECT target_json FROM game_stop_jobs WHERE id=?").get(record.id) as { target_json: string }).target_json),
      { id: record.id, identity, server: "srv" });
  } finally { db.close(); }
});

test("a version 21 file takes step 22 to a new file's exact shape and keeps its rows; older versions are refused untouched", () => {
  const path = join(dir, "v21.db"), old = v21Db(path);
  ingestCards(old, FIXTURES);
  old.exec(`INSERT INTO decks(id,user_id,name,category) VALUES (7,1,'Kept deck','paper');
    UPDATE sqlite_sequence SET seq=100 WHERE name='decks';
    INSERT INTO deck_cards(deck_id,oracle_id,quantity) VALUES (7,'id-forest',3);
    INSERT INTO ownership_evidence(oracle_id,status,basis,author,author_label) VALUES ('id-forest','owned','Have tag','migration','migration');`);
  const record = { id: "kept-match", identity, consumers_stopped: false };
  old.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES(?,?,?,?,?)").run(record.id, 1, "req", "in", JSON.stringify(record));
  const before = { decks: rows(old, "decks"), cards: rows(old, "deck_cards"), launches: rows(old, "game_launches") };
  old.close();

  const upgraded = openDb(path), fresh = openDb(":memory:");
  try {
    assert.deepEqual(master(upgraded), master(fresh));
    assert.equal((upgraded.prepare("SELECT value FROM meta WHERE key='schema_version'").get() as { value: string }).value, String(SCHEMA_VERSION));
    assert.deepEqual({ decks: rows(upgraded, "decks"), cards: rows(upgraded, "deck_cards"), launches: rows(upgraded, "game_launches") }, before);
    assert.ok(listDecks(upgraded, OWNER).some(d => d.name === "Kept deck"));
    assert.equal(ownershipEvidence(upgraded, OWNER, "id-forest")[0]!.author_display, "System migration");
    assert.ok(createDeck(upgraded, OWNER, "Next list") > 100);
    upgraded.prepare("DELETE FROM game_launches WHERE id=?").run(record.id);
    assert.deepEqual(JSON.parse((upgraded.prepare("SELECT target_json FROM game_stop_jobs WHERE id=?").get(record.id) as { target_json: string }).target_json), { id: record.id, identity });
    assert.deepEqual(upgraded.prepare("PRAGMA foreign_key_check").all(), []);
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

test("the stdio shim authenticates with a Settings token saved as data/stdio-token, on a new file and on a version 21 file", async () => {
  for (const start of ["new", "21"] as const) {
    const data = join(dir, `stdio-${start}`), path = join(data, "deck-builder.db");
    mkdirSync(data, { recursive: true });
    let token: string;
    if (start === "21") {
      // A token the schema-21 build stored; the upgrade must keep it working.
      token = `dbk_${randomBytes(32).toString("base64url")}`;
      const old = v21Db(path);
      old.prepare("INSERT INTO agent_tokens(user_id,label,prefix,token_hash) VALUES (1,'stdio',?,?)").run(token.slice(0, 12), createHash("sha256").update(token).digest("hex"));
      old.close();
    }
    const db = openDb(path);
    if (start === "new") token = createToken(db, OWNER, "stdio").token;
    writeFileSync(join(data, "stdio-token"), token!, { mode: 0o600 });
    const app = createApp(db, { mode: "local" });
    await new Promise<void>((resolve) => app.server.listen(0, "127.0.0.1", resolve));
    const child = spawn(process.execPath, [join(PKG_ROOT, "src/mcp/stdio.ts")], {
      env: { ...process.env, DECKBUILDER_MODE: "local", DECKBUILDER_DATA: data, DECKBUILDER_TOKEN_FILE: "", DECKBUILDER_PORT: String((app.server.address() as AddressInfo).port) },
    });
    let stdout = "", stderr = "";
    child.stdout.on("data", d => { stdout += d; }); child.stderr.on("data", d => { stderr += d; });
    const timeout = setTimeout(() => child.kill(), 10_000);
    try {
      child.stdin.end(JSON.stringify({ jsonrpc: "2.0", id: 7, method: "tools/list", params: {} }) + "\n");
      const [code] = await once(child, "exit");
      assert.equal(code, 0, stderr);
      const reply = JSON.parse(stdout.trim());
      assert.equal(reply.id, 7, start);
      assert.ok(reply.result?.tools?.some((t: { name: string }) => t.name === "start_session"), `${start}: ${stdout}`);
    } finally { clearTimeout(timeout); child.kill(); await app.close(); db.close(); }
  }
});

test("concurrent openers of a version 21 file wait on BEGIN IMMEDIATE and upgrade it once", { timeout: 15_000 }, async () => {
  const concPath = join(dir, "conc-v21.db"), parent = v21Db(concPath);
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
