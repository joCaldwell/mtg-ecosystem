import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { PermissionError } from "../src/actor.ts";
import { CardResolutionError, lintProse, resolveCard, resolveCards, suggestNames } from "../src/cards.ts";
import { openDb, withTransaction } from "../src/db.ts";
import { applyImport, parseDeckList } from "../src/deck/interop.ts";
import { cardHistory, getLogEntry, listLog, markReviewed, unreviewedCount } from "../src/deck/log.ts";
import { applyChanges, undo } from "../src/deck/membership.ts";
import { acceptItems, createProposal, getProposal, listProposals, pendingItemIds, rejectItems } from "../src/deck/proposals.ts";
import { createDeck, createSlot, createTag, deleteSlot, getDeck, organizeCard, setDeckCategory, shortlistCard } from "../src/deck/service.ts";
import { deckTokens } from "../src/deck/tokens.ts";
import { ingestCards, type ScryfallCard } from "../src/ingest.ts";
import { renderDeck } from "../src/mcp/render.ts";
import { changePlaytest, startPlaytest } from "../src/playtest/service.ts";
import { search } from "../src/search/index.ts";
import { setVisibility } from "../src/sharing.ts";
import { deckState, publicDeckState } from "../src/state.ts";
import { stageTokenCatalog, tokenStatus, type TokenPrinting } from "../src/token-catalog.ts";
import { OWNER, agent } from "./actors.ts";
import { AGENT, add, cut, newDeck, testDb } from "./helpers.ts";

const db = testDb();
const names = (id: number) => getDeck(db, OWNER, id).cards.filter((c) => !c.maybe).map((c) => c.name);

// ---- Card resolution, suggestions & prose linting (contract §4.3, §10.5) ----

test("exact resolution, face/full-name precedence, suggestions and prose linting", () => {
  assert.equal(resolveCard(db, "Sol Ring").oracle_id, "id-solring");
  assert.equal(resolveCard(db, "  sol ring ").oracle_id, "id-solring");
  assert.equal(resolveCard(db, "id-atraxa").name, "Atraxa, Praetors' Voice");
  assert.equal(resolveCard(db, "Witch Enchanter").oracle_id, "id-witch");
  assert.equal(resolveCard(db, "Witch-Blessed Meadow").oracle_id, "id-witch");
  assert.equal(resolveCard(db, "Rampant Growth").oracle_id, "id-rampant");
  assert.equal(resolveCard(db, "Studious First-Year").oracle_id, "id-firstyear");
  assert.equal(resolveCard(db, "Studious First-Year // Rampant Growth").oracle_id, "id-firstyear");
  assert.throws(() => resolveCard(db, "Sol Rin"), CardResolutionError);

  assert.throws(() => resolveCards(db, ["Sol Ring", "Sol Ringz", "Counterspel"]), (e: any) =>
    e instanceof CardResolutionError && e.failures.length === 2 && /Sol Ring/.test(e.message) && /Counterspell/.test(e.message));
  assert.equal(suggestNames(db, "Sol Ringz")[0], "Sol Ring");
  assert.equal(suggestNames(db, "Atraxa Praetors Voice")[0], "Atraxa, Praetors' Voice");
  assert.deepEqual(suggestNames(db, "Qqqzzzxx"), []);

  assert.deepEqual(lintProse(db, "Swap [[Llanowar Elves]] for [[Sol Ring]]; keep [[sol ring]].").map(c => c.name).sort(), ["Llanowar Elves", "Sol Ring"]);
  assert.deepEqual(lintProse(db, "Too slow."), []);
  assert.equal(lintProse(db, "[[Rampant Growth]] ramps.")[0].oracle_id, "id-rampant");
  assert.throws(() => lintProse(db, "Add [[Signet of the Adeptus]]"), /is not a card name/);
});

// ---- Membership, lifecycle, undo & review queue (contract §5, §8-8.4) ----

