#!/usr/bin/env node
// Builds every seed the browser checks run against, from the inputs.lock.json
// pins and tracked code only:
//
//   sh scripts/engine-env.sh node packages/deck-builder/browser-checks/seed.ts
//
// builds the pair seed/ (seed.db, seed.json) and long-notes/ (seed.db,
// seed.json, coverage.json) in a folder only this process writes, then puts
// that folder in place with one rename at the name lib/paths.mjs gives it
// (seedPaths). A pair already there is reused, and a build that fails or is
// stopped leaves nothing at that name. The card database is cached by
// lib/cards.ts. Seeds and card databases unused for two days are deleted.
//
// Card facts, prices and the token catalog come from lib/cards.ts. Everything
// else is built through the capability layer: the owner's own actions as a UI
// actor, agent writes through the MCP tool adapters as an agent actor, so
// activity and attribution are what a real session leaves. Time and randomness
// are fixed (lib/determinism.ts), so the same inputs give the same seeds.

import { privateName, publish, pruneSeeds, seedPaths } from "./lib/paths.mjs";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { DatabaseSync, backup } from "node:sqlite";
import { FROZEN_NOW, RealDate, installClock, installRandom, installSqliteClock, setNow } from "./lib/determinism.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const PKG = resolve(HERE, "..");
const FIXTURES = join(PKG, "test", "fixtures", "moxfield");
/** Lists the seed corrects; the import samples under test/fixtures stay as they are. */
const DECKS = join(HERE, "fixtures", "decks");
const started = performance.now();
const TARGET = seedPaths().dir;
if (existsSync(TARGET)) {
  console.log(JSON.stringify({ seeds: TARGET, reused: true }));
  process.exit(0);
}
const PARTIAL = privateName(TARGET);
const BASE = join(PARTIAL, "seed");
const LONG_NOTES = join(PARTIAL, "long-notes");
const OUT = join(BASE, "seed.db");
// A build that fails or is stopped leaves only its own folder, and removes that.
let published = false;
process.on("exit", () => { if (!published) rmSync(PARTIAL, { recursive: true, force: true }); });
for (const signal of ["SIGINT", "SIGTERM"] as const) process.on(signal, () => process.exit(1));

// Never let the app's default data folder be touched: src/db.ts reads these at import.
const scratch = join(PARTIAL, "app-data");
mkdirSync(scratch, { recursive: true });
process.env.DECKBUILDER_DATA = scratch;
process.env.DECKBUILDER_DB = join(scratch, "unused.db");
process.env.DECKBUILDER_MODE = "local";

installClock();
installRandom(0x5eed);

const { openDb } = await import("../src/db.ts");
const { beginSignup, provisionIdentity } = await import("../src/auth.ts");
const { createDeck, setDeckCategory, createSlot, createTag, organizeCard, shortlistCard } = await import("../src/deck/service.ts");
const { applyImport } = await import("../src/deck/interop.ts");
const { updateBrief, setEngine } = await import("../src/deck/brief.ts");
const { acceptItems, rejectItems, pendingItemIds } = await import("../src/deck/proposals.ts");
const { setVisibility, setPublishDecisions } = await import("../src/sharing.ts");
const { setProfile } = await import("../src/documents.ts");
const { remember } = await import("../src/memory.ts");
const { createToken } = await import("../src/tokens.ts");
const { createDemo } = await import("../src/demo.ts");
const { forkDeck } = await import("../src/deck/fork.ts");
const { recordView } = await import("../src/discover.ts");
const { callTool } = await import("../src/mcp/tools.ts");
const { tryResolveCard } = await import("../src/cards.ts");
const { cardDatabase } = await import("./lib/cards.ts");
const { buildLongNotes } = await import("./seed-long-notes.ts");

type Actor = { user_id: number; via: "ui" | "agent"; label: string };

// ---------- 1. card data from the pinned inputs ----------

function columns(db: DatabaseSync, schema: string, table: string): string[] {
  return (db.prepare(`PRAGMA ${schema}.table_info(${table})`).all() as { name: string }[]).map(c => c.name);
}

const cards = await cardDatabase();
// Building the card database draws random numbers and reusing it does not, so
// the sequence starts again here: a warm and a cold cache give the same seeds.
installRandom(0x5eed);
mkdirSync(BASE, { recursive: true });
{
  const ro = new DatabaseSync(cards, { readOnly: true });
  await backup(ro, OUT);
  ro.close();
}
const db = openDb(OUT) as unknown as DatabaseSync;
installSqliteClock(db);

// ---------- 2. people ----------

