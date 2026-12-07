// End-to-end witness for docs/self-hosted-server.md phase 1: a local site with
// only self-hosted play, the real server CLI and engine on this machine, the
// browser connect flow, a game played through the relay, and a server restart
// that resumes the same match. Disposable data only; never owner data.
//
//   npm --prefix packages/multiverse run build:web
//   sh scripts/engine-env.sh cargo build --release -p mtg-server --bin mtg-server
//   sh scripts/engine-env.sh node packages/game/browser-checks/self-hosted-witness.ts --out DIR
//
// `--server DIR/multiverse-server/multiverse-server` runs an unpacked download
// (scripts/server-release.mjs) from its own directory instead of the checkout.
//
// The site composition below is the test-only browser qualification, like the
// product session fixture; the production composition stays unqualified.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { chromium, type Page } from "@playwright/test";
import { gameApplication } from "../server/index.ts";
import { createHost } from "../../deck-builder/src/host.ts";
import { openDb } from "../../deck-builder/src/db.ts";
import { ingestCards } from "../../deck-builder/src/ingest.ts";
import { createDeck } from "../../deck-builder/src/deck/service.ts";
import { applyChanges } from "../../deck-builder/src/deck/membership.ts";
import { isApplicationPath } from "../../multiverse/src/page-paths.ts";
import { freePort, repository } from "./lib/product-session-fixture.ts";
import type { GameRecord } from "../shared/contracts.ts";

const ORACLE_SOURCE = "f8cb9da28e34b01dbd72504f059e012bda62db7d332acd2e3b43e75570e92738"; // inputs.lock.json
const { values } = parseArgs({ options: { out: { type: "string" }, native: { type: "string" }, server: { type: "string" }, "oracle-source": { type: "string" } } });
if (!values.out) throw new Error("Pass --out DIR for screenshots and the summary");
const out = resolve(values.out); mkdirSync(out, { recursive: true });
const packaged = values.server ? resolve(values.server) : undefined;
const native = resolve(values.native ?? (packaged ? join(packaged, "../bin/mtg-server") : join(repository, "target/engine/release/mtg-server")));
const oracle = resolve(values["oracle-source"] ?? join(process.env.HOME!, ".local/share/mtg-ecosystem/inputs/sha256", ORACLE_SOURCE));
const work = mkdtempSync(join(process.env.XDG_RUNTIME_DIR ?? "/tmp", "self-hosted-witness-"));
const steps: string[] = [];
const step = (line: string) => { steps.push(line); console.log(line); };
const until = async <T>(read: () => Promise<T | undefined> | T | undefined, what: string, ms = 60_000): Promise<T> => {
  for (const end = Date.now() + ms; ;) {
    const value = await read();
    if (value !== undefined && value !== false) return value;
    if (Date.now() > end) throw new Error(`Timed out: ${what}`);
    await new Promise(r => setTimeout(r, 250));
  }
};

// Seed a disposable local account with the engine profile's default deck,
// ingesting exact pinned Oracle records for its cards.
const profile = JSON.parse(execFileSync(native, ["lifecycle-profile", "commander-foundations-v1"], { encoding: "utf8", maxBuffer: 64 << 20 }));
const selected = profile.decks[0] as { commander: string; cards: { oracle_id: string; count: number }[] };
const wanted = new Set(selected.cards.map(c => c.oracle_id));
const sources = (JSON.parse(readFileSync(oracle, "utf8")) as { oracle_id: string }[]).filter(c => wanted.has(c.oracle_id));
if (sources.length !== wanted.size) throw new Error("Pinned Oracle source lacks the profile deck's cards");
const database = join(work, "site.sqlite");
{
  const db = openDb(database);
  ingestCards(db, sources as Parameters<typeof ingestCards>[1]);
  const actor = { user_id: 1, via: "ui" as const, label: "ui" };
  const deck = createDeck(db, actor, "Self-hosted witness");
  applyChanges(db, actor, deck, selected.cards.map(c => ({ action: "add", oracle_id: c.oracle_id, quantity: c.count, role: c.oracle_id === selected.commander ? "commander" : "card" })), { kind: "import" });
  db.close();
}
const port = await freePort(), site = `http://127.0.0.1:${port}`;
const host = await createHost({ mode: "local", port, databasePath: database, dataDirectory: work, backgroundJobs: false,
  webDist: join(repository, "packages/multiverse/web/dist"), isApplicationPath,
  application: gameApplication({ browser_session_qualified: false, operation_timeout_ms: 150_000, self_hosted: { browser_session_qualified: () => true } }) });