test("membership batches, rollback, Theorycrafted/Paper gates, undo, history and review queue", () => {
  const id = newDeck(db);
  const logId = applyChanges(db, OWNER, id, [
    { action: "add", oracle_id: "id-atraxa", role: "commander" },
    { action: "add", oracle_id: "id-solring" },
    { action: "add", oracle_id: "id-forest", quantity: 3 },
  ], { kind: "edit" })!;
  assert.equal(getDeck(db, OWNER, id).deck.revision, 1);
  assert.equal(getLogEntry(db, OWNER, logId)!.summary, "+5 cards");
  assert.equal(applyChanges(db, OWNER, id, [{ action: "role", oracle_id: "id-solring", role: "card" }], { kind: "edit" }), null);
  assert.throws(() => applyChanges(db, OWNER, id, [{ action: "add", oracle_id: "id-ball" }, { action: "cut", oracle_id: "id-counterspell" }], { kind: "edit" }), /not in the deck/);
  assert.equal(getDeck(db, OWNER, id).deck.revision, 1);

  // Paper vs Theorycrafted agent gates
  const paper = newDeck(db, "paper");
  assert.throws(() => applyChanges(db, AGENT, paper, [{ action: "add", oracle_id: "id-solring" }], { kind: "edit" }), (e: any) => e instanceof PermissionError && /propose_changes/.test(e.message));
  const ownerLog = add(db, paper, "id-solring")!;
  setDeckCategory(db, OWNER, paper, "theorycrafted");
  const agLog = applyChanges(db, AGENT, paper, [{ action: "add", oracle_id: "id-forest" }], { kind: "edit" })!;
  assert.equal(getLogEntry(db, OWNER, agLog)!.author, "test-agent");
  assert.throws(() => undo(db, AGENT, ownerLog), PermissionError);
  assert.throws(() => applyChanges(db, AGENT, paper, [{ action: "add", oracle_id: "id-ball" }], { kind: "accept" }), PermissionError);

  // Undo restores slots/tags, batches, parked cards, skips moved-past cards, refuses re-undo & reject
  const u = newDeck(db);
  const slot = createSlot(db, OWNER, u, "Ramp"), tag = createTag(db, OWNER, u, "rock");
  const addId = add(db, u, "id-solring", { slotId: slot })!;
  organizeCard(db, OWNER, u, "id-solring", { tagIds: [tag] });
  const cutId = cut(db, u, "id-solring")!;
  const undone = undo(db, OWNER, cutId);
  assert.deepEqual([getDeck(db, OWNER, u).cards[0].slot_id, getDeck(db, OWNER, u).cards[0].tag_ids], [slot, [tag]]);
  assert.throws(() => undo(db, OWNER, cutId), /already been undone/);
  assert.throws(() => undo(db, OWNER, undone.log_id), /cannot itself be undone/);
  const parked = cut(db, u, "id-solring", { park: true })!;
  assert.equal(getDeck(db, OWNER, u).cards[0].maybe, 1);
  undo(db, OWNER, parked);
  assert.equal(getDeck(db, OWNER, u).cards[0].maybe, 0);
  undo(db, OWNER, addId);
  assert.deepEqual(names(u), []);

  const batchDeck = newDeck(db);
  const batch = applyChanges(db, OWNER, batchDeck, [{ action: "add", oracle_id: "id-solring" }, { action: "add", oracle_id: "id-forest", quantity: 2 }], { kind: "edit" })!;
  cut(db, batchDeck, "id-solring");
  assert.deepEqual(undo(db, OWNER, batch).skipped, ["Sol Ring is no longer in the deck"]);
  assert.deepEqual(names(batchDeck), []);

  // Card history & review queue (isolated fresh DB for unreviewedCount)
  const fresh = testDb();
  try {
    const active = newDeck(fresh, "paper"), draft = newDeck(fresh, "theorycrafted");
    add(fresh, draft, "id-solring");
    applyChanges(fresh, AGENT, draft, [{ action: "add", oracle_id: "id-forest" }], { kind: "edit" });
    assert.equal(unreviewedCount(fresh, OWNER), 0);
    const first = add(fresh, active, "id-solring")!, second = add(fresh, active, "id-forest")!;
    assert.equal(unreviewedCount(fresh, OWNER), 2);
    assert.equal(markReviewed(fresh, OWNER, { ids: [first] }), 1);
    assert.equal(markReviewed(fresh, OWNER, { through: second }), 1);
    assert.equal(unreviewedCount(fresh, OWNER), 0);
    assert.throws(() => markReviewed(fresh, OWNER, {}), /ids of the decisions/);
    undo(fresh, OWNER, first);
    assert.deepEqual(cardHistory(fresh, OWNER, active, "id-solring").map(h => [h.kind, h.action, h.undone]), [["undo", "cut", false], ["edit", "add", true]]);
  } finally { fresh.close(); }
});