// A fictional timeline ending shortly before the frozen "now" the browser sees.
const T = Date.parse(FROZEN_NOW);
function at(daysAgo: number, hhmm: string) {
  const [h, m] = hhmm.split(":").map(Number);
  const d = new Date(T - daysAgo * 86_400_000);
  setNow(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), h, m, 0));
}

const env = {
  ...process.env,
  DECKBUILDER_CLAIM_CODE: "checks-fixture-claim-code-0123456789abcdef",
  DECKBUILDER_INVITES_REQUIRED: "0",
};
const OWNER: Actor = { user_id: 1, via: "ui", label: "ui" };
const CLAUDE: Actor = { user_id: 1, via: "agent", label: "claude-code" };
const CODEX: Actor = { user_id: 1, via: "agent", label: "codex" };
const tool = (actor: Actor, name: string, args: unknown) => callTool({ db: db as any, actor }, name, args);

function oracle(name: string): string {
  const hit = tryResolveCard(db as any, name) as { oracle_id: string } | { problem: string };
  if ("problem" in hit) throw new Error(`Seed card does not resolve: ${name} (${hit.problem})`);
  return hit.oracle_id;
}
const list = (file: string) => readFileSync(file.includes("/") ? join(HERE, file) : join(FIXTURES, file), "utf8");

/** A new deck filled the way the app's Import does it: createDeck, then applyImport. Every line must land. */
function imported(name: string, file: string, category: "paper" | "theorycrafted" | "archived"): number {
  const id = createDeck(db as any, OWNER, name, category === "theorycrafted" ? {} : { category });
  const { diff } = applyImport(db as any, OWNER, id, list(file));
  const misses = [...diff.unresolved.map(u => `unknown "${u.name}"`), ...diff.ambiguous.map(a => `ambiguous "${a.name}"`),
    ...diff.unparsed.map(u => `unreadable line ${u.line_no} "${u.raw}"`)];
  if (misses.length) throw new Error(`${file} does not import cleanly: ${misses.join("; ")}. Correct the seed's own copy under ${DECKS}.`);
  return id;
}
/** The items of the deck's newest proposal. */
function pendingIds(deckId: number): number[] {
  const { id } = db.prepare("SELECT MAX(id) id FROM proposals WHERE deck_id = ?").get(deckId) as { id: number };
  return pendingItemIds(db as any, OWNER, id);
}

// Everything below runs in time order, so ids and timestamps agree in every list.

// ---------- 3. Rowan: the owner, with six decks and connected agents ----------

at(40, "18:00");
// User 1 exists from the first migration; claiming gives it a real identity.
provisionIdentity(db as any, { id: "fixture-rowan", name: "Rowan Ellis", signupHandle: "rowan" }, beginSignup(db as any, env.DECKBUILDER_CLAIM_CODE, true, env), env);
// Give user 1 the fictional timeline's clock, not the card build's.
db.prepare("UPDATE users SET created_at = datetime('now') WHERE id = 1").run();

at(38, "17:30");
const rograkh = imported("Rograkh Silas", "fixtures/decks/rograkh-silas.txt", "paper");

at(34, "19:05");
const najeela = imported("Najeela Warriors", "fixtures/decks/najeela.txt", "paper");
at(33, "20:00");
createSlot(db as any, OWNER, najeela, "fast mana", 14, 18);
createSlot(db as any, OWNER, najeela, "tutors", 10, 14);
createSlot(db as any, OWNER, najeela, "interaction", 12, 16);
createSlot(db as any, OWNER, najeela, "win lines", 3, 5);
const nTags = {
  buy: createTag(db as any, OWNER, najeela, "Need to buy"),
  testing: createTag(db as any, OWNER, najeela, "Testing"),
  proxy: createTag(db as any, OWNER, najeela, "Proxy"),
};
for (const [name, tagIds] of [
  ["Imperial Seal", [nTags.buy]],
  ["Gemstone Caverns", [nTags.buy, nTags.proxy]],
  ["Lion's Eye Diamond", [nTags.proxy]],
  ["Hexing Squelcher", [nTags.testing]],
  ["Voice of Victory", [nTags.testing]],
  ["The Cabbage Merchant", [nTags.testing]],
] as [string, number[]][]) organizeCard(db as any, OWNER, najeela, oracle(name), { tagIds });
updateBrief(db as any, OWNER, najeela, {
  thesis:
    "Najeela makes a warrior army every combat, and the deck turns that into extra combats with " +
    "[[Derevi, Empyrial Tactician]] or ends the game on the spot with [[Thassa's Oracle]] or an " +
    "[[Underworld Breach]] loop. Fast mana and tutors find a line by turn three; free counters protect it.",
  constraints_md:
    "- Competitive table: assume fast combo from every opponent.\n" +
    "- Every win line must be findable with a single tutor.\n" +
    "- Keep the land count at 26 or fewer.\n" +
    "- No new cards over $150 until the reserved-list duals are bought.",
});
setEngine(db as any, OWNER, najeela, "Breach loop", "Lion's Eye Diamond and Brain Freeze recur from the graveyard until every library is empty.",
  ["Underworld Breach", "Lion's Eye Diamond", "Brain Freeze"].map(name => ({ oracle_id: oracle(name) })));
