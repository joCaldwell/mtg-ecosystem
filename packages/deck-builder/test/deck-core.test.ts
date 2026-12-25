import { stageCatalog } from "../src/printings.ts";
import { dealtDeck } from "../src/playtest/service.ts";
import { newSession, readSession } from "../src/playtest/session.ts";
import { test } from "node:test";
import assert from "node:assert/strict";
import { PermissionError } from "../src/actor.ts";
import { CardResolutionError, lintProse, resolveCard, resolveCards, suggestNames } from "../src/cards.ts";
import { cardHistory, getLogEntry, markReviewed, unreviewedCount } from "../src/deck/log.ts";
import { applyChanges, undo } from "../src/deck/membership.ts";
import { acceptItems, applyReview, createProposal, undoReview, getProposal, listProposals, pendingItemIds, rejectItems } from "../src/deck/proposals.ts";
import { ingestCards, toRow } from "../src/ingest.ts";
import { applyImport, exportDeck, previewImport } from "../src/deck/interop.ts";
import { commanderPair } from "../src/deck/roles.ts";
import { createSlot, createTag, deleteSlot, getDeck, organizeCard, setDeckCategory, shortlistCard } from "../src/deck/service.ts";
import { applicationPorts } from "../src/application.ts";
import { OWNER } from "./actors.ts";
import { knownTokens, tokenPrintings } from "../src/deck/tokens.ts";
import { ServiceError } from "../src/errors.ts";
import { FIXTURES } from "./fixtures.ts";
import { search } from "../src/search/index.ts";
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
  shortlistCard(db, OWNER, u, "id-solring", "Keep for ramp");
  undo(db, OWNER, add(db, u, "id-solring")!);
  assert.equal(getDeck(db, OWNER, u).cards[0].maybe_note, "Keep for ramp");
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

test("a search leads with the card named as typed, then names starting with the text, and counts every match", () => {
  const db = testDb();
  const extra = (name: string, commander = "legal") => ({ ...FIXTURES[0]!, oracle_id: `id-${name}`, name, legalities: { commander } });
  ingestCards(db, [...FIXTURES, extra("Absolute Law"), extra("Sol Grail"), extra("Solar Flare", "not_legal"), extra("A Sol Ring Copy"),
    extra("Lightning Bolt"), { ...extra("Emeritus of Conflict // Lightning Bolt"), card_faces: [{ name: "Emeritus of Conflict" }, { name: "Lightning Bolt" }] }]);
  const found = (query: string) => search(db, OWNER, query).cards.map((c) => c.name);
  assert.deepEqual(found("sol"), ["Sol Grail", "Sol Ring", "A Sol Ring Copy", "Absolute Law", "Solar Flare"]);
  assert.deepEqual(found('!"Lightning Bolt"'), ["Lightning Bolt", "Emeritus of Conflict // Lightning Bolt"]);
  assert.equal(found("sol ring")[0], "Sol Ring");
  assert.equal(found("solar flare")[0], "Solar Flare");
  assert.equal(search(db, OWNER, "sol", { limit: 2 }).total, 5);
});

test("a search finds a name however its punctuation is typed, and the closest names when it is misspelt", () => {
  const db = testDb();
  const names = ["Painter's Servant", "Lim-Dûl's Vault", "Will-o'-the-Wisp", "Minsc & Boo, Timeless Heroes"];
  ingestCards(db, [...FIXTURES, ...names.map((name) => ({ ...FIXTURES[0]!, oracle_id: `id-${name}`, name }))]);
  const typed = { "Painter's Servant": ["painters", "painter’s servant", '"painters servant"'], "Lim-Dûl's Vault": ["limduls vault", "lim-dul", "lim dûl"],
    "Will-o'-the-Wisp": ["will o the wisp", "willo"], "Minsc & Boo, Timeless Heroes": ["minsc and boo", "minsc & boo"] };
  for (const [name, queries] of Object.entries(typed)) for (const query of queries)
    assert.deepEqual(search(db, OWNER, query).cards.map((c) => c.name), [name], query);
  const misspelt = { "Painter's Servant": ["paniters servent", "the painter servnat", "paintersservent"], "Lim-Dûl's Vault": ["lim dull vualt"] };
  for (const [name, queries] of Object.entries(misspelt)) for (const query of queries) {
    const page = search(db, OWNER, query);
    assert.deepEqual([page.cards[0]?.name, page.closest], [name, true], query);
  }
  // A real name the rest of the search rules out, and one near nothing, still find nothing.
  for (const query of ["painters mv>90", "paniters mv>90", "qqqzzzxx"]) assert.deepEqual(search(db, OWNER, query), { cards: [], total: 0 }, query);
});

