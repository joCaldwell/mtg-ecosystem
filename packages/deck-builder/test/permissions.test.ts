import { randomUUID } from "node:crypto";
import { test } from "node:test";
import assert from "node:assert/strict";
import type { Database } from "../src/sqlite.ts";
import { type Actor, PermissionError, isDeckOwner, requireDeckOwner, requireSelf } from "../src/actor.ts";
import * as decks from "../src/deck/service.ts";
import * as brief from "../src/deck/brief.ts";
import * as fork from "../src/deck/fork.ts";
import * as interop from "../src/deck/interop.ts";
import * as log from "../src/deck/log.ts";
import * as membership from "../src/deck/membership.ts";
import * as power from "../src/deck/power.ts";
import * as proposals from "../src/deck/proposals.ts";
import * as sourcing from "../src/deck/sourcing.ts";
import * as documents from "../src/documents.ts";
import * as memory from "../src/memory.ts";
import * as activity from "../src/activity.ts";
import * as focus from "../src/focus.ts";
import * as sharing from "../src/sharing.ts";
import * as discover from "../src/discover.ts";
import * as stats from "../src/stats.ts";
import * as state from "../src/state.ts";
import * as playtest from "../src/playtest/service.ts";
import * as tokens from "../src/tokens.ts";
import { getSetting, setSetting } from "../src/db.ts";
import { testDb } from "./helpers.ts";
import { changeSleeves } from "../src/sleeves.ts";
import { saveTableLook, uiPreferences } from "../src/preferences.ts";
import { OWNER, agent } from "./actors.ts";

const notFound = (error: any) => error.status === 404;
const slugOf = (t: { id: number }) => `S${String(t.id).padStart(9, "0")}`;
type Classification = "read" | "write" | "owner-only" | "suggest";
type Target = { id: number; ui: Actor; ag: Actor; slot: number; tag: number; engine: number; memory: number; proposal: number; item: number; edit: number; log: number; session: ReturnType<typeof playtest.startPlaytest>; category: decks.DeckCategory; token: number };
type Fixture = ReturnType<typeof fixture>;
type Case = { kind: Classification; run: (db: Database, actor: Actor, t: Target, f: Fixture) => unknown; agentBlocked?: "all" | "paper"; archived?: boolean };

