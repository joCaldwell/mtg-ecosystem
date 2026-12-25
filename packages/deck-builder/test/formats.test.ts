import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import assert from "node:assert/strict";
import { Client, StreamableHTTPClientTransport } from "@modelcontextprotocol/client";
import { createApp } from "../src/app.ts";
import { openDb } from "../src/db.ts";
import { applyChanges, undo } from "../src/deck/membership.ts";
import { forkDeck } from "../src/deck/fork.ts";
import { createDeck, createSlot, createTag, getDeck, listDecks, organizeCard, setDeckCover, shortlistCard } from "../src/deck/service.ts";
import { listPublicDecks } from "../src/discover.ts";
import { deckProblems, FORMATS, type CheckedCard } from "../src/formats.ts";
import { ingestCards, type ScryfallCard } from "../src/ingest.ts";
import { setVisibility } from "../src/sharing.ts";
import { dealtDeck } from "../src/playtest/service.ts";
import { newSession } from "../src/playtest/session.ts";
import { search } from "../src/search/index.ts";
import { createToken } from "../src/tokens.ts";
import { agent, OWNER } from "./actors.ts";
import { withoutSideboards } from "./helpers.ts";
import { applicationPorts } from "../src/application.ts";
import { setCopies } from "../src/deck/membership.ts";
import { applyImport, exportDeck } from "../src/deck/interop.ts";
import { acceptItems, createProposal, pendingItemIds } from "../src/deck/proposals.ts";
import { stageCatalog } from "../src/printings.ts";

// The decks the engine checks too (sim/src/pod_cli/tests.rs), over the same card facts.
const fixtures = new URL("../../game-engine/tests/fixtures/", import.meta.url);
const read = (file: string) => JSON.parse(readFileSync(new URL(file, fixtures), "utf8"));
const table = read("format-decks.json") as {
  cards: Record<string, string>; unplayable: Omit<ScryfallCard, "layout">[];
  decks: { name: string; format: string; cards: Record<string, number>; sideboard?: Record<string, number>; commander: string | null; problems: [string, string | null][] }[];
};
function cardDb(path = ":memory:", extra: ScryfallCard[] = []) {
  const db = openDb(path);
  ingestCards(db, [...Object.values(table.cards).map(id => read(`cards/${id}.json`).source), ...table.unplayable.map(card => ({ layout: "normal", ...card })), ...extra]);
  return db;
}

test("each format refuses what its row says, the deck page and the engine alike", () => {
  const db = cardDb();
  const facts = new Map((db.prepare("SELECT oracle_id, name, type_line, oracle_text, color_identity, legalities FROM cards").all() as any[]).map(c => [c.name, c]));
  for (const deck of table.decks) {
    const { legality } = FORMATS.find(f => f.id === deck.format)!;
    const cards = Object.keys({ ...deck.cards, ...deck.sideboard }).map((name): CheckedCard => ({ ...facts.get(name), quantity: deck.cards[name] ?? 0, side: deck.sideboard?.[name] ?? 0,
      legality: JSON.parse(facts.get(name).legalities)[legality], role: name === deck.commander ? "commander" : "card" }));
    const problems = deckProblems(FORMATS.find(f => f.id === deck.format)!, cards).map(p => [p.code, "name" in p ? p.name : null]);
    assert.deepEqual(problems.sort(), deck.problems.sort(), deck.name);
  }
  // A copy limit counts every card of that English name (CR 201.3b).
  const bolt = { ...facts.get("Lightning Bolt"), quantity: 3, legality: "legal", role: "card" } as CheckedCard;
  assert.deepEqual(deckProblems(FORMATS[3]!, [bolt, { ...bolt, oracle_id: "twin" }]).map(p => p.code), ["size", "copies"]);

  const names = (query: string) => search(db, OWNER, query).cards.map(c => c.name);
  assert.deepEqual([names("banned:modern"), names("restricted:vintage"), names("f:vintage t:sorcery")], Array(3).fill(["Treasure Cruise"]));
  assert.deepEqual(names("f:pioneer t:creature"), ["Llanowar Elves"]);
  db.close();
});

