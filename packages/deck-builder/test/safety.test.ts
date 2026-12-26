import { test } from "node:test";
import assert from "node:assert/strict";
import type { Actor } from "../src/actor.ts";
import { createDeck, requireViewableDeck } from "../src/deck/service.ts";
import { publicDeckState } from "../src/state.ts";
import { setVisibility } from "../src/sharing.ts";
import { listPublicDecks } from "../src/discover.ts";
import { handleProblem } from "../src/handles.ts";
import { blockUser, isBlocked, listBlocked, moderate, moderationQueue, report, spendAction, unblockUser } from "../src/safety.ts";
import { accountInfo, createInvite, deleteAccount, exportAccount } from "../src/accounts.ts";
import { commentInbox, deckComments, deleteComment, postComment, setCommentsOff } from "../src/comments.ts";
import { createArtPrintings, displayNameProblem, publicProfile, updateProfile } from "../src/profiles.ts";
import { createPlaygroup } from "../src/playgroups.ts";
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

test("comments: blocks, comments off, reports, the owner's delete and a deleted account decide who reads and writes them", () => {
  const db = testDb();
  try {
    const owner = person(db, "maker"), [ann, bo, cy, dee] = ["ann", "bob", "cyd", "dee"].map(h => person(db, h));
    const slug = setVisibility(db, owner, createDeck(db, owner, "Talked about"), "public").slug!;
    const bodies = (viewer: Actor | null) => deckComments(db, viewer, slug).comments.map(c => c.author ? `${c.author.handle}: ${c.body}` : "deleted");
    const first = postComment(db, ann, slug, "Love the mana base");
    assert.deepEqual(first.notify, [owner.user_id]);
    // A block either way tells no one; the blocker stops seeing the blocked person's comments.
    blockUser(db, owner, "bob");
    assert.throws(() => postComment(db, bo, slug, "Hi"), { status: 403 });
    blockUser(db, cy, "ann");
    assert.deepEqual(bodies(cy), []);
    assert.deepEqual(postComment(db, cy, slug, "Thanks @ann and @maker").notify, [owner.user_id]);
    assert.deepEqual(commentInbox(db, owner).map(c => [c.author, c.mention]), [["cyd", true], ["ann", false]]);
    assert.deepEqual(bodies(null), ["ann: Love the mana base", "cyd: Thanks @ann and @maker"]);
    assert.throws(() => postComment(db, dee, slug, "x".repeat(1001)), { status: 400 });
    // Three reporters hide a comment from everyone but its author.
    const spam = postComment(db, dee, slug, "Buy cards here").id;
    for (const r of [ann, bo, cy]) report(db, r, { kind: "comment", id: spam, reason: "spam" });
    assert.equal(bodies(null).length, 2);
    assert.equal(deckComments(db, dee, slug).comments.at(-1)?.hidden, true);
    // Its owner deletes any comment on the deck; nobody else deletes another's.
    assert.throws(() => deleteComment(db, ann, spam), { status: 404 });
    deleteComment(db, owner, spam);
    // Off: nothing new, and readers see none of it until the owner turns them back on.
    setCommentsOff(db, owner, slug, true);
    assert.throws(() => postComment(db, dee, slug, "Hello"), { status: 409 });
    assert.deepEqual([bodies(null).length, bodies(owner).length], [0, 2]);
    setCommentsOff(db, owner, slug, false);
    // A deleted account's comment that someone replied to stays as a wordless placeholder.
    deleteAccount(db, ann, accountInfo(db, ann).handle);
    assert.deepEqual(bodies(null), ["deleted", "cyd: Thanks @ann and @maker"]);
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

test("handles and display names: slurs through leetspeak and separators are refused, innocent words pass", () => {
  for (const [check, handle, problem] of [
    [handleProblem, "sp1c_lord", /isn't allowed/], [handleProblem, "n1gg_er", /isn't allowed/], [handleProblem, "xx-f4g-xx", /isn't allowed/],
    [handleProblem, "the_admin", /reserved/], [handleProblem, "support", /reserved/],
    [handleProblem, "raccoon_tycoon", null], [handleProblem, "sniggering", null], [handleProblem, "spicy_pakistan", null], [handleProblem, "fagioli", null], [handleProblem, "scunthorpe", null],
    [displayNameProblem, "Sp1c Lord", /isn't allowed/], [displayNameProblem, "Multiverse Support", /reserved/], [displayNameProblem, "Jordan Lee", null],
  ] as const) assert.equal(problem ? problem.test(check(handle) ?? "") : check(handle), problem ? true : null, handle);
});

test("a profile shows public decks and comments on Public decks only, never playgroups or presence; hidden and banned people answer 404", () => {
  const db = testDb();
  try {
    const [jo, ann, bo, cy, dee] = ["joe", "ann", "bob", "cyd", "dee"].map(h => person(db, h));
    createPlaygroup(db, jo, { name: "Friday table" });
    const deck = (who: Actor, name: string, visibility: "public" | "unlisted" | "playgroups") => setVisibility(db, who, createDeck(db, who, name), visibility).slug!;
    deck(jo, "Open deck", "public"); deck(jo, "Link only", "unlisted"); deck(jo, "Group only", "playgroups");
    const open = deck(ann, "Ann's", "public"), quiet = deck(ann, "Ann's quiet", "public"), unlisted = deck(ann, "Ann's link", "unlisted");
    postComment(db, jo, open, "Shown"); postComment(db, jo, unlisted, "On a link-only deck"); postComment(db, jo, quiet, "Comments go off");
    setCommentsOff(db, ann, quiet, true);
    const spam = postComment(db, jo, open, "Hidden by reports").id;
    for (const r of [ann, bo, cy]) report(db, r, { kind: "comment", id: spam, reason: "spam" });
    const profile = publicProfile(db, null, "joe");
    assert.deepEqual(Object.keys(profile).sort(), ["avatar", "banner", "comments", "decks", "display_name", "handle", "joined"]);
    assert.deepEqual(profile.decks.map(d => d.name), ["Open deck"]);
    assert.deepEqual(profile.comments!.map(c => [c.body, c.deck.slug]), [["Shown", open]]);
    // Blocking hides their comments from the blocker, never their public decks (§19.2); agents read no comments.
    blockUser(db, dee, "joe");
    assert.deepEqual([publicProfile(db, dee, "joe").decks.length, publicProfile(db, dee, "joe").comments], [1, []]);
    assert.equal(publicProfile(db, agent("bot", ann.user_id), "joe").comments, null);
    for (const r of [ann, bo, cy]) report(db, r, { kind: "profile", handle: "joe", reason: "spam" });
    assert.throws(() => publicProfile(db, null, "joe"), { status: 404 });
    assert.throws(() => publicProfile(db, ann, "joe"), { status: 404 });
    assert.equal(publicProfile(db, OWNER, "joe").handle, "joe");
    db.prepare("UPDATE users SET standing = 'banned' WHERE handle = 'ann'").run();
    assert.throws(() => publicProfile(db, jo, "ann"), { status: 404 });
  } finally { db.close(); }
});

test("profile art uses a printing Scryfall offered for that card, stored with its artist; a chosen name replaces the handle publicly", async () => {
  const db = testDb();
  try {
    const me = person(db, "painter");
    const id = createDeck(db, me, "Sketches");
    const slug = setVisibility(db, me, id, "unlisted").slug!;
    db.prepare("UPDATE users SET display_name = 'Jane Q. Doe' WHERE handle = 'painter'").run();
    assert.equal(publicDeckState(db, null, slug).deck.owner.display_name, "painter");
    setVisibility(db, me, id, "public");
    assert.equal(publicProfile(db, null, "painter").display_name, "painter");
    // Scryfall oracle ids are UUIDs; the fixture's are not.
    db.exec("PRAGMA foreign_keys = OFF");
    const oracle = "44444444-4444-4444-8444-444444444444", { name } = db.prepare("UPDATE cards SET oracle_id = ? WHERE oracle_id = 'id-forest' RETURNING name").get(oracle) as { name: string };
    const printing = (id: string, oracleId: string, artist: string | null) => ({ id, oracle_id: oracleId, set: "abc", set_name: "Set", collector_number: "1", released_at: "2026-01-01", artist, image_uris: { art_crop: `https://cards.scryfall.io/art_crop/front/${id[0]}/${id[1]}/${id}.jpg?1` } });
    const offered = "11111111-1111-4111-8111-111111111111", uncredited = "22222222-2222-4222-8222-222222222222";
    const lookups = createArtPrintings(async () => Response.json({ data: [printing(offered, oracle, "Ann Artist"), printing(uncredited, oracle, null), printing("33333333-3333-4333-8333-333333333333", "00000000-0000-4000-8000-000000000000", "Other")] }));
    const cached = (id: string) => lookups.cached(me.user_id, id);
    assert.throws(() => updateProfile(db, me, { banner: { oracle_id: oracle, printing_id: offered } }, cached), { status: 409 });
    assert.deepEqual((await lookups.lookup(me.user_id, oracle)).map(p => p.id), [offered]);
    assert.throws(() => updateProfile(db, me, { banner: { oracle_id: oracle, printing_id: uncredited } }, cached), { status: 409 });
    const saved = updateProfile(db, me, { display_name: "  The   Painter ", banner: { oracle_id: oracle, printing_id: offered } }, cached);
    assert.deepEqual([saved.display_name, saved.banner], ["The Painter", { oracle_id: oracle, name, image_art_crop: `https://cards.scryfall.io/art_crop/front/1/1/${offered}.jpg?1`, artist: "Ann Artist" }]);
    assert.deepEqual([publicProfile(db, null, "painter").display_name, publicProfile(db, null, "painter").banner], ["The Painter", saved.banner]);
    assert.throws(() => updateProfile(db, me, { banner: null, avatar: { oracle_id: oracle, printing_id: uncredited } }, cached), { status: 409 });
    const picked = updateProfile(db, me, { avatar: { oracle_id: oracle, printing_id: offered } }, cached);
    assert.deepEqual([picked.banner, publicProfile(db, null, "painter").avatar], [saved.banner, saved.banner]);
    updateProfile(db, me, { avatar: null }, cached);
    assert.equal(publicProfile(db, null, "painter").avatar, null);
    assert.throws(() => updateProfile(db, agent("bot", me.user_id), { banner: null }, cached), { status: 403 });
  } finally { db.close(); }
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

test("playing together: a block, a ban and a deleted account take people out of lobbies and unfinished games", () => {
  const db = testDb();
  try {
    const [host, ann, bo, cy] = ["host", "ann", "bob", "cyd"].map(h => person(db, h)) as [Actor, Actor, Actor, Actor];
    const all = [host, ann, bo, cy];
    db.prepare("INSERT INTO game_servers(id,user_id,name,key_hash,platform,version) VALUES('home',?,'Home','k','linux','1')").run(host.user_id);
    db.prepare("INSERT INTO game_lobbies(id,user_id,server_id,players,code,code_expires_at,request_id,used_at) VALUES('lobby',?,'home',4,'secret-code',9,'r',1)").run(host.user_id);
    for (const [id, state] of [["now", "active"], ["over", "completed"]] as const) {
      db.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES(?,?,?,'h',?)").run(id, host.user_id, id, JSON.stringify({ id, state, shared: true, modes: all.map(() => "person"), private: "every deck" }));
      all.forEach((who, seat) => db.prepare("INSERT INTO game_people(game_id,seat,user_id,handle) VALUES(?,?,?,?)").run(id, seat, who.user_id, `p${seat}`));
    }
    const sit = () => all.forEach((who, seat) => db.prepare("INSERT OR IGNORE INTO lobby_seats(lobby_id,seat,user_id,precon) VALUES('lobby',?,?,1)").run(seat, who.user_id));
    const sitting = () => db.prepare("SELECT seat FROM lobby_seats ORDER BY seat").all().map(r => r.seat);
    const playing = (id: string) => db.prepare("SELECT seat FROM game_grants WHERE game_id=? ORDER BY seat").all(id).map(r => r.seat);
    sit();
    // Of two guests the blocker goes; of a guest and the host, the guest.
    blockUser(db, ann, "bob");
    assert.deepEqual([sitting(), playing("now"), playing("over")], [[0, 2, 3], [0, 2, 3], [0, 1, 2, 3]]);
    blockUser(db, host, "cyd");
    assert.deepEqual([sitting(), playing("now"), playing("over")], [[0, 2], [0, 2], [0, 1, 2, 3]]);
    // An export holds one's own seats, never the link or the game's record.
    const exported = JSON.stringify(exportAccount(db, host));
    assert.deepEqual([exported.includes("secret-code"), exported.includes("every deck")], [false, false]);
    assert.deepEqual(exportAccount(db, bo).tables.game_people.map(r => r.seat), [2, 2]);
    // The others still see that someone sat there.
    deleteAccount(db, bo, accountInfo(db, bo).handle);
    assert.deepEqual([sitting(), playing("now"), playing("over")], [[0], [0], [0, 1, 3]]);
    assert.deepEqual(db.prepare("SELECT handle, revoked_at IS NULL AS stayed FROM game_people WHERE seat=2 ORDER BY game_id").all().map(r => [r.handle, r.stayed]), [["deleted_account", 0], ["deleted_account", 1]]);
    assert.throws(() => db.exec("UPDATE game_launches SET record_json=json_remove(record_json,'$.shared') WHERE id='now'"));
    db.prepare("UPDATE users SET standing='banned' WHERE id=?").run(host.user_id);
    assert.deepEqual([sitting(), playing("now"), db.prepare("SELECT count(*) n FROM game_lobbies").get()!.n], [[], [], 0]);
    // A game that goes with its host's account ends in everybody else's record.
    db.prepare("INSERT INTO game_records(user_id,game_id,seat,facts) VALUES(?,'now',1,'{}')").run(ann.user_id);
    db.prepare("DELETE FROM users WHERE id=?").run(host.user_id);
    const { result, done_at } = db.prepare("SELECT result, done_at FROM game_records").get() as { result: string; done_at: number };
    assert.deepEqual([db.prepare("SELECT count(*) n FROM game_launches").get()!.n, JSON.parse(result).state, done_at > 0], [0, "interrupted", true]);
  } finally { db.close(); }
});