const cases: Record<string, Case> = {
  getDeck: { kind: "read", run: (db, a, t) => decks.getDeck(db, a, t.id) },
  renameDeck: { kind: "write", run: (db, a, t) => decks.renameDeck(db, a, t.id, "Renamed") },
  deleteDeck: { kind: "write", run: (db, a, t) => decks.deleteDeck(db, a, t.id) },
  setDeckCategory: { kind: "owner-only", run: (db, a, t) => decks.setDeckCategory(db, a, t.id, "theorycrafted"), agentBlocked: "all", archived: true },
  createSlot: { kind: "write", run: (db, a, t) => decks.createSlot(db, a, t.id, "New purpose") },
  deleteSlot: { kind: "write", run: (db, a, t) => decks.deleteSlot(db, a, t.id, t.slot) },
  organizeCard: { kind: "write", run: (db, a, t) => decks.organizeCard(db, a, t.id, "id-forest", { tagIds: [] }) },
  shortlistCard: { kind: "write", run: (db, a, t) => decks.shortlistCard(db, a, t.id, "id-solring", "candidate") },
  updateBrief: { kind: "owner-only", run: (db, a, t) => brief.updateBrief(db, a, t.id, { thesis: "Updated" }), agentBlocked: "all" },
  setEngine: { kind: "owner-only", run: (db, a, t) => brief.setEngine(db, a, t.id, "New engine", "", []), agentBlocked: "all" },
  applyChanges: { kind: "write", run: (db, a, t) => membership.applyChanges(db, a, t.id, [{ action: "add", oracle_id: "id-solring" }], { kind: "edit" }), agentBlocked: "paper" },
  setCopies: { kind: "write", run: (db, a, t) => membership.setCopies(db, a, t.id, "id-forest", { quantity: 8 }), agentBlocked: "paper" },
  undo: { kind: "owner-only", run: (db, a, t) => membership.undo(db, a, t.log), agentBlocked: "all" },
  applyImport: { kind: "owner-only", run: (db, a, t) => interop.applyImport(db, a, t.id, "7 Forest"), agentBlocked: "all" },
  forkDeck: { kind: "write", run: (db, a, t) => fork.forkDeck(db, a, t.id, "New fork"), archived: true },
  recordOwnership: { kind: "write", run: (db, a, t) => sourcing.recordOwnership(db, a, t.id, [{ oracle_id: "id-forest", status: "unknown", basis: "Explicit evidence" }]) },
  setPowerTarget: { kind: "owner-only", run: (db, a, t) => power.setPowerTarget(db, a, t.id, null), agentBlocked: "all" },
  createProposal: { kind: "write", run: (db, a, t) => proposals.createProposal(db, a, t.id, { items: [{ action: "cut", oracle_id: "id-forest", reason: "Preference" }] }) },
  acceptItems: { kind: "owner-only", run: (db, a, t) => proposals.acceptItems(db, a, [t.item]), agentBlocked: "all" },
  rejectItems: { kind: "owner-only", run: (db, a, t) => proposals.rejectItems(db, a, [t.item]), agentBlocked: "all" },
  withdrawProposal: { kind: "write", run: (db, a, t) => proposals.withdrawProposal(db, a, t.proposal, "Withdraw") },
  proposeDocumentEdit: { kind: "suggest", run: (db, a, t) => documents.proposeDocumentEdit(db, a, t.id, "constraints", { content: "New constraint" }, "Preference") },
  ruleDocumentEdit: { kind: "owner-only", run: (db, a, t) => documents.ruleDocumentEdit(db, a, t.edit, "reject"), agentBlocked: "all" },
  remember: { kind: "write", run: (db, a, t) => memory.remember(db, a, { scope: "deck", deck_id: t.id, text: "A new deck preference" }) },
  reviseMemory: { kind: "write", run: (db, a, t) => memory.reviseMemory(db, a, t.memory, { action: "retire" }) },
  setFocus: { kind: "owner-only", run: (db, a, t) => focus.setFocus(db, a, t.id, [], { tab_id: randomUUID(), sequence: 0, claim: true }), agentBlocked: "all", archived: true },
  startPlaytest: { kind: "owner-only", run: (db, a, t) => playtest.startPlaytest(db, a, t.id, { mode: "practice", replace: true, session_id: t.session.session.id, expected_version: 0 }), agentBlocked: "all", archived: true },
  changePlaytest: { kind: "owner-only", run: (db, a, t) => playtest.changePlaytest(db, a, t.id, { session_id: t.session.session.id, expected_version: 0, action: { type: "keep" } }), agentBlocked: "all", archived: true },
  savePlaytestUi: { kind: "owner-only", run: (db, a, t) => playtest.savePlaytestUi(db, a, t.id, { session_id: t.session.session.id, expected_version: 0, ui: { selected: [] } }), agentBlocked: "all", archived: true },
  saveObservation: { kind: "owner-only", run: (db, a, t) => playtest.saveObservation(db, a, t.id, { session_id: t.session.session.id, request_id: randomUUID(), text: "Tested preference", oracle_id: null }), agentBlocked: "all" },
  setVisibility: { kind: "owner-only", run: (db, a, t) => sharing.setVisibility(db, a, t.id, "unlisted"), agentBlocked: "all", archived: true },
  setPublishDecisions: { kind: "owner-only", run: (db, a, t) => sharing.setPublishDecisions(db, a, t.id, true), agentBlocked: "all", archived: true },
  hideLogEntry: { kind: "owner-only", run: (db, a, t) => log.hideLogEntry(db, a, t.log, true), agentBlocked: "all", archived: true },
};