await host.start();
step(`site ${site} (local mode, disposable database)`);

const serverData = join(work, "server");
const output: string[] = [];
function runServer(): ChildProcess {
  const args = ["--site", site, "--data", serverData, "--name", "witness-box"];
  const child = spawn(packaged ?? process.execPath, packaged ? args : [join(repository, "packages/game/server/self-hosted-main.ts"), ...args, "--native", native],
    { cwd: packaged ? work : repository, env: Object.fromEntries(["PATH", "HOME", ...(packaged ? [] : ["LD_LIBRARY_PATH"]), "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"].flatMap(k => process.env[k] ? [[k, process.env[k]]] : [])), stdio: ["ignore", "pipe", "pipe"] });
  child.stdout!.setEncoding("utf8").on("data", (text: string) => output.push(...text.trim().split("\n")));
  child.stderr!.setEncoding("utf8").on("data", (text: string) => output.push(...text.trim().split("\n").map(l => `stderr: ${l}`)));
  return child;
}
const api = async (path: string, body?: unknown) => {
  const response = await fetch(site + path, body === undefined ? {} : { method: "POST", headers: { "Content-Type": "application/json", Origin: site }, body: JSON.stringify(body) });
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return response.json();
};
const shot = async (page: Page, name: string) => { await page.locator("#boot").waitFor({ state: "detached" }); await page.screenshot({ path: join(out, `${name}.png`), fullPage: true }); step(`screenshot ${name}.png`); };

/** Plays a land when the table offers one and passes with the bar's primary
 * button (Space) until turn 2 begins; every choice is a visible control. */
async function playFirstTurn(page: Page) {
  const turn = async () => Number(/Turn\s*(\d+)/.exec(await page.locator("header, [role=toolbar], body").first().innerText())?.[1] ?? 0);
  const end = Date.now() + 180_000;
  let played = false, passes = 0, shots = 0;
  while (await turn() < 2) {
    if (Date.now() > end) { await shot(page, "first-turn-timeout"); throw new Error("Timed out: first turn"); }
    // A land is played by clicking the hand card the table lights with "Play".
    const play = page.locator('[role=button][aria-label^="Choosable: Play"]');
    if (!played && await play.count()) {
      await play.first().click(); played = true; step("human played a land"); await page.waitForTimeout(1_500);
      if (shots++ < 3) await shot(page, `first-turn-${shots}`);
      continue;
    }
    // A required decision such as declaring attackers: confirm the empty choice.
    const confirm = page.getByRole("button", { name: "Confirm choice" });
    if (await confirm.count() && await confirm.first().isEnabled()) { await confirm.first().click(); passes++; await page.waitForTimeout(700); continue; }
    const pass = page.locator('button[aria-keyshortcuts="Space"]:not([disabled])');
    if (await pass.count() && await pass.first().isVisible()) { await pass.first().click(); passes++; await page.waitForTimeout(700); continue; }
    await page.waitForTimeout(500);
  }
  step(`turn 2 began after ${passes} passes${played ? " and a land" : ""}`);
  await shot(page, "turn-2");
}