test("over MCP a deck is made in a format, its banned card named and a legal one found; changing format keeps every card", async () => {
  const db = cardDb(), app = createApp(db, {});
  await new Promise<void>(resolve => app.server.listen(0, "127.0.0.1", resolve));
  const client = new Client({ name: "test-client", version: "1.0.0" }, {});
  const headers = { Authorization: `Bearer ${createToken(db, OWNER, "agent").token}` };
  await client.connect(new StreamableHTTPClientTransport(new URL(`http://127.0.0.1:${(app.server.address() as AddressInfo).port}/mcp`), { requestInit: { headers } }));
  const call = async (name: string, args: object) => ((await client.callTool({ name, arguments: args as any })).content as { text: string }[]).map(c => c.text).join("\n");
  try {
    assert.match(await call("create_deck", { name: "Elves", format: "modern", list: "55 Forest\n4 Llanowar Elves\n1 Treasure Cruise" }), /60\/60\+ cards[^]*Treasure Cruise is banned in Modern/);
    const deck = (db.prepare("SELECT id FROM decks").get() as { id: number }).id;
    assert.match(await call("edit_cards", { deck, format: "pioneer" }), /format Pioneer[^]*Checks: no problems/);
    assert.match(await call("search_cards", { deck, query: "mv=1" }), /Llanowar Elves[^]*Lightning Bolt[^]*not legal in Pioneer/);
    assert.match(await call("edit_cards", { deck, commanders: ["Isamaru, Hound of Konda"] }), /has no commander/);
    assert.match(await call("edit_cards", { deck, remove: [{ card: "Treasure Cruise" }], add: [{ card: "Forest" }] }), /Checks: no problems/);
    assert.equal(newSession(dealtDeck(db, OWNER, deck), "practice", 1, null).frame.opponents[0]!.life, 20);

    const led = createDeck(db, OWNER, "Hound");
    applyChanges(db, OWNER, led, [{ action: "add", oracle_id: table.cards["Isamaru, Hound of Konda"]!, role: "commander" }, { action: "add", oracle_id: table.cards.Plains!, quantity: 59 }], { kind: "edit" });
    const before = getDeck(db, OWNER, led).deck.revision;
    assert.match(await call("edit_cards", { deck: led, format: "modern" }), /format Modern[^]*Checks: no problems/);
    const { deck: after, cards } = getDeck(db, OWNER, led);
    assert.deepEqual([after.format, after.color_identity, after.revision > before, cards.map(c => [c.name, c.role, c.quantity])],
      ["modern", "W", true, [["Isamaru, Hound of Konda", "card", 1], ["Plains", "card", 59]]]);
    undo(db, OWNER, (db.prepare("SELECT max(id) id FROM log WHERE deck_id = ?").get(led) as { id: number }).id);
    const undone = getDeck(db, OWNER, led);
    assert.deepEqual([undone.deck.format, undone.cards.map(c => [c.name, c.role])], ["commander", [["Isamaru, Hound of Konda", "commander"], ["Plains", "card"]]]);

    // The commander leaves with its format in one edit, and joins with it in another; undo takes each back whole.
    const last = () => (db.prepare("SELECT max(id) id FROM log WHERE deck_id = ?").get(led) as { id: number }).id;
    const shape = () => { const { deck, cards } = getDeck(db, OWNER, led); return [deck.format, ...cards.map(c => c.name + " " + c.role)]; };
    const isamaru = ["Isamaru, Hound of Konda"], whole = shape();
    await call("edit_cards", { deck: led, format: "modern", remove: [{ card: isamaru[0] }] });
    const without = shape(), left = last();
    await call("edit_cards", { deck: led, format: "commander", commanders: isamaru });
    assert.deepEqual(shape(), whole);
    undo(db, OWNER, last());
    assert.deepEqual(shape(), without);
    undo(db, OWNER, left);
    assert.deepEqual(shape(), whole);
  } finally { await client.close(); await app.close(); db.close(); }
});