at(33, "20:20");
tool(CLAUDE, "file_cards", {
  deck: najeela,
  filings: [
    ...["Ancient Tomb", "Chrome Mox", "Lotus Petal", "Mana Vault", "Mox Diamond", "Mox Opal", "Sol Ring", "Dark Ritual", "Elvish Spirit Guide", "Simian Spirit Guide", "Rite of Flame", "Lion's Eye Diamond", "Gemstone Caverns", "Birds of Paradise", "Noble Hierarch"].map(card => ({ card, slot: "fast mana" })),
    ...["Demonic Tutor", "Vampiric Tutor", "Imperial Seal", "Mystical Tutor", "Enlightened Tutor", "Worldly Tutor", "Demonic Consultation", "Tainted Pact", "Diabolic Intent", "Gamble", "Summoner's Pact", "Green Sun's Zenith", "Eladamri's Call"].map(card => ({ card, slot: "tutors" })),
    ...["Force of Will", "Fierce Guardianship", "Flusterstorm", "Pact of Negation", "Swan Song", "Mental Misstep", "Mindbreak Trap", "Red Elemental Blast", "Deflecting Swat", "Swords to Plowshares", "Silence", "Veil of Summer", "Chain of Vapor"].map(card => ({ card, slot: "interaction" })),
    ...["Thassa's Oracle", "Underworld Breach", "Brain Freeze", "Ad Nauseam"].map(card => ({ card, slot: "win lines" })),
  ],
});

at(31, "18:00");
setProfile(db as any, OWNER,
  "I play cEDH on Thursdays and casual Commander on Sundays.\n\n" +
  "- I like decks that win the turn they start, and I dislike long, symmetrical lock pieces.\n" +
  "- I buy slowly; proxies stand in until the real card arrives.\n" +
  "- I keep a deck's history: tell me why a card left before suggesting it again.");
at(31, "18:05");
createToken(db as any, OWNER, "claude-code");
at(31, "18:06");
createToken(db as any, OWNER, "codex");

at(30, "20:40");
const kinnan = imported("Kinnan Midrange", "fixtures/decks/kinnan-midrange.txt", "paper");
at(29, "19:00");
createSlot(db as any, OWNER, kinnan, "mana dorks", 8, 10);
createSlot(db as any, OWNER, kinnan, "counterspells", 8, 12);
const kTesting = createTag(db as any, OWNER, kinnan, "Testing");
organizeCard(db as any, OWNER, kinnan, oracle("The Unagi of Kyoshi Island"), { tagIds: [kTesting] });
updateBrief(db as any, OWNER, kinnan, {
  thesis: "Kinnan untaps nonland mana into a huge creature from the library. Midrange first: it wins long games when the combo is answered.",
});
shortlistCard(db as any, OWNER, kinnan, oracle("Sylvan Library"), "Card selection that never leaves the table.");

// A decided history: one accepted and one rejected proposal, each with a reason.
at(27, "21:10");
tool(CLAUDE, "propose_changes", {
  deck: najeela, summary: "Trim the weakest mana piece",
  items: [{ action: "cut", card: "Tinder Wall", reason: "The weakest mana piece once the deck has eight free fast-mana cards." }],
});
at(27, "21:40");
acceptItems(db as any, OWNER, pendingIds(najeela), "Agreed, it has been a dead draw in every game.");

at(26, "18:15");
const caesar = imported("Hail Caesar", "precon-hail-caesar.copy-plain-text.txt", "paper");
at(25, "18:00");
updateBrief(db as any, OWNER, caesar, {
  thesis: "The Fallout precon, upgraded slowly. Caesar makes soldier tokens, sacrifices them for value, and drains the table.",
  constraints_md: "- Casual table, bracket 2.\n- Upgrades stay under $5 each.",
});
setVisibility(db as any, OWNER, caesar, "public");
setPublishDecisions(db as any, OWNER, caesar, true);