// CR 903.3: a legendary creature, Vehicle, or Spacecraft with a power/toughness box.
// Fields are the 2026-12-08 Scryfall Oracle Cards values.
test("commander eligibility admits legendary Vehicles and Spacecraft with a power/toughness box", () => {
  const card = (name: string, type_line: string, power?: string, toughness?: string) =>
    toRow({ oracle_id: name, name, type_line, oracle_text: "", power, toughness, color_identity: [], layout: "normal",
      legalities: { commander: "legal" } })!.is_commander;
  assert.deepEqual([
    card("Weatherlight", "Legendary Artifact — Vehicle", "4", "5"),
    card("Hearthhull, the Worldseed", "Legendary Artifact — Spacecraft", "6", "7"),
    card("The Eternity Elevator", "Legendary Artifact — Spacecraft"),
    card("The One Ring", "Legendary Artifact"),
  ], [1, 1, 0, 0]);
});

// CR 702.124: the deck check's pairing matches engine admission.
test("commander pairs need a shared partner ability, each other's name, a Background, or a Doctor", () => {
  const c = (name: string, oracle_text: string, type_line = "Legendary Creature — Human") => ({ name, oracle_text, type_line });
  const survivor = c("A", "Partner—Survivors (You can have two commanders if both have this ability.)");
  assert.deepEqual([
    commanderPair(survivor, c("B", "Partner—Survivors")), commanderPair(survivor, c("B", "Partner")),
    commanderPair(c("Okaun", "Partner with Zndrsplt"), c("Zndrsplt", "Partner with Okaun")),
    commanderPair(c("Okaun", "Partner with Zndrsplt"), c("Krark", "Partner with Sakashima")),
    commanderPair(c("A", "Choose a Background"), c("B", "", "Legendary Enchantment — Background")),
    commanderPair(c("A", "Doctor’s companion"), c("B", "", "Legendary Creature — Time Lord Doctor")),
  ], ["partner", null, "partner_with", null, "background", "doctors_companion"]);
});