function fixture() {
  const db = testDb();
  db.exec("INSERT INTO users(id,handle,display_name) VALUES (2,'second','Second')");
  const users = [OWNER, { ...OWNER, user_id: 2 }];
  const targets: Target[] = [];
  for (const ui of users) {
    documents.setProfile(db, ui, `Private profile ${ui.user_id}`);
    memory.remember(db, agent("test-agent", ui.user_id), { scope: "global", text: `Private global preference ${ui.user_id}` });
    for (const category of ["paper", "theorycrafted"] as const) {
      const ag = agent("test-agent", ui.user_id), id = decks.createDeck(db, ui, category, { category });
      const slot = decks.createSlot(db, ui, id, "Utility"), tag = decks.createTag(db, ui, id, "Have");
      const logId = membership.applyChanges(db, ui, id, [{ action: "add", oracle_id: "id-forest", quantity: 7 }], { kind: "edit" })!;
      decks.organizeCard(db, ui, id, "id-forest", { tagIds: [tag] });
      decks.shortlistCard(db, ui, id, "id-solring");
      brief.setEngine(db, ui, id, "Engine", "", []);
      const engine = brief.getBrief(db, ui, id).engines[0].id;
      const mem = memory.remember(db, ag, { scope: "deck", deck_id: id, text: `Private deck preference ${id}`, cards: ["id-forest"] }).memory.id;
      const proposal = proposals.createProposal(db, ag, id, { items: [{ action: "add", oracle_id: "id-solring", reason: "Preference" }] });
      const item = proposals.pendingItemIds(db, ui, proposal)[0];
      const edit = documents.proposeDocumentEdit(db, ag, id, "thesis", { content: "Proposed thesis" }, "Preference").edit_id!;
      const session = playtest.startPlaytest(db, ui, id, { mode: "practice" });
      const token = tokens.createToken(db, ui, "Matrix client").credential.id;
      targets.push({ id, ui, ag, slot, tag, engine, memory: mem, proposal, item, edit, log: logId, session, category, token });
    }
    focus.setFocus(db, ui, targets.find(t => t.ui.user_id === ui.user_id)!.id, [], { tab_id: "fixture", sequence: 0 });
    memory.setBudgets(db, ui, { global: 1000 + ui.user_id });
    activity.recordActivity(db, agent("test-agent", ui.user_id), "fixture", targets.find(t => t.ui.user_id === ui.user_id)!.id, `Private activity ${ui.user_id}`);
  }
  for (const t of targets) db.prepare("UPDATE decks SET slug=? WHERE id=?").run(slugOf(t), t.id);
  return { db, users, targets };
}

test("mutating and read capabilities enforce tenant 404, lifecycle and human-only gates across all categories", () => {
  const f = fixture();
  try {
    for (const category of ["paper", "theorycrafted", "archived"] as const) {
      const t = f.targets.find(x => x.ui.user_id === 1 && x.category === (category === "archived" ? "theorycrafted" : category))!;
      for (const [name, c] of Object.entries(cases)) {
        for (const via of ["ui", "agent"] as const) {
          f.db.exec("SAVEPOINT sp_case");
          try {
            if (category === "archived") decks.setDeckCategory(f.db, t.ui, t.id, "archived");
            const other = { user_id: 2, via, label: via === "ui" ? "ui" : "test-agent" } as Actor;
            assert.throws(() => c.run(f.db, other, t, f), (err: any) => err.status === 404 || (via === "agent" && name === "setFocus" && err instanceof PermissionError), `${name} (${category}) foreign ${via}`);
            const own = via === "ui" ? t.ui : t.ag;
            const blocked = (via === "agent" && (c.agentBlocked === "all" || (category === "paper" && c.agentBlocked === "paper"))) ||
              (category === "archived" && c.kind !== "read" && !c.archived);
            if (blocked) assert.throws(() => c.run(f.db, own, t, f), PermissionError, `${name} (${category}) ${via} blocked`);
            else assert.doesNotThrow(() => c.run(f.db, own, t, f), `${name} (${category}) own ${via}`);
            assert.deepEqual(f.db.prepare("PRAGMA foreign_key_check").all(), [], `${name} FK`);
          } finally {
            f.db.exec("ROLLBACK TO sp_case; RELEASE sp_case");
          }
        }
      }
    }
  } finally { f.db.close(); }
});