at(24, "19:30");
tool(CLAUDE, "propose_changes", {
  deck: najeela, summary: "A sturdier top end",
  items: [{ action: "add", card: "Necropotence", reason: "Draws far more than [[Ad Nauseam]] at a table that rarely pressures life totals.", slot: "win lines" }],
});
at(24, "20:05");
const rejection = rejectItems(db as any, OWNER, pendingIds(najeela), "Too slow here. Necropotence waits a turn; Ad Nauseam wins the turn it resolves.");
at(24, "20:07");
tool(CLAUDE, "remember", {
  text: "Rowan prefers win lines that finish the turn they start; [[Necropotence]] was rejected because it waits a turn.",
  scope: "deck", deck: najeela, basis: "stated", source_decision: rejection,
});

at(22, "21:00");
const bombadil = imported("Bombadil Enchantments", "bombadil-jegantha.copy-plain-text.txt", "theorycrafted");
// Theorycrafted, so an agent edits it directly.
at(20, "22:30");
tool(CLAUDE, "edit_cards", {
  deck: bombadil,
  remove: [{ card: "Mana Crypt" }],
  add: [{ card: "Arcane Signet" }],
  note: "Mana Crypt is banned in Commander; Arcane Signet keeps the colour fixing.",
});
at(20, "22:34");
tool(CLAUDE, "shortlist_cards", {
  deck: bombadil,
  add: [
    { card: "Enlightened Tutor", note: "Finds a Saga or an enchantress at instant speed." },
    { card: "Estrid's Invocation", note: "Copies the best enchantment on the table." },
  ],
});

at(19, "19:45");
const stickers = imported("Stickers and Attractions", "stickers-attractions.copy-plain-text.txt", "theorycrafted");

at(15, "17:00");
setDeckCategory(db as any, OWNER, rograkh, "archived");

at(12, "20:00");
tool(CLAUDE, "remember", {
  text: "Rowan plays at a competitive table on Thursdays and a casual one on Sundays; ask which table a change is for.",
  scope: "global", basis: "stated",
});
at(9, "19:20");
tool(CODEX, "remember", {
  text: "Rowan tends to keep cards that protect the commander over cards that draw.",
  scope: "global", basis: "inferred",
});
at(6, "21:05");
tool(CLAUDE, "remember", {
  text: "[[Gemstone Caverns]] is a proxy until the real copy arrives; do not count it toward the budget.",
  scope: "deck", deck: najeela, basis: "stated",
});
at(5, "18:45");
remember(db as any, OWNER, { text: "Kinnan wins most games through [[Hullbreaker Horror]], not the combo.", scope: "deck", deck_id: kinnan, basis: "stated" });

// Open work in the inbox, written by agents. One Kinnan proposal is decided on a phone.
at(3, "18:30");
tool(CLAUDE, "propose_changes", {
  deck: kinnan, summary: "Card selection over a tax piece",
  items: [
    { action: "cut", card: "Trinisphere", reason: "Taxes Kinnan's own cheap creatures as much as the opponents' spells.", to_maybe: true, group: "selection" },
    { action: "add", card: "Sylvan Library", reason: "Already on the maybe list; sees three cards a turn for one green mana.", group: "selection" },
  ],
});

// ---------- 4. Sam: a new, empty account for the first-run views ----------
at(2, "20:10");
const sam = provisionIdentity(db as any, { id: "fixture-sam", name: "Sam Okafor", signupHandle: "sam" }, beginSignup(db as any, "", true, env), env).user_id;

at(2, "22:15");
tool(CLAUDE, "propose_changes", {
  deck: najeela, summary: "A faster turn-two Najeela",
  items: [
    { action: "cut", card: "Final Fortune", reason: "The extra turn only matters after a win line has already failed.", group: "fast-start" },
    { action: "add", card: "Gaea's Cradle", reason: "Najeela's warrior tokens make it tap for three or more from the second attack onward.", slot: "fast mana", group: "fast-start" },
  ],
});
at(2, "22:18");
tool(CLAUDE, "propose_changes", {
  deck: najeela, summary: "Protect the combo turn",
  items: [{ action: "add", card: "Pyroblast", reason: "Answers a blue counterspell on the combo turn for one red mana, like [[Red Elemental Blast]].", slot: "interaction" }],
});
at(1, "09:40");
tool(CODEX, "propose_changes", {
  deck: najeela, summary: "Trim a slow card",
  items: [{ action: "cut", card: "Mockingbird", reason: "Copies a creature for full mana; rarely cast before turn five in recorded games.", to_maybe: true }],
});
at(1, "09:44");
tool(CODEX, "propose_brief_edit", {
  deck: najeela, kind: "constraints",
  text:
    "- Competitive table: assume fast combo from every opponent.\n" +
    "- Every win line must be findable with a single tutor.\n" +
    "- Keep the land count at 26 or fewer.\n" +
    "- No new cards over $150 until the reserved-list duals are bought.\n" +
    "- A win line must finish the turn it starts.",
  reason: "Rowan rejected [[Necropotence]] because it waits a turn; the brief should say so.",
});

