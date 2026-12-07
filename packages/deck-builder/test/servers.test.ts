import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { accountInfo, deleteAccount, exportAccount } from "../src/accounts.ts";
import { approvePairing, createPairing, listServers, normalizePairingCode, pairingDetails, pairingState, removeServer, renameServer, requireOwnedServer, verifyServerKey } from "../src/servers.ts";
import { testDb } from "./helpers.ts";
import { OWNER, agent } from "./actors.ts";

const newKey = () => `mvh_${randomBytes(32).toString("base64url")}`;
const sha = (key: string) => createHash("sha256").update(key).digest("hex");
const offer = (key: string) => ({ key_sha256: sha(key), name: "workstation", platform: "Linux x64", version: "0.1.0" });
const IP = "203.0.113.7";
const SECOND = { user_id: 2, via: "ui" as const, label: "ui" };

test("a server key pairs once through the owner's UI session and only resolves to a hosting principal", () => {
  const db = testDb();
  try {
    db.exec("INSERT INTO users(id,handle,display_name) VALUES (2,'second','Second')");
    const key = newKey(), now = 1_000_000;
    assert.equal(pairingState(db, key, now), null);
    const { code, expires_at } = createPairing(db, offer(key), IP, now);
    assert.match(code, /^[BCDFGHJKLMNPQRSTVWXZ]{4}-[BCDFGHJKLMNPQRSTVWXZ]{4}$/);
    assert.equal(expires_at, now + 600_000);
    assert.deepEqual(pairingState(db, key, now), { state: "pending" });
    assert.equal(normalizePairingCode(code.toLowerCase().replace("-", " ")), code);
    // Only digests are stored; a fresh offer for the same key replaces the code.
    assert.equal(JSON.stringify(db.prepare("SELECT * FROM game_server_pairings").all()).includes(key), false);
    const again = createPairing(db, offer(key), IP, now).code;
    assert.throws(() => pairingDetails(db, OWNER, code, now), { status: 404 });
    assert.throws(() => approvePairing(db, agent("cli"), again, "x", now), { status: 403 });
    assert.deepEqual(pairingDetails(db, OWNER, again, now), { code: again, name: "workstation", platform: "Linux x64", version: "0.1.0", provider: null });
    assert.throws(() => approvePairing(db, OWNER, again, "x", now + 600_000), { status: 404 });
    const server = approvePairing(db, OWNER, again, " Den PC ", now);
    assert.equal(server.name, "Den PC"); assert.match(server.id, /^[a-f0-9]{32}$/);
    assert.throws(() => approvePairing(db, OWNER, again, "x", now), { status: 404 });
    assert.deepEqual(verifyServerKey(db, key), { server_id: server.id, user_id: 1 });
    assert.equal(verifyServerKey(db, newKey()), null);
    assert.equal(verifyServerKey(db, "Bearer " + key), null);
    assert.deepEqual(pairingState(db, key, now), { state: "connected", server: { id: server.id, name: "Den PC" }, owner: { display_name: (db.prepare("SELECT display_name FROM users WHERE id=1").get() as { display_name: string }).display_name } });
    assert.throws(() => createPairing(db, offer(key), IP, now), { status: 409 });
    // Other accounts and agents never see or use the owner's server.
    assert.throws(() => requireOwnedServer(db, SECOND, server.id), { status: 404 });
    assert.throws(() => renameServer(db, SECOND, server.id, "mine"), { status: 404 });
    assert.throws(() => removeServer(db, SECOND, server.id), { status: 404 });
    assert.throws(() => listServers(db, agent("cli")), { status: 403 });
    assert.deepEqual(listServers(db, SECOND), []);
    assert.equal(renameServer(db, OWNER, server.id, "Office").name, "Office");
    assert.equal(JSON.stringify(exportAccount(db, OWNER)).includes(sha(key)), false);
    // Removal revokes the key at once.
    removeServer(db, OWNER, server.id);
    assert.equal(verifyServerKey(db, key), null);
    assert.equal(pairingState(db, key, now), null);
  } finally { db.close(); }
});

test("pairing input is bounded and account deletion revokes every server", () => {
  const db = testDb();
  try {
    assert.throws(() => createPairing(db, { ...offer(newKey()), key_sha256: "not-a-digest" }, IP), { status: 400 });
    assert.throws(() => createPairing(db, { ...offer(newKey()), name: "x".repeat(61) }, IP), { status: 400 });
    assert.throws(() => createPairing(db, { ...offer(newKey()), platform: "Li\nnux" }, IP), { status: 400 });
    db.exec("INSERT INTO users(id,handle,display_name) VALUES (2,'second','Second')");
    const keys = Array.from({ length: 10 }, newKey);
    for (const key of keys) approvePairing(db, SECOND, createPairing(db, offer(key), IP).code, "box");
    assert.throws(() => approvePairing(db, SECOND, createPairing(db, offer(newKey()), IP).code, "box"), { status: 409 });
    // One address holds at most three pending codes; others are unaffected.
    for (let i = 0; i < 3; i++) createPairing(db, offer(newKey()), "198.51.100.9");
    assert.throws(() => createPairing(db, offer(newKey()), "198.51.100.9"), { status: 429 });
    assert.ok(createPairing(db, offer(newKey()), IP).code);
    deleteAccount(db, SECOND, accountInfo(db, SECOND).handle);
    assert.equal(db.prepare("SELECT count(*) n FROM game_servers").get()!.n, 0);
    for (const key of keys) assert.equal(verifyServerKey(db, key), null);
  } finally { db.close(); }
});

test("a game's server is immutable capture and travels with the stop handoff", () => {
  const db = testDb();
  try {
    const identity = { catalog_sha256: "b".repeat(64), profile: "p", engine_build_id: "e", server_build_id: "s" };
    const insert = (id: string, record: object) => db.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES(?,?,?,?,?)")
      .run(id, 1, `request_${id}_000000`, "h", JSON.stringify({ id, identity, deck: {}, consumers_stopped: false, ...record }));
    insert("hosted", { server: "c".repeat(32) }); insert("local", {});
    assert.throws(() => db.prepare("UPDATE game_launches SET record_json=json_set(record_json,'$.server',?) WHERE id='hosted'").run("d".repeat(32)), /immutable/);
    assert.throws(() => db.prepare("UPDATE game_launches SET record_json=json_set(record_json,'$.server',?) WHERE id='local'").run("d".repeat(32)), /immutable/);
    db.exec("DELETE FROM game_launches");
    const jobs = Object.fromEntries((db.prepare("SELECT id,target_json FROM game_stop_jobs").all() as { id: string; target_json: string }[]).map(j => [j.id, JSON.parse(j.target_json)]));
    assert.deepEqual(jobs, { hosted: { id: "hosted", identity, server: "c".repeat(32) }, local: { id: "local", identity } });
  } finally { db.close(); }
});