const VISIBILITY_ROWS = [["private", 0], ["unlisted", 0], ["public", 0], ["public", 1]] as const;
const PUBLIC_KEYS = {
  top: ["brief", "cards", "checks", "computed", "deck", "engines", "power", "price", "slots", "tags", "tokens", "tokens_status"],
  deck: ["can_suggest", "category", "color_identity", "commander", "comments", "copies", "cover_oracle_id", "format", "name", "owner", "parent", "slug", "views", "visibility", "withheld"],
  tile: ["bracket", "card_count", "category", "color_identity", "commander_art", "commanders", "copies", "format", "name", "owner_handle", "price", "public_since", "slug", "views"],
  power: ["latest_owner_assessment", "target"],
  price: ["as_of", "currency", "source", "store", "total_cents", "unpriced"],
  decision: ["at", "by", "cards", "kind", "reason", "summary"],
};
const PRIVATE_TEXT = ["Private deck preference", "Private activity", "Private profile", "Private global", "Proposed thesis", "test-agent", "Matrix client", "Preference", "Shortlist note"];

function assertPublicShape(shared: state.PublicDeckState, published: boolean) {
  assert.deepEqual(Object.keys(shared).sort(), [...PUBLIC_KEYS.top, ...(published ? ["decisions"] : [])].sort());
  assert.deepEqual(Object.keys(shared.deck).sort(), PUBLIC_KEYS.deck);
  assert.deepEqual(Object.keys(shared.deck.owner).sort(), ["display_name", "handle"]);
  assert.deepEqual(Object.keys(shared.power).sort(), PUBLIC_KEYS.power);
  assert.deepEqual(Object.keys(shared.price).sort(), PUBLIC_KEYS.price);
  assert.deepEqual(Object.keys(shared.brief).sort(), ["constraints_md", "thesis"]);
  for (const d of shared.decisions ?? []) { assert.deepEqual(Object.keys(d).sort(), PUBLIC_KEYS.decision); assert.ok(["owner", "agent"].includes(d.by)); }
  assert.ok(shared.cards.every(c => c.maybe_note === ""), "shortlist notes stay private");
  assert.deepEqual(shared.tags, []); assert.ok(shared.cards.every(c => c.tag_ids.length === 0));
  assert.ok(!shared.checks.some(f => f.key.startsWith("power_")));
  const cost = shared.computed.cost;
  assert.deepEqual(shared.computed.pending, { adds: 0, cuts: 0, projected_count: shared.computed.card_count, by_slot: {}, projected_cost: cost, cost_delta: { ...cost, cents: 0, unpriced: 0 } });
  const text = JSON.stringify(shared);
  for (const secret of PRIVATE_TEXT) assert.ok(!text.includes(secret), `public state leaks "${secret}"`);
  for (const key of ["user_id", "author", "author_label", "author_display", "author_via", "author_user_id", "id", "revision", "proposal_id", "document_edit_id", "memories", "proposals", "document_edits", "log"]) {
    assert.ok(!new RegExp(`"${key}":`).test(JSON.stringify({ ...shared, cards: [], slots: [], tags: [] })), `public state carries ${key}`);
  }
}

