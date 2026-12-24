import { test } from "node:test";
import assert from "node:assert/strict";
import type { Actor } from "../src/actor.ts";
import { createDeck, requireViewableDeck } from "../src/deck/service.ts";
import { setVisibility } from "../src/sharing.ts";
import { blockUser } from "../src/safety.ts";
import { createLink, createPlaygroup, createPost, joinByLink, playgroupPage, previewLink, removeMember } from "../src/playgroups.ts";
import { hideLogEntry } from "../src/deck/log.ts";
import { applyChanges, undo } from "../src/deck/membership.ts";
import { suggestChanges } from "../src/deck/proposals.ts";
import { postComment } from "../src/comments.ts";
import { testDb } from "./helpers.ts";

const person = (db: ReturnType<typeof testDb>, handle: string): Actor => ({
  user_id: Number(db.prepare("INSERT INTO users(handle, display_name, created_at) VALUES (?, ?, datetime('now', '-2 days'))").run(handle, handle).lastInsertRowid),
  via: "ui", label: "ui",
});

test("an invite link admits until it expires or is used up, and never seats a blocked pair", () => {
  const db = testDb();
  try {
    const [host, ann, bo, cy, dee] = ["host", "ann", "bob", "cyd", "dee"].map(h => person(db, h));
    const { id } = createPlaygroup(db, host, { name: "Thursday pod" });
    const state = (viewer: Actor | null, code: string) => previewLink(db, viewer, code).invite.state;
    const { code } = createLink(db, host, id, { days: 7, uses: 2 }).link;
    assert.equal(state(null, code), "ok");
    assert.equal(joinByLink(db, ann, code).playgroup_id, id);
    assert.equal(state(ann, code), "member");
    // A member who blocked the joiner makes the link look expired; a joiner who blocked a member is told.
    blockUser(db, ann, "bob");
    assert.equal(state(bo, code), "expired");
    assert.throws(() => joinByLink(db, bo, code), { status: 409 });
    blockUser(db, cy, "ann");
    assert.equal(state(cy, code), "blocked");
    assert.throws(() => joinByLink(db, cy, code), { status: 409 });
    joinByLink(db, dee, code);
    assert.equal(state(null, code), "used");
    const fresh = createLink(db, host, id, {}).link.code;
    assert.equal(state(null, code), "expired", "a member's new link replaces their old one");
    removeMember(db, host, id, "dee");
    assert.equal(state(dee, fresh), "expired", "someone removed can't walk back in on a link");
    db.prepare("UPDATE playgroup_links SET expires_at = datetime('now', '-1 minute') WHERE code = ?").run(fresh);
    assert.equal(state(null, fresh), "expired");
  } finally { db.close(); }
});

test("a Playgroups deck, suggestions and presence reach only fellow members the owner has not blocked", () => {
  const db = testDb();
  try {
    const [owner, friend, rival, stranger] = ["owner1", "friend", "rival", "stranger"].map(h => person(db, h));
    const { id } = createPlaygroup(db, owner, { name: "Pod" });
    for (const p of [friend, rival]) joinByLink(db, p, createLink(db, owner, id, {}).link.code);
    const deck = createDeck(db, owner, "Group deck");
    const slug = setVisibility(db, owner, deck, "playgroups").slug!;
    blockUser(db, owner, "rival");
    const reads = (viewer: Actor | null) => { try { requireViewableDeck(db, viewer, slug); return true; } catch { return false; } };
    const suggests = (actor: Actor) => { try { return suggestChanges(db, actor, slug, { changes: [{ add: "id-forest" }], note: "Try this" }).owner === owner.user_id; } catch { return false; } };
    assert.deepEqual([owner, friend, rival, stranger, null].map(reads), [true, true, false, false, false]);
    assert.deepEqual([owner, friend, rival, stranger].map(suggests), [false, true, false, false]);
    // A change already waiting for the owner answers like any send, so pending proposals cannot be probed.
    assert.equal(suggestChanges(db, friend, slug, { changes: [{ add: "id-forest" }] }).id, null);
    assert.throws(() => suggestChanges(db, friend, slug, { changes: [{ add: "id-forest" }, { add: "id-forest" }] }), { status: 400 });
    const edit = applyChanges(db, owner, deck, [{ action: "add", oracle_id: "id-solring" }], { kind: "edit" })!;
    undo(db, owner, edit);
    db.prepare("UPDATE log SET ts=datetime('now','+1 minute') WHERE deck_id=?").run(deck);
    const changes = () => playgroupPage(db, friend, id, () => false).playgroup.activity.filter(e => e.kind === "changed");
    assert.ok(changes().length);
    hideLogEntry(db, owner, edit, true);
    assert.deepEqual(changes(), []);
    const message = createPost(db, friend, id, "See you Friday");
    createPost(db, rival, id, "Blocked");
    postComment(db, friend, slug, "Nice deck");
    const group = playgroupPage(db, owner, id, () => true).playgroup;
    assert.deepEqual(group.messages.map(m => m.id), [message.id]);
    assert.deepEqual(group.activity.filter(f => f.kind === "comment").map(f => f.kind === "comment" && f.excerpt), ["Nice deck"]);
    const online = playgroupPage(db, friend, id, () => true).playgroup.members.map(m => [m.handle, m.online]);
    assert.deepEqual(online, [["owner1", true], ["friend", false], ["rival", true]]);
    assert.deepEqual(playgroupPage(db, owner, id, () => true).playgroup.members.find(m => m.handle === "rival")?.online, false);
    assert.throws(() => playgroupPage(db, stranger, id, () => true), { status: 404 });
    // A block between commenter and owner takes the comment out of everyone's feed.
    const pal = person(db, "pal");
    joinByLink(db, pal, createLink(db, owner, id, {}).link.code);
    const palSees = () => playgroupPage(db, pal, id, () => true).playgroup.activity.filter(f => f.kind === "comment").length;
    assert.equal(palSees(), 1);
    blockUser(db, friend, "owner1");
    assert.equal(palSees(), 0);
  } finally { db.close(); }
});