test("one card with a copy in the deck and three beside it keeps its tag and looks through moves, cuts, undo, a proposal, fork and export", async () => {
  const db = cardDb(":memory:", [{
    oracle_id: "id-kaheera", name: "Kaheera, the Orphanguard", mana_cost: "{1}{G/W}{G/W}", cmc: 3,
    type_line: "Legendary Creature — Cat Beast", oracle_text: "Companion — Each creature card in your starting deck is a Cat, Elemental, Nightmare, Dinosaur, or Beast card.",
    colors: ["G", "W"], color_identity: ["G", "W"], legalities: { modern: "legal", commander: "legal" }, layout: "normal",
  }]), bolt = table.cards["Lightning Bolt"]!, forest = table.cards.Forest!, catalog = stageCatalog(db);
  for (const n of ["1", "2"]) {
    const id = `00000000-0000-0000-0000-00000000000${n}`;
    catalog.add({ ...read(`cards/${bolt}.json`).source, id, set: "tst", collector_number: n, games: ["paper"], finishes: ["nonfoil"],
      image_uris: { normal: `https://cards.scryfall.io/normal/front/0/0/${id}.jpg?1` }, prices: { usd: "1.00" } });
  }
  await catalog.publish();
  const deck = createDeck(db, OWNER, "Burn", { format: "modern" });
  applyImport(db, OWNER, deck, "59 Forest\n1 Lightning Bolt (TST) 1\n\nSideboard\n1 Lightning Bolt (TST) 1\n1 Lightning Bolt (TST) 2\n1 Lightning Bolt");
  const tag = createTag(db, OWNER, deck, "burn");
  organizeCard(db, OWNER, deck, bolt, { tagIds: [tag] });
  const held = (id = deck) => { const c = getDeck(db, OWNER, id).cards.find(c => c.oracle_id === bolt); return c && [c.quantity, c.side, c.tag_ids.length, c.printings?.map(p => p.number + "x" + p.quantity).join() ?? "", c.side_printings?.map(p => p.number + "x" + p.quantity).join() ?? ""]; };
  const start = [1, 3, 1, "1x1", "1x1,2x1"];
  assert.deepEqual(held(), start);
  const { computed } = getDeck(db, OWNER, deck);
  assert.deepEqual([computed.card_count, computed.side_count, computed.problems, computed.curve["1"]], [60, 3, [], 1]);

  // The only copy in the deck moves out and back with its look; its row, and so its tag, stays.
  const all = setCopies(db, OWNER, deck, bolt, { quantity: 0, side: 4 })!;
  assert.deepEqual(held(), [0, 4, 1, "", "1x2,2x1"]);
  assert.equal(getDeck(db, OWNER, deck).computed.card_count, 59);
  undo(db, OWNER, all);
  assert.deepEqual(held(), start);
  const cut = applyChanges(db, OWNER, deck, [{ action: "cut", oracle_id: bolt, quantity: "all" }, { action: "cut", oracle_id: bolt, side: true, quantity: "all" }], { kind: "edit" })!;
  assert.equal(held(), undefined);
  undo(db, OWNER, cut);
  assert.deepEqual(held(), start);
  assert.throws(() => applyChanges(db, OWNER, deck, [{ action: "cut", oracle_id: bolt, park: true }], { kind: "edit" }), /3 copies in the sideboard/);

  // Two copies leave the deck and one of them stays beside it: undo moves that one back and adds the other.
  const counts = (id: string, of = deck) => { const c = getDeck(db, OWNER, of).cards.find(c => c.oracle_id === id); return c && [c.quantity, c.side, c.maybe, c.maybe_note]; };
  undo(db, OWNER, setCopies(db, OWNER, deck, forest, { quantity: 57, side: 1 })!);
  assert.deepEqual(counts(forest), [59, 0, 0, ""]);
  // Moving the last main copy to the sideboard while adding another sideboard copy undoes both cleanly.
  const elves = table.cards["Llanowar Elves"]!;
  applyChanges(db, OWNER, deck, [{ action: "add", oracle_id: elves, quantity: 1 }, { action: "add", oracle_id: elves, side: true, quantity: 1 }], { kind: "edit" });
  const movedAndAdded = setCopies(db, OWNER, deck, elves, { quantity: 0, side: 3 })!;
  assert.deepEqual(counts(elves), [0, 3, 0, ""]);
  assert.deepEqual(undo(db, OWNER, movedAndAdded).skipped, []);
  assert.deepEqual(counts(elves), [1, 1, 0, ""]);
  // Round-tripping a move and cutting a main copy in one act still undoes back to 2/0.
  setCopies(db, OWNER, deck, elves, { quantity: 2, side: 0 });
  const roundTrip = applyChanges(db, OWNER, deck, [
    { action: "move", oracle_id: elves, side: true, quantity: 1 },
    { action: "move", oracle_id: elves, side: false, quantity: 1 },
    { action: "cut", oracle_id: elves, quantity: 1 },
  ], { kind: "edit" })!;
  assert.deepEqual([undo(db, OWNER, roundTrip).skipped, counts(elves)], [[], [2, 0, 0, ""]]);
  applyChanges(db, OWNER, deck, [{ action: "cut", oracle_id: elves, quantity: "all" }], { kind: "edit" });
  // A maybe an import put into both piles is a maybe again, with its note.
  const listed = createDeck(db, OWNER, "Listed", { format: "modern" });
  shortlistCard(db, OWNER, listed, forest, "later");
  applyImport(db, OWNER, listed, "60 Forest\n\nSideboard\n1 Forest");
  assert.deepEqual(counts(forest, listed), [60, 1, 0, ""]);
  undo(db, OWNER, (db.prepare("SELECT max(id) id FROM log WHERE deck_id = ?").get(listed) as { id: number }).id);
  assert.deepEqual(counts(forest, listed), [1, 0, 1, "later"]);

  // An agent proposes the same move as one change.
  const move = [{ action: "cut" as const, oracle_id: bolt, side: true, reason: "In." }, { action: "add" as const, oracle_id: bolt, reason: "In." }];
  assert.throws(() => createProposal(db, agent("a"), deck, { items: move }), /same group/);
  const proposal = createProposal(db, agent("a"), deck, { items: move.map(item => ({ ...item, group: "move" })) });
  const accepted = acceptItems(db, OWNER, pendingItemIds(db, OWNER, proposal));
  assert.deepEqual(held(), [2, 2, 1, "1x1", "1x1,2x1"]);
  undo(db, OWNER, accepted);
  // One proposal cannot push a card past its copy limit at creation or at acceptance.
  const capped = createDeck(db, OWNER, "Capped", { format: "modern" });
  applyChanges(db, OWNER, capped, [{ action: "add", oracle_id: elves, quantity: 2 }], { kind: "edit" });
  const twoAdds = [
    { action: "add" as const, oracle_id: elves, reason: "Main." },
    { action: "add" as const, oracle_id: elves, side: true, reason: "Side." },
  ];
  const growing = createProposal(db, agent("a"), capped, { items: twoAdds });
  applyChanges(db, OWNER, capped, [{ action: "add", oracle_id: elves, quantity: 1 }], { kind: "edit" });
  assert.throws(() => acceptItems(db, OWNER, pendingItemIds(db, OWNER, growing), "", {
    expected_revision: getDeck(db, OWNER, capped).deck.revision, acknowledge_stale: true,
  }), /4 copies/);
  assert.deepEqual(counts(elves, capped), [3, 0, 0, ""]);
  applyChanges(db, OWNER, capped, [{ action: "add", oracle_id: bolt, quantity: 3 }], { kind: "edit" });
  assert.throws(() => createProposal(db, agent("a"), capped, { items: [
    { action: "add", oracle_id: bolt, reason: "Main." },
    { action: "add", oracle_id: bolt, side: true, reason: "Side." },
  ] }), /4 copies/);

  assert.deepEqual(held(forkDeck(db, OWNER, deck, "Burn again")), start);
  const list = exportDeck(db, OWNER, deck, { categories: false }).text, copy = createDeck(db, OWNER, "Pasted", { format: "modern" });
  applyImport(db, OWNER, copy, list);
  assert.deepEqual(held(copy), [1, 3, 0, "1x1", "1x1,2x1"]);
  assert.deepEqual(applyImport(db, OWNER, copy, "59 Forest\n1 Lightning Bolt").diff.cuts, [], "a list without a sideboard leaves it alone");
  // Anything under a Companion heading in a non-commander format is left out with a note, while a [Companion] slot tag round-trips into a fresh deck.
  const compDeck = createDeck(db, OWNER, "Companion", { format: "modern" });
  const compImport = applyImport(db, OWNER, compDeck, "Companion\n1 Llanowar Elves\n\nDeck\n60 Forest");
  assert.deepEqual([getDeck(db, OWNER, compDeck).computed.card_count, compImport.diff.ignored.map(i => i.name)], [60, ["Llanowar Elves"]]);
  assert.match(compImport.diff.notes.join("\n"), /Companions aren't supported in Modern/);
  const kaheeraHeading = applyImport(db, OWNER, compDeck, "Companion\n1 Kaheera, the Orphanguard\n\nDeck\n60 Forest");
  assert.deepEqual([getDeck(db, OWNER, compDeck).computed.card_count, kaheeraHeading.diff.ignored.map(i => i.name)], [60, ["Kaheera, the Orphanguard"]]);
  const slotDeck = createDeck(db, OWNER, "Slotted", { format: "modern" });
  const compSlot = createSlot(db, OWNER, slotDeck, "Companion");
  applyChanges(db, OWNER, slotDeck, [{ action: "add", oracle_id: forest, quantity: 59, slot_id: compSlot }, { action: "add", oracle_id: "id-kaheera", quantity: 1, slot_id: compSlot }], { kind: "edit" });
  const exportedSlot = exportDeck(db, OWNER, slotDeck).text;
  assert.doesNotMatch(exportedSlot, /^Companion$/m);
  assert.match(exportedSlot, /1 Kaheera, the Orphanguard \[Companion\]/);
  const freshDeck = createDeck(db, OWNER, "Fresh", { format: "modern" });
  const reimported = applyImport(db, OWNER, freshDeck, exportedSlot);
  assert.deepEqual([getDeck(db, OWNER, freshDeck).computed.card_count, reimported.diff.ignored], [60, []]);
  const captured = applicationPorts(db).captureOwnedDeck(OWNER, deck, getDeck(db, OWNER, deck).deck.revision);
  assert.ok(!("state" in captured));
  assert.deepEqual([captured.cards.length, captured.sideboard, captured.side_looks?.[bolt]?.length], [2, [{ oracle_id: bolt, quantity: 3 }], 2]);

  // A format without a sideboard takes its copies into the deck, and undo returns them.
  const format = applyChanges(db, OWNER, deck, [], { kind: "edit", format: FORMATS.find(f => !f.sideboard)! })!;
  assert.deepEqual(held(), [4, 0, 1, "1x2,2x1", ""]);
  undo(db, OWNER, format);
  assert.deepEqual(held(), start);
  db.close();
});

test("a deck without commanders goes by its chosen cover or its rarest legend, and Browse finds it by format and colours", () => {
  const dir = mkdtempSync(join(tmpdir(), "deck-builder-formats-")), path = join(dir, "decks.db");
  let db = cardDb(path);
  const deck = createDeck(db, OWNER, "Dogs", { format: "pioneer" }), id = (name: string) => table.cards[name]!;
  applyChanges(db, OWNER, deck, [["Lightning Bolt", 4], ["Isamaru, Hound of Konda", 1], ["Forest", 20]].map(([name, quantity]) =>
    ({ action: "add", oracle_id: id(name as string), quantity: quantity as number })), { kind: "edit" });
  const shown = () => listDecks(db, OWNER)[0]!.commander_art.map(art => art.name);
  assert.deepEqual(shown(), ["Isamaru, Hound of Konda"]);
  setDeckCover(db, OWNER, deck, id("Lightning Bolt"));
  assert.deepEqual([shown(), getDeck(db, OWNER, deck).deck.cover_oracle_id], [["Lightning Bolt"], id("Lightning Bolt")]);
  applyChanges(db, OWNER, deck, [{ action: "cut", oracle_id: id("Lightning Bolt"), quantity: 4 }], { kind: "edit" });
  assert.deepEqual(shown(), ["Isamaru, Hound of Konda"]);
  setVisibility(db, OWNER, deck, "public");
  const found = (query: object) => listPublicDecks(db, null, query).decks.map(tile => [tile.name, tile.commander_art[0]?.name]);
  assert.deepEqual([found({ format: "pioneer", colors: "W" }), found({ format: "commander" })], [[["Dogs", "Isamaru, Hound of Konda"]], []]);
  // A choice the shared deck doesn't show never reaches someone else's fork.
  db.prepare("INSERT INTO users(id, handle, display_name) VALUES (2, 'other', 'Other')").run();
  const copied = (name: string) => {
    const copy = forkDeck(db, { ...OWNER, user_id: 2 }, { slug: getDeck(db, OWNER, deck).deck.slug! }, name);
    return (db.prepare("SELECT cover_oracle_id FROM decks WHERE id = ?").get(copy) as { cover_oracle_id: string | null }).cover_oracle_id;
  };
  assert.equal(copied("Cut"), null);
  setDeckCover(db, OWNER, deck, id("Isamaru, Hound of Konda"));
  const format = db.prepare("UPDATE decks SET format = ? WHERE id = ?");
  format.run("commander", deck);
  assert.equal(copied("Led"), null);
  format.run("pioneer", deck);
  // Version 39 kept no colours for these decks.
  withoutSideboards(db);
  db.exec("DROP TRIGGER lobby_bots_changed; ALTER TABLE game_lobbies DROP COLUMN bots");
  db.exec("ALTER TABLE cards DROP COLUMN rarity; UPDATE decks SET color_identity = ''; UPDATE meta SET value = '39' WHERE key = 'schema_version'");
  db.close(); db = openDb(path);
  assert.deepEqual(found({ format: "pioneer", colors: "W" }), [["Dogs", "Isamaru, Hound of Konda"]]);
  db.close(); rmSync(dir, { recursive: true });
});