// ---------- 5. Jordan: the sample deck, as first run creates it ----------
at(1, "21:30");
const jordan = provisionIdentity(db as any, { id: "fixture-jordan", name: "Jordan Lee", signupHandle: "jordan" }, beginSignup(db as any, "", true, env), env).user_id;
if (sam !== 2 || jordan !== 3) throw new Error(`Unexpected user ids ${sam}, ${jordan}`);
at(1, "21:35");
const demo = createDemo(db as any, { user_id: jordan, via: "ui", label: "ui" });
if (demo.missing.length) console.warn(`Sample deck skipped cards not in this card data: ${demo.missing.join(", ")}`);

// Browse (§18.6): a few Public decks from two owners, one copied across owners, with views.
const JORDAN: Actor = { user_id: jordan, via: "ui", label: "ui" };
at(1, "21:40");
setVisibility(db as any, OWNER, kinnan, "public");
setVisibility(db as any, OWNER, bombadil, "public");
setVisibility(db as any, JORDAN, demo.deckId, "public");
const caesarSlug = (db.prepare("SELECT slug FROM decks WHERE id = ?").get(caesar) as { slug: string }).slug;
forkDeck(db as any, JORDAN, { slug: caesarSlug }, "Hail Caesar (copy)");
for (const [deck, readers] of [[caesar, 5], [kinnan, 3], [bombadil, 1]] as const)
  for (let i = 0; i < readers; i++) recordView(db as any, { id: deck, user_id: 1 }, null, { address: `198.51.100.${i}`, userAgent: "Mozilla/5.0 Firefox/140.0" }, new Date(T));

at(0, "16:20");
tool(CLAUDE, "propose_changes", {
  deck: kinnan, summary: "A second big payoff",
  items: [{ action: "add", card: "Koma, Cosmos Serpent", reason: "A second creature [[Kinnan, Bonder Prodigy]] can find that ends long games on its own." }],
});

// ---------- 6. integrity and the absence of real time ----------

setNow(FROZEN_NOW);
const fk = db.prepare("PRAGMA foreign_key_check").all();
if (fk.length) throw new Error(`Foreign key problems: ${JSON.stringify(fk.slice(0, 5))}`);
const realToday = new RealDate(performance.timeOrigin + performance.now()).toISOString().slice(0, 10);
const leaks: string[] = [];
for (const { name } of db.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE '%fts%' AND name NOT IN ('cards','card_names','card_prices')").all() as { name: string }[])
  for (const col of columns(db, "main", name))
    if ((db.prepare(`SELECT COUNT(*) n FROM "${name}" WHERE CAST("${col}" AS TEXT) LIKE ?`).get(`%${realToday}%`) as { n: number }).n)
      leaks.push(`${name}.${col}`);
if (leaks.length && !FROZEN_NOW.startsWith(realToday)) throw new Error(`Real-time timestamps leaked into: ${leaks.join(", ")}`);

const counts = Object.fromEntries(["users", "decks", "deck_cards", "proposals", "document_edits", "memories", "activity", "log", "cards", "card_prices"].map(t =>
  [t, (db.prepare(`SELECT COUNT(*) n FROM ${t}`).get() as { n: number }).n]));
// Rollback journal, so a read-only reader leaves no -wal or -shm beside the seed.
db.exec("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE");
db.close();
const info = { users: { owner: 1, empty: sam, sample: jordan }, decks: { najeela, kinnan, caesar, bombadil, stickers, rograkh, sample: demo.deckId }, handles: { owner: "rowan", empty: "sam", sample: "jordan" } };
writeFileSync(join(BASE, "seed.json"), JSON.stringify(info, null, 2) + "\n");

// The long-note seed reads the unpublished base seed; then the pair goes into place as one.
mkdirSync(LONG_NOTES, { recursive: true });
await buildLongNotes(BASE, LONG_NOTES);
rmSync(scratch, { recursive: true, force: true });
publish(PARTIAL, TARGET);
published = true;
pruneSeeds(basename(TARGET));
console.log(JSON.stringify({ seeds: TARGET, counts, seconds: Math.round((performance.now() - started) / 1000) }));
