import { test } from "node:test";
import assert from "node:assert/strict";
import type { Actor } from "../src/actor.ts";
import { createDeck, requireViewableDeck } from "../src/deck/service.ts";
import { setVisibility } from "../src/sharing.ts";
import { listPublicDecks } from "../src/discover.ts";
import { handleProblem } from "../src/handles.ts";
import { blockUser, isBlocked, listBlocked, moderate, moderationQueue, report, spendAction, unblockUser } from "../src/safety.ts";
import { createInvite } from "../src/accounts.ts";
import { OWNER, agent } from "./actors.ts";
import { testDb } from "./helpers.ts";
import { enroll, fixture } from "./hosted-fixture.ts";

const person = (db: ReturnType<typeof testDb>, handle: string, age = "-2 days"): Actor => ({
  user_id: Number(db.prepare("INSERT INTO users(handle, display_name, created_at) VALUES (?, ?, datetime('now', ?))").run(handle, handle, age).lastInsertRowid),
  via: "ui", label: "ui",
});

test("a block is one-way, silent and UI-only", () => {
  const db = testDb();
  try {
    const ann = person(db, "ann"), bo = person(db, "bob");
    blockUser(db, ann, "bob");
    assert.equal(isBlocked(db, ann.user_id, bo.user_id), true);
    assert.equal(isBlocked(db, bo.user_id, ann.user_id), false);
    assert.deepEqual(listBlocked(db, ann).map(b => b.handle), ["bob"]);
    assert.deepEqual(listBlocked(db, bo), []);
    assert.throws(() => blockUser(db, agent("bot", bo.user_id), "ann"), { status: 403 });
    unblockUser(db, ann, "bob");
    assert.equal(isBlocked(db, ann.user_id, bo.user_id), false);
  } finally { db.close(); }
});

test("three different reporters hide a deck from everyone but its owner and admins until dismissed", () => {
  const db = testDb();
  try {
    const owner = person(db, "maker"), viewers = ["rep1", "rep2", "rep3"].map(h => person(db, h));
    const deck = createDeck(db, owner, "Reported deck");
    const slug = setVisibility(db, owner, deck, "public").slug!;
    const listed = () => listPublicDecks(db, null, {}).decks.map(d => d.name);
    report(db, viewers[0], { kind: "deck", slug, reason: "hate" });
    report(db, viewers[0], { kind: "deck", slug, reason: "spam" }); // one report per person
    report(db, viewers[1], { kind: "deck", slug, reason: "hate" });
    assert.deepEqual(listed(), ["Reported deck"]);
    report(db, viewers[2], { kind: "deck", slug, reason: "other" });
    assert.deepEqual(listed(), []);
    assert.throws(() => requireViewableDeck(db, null, slug), { status: 404 });
    assert.throws(() => requireViewableDeck(db, viewers[0], slug), { status: 404 });
    assert.equal(requireViewableDeck(db, owner, slug).role, "owner");
    assert.equal(requireViewableDeck(db, OWNER, slug).role, "viewer");
    const [target] = moderationQueue(db, OWNER).targets;
    assert.equal(target.reports.length, 3);
    moderate(db, OWNER, target.id, "dismiss", "Fine");
    assert.deepEqual(listed(), ["Reported deck"]);
  } finally { db.close(); }
});

test("an account under a day old reaches its hourly report cap sooner", () => {
  const db = testDb();
  try {
    const young = person(db, "newcomer", "-1 hours"), old = person(db, "regular");
    for (let i = 0; i < 3; i++) { spendAction(db, young, "report"); spendAction(db, old, "report"); }
    assert.throws(() => spendAction(db, young, "report"), { status: 429, message: /less than a day old/ });
    spendAction(db, old, "report");
    assert.doesNotThrow(() => spendAction(db, young, "report", Date.now() + 3_600_001));
  } finally { db.close(); }
});

test("handles: slurs through leetspeak and separators are refused, innocent words pass", () => {
  for (const [handle, problem] of [
    ["sp1c_lord", /isn't allowed/], ["n1gg_er", /isn't allowed/], ["xx-f4g-xx", /isn't allowed/],
    ["the_admin", /reserved/], ["support", /reserved/],
    ["raccoon_tycoon", null], ["sniggering", null], ["spicy_pakistan", null], ["fagioli", null], ["scunthorpe", null],
  ] as const) assert.equal(problem ? problem.test(handleProblem(handle) ?? "") : handleProblem(handle), problem ? true : null, handle);
});

test("a suspended account reads and leaves, but writes nothing else", async () => {
  const f = await fixture();
  try {
    const id = enroll(f.db, "suspendee", createInvite(f.db, OWNER).code).user_id;
    const cookie = await f.session("suspendee"), headers = { Cookie: cookie, "Content-Type": "application/json" };
    report(f.db, { user_id: person(f.db, "witness").user_id, via: "ui", label: "ui" }, { kind: "profile", handle: "suspendee", reason: "harassment" });
    moderate(f.db, OWNER, moderationQueue(f.db, OWNER).targets[0].id, "suspend", "Harassment");
    const write = await f.call("/api/decks", { method: "POST", headers, body: '{"name":"Nope"}' });
    assert.equal(write.status, 403);
    assert.match((await write.json() as { error: string }).error, /read-only/);
    assert.equal((await f.call("/api/decks", { headers })).status, 200);
    assert.equal((await f.call("/api/account/export", { headers })).status, 200);
    assert.equal(f.db.prepare("SELECT COUNT(*) n FROM decks WHERE user_id = ?").get(id)!.n, 0);
  } finally { await f.close(); }
});

test("a ban ends the session and refuses every linked sign-in and the email", async () => {
  const f = await fixture();
  try {
    enroll(f.db, "banned-auth", createInvite(f.db, OWNER).code, "Spammer");
    const cookie = await f.session("banned-auth"), ctx = await f.auth.ready;
    f.db.prepare('INSERT INTO account(id,"accountId","providerId","userId","createdAt","updatedAt") VALUES(?,?,?,?,?,?)').run("acc-1", "discord-42", "discord", "banned-auth", Date.now(), Date.now());
    report(f.db, person(f.db, "witness"), { kind: "profile", handle: "spammer", reason: "spam" });
    moderate(f.db, OWNER, moderationQueue(f.db, OWNER).targets[0].id, "ban", "Spam");
    assert.equal((await f.call("/api/decks", { headers: { Cookie: cookie } })).status, 401);
    // A later suspend from another report never lifts the ban.
    report(f.db, person(f.db, "witness2"), { kind: "profile", handle: "spammer", reason: "spam" });
    moderate(f.db, OWNER, moderationQueue(f.db, OWNER).targets[0].id, "suspend", "Again");
    assert.equal(f.db.prepare("SELECT standing FROM users WHERE handle = 'spammer'").get()!.standing, "banned");
    const refused = { message: "This account can't sign in here" };
    await assert.rejects(ctx.internalAdapter.createSession("banned-auth"), refused);
    // A new user with the same email (after the old row is gone), or the same Discord account linked to someone new.
    f.db.prepare('UPDATE "user" SET email = ? WHERE id = ?').run("renamed@test.invalid", "banned-auth");
    await assert.rejects(ctx.internalAdapter.createUser({ name: "Again", email: "Banned-Auth@test.invalid", emailVerified: true }, { method: "oauth" }), refused);
    await assert.rejects(ctx.internalAdapter.linkAccount({ providerId: "discord", accountId: "discord-42", userId: "someone-else" }), refused);
  } finally { await f.close(); }
});
