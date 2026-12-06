import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { Client, StreamableHTTPClientTransport } from "@modelcontextprotocol/client";
import { agentConnections } from "../src/agent-status.ts";
import { createApp } from "../src/app.ts";
import { openDb } from "../src/db.ts";
import { getDeck } from "../src/deck/service.ts";
import { getFocus, setFocus } from "../src/focus.ts";
import { ingestCards } from "../src/ingest.ts";
import { INSTRUCTIONS } from "../src/mcp/playbook.ts";
import { callTool } from "../src/mcp/tools.ts";
import { uiPreferences } from "../src/preferences.ts";
import { createToken, revokeToken, verifyToken } from "../src/tokens.ts";
import { OWNER } from "./actors.ts";
import { FIXTURES } from "./fixtures.ts";
import { AGENT, add, newDeck, testDb } from "./helpers.ts";
import { legacyDb, removeCommands } from "./legacy-db.ts";

const db = testDb();
const TOKEN = createToken(db, OWNER, "agent").token;
const tokenDir = mkdtempSync(join(tmpdir(), "http-token-"));
const deck = newDeck(db, "paper", "Served deck");
add(db, deck, "id-teferi", { role: "commander" });

const app = createApp(db, {});
let base = "";

before(async () => {
  await new Promise<void>((resolve) => app.server.listen(0, "127.0.0.1", resolve));
  base = `http://127.0.0.1:${(app.server.address() as AddressInfo).port}`;
});
after(async () => { await app.close(); db.close(); rmSync(tokenDir, { recursive: true, force: true }); });

async function connect(token = TOKEN, modern = false) {
  const client = new Client(
    { name: "test-client", version: "1.0.0" },
    modern ? { versionNegotiation: { mode: { pin: "2026-07-28" } } } : {},
  );
  await client.connect(new StreamableHTTPClientTransport(new URL(`${base}/mcp`), { requestInit: { headers: { Authorization: `Bearer ${token}` } } }));
  return client;
}

test("MCP protocol eras negotiate identical tools, read-only contact stays visible, and revoked stdio/HTTP tokens fail", async () => {
  const legacy = await connect(TOKEN, false), modern = await connect(TOKEN, true);
  try {
    assert.equal(legacy.getNegotiatedProtocolVersion(), "2025-11-25");
    assert.equal(modern.getNegotiatedProtocolVersion(), "2026-07-28");
    const tools = (await modern.listTools()).tools.map(t => t.name);
    assert.deepEqual(tools, (await legacy.listTools()).tools.map(t => t.name));
    assert.ok(tools.includes("start_session") && tools.includes("edit_cards") && tools.includes("get_deck"));
    assert.equal(modern.getInstructions(), INSTRUCTIONS);
    const session = await modern.callTool({ name: "start_session", arguments: {} });
    assert.match((session.content as any[]).map(c => c.text).join("\n"), /# Playbook/);
  } finally { await legacy.close(); await modern.close(); }

  // Read-only contact + revocation
  const ro = createToken(db, OWNER, "read-only audit");
  const reader = await connect(ro.token, false);
  try {
    assert.equal((await reader.callTool({ name: "start_session", arguments: {} })).isError, undefined);
    assert.equal(uiPreferences(db, OWNER).has_agent_activity, false);
    const conns = await (await fetch(`${base}/api/agents`)).json() as ReturnType<typeof agentConnections>;
    assert.ok(conns.find(c => c.label === "read-only audit")?.last_used_at);
    assert.ok(!JSON.stringify(conns).includes(ro.token));
    revokeToken(db, OWNER, ro.credential.id);
    assert.ok(!agentConnections(db, OWNER).some(c => c.label === "read-only audit"));
  } finally { await reader.close(); }

  // Stdio shim returns auth failure to original JSON-RPC request
  const file = join(tokenDir, "revoked");
  writeFileSync(file, ro.token, { mode: 0o600 });
  const child = spawn(process.execPath, [new URL("../src/mcp/stdio.ts", import.meta.url).pathname, "--token-file", file], {
    env: { ...process.env, DECKBUILDER_MODE: "local", DECKBUILDER_PORT: new URL(base).port },
  });
  let stdout = "", stderr = "";
  child.stdout.on("data", d => { stdout += d; }); child.stderr.on("data", d => { stderr += d; });
  const timeout = setTimeout(() => child.kill(), 5000);
  try {
    child.stdin.end(JSON.stringify({ jsonrpc: "2.0", id: 42, method: "tools/list", params: {} }) + "\n");
    const [code] = await once(child, "exit");
    assert.equal(code, 0, stderr);
    const res = JSON.parse(stdout.trim());
    assert.equal(res.id, 42); assert.match(res.error.message, /token/i);
  } finally { clearTimeout(timeout); child.kill(); }
});

test("UI/MCP command idempotency replay, stale version conflicts, and revoked retry checks", async () => {
  const headers = { "Content-Type": "application/json", "Idempotency-Key": "http-create" };
  const write = () => fetch(`${base}/api/decks`, { method: "POST", headers, body: JSON.stringify({ name: "Retry-safe UI deck" }) });
  const first = await (await write()).json() as any, second = await (await write()).json() as any;
  assert.equal(second.state.deck.id, first.state.deck.id);
  assert.equal(second.command.replayed, true);
  assert.equal((await fetch(`${base}/api/decks/${first.state.deck.id}`, { method: "PATCH", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ name: "Stale", expected_edit_version: 999 }) })).status, 409);

  const cred = createToken(db, OWNER, "write retry");
  const client = await connect(cred.token, false);
  try {
    const args = { deck: first.state.deck.id, add: [{ card: "id-forest" }], idempotency_key: "write-once" };
    assert.equal(((await client.callTool({ name: "edit_cards", arguments: args })).structuredContent as any).command.decks[0].computed.card_count, 1);
    assert.equal(((await client.callTool({ name: "edit_cards", arguments: args })).structuredContent as any).command.replayed, true);
    revokeToken(db, OWNER, cred.credential.id);
    await assert.rejects(() => client.callTool({ name: "edit_cards", arguments: args }), /401|revoked|token/i);
  } finally { await client.close(); }
});