test("public-read allowlist, sharing controls and per-user feed/search/credential isolation hold", () => {
  const f = fixture(), { db } = f;
  try {
    // Public-read allowlist across lifecycle × visibility × published × viewers
    for (const t of f.targets.filter(x => x.ui.user_id === 1)) {
      decks.shortlistCard(db, t.ui, t.id, "id-solring", "Shortlist note");
      if (t.category === "theorycrafted") membership.applyChanges(db, t.ag, t.id, [{ action: "add", oracle_id: "id-counterspell" }], { kind: "edit" });
      power.setPowerTarget(db, t.ui, t.id, { profile: {}, game_changers_max: 2, notes: "Owner target" });
      power.recordPowerAssessment(db, t.ag, t.id, { profile: {}, revision: decks.requireDeck(db, t.ui, t.id).revision, evidence: "list", confidence: "tentative", notes: "Agent guess" });
      const hidden = membership.applyChanges(db, t.ui, t.id, [{ action: "add", oracle_id: "id-llanowar" }], { kind: "edit", summary: "Hidden entry" })!;
      log.hideLogEntry(db, t.ui, hidden, true);

      const actors: Array<[string, Actor | null]> = [["owner-ui", t.ui], ["owner-agent", t.ag], ["other-ui", { user_id: 2, via: "ui", label: "ui" }], ["other-agent", agent("test-agent", 2)], ["anonymous", null]];
      for (const category of [t.category, "archived"]) {
        for (const [visibility, suggestions] of VISIBILITY_ROWS) {
          for (const published of [0, 1]) {
            db.prepare("UPDATE decks SET visibility=?, accept_suggestions=?, category=?, publish_decisions=? WHERE id=?").run(visibility, suggestions, category, published, t.id);
            db.prepare(visibility === "public" ? "INSERT OR IGNORE INTO public_since(deck_id) VALUES (?)" : "DELETE FROM public_since WHERE deck_id = ?").run(t.id);
            const before = personalSnapshot(db);
            for (const [who, viewer] of actors) {
              const owner = viewer?.user_id === 1, readable = owner || visibility !== "private", label = `${who} ${visibility} ${category} pub=${published}`;
              // Browse lists Public decks only, for everyone, owner included.
              const tiles = discover.listPublicDecks(db, viewer, {}).decks;
              assert.equal(tiles.some(d => d.slug === slugOf(t)), visibility === "public", label);
              for (const tile of tiles) { assert.deepEqual(Object.keys(tile).sort(), PUBLIC_KEYS.tile); assert.ok(!PRIVATE_TEXT.some(p => JSON.stringify(tile).includes(p))); }
              if (!readable) {
                for (const run of [() => state.publicDeckState(db, viewer, slugOf(t)), () => interop.exportPublicDeck(db, viewer, slugOf(t)), () => decks.requireViewableDeck(db, viewer, slugOf(t))]) {
                  assert.throws(run, notFound, label);
                }
              } else {
                const shared = state.publicDeckState(db, viewer, slugOf(t));
                assertPublicShape(shared, !!published);
                assert.equal(shared.deck.visibility, visibility); assert.equal(shared.deck.owner.handle, "owner");
                assert.equal(shared.power.target!.notes, "Owner target"); assert.equal(shared.power.latest_owner_assessment, null);
                if (published) {
                  assert.ok(shared.decisions!.length > 0);
                  assert.ok(!shared.decisions!.some(d => d.cards.some(c => c.oracle_id === "id-llanowar") || d.summary === "Hidden entry"));
                  if (t.category === "theorycrafted") assert.ok(shared.decisions!.some(d => d.by === "agent"));
                }
                assert.equal(decks.requireViewableDeck(db, viewer, slugOf(t)).role, owner ? "owner" : "viewer");
                assert.match(interop.exportPublicDeck(db, viewer, slugOf(t)).text, /Forest/);
              }
            }
            assert.deepEqual(personalSnapshot(db), before, "public reads write nothing");
          }
        }
      }
    }
    assert.throws(() => state.publicDeckState(db, null, "NoSuchSlug"), notFound);

    // Sharing controls: slug stability, agent refusal, archived sharing
    const t = f.targets.find(x => x.ui.user_id === 1 && x.category === "paper")!;
    db.prepare("UPDATE decks SET slug=NULL, visibility='private', category='paper' WHERE id=?").run(t.id);
    assert.equal(sharing.setVisibility(db, t.ui, t.id, "private").slug, null);
    const slug = sharing.setVisibility(db, t.ui, t.id, "unlisted").slug!;
    assert.match(slug, /^[0-9A-Za-z]{10}$/);
    assert.equal(sharing.setVisibility(db, t.ui, t.id, "public").slug, slug);
    assert.equal(sharing.setVisibility(db, t.ui, t.id, "private").slug, slug);
    assert.throws(() => state.publicDeckState(db, f.users[1], slug), notFound);
    assert.throws(() => sharing.setVisibility(db, t.ag, t.id, "public"), PermissionError);
    assert.throws(() => sharing.setPublishDecisions(db, t.ag, t.id, true), PermissionError);
    assert.throws(() => log.hideLogEntry(db, t.ag, t.log, true), PermissionError);
    assert.throws(() => sharing.setVisibility(db, t.ui, t.id, "everyone" as any), { status: 400 });
    decks.setDeckCategory(db, t.ui, t.id, "archived");
    assert.equal(sharing.setVisibility(db, t.ui, t.id, "public").visibility, "public");
    assert.equal(state.publicDeckState(db, null, slug).deck.category, "archived");
  } finally { db.close(); }

  // Per-user feeds, searches, settings, credentials and malformed ancestry isolation
  const f2 = fixture();
  try {
    const { db: db2 } = f2;
    for (const ui of f2.users) {
      const own = f2.targets.filter(t => t.ui.user_id === ui.user_id), other = f2.targets.filter(t => t.ui.user_id !== ui.user_id);
      const ag = agent("test-agent", ui.user_id);
      assert.deepEqual(decks.listDecks(db2, ag).map(d => d.id).sort(), own.map(t => t.id).sort());
      assert.equal(documents.getProfile(db2, ag).body_md, `Private profile ${ui.user_id}`);
      assert.throws(() => documents.setProfile(db2, ag, "agent direct"), PermissionError);
      assert.equal(memory.getBudgets(db2, ag).global, 1000 + ui.user_id);
      setSetting(db2, ui, "private", String(ui.user_id)); assert.equal(getSetting(db2, ag, "private"), String(ui.user_id));
      const appearance = { mat: "Navy", intensity: 60, dice: "Jade", sleeve: "Canopy" };
      assert.equal(uiPreferences(db2, ui).table_look, null);
      assert.throws(() => saveTableLook(db2, ag, appearance), PermissionError);
      saveTableLook(db2, ui, appearance);
      assert.deepEqual(uiPreferences(db2, ui).table_look, appearance);
      const deck_id = own[0].id;
      assert.throws(() => saveTableLook(db2, ui, { deck_id: other[0].id, ...appearance }), notFound);
      assert.throws(() => saveTableLook(db2, ui, { deck_id, intensity: 25 }), { status: 400 });
      saveTableLook(db2, ui, { deck_id, dice: "Frost" });
      saveTableLook(db2, ui, { deck_id: own[1].id, ...appearance });
      saveTableLook(db2, ui, { deck_id: own[1].id });
      assert.deepEqual(uiPreferences(db2, ui).deck_looks, { [deck_id]: { dice: "Frost" } });
      const ink = { fill: "Solid", colors: ["#121212"], angle: 0 };
      const arrow = { kind: "Arrow", paint: ink, stroke: 12, x: 200, y: 280, rotation: 0, size: 80,
        mirror: false, locked: false, hidden: false, opacity: 100 };
      const design = { id: randomUUID(), name: "Ink", background: ink, layers: [arrow] };
      assert.throws(() => changeSleeves(db2, ui, { ...design, layers: [{ ...arrow, stroke: 0 }] }), { status: 400 });
      const sleeve = { design_id: design.id };
      assert.throws(() => changeSleeves(db2, ag, design), PermissionError);
      assert.deepEqual(uiPreferences(db2, ui).sleeve_designs, []);
      changeSleeves(db2, ui, design);
      assert.throws(() => saveTableLook(db2, other[0].ui, { ...appearance, sleeve }), { status: 400 });
      saveTableLook(db2, ui, { deck_id, sleeve });
      assert.throws(() => changeSleeves(db2, ui, { ...design, name: "Overwrite" }), { status: 409 });
      assert.throws(() => changeSleeves(db2, ui, { remove: design.id }), { status: 409 });
      changeSleeves(db2, ui, { ...design, id: randomUUID(), name: "Copy" });
      assert.deepEqual(uiPreferences(db2, ui).deck_looks[deck_id], { sleeve });
      assert.equal(focus.getFocus(db2, ag)!.deck_id, own[0].id);
      assert.equal(stats.playerStats(db2, ag).deck_count, 1);
      for (const q of [{}, { query: "private" }, { scope: "global" as const }, { cardId: "id-forest" }]) {
        const rows = memory.listMemories(db2, ag, q); assert.ok(rows.length && rows.every(m => m.user_id === ui.user_id));
      }
      assert.ok(memory.memoriesForCards(db2, ag, ["id-forest"], own[0].id).get("id-forest")!.every(m => m.user_id === ui.user_id));
      assert.ok(memory.remember(db2, ag, { scope: "global", text: "A different private global preference" }).similar.every(m => m.user_id === ui.user_id));
      const proposalsForUser = proposals.listProposals(db2, ag);
      assert.equal(proposalsForUser.length, 2);
      assert.ok(proposalsForUser.every(p => own.some(t => t.id === p.deck_id)));
      documents.proposeDocumentEdit(db2, ag, null, "profile", { content: "Pending profile" }, "Preference");
      const edits = documents.listDocumentEdits(db2, ag);
      assert.equal(edits.length, 3);
      assert.ok(edits.every(e => e.author_user_id === ui.user_id));
      for (const e of edits) assert.equal(e.author_display, `test-agent for ${ui.user_id === 1 ? "owner" : "second"}`);
      assert.equal(log.unreviewedCount(db2, ag), 1);
      assert.ok(log.listLog(db2, ag).every(e => own.some(t => t.id === e.deck_id)));
      assert.ok(activity.listActivity(db2, ag).every(e => e.user_id === ui.user_id && e.actor_user_id === ui.user_id && e.actor_via === "agent"));
      assert.ok(sourcing.ownershipEvidence(db2, ag, "id-forest").every(e => e.source_deck_id != null && own.some(t => t.id === e.source_deck_id)));
      assert.throws(() => decks.setDeckParent(db2, ui, own[0].id, other[0].id), notFound);
      assert.throws(() => decks.createDeck(db2, ag, "Bad parent", { parentId: other[0].id }), notFound);
      assert.throws(() => memory.remember(db2, ag, { scope: "global", text: "Bad source", source_log_id: other[0].log }), notFound);
      assert.throws(() => log.markReviewed(db2, ag, { ids: [own[0].log, other[0].log] }), notFound);
      assert.equal(log.unreviewedCount(db2, ag), 1, "mixed review IDs cannot partially write");
      const cred = tokens.createToken(db2, ui, "test-agent");
      assert.equal(tokens.verifyToken(db2, cred.token)!.user_id, ui.user_id);
      assert.ok(tokens.listTokens(db2, ui).every(t => t.user_id === ui.user_id));
      assert.throws(() => tokens.listTokens(db2, ag), PermissionError);
      assert.throws(() => tokens.createToken(db2, ag, "forbidden"), PermissionError);
      tokens.revokeToken(db2, ui, cred.credential.id); assert.equal(tokens.verifyToken(db2, cred.token), null);
    }
    const [a, , b] = f2.targets;
    db2.prepare("UPDATE decks SET parent_id = ? WHERE id = ?").run(b.id, a.id);
    assert.ok(log.cardHistory(db2, a.ag, a.id, "id-forest").every(r => r.log_id !== b.log));
    assert.equal(decks.getDeck(db2, a.ag, a.id).deck.parent, null);
    assert.equal(decks.listDecks(db2, a.ag).find(d => d.id === a.id)!.parent_id, null);
    assert.equal(isDeckOwner(db2, a.ag, a.id), true); assert.equal(isDeckOwner(db2, b.ag, a.id), false);
    assert.throws(() => requireDeckOwner(db2, b.ag, a.id), notFound); assert.throws(() => requireSelf(a.ag, 2), notFound);
  } finally { f2.db.close(); }
});