test("an import proposes a lone near name and a lone possible commander, and applies only what it is sent", async () => {
  const db = testDb();
  const split = newDeck(db);
  const catalog = stageCatalog(db);
  const land = FIXTURES.find(c => c.oracle_id === "id-forest")!;
  for (const n of [1,2,3]) {
    const id = `00000000-0000-0000-0000-00000000000${n}`;
    catalog.add({ ...land, id, set: "test", collector_number: `0${n}`, games: ["paper"], finishes: ["foil"],
      image_uris: { normal: `https://cards.scryfall.io/normal/front/0/0/${id}.jpg?1` }, prices: { usd_foil: n === 2 ? null : "1.00" } });
  }
  await catalog.publish();
  const list = "4 Forest (TEST) 01 *F*\n3 Forest (TEST) 02 *F*\n3 Forest (TEST) 03 *F*\n2 Forest (TEST) 99";
  const imported = applyImport(db, OWNER, split, list);
  assert.equal(imported.diff.printing_misses?.[0].quantity, 2);
  const picked = () => getDeck(db, OWNER, split);
  assert.partialDeepStrictEqual(picked().computed.chosen, { selected: 10, copies: 12, unpriced: 5, cents: 700 });
  const cut = applyImport(db, OWNER, split, "7 Forest").log_id!;
  assert.deepEqual(picked().cards[0].printings?.map(p => p.quantity), [4, 3]);
  undo(db, OWNER, cut);
  const captured = applicationPorts(db).captureOwnedDeck(OWNER, split, picked().deck.revision);
  assert.ok(!("state" in captured));
  assert.deepEqual(captured.deck_looks?.["id-forest"]?.map(look => look?.slice(-3)),
    ["1@1","1@1","1@1","1@1","2@1","2@1","2@1","3@1","3@1","3@1"]);
  const saved = newSession(dealtDeck(db, OWNER, split), "practice", 0, null);
  const objects = readSession(JSON.stringify(saved), split, true).frame.objects;
  assert.deepEqual(Object.values(objects).map(o => o.printing?.image_normal.at(-7)).sort(),
    ["1","1","1","1","2","2","2","3","3","3",undefined,undefined]);
  db.exec("UPDATE printing_catalog SET id = 'replacement' WHERE number = '01'");
  assert.equal(picked().cards[0].printings?.[0].printing, null);
  assert.equal(exportDeck(db, OWNER, split, { categories: false }).text, list.replace(" (TEST) 99", "\n"));

  const typo = "1 Sol Rng\n1 Golos, Tireless Pilgrim";
  const shown = previewImport(db, OWNER, null, typo);
  assert.equal(shown.unresolved[0].used?.name, "Sol Ring");
  assert.deepEqual([shown.card_count, shown.commanders], [2, ["id-golos"]]);
  assert.equal(previewImport(db, OWNER, null, typo, { fixes: { "Sol Rng": null } }).card_count, 1, "left out");
  assert.deepEqual(previewImport(db, OWNER, null, `${typo}\n1 Kenrith, the Returned King`).commanders, [], "two could lead: ask");
  assert.deepEqual(previewImport(db, OWNER, null, "1 Golos, Tireless Pilgrim [Companion]\n1 Forest").commanders, [], "a companion is not the commander");

  // One bad count stays on its line; the list applies only once it is left out.
  const counts = "600 Forest\n600 Forest\n0 Sol Ring\n1 Golos, Tireless Pilgrim";
  const bad = previewImport(db, OWNER, null, counts);
  assert.deepEqual([bad.card_count, bad.miscounted.map(l => l.line_no)], [601, [2, 3]]);
  const some = newDeck(db);
  assert.throws(() => applyImport(db, OWNER, some, counts, undefined, { left_out: [2] }), { status: 400 });
  assert.equal(applyImport(db, OWNER, some, counts, undefined, { left_out: [2, 3] }).applied.added, 601, "the good line stays");

  const deck = newDeck(db);
  const roles = () => Object.fromEntries(getDeck(db, OWNER, deck).cards.map(c => [c.oracle_id, c.role]));
  assert.equal(applyImport(db, OWNER, deck, "1 Sol Rng\n1 Forest").applied.added, 1, "nothing is corrected silently");
  add(db, deck, "id-golos", { role: "commander" });
  const swap = applyImport(db, OWNER, deck, `${typo}\n1 Kenrith, the Returned King`, undefined, { fixes: { "Sol Rng": "id-solring" }, commanders: ["id-kenrith"] });
  assert.deepEqual(roles(), { "id-golos": "card", "id-kenrith": "commander", "id-solring": "card" });
  undo(db, OWNER, swap.log_id!);
  assert.deepEqual(roles(), { "id-forest": "card", "id-golos": "commander" });

  // Undo takes off only what the import shortlisted, and returns whole what it moved in or out.
  const board = newDeck(db), slot = createSlot(db, OWNER, board, "Ramp"), other = createSlot(db, OWNER, board, "Other"), tag = createTag(db, OWNER, board, "rock");
  add(db, board, "id-solring", { slotId: slot });
  add(db, board, "id-forest", { quantity: 7 });
  organizeCard(db, OWNER, board, "id-solring", { tagIds: [tag] });
  shortlistCard(db, OWNER, board, "id-kenrith", "mine");
  organizeCard(db, OWNER, board, "id-kenrith", { slotId: slot, secondarySlotIds: [other], tagIds: [tag] });
  shortlistCard(db, OWNER, board, "id-counterspell", "mine too");
  const held = () => getDeck(db, OWNER, board).cards.map(c => [c.oracle_id, c.quantity, c.maybe, c.maybe_note, c.slot_id, c.secondary_slot_ids, c.tag_ids]).sort();
  const before = held(), aside = "1 Sol Ring\n1 Forest\n1 Counterspell\n1 Golos, Tireless Pilgrim";
  const moved = applyImport(db, OWNER, board, `1 Kenrith, the Returned King [Other]\n\nMaybeboard\n${aside}`);
  assert.deepEqual([moved.applied.shortlisted, held().filter(c => c[2]).length], [3, 4]);
  undo(db, OWNER, moved.log_id!);
  assert.deepEqual(held(), before);
  const only = applyImport(db, OWNER, some, "Maybeboard\n1 Kenrith, the Returned King");
  assert.deepEqual(undo(db, OWNER, only.log_id!).skipped, []);
  assert.equal(getDeck(db, OWNER, some).cards.some(c => c.maybe), false, "an import of maybes alone undoes too");
});