test("MCP argument validation, audit rollback, prose lint, connection ordering and focus tab fencing", t => {
  const d = testDb();
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  try {
    const draft = newDeck(d, "theorycrafted");
    assert.throws(() => callTool({ db: d, actor: AGENT }, "edit_cards", { deck: draft, add: [{ card: "id-solring", quantitty: 4 }] }), /quantitty/);
    assert.throws(() => callTool({ db: d, actor: AGENT }, "edit_cards", { deck: draft, add: [{ card: "id-solring" }], note: "[[not-a-real-card]]." }), /not-a-real-card/);
    assert.equal(getDeck(d, AGENT, draft).computed.card_count, 0);

    // Late audit trigger failure rolls back card write and log together
    d.exec("CREATE TEMP TRIGGER reject_activity BEFORE INSERT ON activity BEGIN SELECT RAISE(ABORT, 'audit unavailable'); END");
    assert.throws(() => callTool({ db: d, actor: AGENT }, "edit_cards", { deck: draft, add: [{ card: "id-solring" }] }), /audit unavailable/);
    assert.equal(getDeck(d, AGENT, draft).computed.card_count, 0);
    assert.equal(d.prepare("SELECT id FROM log WHERE deck_id=?").get(draft), undefined);
    d.exec("DROP TRIGGER reject_activity");

    // OAuth + token connection ordering & tenant isolation
    d.prepare("INSERT INTO users(id,handle,display_name) VALUES(2,'other','Other')").run();
    d.prepare("INSERT INTO user(id,name,email,emailVerified,createdAt,updatedAt) VALUES(?,?,?,1,?,?)").run("audit-owner", "Owner", "audit@example.invalid", now, now);
    d.prepare("UPDATE users SET auth_id='audit-owner' WHERE id=1").run();
    d.prepare("INSERT INTO oauthClient(id,clientId,name,redirectUris) VALUES('audit-client','audit-client','OAuth reader','[]')").run();
    d.prepare("INSERT INTO oauthConsent(id,clientId,userId,scopes,createdAt,updatedAt) VALUES('audit-consent','audit-client','audit-owner','[\"deck-builder\"]',0,0)").run();
    const tok = createToken(d, OWNER, "Token reader");
    verifyToken(d, tok.token, Date.parse("2026-10-30T12:00:00Z"));
    d.prepare("INSERT INTO oauth_usage(user_id,client_id,label,last_used_at) VALUES(1,'audit-client','OAuth reader','2026-10-30 13:00:00')").run();
    assert.deepEqual(agentConnections(d, OWNER).map(c => c.label), ["OAuth reader", "Token reader"]);
    assert.deepEqual(agentConnections(d, { ...OWNER, user_id: 2 }), []);
    assert.throws(() => agentConnections(d, AGENT), /Only the owner|app|UI/i);

    // Focus tab ownership, staleness & explicit-ID requirement
    const other = newDeck(d, "theorycrafted");
    const tab = (id: string, sequence: number, claim = false) => ({ tab_id: id, sequence, claim });
    assert.equal(setFocus(d, OWNER, draft, [], tab("a", 1)), true);
    assert.equal(setFocus(d, OWNER, other, [], tab("b", 1)), false);
    assert.equal(setFocus(d, OWNER, other, [], tab("b", 2, true)), true);
    assert.equal(getFocus(d, OWNER)?.deck_id, other);
    now += 4 * 60_000;
    assert.equal(getFocus(d, OWNER)?.stale, true);
    assert.throws(() => callTool({ db: d, actor: AGENT }, "rename_deck", { deck: "focus", name: "Old" }), /explicit ID/);
    now += 31 * 60_000;
    assert.equal(getFocus(d, OWNER), null);
    assert.throws(() => setFocus(d, AGENT, draft), { status: 403 });
  } finally { d.close(); }
});