const browser = await chromium.launch();
let server = runServer();
try {
  const code = await until(() => output.map(l => /enter ([A-Z]{4}-[A-Z]{4})$/.exec(l)?.[1]).find(Boolean), "pairing code");
  step(`server printed: ${output.join(" | ")}`);
  const page = await browser.newPage({ viewport: { width: 1280, height: 860 } });
  await page.goto(`${site}/servers/connect`);
  await page.getByLabel("Code").waitFor();
  await shot(page, "connect-code-entry");
  await page.goto(`${site}/servers/connect#${code}`);
  await page.getByRole("button", { name: "Connect" }).waitFor();
  await shot(page, "connect-approve");
  const phone = await browser.newPage({ viewport: { width: 390, height: 844 } });
  await phone.goto(`${site}/servers/connect#${code}`);
  await phone.getByRole("button", { name: "Connect" }).waitFor();
  await shot(phone, "connect-approve-phone");
  await phone.close();
  await page.getByRole("button", { name: "Connect" }).click();
  await page.getByText("Server connected").waitFor();
  if (page.url().includes(code)) throw new Error("The pairing code stayed in the URL");
  await shot(page, "connect-done");
  await until(() => output.some(l => l === "Connected."), "relay connection");
  step(`server printed: ${output.slice(-2).join(" | ")}`);

  const { servers } = await api("/api/servers") as { servers: { id: string }[] };
  const listed = await api("/api/decks") as { id: number; name: string; revision: number }[] | { decks: { id: number; name: string; revision: number }[] };
  const deck = (Array.isArray(listed) ? listed : listed.decks).find(d => d.name === "Self-hosted witness")!;
  const admission = (await api("/api/games/admission", { deck_id: deck.id, expected_revision: deck.revision, server_id: servers[0]!.id })).admission;
  if (admission.state !== "supported" || !admission.launch_ready) throw new Error(`admission ${JSON.stringify(admission)}`);
  step(`admitted on the server: engine ${admission.identity.engine_build_id.slice(0, 12)}`);
  const launched = await api("/api/games", { deck_id: deck.id, expected_revision: deck.revision, request_id: `witness_${Date.now()}_launch`, server_id: servers[0]!.id });
  const id = launched.game.id as string;
  const record = async () => (await api("/api/games") as { games: GameRecord[] }).games.find(g => g.id === id)!;
  let last: GameRecord | undefined;
  await until(async () => { last = await record(); return last.state === "active" || undefined; }, "game active", 150_000)
    .catch(error => { console.error(JSON.stringify({ state: last?.state, pause: last?.pause, launched: launched.admission })); throw error; });
  step(`game ${id} active on server ${servers[0]!.id}`);

  // The unchanged table loads its seat and observations through the relay.
  await page.goto(`${site}/play/games/${id}`);
  await page.locator("[data-table], main").first().waitFor();
  await page.waitForTimeout(4_000);
  await shot(page, "table-over-relay");
  const keep = page.getByRole("button", { name: /^Keep/ });
  if (await keep.count()) { await keep.first().click(); step("human kept the opening hand"); await page.waitForTimeout(3_000); await shot(page, "table-after-keep"); }
  await playFirstTurn(page);

  // Stopping the server pauses the game without a result; restarting resumes it.
  server.kill("SIGTERM");
  await new Promise(r => server.once("exit", r));
  const paused = await until(async () => { const g = await record(); return g.state === "paused" ? g : undefined; }, "absence pause");
  if (paused.outcome !== null || paused.pause !== "native_unavailable") throw new Error("Absence changed the game result");
  step(`server stopped: game paused (${paused.pause}), outcome ${paused.outcome}`);
  output.length = 0; server = runServer();
  await until(() => output.some(l => l === "Connected."), "reconnect");
  step(`server restarted: ${output.join(" | ")}`);
  const resumed = await until(async () => { const g = await record(); return g.state === "active" ? g : undefined; }, "resume", 150_000);
  step(`game ${resumed.id} active again, absent ${resumed.absent_ms} ms, same match ${resumed.id === id}`);
  await page.reload(); await page.waitForTimeout(4_000);
  await shot(page, "table-after-reconnect");
  writeFileSync(join(out, "witness.json"), JSON.stringify({ site_mode: "local", server: packaged ?? "checkout", native, oracle_source: ORACLE_SOURCE, steps }, null, 2));
} catch (error) {
  console.error(output.join("\n")); throw error;
} finally {
  await browser.close();
  server.kill("SIGTERM"); await new Promise(r => server.exitCode === null ? server.once("exit", r) : r(null));
  await host.close();
}