test("a review applies kept and skipped changes across proposals in one act, and one undo puts them all back", () => {
  const id = newDeck(db); add(db, id, "id-teferi", { role: "commander" }); add(db, id, "id-counterspell"); add(db, id, "id-forest");
  const a = createProposal(db, AGENT, id, { items: [
    { action: "cut", oracle_id: "id-counterspell", reason: "Swap.", group: "swap" },
    { action: "add", oracle_id: "id-solring", reason: "Swap.", group: "swap" },
  ] });
  const b = createProposal(db, AGENT, id, { items: [{ action: "cut", oracle_id: "id-forest", reason: "Too many lands." }] });
  const [cutItem, addItem] = pendingItemIds(db, OWNER, a);
  const [forestItem] = pendingItemIds(db, OWNER, b);
  const revision = () => getDeck(db, OWNER, id).deck.revision;
  assert.throws(() => applyReview(db, AGENT, id, revision(), [{ item_id: addItem, keep: true }]), PermissionError);
  assert.throws(() => applyReview(db, OWNER, id, revision(), [{ item_id: addItem, keep: true }, { item_id: cutItem, keep: false }]), /as one change/);
  // Keeping proposal a's swap does not make proposal b "changed since proposed".
  const logIds = applyReview(db, OWNER, id, revision(), [
    { item_id: cutItem, keep: true }, { item_id: addItem, keep: true }, { item_id: forestItem, keep: false, reason: "Need it." },
  ]);
  assert.deepEqual(names(id).sort(), ["Forest", "Sol Ring", "Teferi, Temporal Archmage"]);
  assert.equal(getProposal(db, OWNER, b)!.stale, false);
  assert.deepEqual(getLogEntry(db, OWNER, logIds[0])!.cards.map(c => c.group_id), ["swap", "swap"]);
  undoReview(db, OWNER, id, logIds);
  assert.deepEqual(names(id).sort(), ["Counterspell", "Forest", "Teferi, Temporal Archmage"]);
  assert.deepEqual(pendingItemIds(db, OWNER, a).length + pendingItemIds(db, OWNER, b).length, 3);
  assert.equal(getProposal(db, OWNER, b)!.status, "open");
  // Undo never reopens a change that is waiting again in a newer proposal.
  const again = applyReview(db, OWNER, id, revision(), [{ item_id: forestItem, keep: false }]);
  const c = createProposal(db, AGENT, id, { items: [{ action: "cut", oracle_id: "id-forest", reason: "Still too many." }] });
  assert.match(undoReview(db, OWNER, id, again).join(), /already waiting/);
  assert.deepEqual([pendingItemIds(db, OWNER, b).length, pendingItemIds(db, OWNER, c).length], [0, 1]);
});

test("token printings name each creator's tokens as facts only, for a capped list of Oracle IDs", () => {
  const db = testDb(), creator = "0b5d2a6e-1c3f-4e8a-9d7b-2f6c8e1a4b3d", token = { oracle_id: "t-1", name: "Goblin", kind: "token", type_line: "Token Creature — Goblin",
    oracle_text: "", power: "1", toughness: "1", colors: "R", keywords: [], image_small: null, image_normal: "n.jpg", image_art_crop: null, artist: "A" };
  ingestCards(db, [...FIXTURES, { ...FIXTURES[0]!, oracle_id: creator, name: "Goblin Maker" }]);
  db.prepare("INSERT INTO token_catalog VALUES (?, ?)").run("t-1", JSON.stringify(token));
  db.prepare("INSERT INTO card_token_links VALUES (?, ?)").run(creator, "t-1");
  const { kind: _k, image_small: _s, image_art_crop: _a, artist: _r, ...facts } = token;
  assert.deepEqual(tokenPrintings(db, [creator, creator]), { creators: { [creator]: [facts] } });
  const id = "1b5d2a6e-1c3f-4e8a-9d7b-2f6c8e1a4b3d";
  db.prepare("INSERT INTO token_catalog VALUES (?, ?)").run(id, JSON.stringify({ ...token, oracle_id: id }));
  db.prepare("INSERT INTO card_token_links VALUES (?, ?)").run(creator, id);
  assert.deepEqual(knownTokens(db, [id, creator]), { tokens: { [id]: { ...facts, oracle_id: id, makers: [creator] } } });
  assert.equal(search(db, OWNER, "goblin", { tokens: true, limit: 1 }).total, 3, "a search counts the tokens past its limit too");
  assert.throws(() => tokenPrintings(db, Array.from({ length: 101 }, (_, i) => creator.replace(/.{3}$/, String(i).padStart(3, "0")))), ServiceError);
});