test("v16 command migration replays once across restart, isolates credentials and expires receipts", () => {
  const dir = mkdtempSync(join(tmpdir(), "agent-commands-")), path = join(dir, "commands.db");
  let cdb = legacyDb(path);
  try {
    ingestCards(cdb, FIXTURES);
    const id = newDeck(cdb, "theorycrafted"), before = getDeck(cdb, OWNER, id);
    removeCommands(cdb); cdb.exec("UPDATE meta SET value='16' WHERE key='schema_version'");
    cdb.close(); cdb = openDb(path);
    assert.deepEqual(getDeck(cdb, OWNER, id), before);
    const actor = { ...AGENT, token_id: createToken(cdb, OWNER, "Retry client").credential.id };
    const args = { deck: id, add: [{ card: "id-forest" }], expected_revision: 0, expected_edit_version: 0, idempotency_key: "first-write" };
    const first = callTool({ db: cdb, actor }, "edit_cards", args);
    assert.equal(first.command?.decks[0].computed?.card_count, 1);
    assert.throws(() => callTool({ db: cdb, actor }, "edit_cards", { ...args, add: [{ card: "id-forest", quantity: 2 }] }), { status: 409 });
    cdb.close(); cdb = openDb(path);
    const retry = callTool({ db: cdb, actor }, "edit_cards", args);
    assert.equal(retry.command?.replayed, true); assert.equal(retry.changed, false);
    const other = { ...actor, token_id: createToken(cdb, OWNER, "Retry client").credential.id };
    assert.equal(callTool({ db: cdb, actor: other }, "remember", { scope: "global", text: "Pref", idempotency_key: "first-write" }).command?.replayed, false);
    assert.throws(() => callTool({ db: cdb, actor: { ...actor, user_id: 999 } }, "edit_cards", args), { status: 404 });
    cdb.prepare("UPDATE command_receipts SET expires_at=0 WHERE credential=?").run(`token:${actor.token_id}`);
    assert.throws(() => callTool({ db: cdb, actor }, "edit_cards", args), /expired/);
    const del = callTool({ db: cdb, actor }, "delete_deck", { deck: id, idempotency_key: "delete" });
    assert.equal(del.command?.decks[0].deleted, true);
    assert.equal(callTool({ db: cdb, actor }, "delete_deck", { deck: id, idempotency_key: "delete" }).command?.replayed, true);
  } finally { cdb.close(); rmSync(dir, { recursive: true, force: true }); }
});