// ---- Proposals (contract §8-8.4) ----

test("proposals validate items/reasons/duplicates/prose, rule atomically as groups/batches, handle stale items and feed inbox", () => {
  const seeded = () => { const id = newDeck(db); add(db, id, "id-teferi", { role: "commander" }); add(db, id, "id-counterspell"); return id; };
  const id = seeded();
  const slot = createSlot(db, OWNER, id, "Ramp");
  const pid = createProposal(db, AGENT, id, { summary: "Swap + add", items: [
    { action: "cut", oracle_id: "id-counterspell", reason: "Swap.", group: "swap" },
    { action: "add", oracle_id: "id-solring", slot_id: slot, reason: "Swap.", group: "swap" },
    { action: "add", oracle_id: "id-forest", reason: "Land." },
  ] });
  assert.equal(getProposal(db, OWNER, pid)!.author, "test-agent");
  assert.throws(() => createProposal(db, AGENT, id, { items: [{ action: "add", oracle_id: "id-solring", reason: "Dup." }] }), /already has a pending add/);
  assert.throws(() => createProposal(db, AGENT, id, { items: [{ action: "add", oracle_id: "id-ball", reason: " " }] }), /needs a reason/);
  assert.throws(() => createProposal(db, AGENT, id, { items: [] }), /at least one item/);
  assert.throws(() => createProposal(db, AGENT, id, { items: [{ action: "cut", oracle_id: "id-ball", reason: "x" }] }), /not in the deck/);
  assert.throws(() => createProposal(db, AGENT, id, { items: [{ action: "add", oracle_id: "id-ball", reason: "Better than [[Not Real]]." }] }), /is not a card name/);

  const [cutItem, addItem, landItem] = pendingItemIds(db, OWNER, pid);
  assert.throws(() => acceptItems(db, AGENT, [addItem]), PermissionError);
  assert.throws(() => rejectItems(db, AGENT, [addItem]), PermissionError);
  // Deleting a slot after proposing doesn't fail accept; group accepts as one unit
  deleteSlot(db, OWNER, id, slot);
  const logId = acceptItems(db, OWNER, [addItem], "Good swap.");
  assert.deepEqual(names(id), ["Sol Ring", "Teferi, Temporal Archmage"]);
  assert.equal(getLogEntry(db, OWNER, logId)!.cards.length, 2);
  assert.equal(getLogEntry(db, OWNER, logId)!.decision_reason, "Good swap.");
  assert.throws(() => rejectItems(db, OWNER, [cutItem]), /already accepted/);
  rejectItems(db, OWNER, [landItem], "Enough lands.");
  assert.equal(getProposal(db, OWNER, pid)!.status, "resolved");
  assert.equal(cardHistory(db, OWNER, id, "id-forest")[0].kind, "reject");

  // Stale item fails whole accept without half-applying
  const s = seeded();
  const sp = createProposal(db, AGENT, s, { items: [{ action: "add", oracle_id: "id-solring", reason: "Ramp." }, { action: "cut", oracle_id: "id-counterspell", reason: "Cut." }] });
  add(db, s, "id-forest");
  db.prepare("DELETE FROM deck_cards WHERE deck_id = ? AND oracle_id = 'id-counterspell'").run(s);
  assert.throws(() => acceptItems(db, OWNER, pendingItemIds(db, OWNER, sp)), /stale/);
  assert.ok(!names(s).includes("Sol Ring"));

  // Copies rules: Squadron Hawk is singleton; Forest and Relentless Rats allow multiples
  add(db, s, "id-squadron-hawk"); add(db, s, "id-forest"); add(db, s, "id-relentless-rats");
  assert.throws(() => createProposal(db, AGENT, s, { items: [{ action: "add", oracle_id: "id-squadron-hawk", reason: "x" }] }), /already in the deck/);
  createProposal(db, AGENT, s, { items: [{ action: "add", oracle_id: "id-forest", reason: "Land." }, { action: "add", oracle_id: "id-relentless-rats", reason: "Rat." }] });
  assert.ok(listProposals(db, OWNER, { status: "open" }).length >= 2);
});

