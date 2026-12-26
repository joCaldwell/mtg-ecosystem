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
import { guestDeck as runGuestDeck } from "../src/guest.ts";
import { INSTRUCTIONS } from "../src/mcp/playbook.ts";
import { setVisibility } from "../src/sharing.ts";
import { createDeck, getDeck, listDecks } from "../src/deck/service.ts";
import { uiPreferences } from "../src/preferences.ts";
import { createToken, revokeToken } from "../src/tokens.ts";
import { OWNER } from "./actors.ts";
import { add, newDeck, testDb } from "./helpers.ts";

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
    assert.deepEqual([uiPreferences(db, OWNER).has_agent, uiPreferences(db, OWNER).has_agent_activity], [true, false]);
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
  // The owner's own edits count as editing (Home's Continue banner), not only an agent's.
  db.prepare("UPDATE decks SET created_at = '2000-01-01 00:00:00' WHERE id = ?").run(deck);
  add(db, deck, "id-forest");
  assert.notEqual(listDecks(db, OWNER).find(d => d.id === deck)!.edited_at, "2000-01-01 00:00:00");
  assert.equal((await fetch(`${base}/api/decks/${first.state.deck.id}`, { method: "PATCH", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ name: "Stale", expected_edit_version: 999 }) })).status, 409);
  // Card edits carry the counts they were computed from: stale writes conflict, unrelated card edits do not.
  const pioneer = createDeck(db, OWNER, "Pioneer", { format: "pioneer" });
  add(db, pioneer, "id-forest", { quantity: 2 });
  const cardReq = (method: string, body: object) => fetch(`${base}/api/decks/${pioneer}/cards/id-forest`, { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
  assert.equal((await cardReq("PATCH", { quantity: 3, expected: { quantity: 2, side: 0 } })).status, 200);
  assert.equal((await cardReq("PATCH", { quantity: 1, side: 1, expected: { quantity: 2, side: 0 } })).status, 409);
  add(db, pioneer, "id-solring");
  assert.equal((await cardReq("PATCH", { quantity: 0, side: 1, expected: { quantity: 3, side: 0 } })).status, 200);
  assert.equal((await cardReq("DELETE", { expected: { quantity: 3, side: 0 } })).status, 409);
  assert.deepEqual(getDeck(db, OWNER, pioneer).cards.find(c => c.oracle_id === "id-forest") && [getDeck(db, OWNER, pioneer).cards.find(c => c.oracle_id === "id-forest")!.quantity, getDeck(db, OWNER, pioneer).cards.find(c => c.oracle_id === "id-forest")!.side], [0, 1]);
  // Guest card edits enforce the exact same expected-card guard (a stale shortlist undo cannot delete a promoted card).
  const guestSnap = { name: "Guest", category: "theorycrafted", format: "modern", brief: { thesis: "", constraints_md: "" }, tags: [], slots: [], cards: [{ oracle_id: "id-forest", role: "card", quantity: 1, side: 0, maybe: 0, maybe_note: "", slot_id: null, secondary_slot_ids: [], tag_ids: [] }] };
  assert.throws(() => runGuestDeck(db, { deck: guestSnap, action: { kind: "remove", oid: "id-forest", expected: { quantity: 0, side: 0, maybe: true } } }), { status: 409 });
  // An import approved for an earlier deck cuts nothing.
  assert.equal((await fetch(`${base}/api/decks/${first.state.deck.id}/import`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ text: "1 Forest", expected_revision: 999 }) })).status, 409);

  const saveBrief = (thesis: string) => fetch(`${base}/api/decks/${first.state.deck.id}/brief`, {
    method: "PUT", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ thesis, expected: { thesis: "" } }),
  });
  assert.equal((await saveBrief("First tab")).status, 200);
  assert.equal((await saveBrief("Second tab")).status, 409);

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

test("copies are bounded across adds and old oversized decks remain listable and deletable", async () => {
  const id = newDeck(db);
  add(db, id, "id-forest", { quantity: 1000 });
  assert.throws(() => add(db, id, "id-forest"), { status: 400 });
  add(db, id, "id-solring");
  setVisibility(db, OWNER, id, "public");
  db.prepare("UPDATE deck_cards SET quantity = ? WHERE deck_id = ?").run(Number.MAX_SAFE_INTEGER, id);
  for (const path of ["public/decks", "public/users/owner", "decks", "settings"])
    assert.equal((await fetch(`${base}/api/${path}`)).status, 200, path);
  assert.equal((await fetch(`${base}/api/decks/${id}`, { method: "DELETE" })).status, 200);
});
