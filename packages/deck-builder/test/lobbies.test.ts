import assert from "node:assert/strict";
import { test } from "node:test";
import { createInvite } from "../src/accounts.ts";
import { withTransaction } from "../src/db.ts";
import { lobbyPort } from "../src/lobbies.ts";
import type { LobbyView, PublicPrecon, DeckChoice, LobbyDeck } from "../src/together.ts";
import { OWNER } from "./actors.ts";
import { enroll, env, fixture } from "./hosted-fixture.ts";

test("an invite seats one guest, and a start holds both people only for the lineup they accepted", async () => {
  let rules: string | null = "server-build";
  const precon = (precon: number): PublicPrecon => ({ kind: "precon", precon, name: "Deck", commanders: [], art: [], cards: [] });
  const tables = {
    serverStatus: () => "online" as const, rules: () => rules, game: () => undefined, precon,
    deck(user: number, _server: string, choice: DeckChoice): LobbyDeck | undefined {
      if ("precon" in choice) return { shown: precon(choice.precon), name: "Deck", check: { state: "playable" } };
      if (user !== choice.deck_id) return;
      return { shown: { kind: "own", commanders: ["Leader"], art: [] }, name: "My secret",
        check: { state: "lands", key: "agreed", replacements: [{ oracle_id: "id", name: "Private", land: "Forest", quantity: 2 }] } };
    },
  };
  const f = await fixture(undefined, () => ({ matches: () => false, async handle() {}, start() {}, async close() {}, tables }));
  const notified: number[] = [], port = lobbyPort(f.db, user => notified.push(user), () => tables);
  try {
    enroll(f.db, "owner", env.DECKBUILDER_CLAIM_CODE, "Private name");
    const [guest, otherId] = ["guest", "other"].map(name => enroll(f.db, name, createInvite(f.db, OWNER).code).user_id);
    const [host, one, two] = await Promise.all(["owner", "guest", "other"].map(f.session));
    const server_id = "b".repeat(32);
    f.db.prepare("INSERT INTO game_servers(id,user_id,name,key_hash,platform,version) VALUES(?,1,'Home','k','linux','1')").run(server_id);
    const ask = (Cookie: string, path: string, body?: object) => f.call("/api/lobbies"+path,
      { headers: { Cookie, "Content-Type": "application/json" }, ...(body && { method: "POST", body: JSON.stringify(body) }) });
    const create = { server_id, players: 2, bots: [{ seat: 1, precon: 42 }], request_id: "one_request_0001" };
    assert.equal((await ask(one, "", create)).status, 404);
    const { lobby: { id, code } } = await (await ask(host, "", create)).json();
    assert.equal((await (await ask(host, "", create)).json()).lobby.id, id);
    const preview = (key: string) => f.call("/api/public/lobby-links/"+key);
    const link = await (await preview(code)).json();
    assert.deepEqual([link.preview.state, link.preview.taken, link.preview.bots], ["open", 1, 1]);
    assert.ok(!JSON.stringify(link).includes("Private name"));
    const joins = await Promise.all([one, two].map(who => ask(who, "/join", { code })));
    assert.deepEqual(joins.map(r => r.status).sort(), [200, 409]);
    const winner = joins[0].ok ? one : two, other = winner === one ? two : one;
    const member = async (who: string, action = "", body?: object): Promise<LobbyView> => {
      const response = await ask(who, "/"+id+action, body);
      assert.equal(response.status, 200);
      return (await response.json()).lobby;
    };
    assert.equal((await member(winner)).code, undefined);
    assert.equal((await ask(other, "/"+id)).status, 404);
    assert.equal((await ask(winner, "/"+id+"/link", {})).status, 404);
    await member(host, "/remove", { seat: 1, revision: (await member(host)).revision });
    const fresh = (await member(host, "/link", {})).code!;
    assert.equal((await preview(code)).status, 404);
    assert.equal((await ask(winner, "/join", { code: fresh })).status, 404);
    assert.ok((await ask(other, "/join", { code: fresh })).ok);
    const deck = await member(other, "/deck", { precon: 98 });
    await member(other, "/ready", { revision: deck.revision, ready: true });
    const agreed = await member(host, "/deck", { precon: 98 });
    assert.equal(agreed.seats[1].ready, false);
    assert.deepEqual((await member(other)).readyReset, { kind: "deck", seat: 0 });
    assert.equal((await ask(other, "/"+id+"/ready", { revision: deck.revision, ready: true })).status, 409);
    const ready = async (revision: number) => {
      for (const who of [host, other]) await member(who, "/ready", { revision, ready: true });
      const frozen = port.freeze(OWNER, id, revision);
      assert.ok("seats" in frozen);
      return frozen.seats;
    };
    await ready(agreed.revision);
    assert.equal((await preview(fresh)).status, 404);
    assert.deepEqual(port.busy([OWNER.user_id]), [OWNER.user_id]);
    f.db.prepare("UPDATE game_lobbies SET used_at=used_at-120001 WHERE id=?").run(id);
    const retry = await member(host);
    assert.ok(retry.code && retry.code !== fresh && retry.seats.every(s => s.bot || !s.ready));
    await ready(retry.revision);
    port.release(id, agreed.revision, { kind: "failed" });
    assert.equal((await member(host)).state, "starting");
    f.db.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES('match',1,'req','hash',?)")
      .run(JSON.stringify({ shared: true, modes: ["person", "person"] }));
    f.db.prepare("INSERT INTO game_people(game_id,seat,user_id,handle) VALUES('match',0,1,'owner'),('match',1,?,'guest')").run(other === one ? guest : otherId);
    notified.length = 0;
    const commit = () => withTransaction(f.db, () => port.commit(id, retry.revision, "match"));
    assert.throws(() => withTransaction(f.db, () => { commit(); throw new Error("rollback"); }));
    await Promise.resolve();
    assert.deepEqual(notified, []);
    commit();
    assert.equal((await member(other)).game_id, "match");
    assert.deepEqual(notified, [OWNER.user_id, other === one ? guest : otherId]);
    f.db.exec("UPDATE game_people SET revoked_at=1 WHERE game_id='match' AND seat=1");
    assert.equal((await member(other)).game_id, undefined);
    const again = async (who: string, action: string) => (await (await ask(who, "/"+id+"/rematch", { action, game_id: "match" })).json()).rematch;
    assert.equal(await again(other, "join"), null);
    port.ended("match");
    assert.deepEqual((await again(other, "recap")).players, []);
    const reopened = await member(host);
    assert.ok(reopened.seats[1].person?.at_recap);
    await again(other, "join");
    assert.deepEqual((await again(host, "table")).players, [{ handle: other === one ? "guest" : "other", art: null }]);
    assert.ok((await member(host)).seats.every(s => !s.ready));
    assert.equal(reopened.game_id, undefined);
    const own = await member(other, "/deck", { deck_id: other === one ? guest : otherId, deck_revision: 1 });
    assert.ok(own.mine?.check.state === "lands");
    const consent = { revision: own.revision, ready: true };
    assert.equal((await ask(other, "/"+id+"/ready", consent)).status, 409);
    await member(other, "/ready", { ...consent, lands: own.mine.check.key });
    const publicSeat = (await member(host, "/ready", consent)).seats[1];
    assert.equal(publicSeat.replacements, 2);
    assert.doesNotMatch(JSON.stringify(publicSeat), /Private|secret|deck_id|agreed/);
    rules = null;
    assert.equal((await member(host)).revision, own.revision);
    assert.ok("problem" in port.freeze(OWNER, id, own.revision));
    rules = "server-build";
    assert.ok((await member(other)).seats.every(s => s.ready));
    rules = "new-build";
    assert.ok("problem" in port.freeze(OWNER, id, own.revision));
    const refreshed = await member(other);
    assert.ok(refreshed.seats.every(s => !s.ready));
    const back = await member(other, "/deck", { precon: 98 });
    await member(other, "/ready", { revision: back.revision, ready: true });
    const mixed = await member(host, "/size", { revision: back.revision, players: 4, bots: [{ seat: 2, precon: 7 }, { seat: 3, precon: 8 }] });
    assert.deepEqual((await member(other)).readyReset, { kind: "size" });
    assert.equal((await ask(other, "/"+id+"/bot", { revision: mixed.revision, seat: 2, precon: 9 })).status, 404);
    const edited = await member(host, "/bot", { revision: mixed.revision, seat: 2, precon: 9 });
    assert.deepEqual((await member(other)).readyReset, { kind: "bot", seat: 2 });
    assert.deepEqual((await ready(edited.revision)).filter(s => s.bot).map(s => s.deck), [{ precon: 9 }, { precon: 8 }]);
    f.db.prepare("UPDATE users SET standing='suspended' WHERE id=?").run(other === one ? guest : otherId);
    assert.throws(() => port.commit(id, edited.revision, "match"), { status: 409 });
    assert.equal((await ask(other, "/"+id+"/leave", { revision: edited.revision })).status, 200);
    port.release(id, edited.revision, { kind: "changed" });
    const restored = (await member(host)).seats[1];
    assert.ok(restored.bot && restored.deck?.kind === "precon" && restored.deck.precon === 42);
  } finally { await f.close(); }
});