test("views count unique non-owner, non-bot readers per UTC day without storing who; copies are other owners' forks; Browse sorts and filters", () => {
  const f = fixture(), { db } = f;
  try {
    const [a, b] = f.targets.filter(x => x.ui.user_id === 1), other = f.users[1];
    for (const t of [a, b]) sharing.setVisibility(db, t.ui, t.id, "public");
    db.prepare("UPDATE public_since SET at = CASE deck_id WHEN ? THEN '2026-12-02 00:00:00' ELSE '2026-12-01 00:00:00' END").run(b.id);
    const firefox = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
    const day = (d: number, h = 10) => new Date(Date.UTC(2026, 11, d, h));
    const deck = decks.requireViewableDeck(db, null, slugOf(a));
    const read = (viewer: Actor | null, address: string, at: Date, userAgent: string | undefined = firefox) => discover.recordView(db, deck, viewer, { address, userAgent }, at);
    read(null, "203.0.113.7", day(1)); read(null, "203.0.113.7", day(1, 23), "Mozilla/5.0 Chrome/150.0"); read(null, "198.51.100.2", day(1));
    read(other, "203.0.113.7", day(1)); read(other, "192.0.2.1", day(1, 23));
    read(a.ui, "203.0.113.9", day(1));
    for (const bot of ["Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)", "Mozilla/5.0 (compatible; Discordbot/2.0; +https://discordapp.com)", "facebookexternalhit/1.1", ""])
      read(null, "203.0.113.10", day(1), bot);
    assert.equal(discover.viewsAndCopies(db, a.id, day(1)).views, 3);
    read(null, "203.0.113.7", day(2));
    assert.equal(discover.viewsAndCopies(db, a.id, day(2)).views, 4);
    assert.doesNotMatch(JSON.stringify(db.prepare("SELECT * FROM deck_views").all()), /203\.0|198\.51|192\.0|Firefox|user:/);
    // The window: a read 30 days on prunes day 1 and counts alone.
    read(null, "203.0.113.7", day(31));
    assert.deepEqual(db.prepare("SELECT DISTINCT day FROM deck_views ORDER BY day").all().map((r: any) => r.day), ["2026-12-02", "2026-12-31"]);

    fork.forkDeck(db, other, { slug: slugOf(b) }, "Copied");
    fork.forkDeck(db, b.ui, { slug: slugOf(b) }, "Own copy");
    assert.equal(discover.viewsAndCopies(db, b.id).copies, 1);
    const now = day(2), slugs = (q: discover.PublicDeckQuery) => discover.listPublicDecks(db, null, q, now).decks.map(d => d.slug);
    for (const [q, expected] of [
      [{}, [a, b]], [{ sort: "copies" }, [b, a]], [{ sort: "new" }, [b, a]], [{ q: "THEORY" }, [b]], [{ q: "forest" }, [a, b]],
      [{ sort: "name" }, [a, b]], [{ name: "theory", include: ["Forest"], exclude: ["Sol Ring"] }, [b]], [{ exclude: ["Forest"] }, []],
      [{ include: ["Forest", "Sol Ring"] }, []], [{ complete: true }, []], [{ creator: "@second" }, []],
      [{ colors: "C" }, [a, b]], [{ colors: "G" }, []], [{ max_cents: 0 }, [a, b]], [{ bracket: 3 }, []], [{ commander: "id-forest" }, []], [{ limit: 1, page: 2 }, [b]],
    ] as Array<[discover.PublicDeckQuery, typeof a[]]>) assert.deepEqual(slugs(q), expected.map(slugOf), JSON.stringify(q));
  } finally { db.close(); }
});

function personalSnapshot(db: Database) {
  const tables = db.prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name").all() as { name: string }[];
  return Object.fromEntries(tables.filter(({ name }) => !name.startsWith("cards") && !["card_names", "card_prices", "meta"].includes(name))
    .map(({ name }) => [name, db.prepare(`SELECT * FROM "${name.replaceAll('"', '""')}"`).all().sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b)))]));
}