// ---- Interop (Archidekt + Moxfield fixtures) ----

test("Archidekt and Moxfield list parsing and sectioned import preserve commander and maybeboard", () => {
  const arch = parseDeckList("1x Sol Ring (cmm) 405 *F* [Ramp,Artifact] ^Buy,#000000^");
  assert.deepEqual([arch.entries[0].quantity, arch.entries[0].name, arch.entries[0].categories], [1, "Sol Ring", ["Ramp", "Artifact"]]);

  const id = createDeck(db, OWNER, "Import sections");
  applyImport(db, OWNER, id, ["Commander", "1 Teferi, Temporal Archmage", "", "Mainboard", "1 Sol Ring", "5 Forest", "", "Maybeboard", "1 Ball Lightning", "1 Tarmogoyf"].join("\n"));
  const view = getDeck(db, OWNER, id);
  assert.equal(view.cards.find(c => c.name === "Teferi, Temporal Archmage")!.role, "commander");
  assert.equal(view.computed.card_count, 7);
  assert.deepEqual(view.cards.filter(c => c.maybe).map(c => c.name).sort(), ["Ball Lightning", "Tarmogoyf"]);

  const plain = parseDeckList(readFileSync(new URL("./fixtures/moxfield/kinnan-midrange.copy-plain-text.txt", import.meta.url), "utf8"));
  assert.deepEqual(plain.unparsed, []);
  assert.equal(plain.entries.filter(e => !e.categories.some(c => /^(sideboard|maybeboard)$/i.test(c))).reduce((n, e) => n + e.quantity, 0), 100);
  assert.equal(plain.entries.filter(e => e.categories.includes("Commander")).length, 1);

  const print = parseDeckList(readFileSync(new URL("./fixtures/moxfield/najeela.copy-for-moxfield.txt", import.meta.url), "utf8"));
  assert.deepEqual(print.unparsed, []);
  assert.ok(print.entries.every(e => !/[()*★]/.test(e.name) && !e.categories.includes("Commander")));
});

// ---- Token catalog, public allowlist, token search & atomic refresh ----

test("token catalog resolves links, tracks public allowlist, searches syntax and rolls back failed refreshes", () => {
  const fixture = JSON.parse(readFileSync(new URL("./fixtures/deck-tokens.json", import.meta.url), "utf8")) as { producers: TokenPrinting[]; tokens: TokenPrinting[] };
  const [avenger, manufactor, teferi, knave] = fixture.producers;
  const asOf = "2026-10-29T21:05:56.154+00:00";
  const tdb = openDb(":memory:");
  try {
    ingestCards(tdb, fixture.producers as ScryfallCard[]);
    const st = stageTokenCatalog(tdb);
    try { for (const c of [...fixture.producers, ...fixture.tokens]) st.add(c); st.finish(asOf); } finally { st.close(); }

    const deck = createDeck(tdb, OWNER, "Token reference");
    shortlistCard(tdb, OWNER, deck, avenger!.oracle_id!, "");
    assert.deepEqual(deckState(tdb, OWNER, deck).tokens, []);
    add(tdb, deck, manufactor!.oracle_id!, { quantity: 2, role: "companion" });
    add(tdb, deck, teferi!.oracle_id!, { role: "commander" });
    add(tdb, deck, knave!.oracle_id!);
    const view = deckState(tdb, OWNER, deck);
    assert.deepEqual(view.tokens.map(t => t.name), ["Clue", "Food", "Teferi, Temporal Archmage Emblem", "Treasure"]);
    assert.equal(view.tokens[2]!.kind, "emblem");
    assert.equal(view.tokens.find(t => t.name === "Treasure")!.producer_count, 2);
    assert.match(renderDeck(tdb, agent("test"), deck, ["tokens"]), /Treasure.*from 2: Academy Manufactor; Ruthless Knave/);

    const slug = setVisibility(tdb, OWNER, deck, "unlisted").slug!;
    assert.deepEqual(publicDeckState(tdb, null, slug).tokens, view.tokens);
    assert.throws(() => deckTokens(tdb, agent("foreign", 2), deck), { status: 404 });

    // Token search & playtest creation
    assert.deepEqual(search(tdb, OWNER, "treasure").map(r => r.name), []);
    assert.deepEqual(search(tdb, OWNER, "pow>=4 t:beast", { tokens: true }).map(r => [r.name, r.power]), [["Beast", "4"]]);
    assert.deepEqual(search(tdb, OWNER, "-usd>1 t:artifact", { tokens: true }).filter(r => r.token).map(r => r.name), ["Clue", "Food", "Treasure"]);
    const treasure = search(tdb, OWNER, "treasure", { tokens: true })[0]!;
    const ptDeck = createDeck(tdb, OWNER, "Token table");
    add(tdb, ptDeck, manufactor!.oracle_id!, { quantity: 8 });
    let pt = startPlaytest(tdb, OWNER, ptDeck, { mode: "practice" });
    pt = changePlaytest(tdb, OWNER, ptDeck, { session_id: pt.session.id, expected_version: pt.session.version, action: { type: "keep" } });
    pt = changePlaytest(tdb, OWNER, ptDeck, { session_id: pt.session.id, expected_version: pt.session.version, action: { type: "token", oracle_id: treasure.oracle_id } });
    const made = pt.session.frame.objects[pt.session.frame.zones.battlefield.at(-1)!]!;
    assert.equal(pt.session.cards[made.oracle_id]!.name, "Treasure");

    // Failed/truncated/unresolved refresh retains previous catalog
    const snap = () => ({ c: tdb.prepare("SELECT * FROM token_catalog ORDER BY oracle_id").all(), l: tdb.prepare("SELECT * FROM card_token_links ORDER BY oracle_id, token_oracle_id").all(), s: tokenStatus(tdb) });
    const before = snap();
    for (const bad of ["truncated", "unresolved", "tx"] as const) {
      const s = stageTokenCatalog(tdb);
      try {
        if (bad === "truncated") { s.add(fixture.tokens[0]!); assert.throws(() => s.finish("new"), /truncated/); }
        else if (bad === "unresolved") {
          const omit = fixture.tokens.find(c => c.name === "Clue")!;
          for (const c of [...fixture.producers, ...fixture.tokens.filter(x => x.id !== omit.id)]) s.add(c);
          assert.throws(() => s.finish("new"), /unresolved/);
        } else {
          for (const c of [...fixture.producers, ...fixture.tokens]) s.add(c);
          assert.throws(() => withTransaction(tdb, () => { s.finish("new"); throw new Error("fail"); }), /fail/);
        }
        assert.deepEqual(snap(), before);
      } finally { s.close(); }
    }
  } finally { tdb.close(); }
});
