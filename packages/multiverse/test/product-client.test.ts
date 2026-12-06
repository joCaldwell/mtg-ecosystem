import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { Inbox } from "../web/src/api/client.ts";
import { createGameRequestBudget } from "../web/src/api/request-budget.ts";
import { href, isPublicRoute, parseRoute, safeNext } from "../web/src/app/routes.ts";
import { routeIdentity } from "../web/src/app/routeAccessibility.ts";
import { addDie, decodePool, DIE_SIDES, POOL_LIMIT, poolDice, poolNotation, poolSize, removeDie, rollPool, subtotals, type DicePool } from "../web/src/domain/dice.ts";
import { deckWaitingState, waitingByDeck, waitingCount } from "../web/src/domain/inbox.ts";
import { parseRange, rollInRange } from "../web/src/domain/random.ts";
import { acceptsDeckState } from "../web/src/features/deck/stateOrdering.ts";
import type { CardInfo } from "../web/src/mtg/CardInfo.ts";
import { createCardCache } from "../web/src/mtg/cardCache.ts";
import { isApplicationPath } from "../src/page-paths.ts";

// ---- Card cache ----

const fixture = JSON.parse(readFileSync(new URL("../../game/fixtures/foundations-opening/presentation.json", import.meta.url), "utf8"));
const source = fixture.cards[0];
const card: CardInfo = { ...source.faces[0], oracle_id: source.oracle_id, power: null, toughness: null, loyalty: null };

test("card cache dedupes concurrent lookups, retries failures and fences late/invalidated errors", async () => {
  let calls = 0;
  const cache = createCardCache(async () => { if (++calls === 1) throw new Error("offline"); return card; });
  const first = cache.lookup(card.name);
  assert.equal(cache.lookup(` ${card.name.toUpperCase()} `), first);
  assert.equal(await first, null);
  assert.equal(await cache.lookup(card.name), card);
  assert.equal(calls, 2);

  // Late failure cannot evict primed facts
  let reject!: (reason: Error) => void;
  const primed = createCardCache(() => new Promise((_, fail) => { reject = fail; }));
  const pending = primed.lookup(card.name);
  await Promise.resolve();
  primed.prime([card]);
  reject(new Error("late failure"));
  assert.equal(await pending, null);
  assert.equal(await primed.lookup(card.name), card);

  // Invalidated failure cannot delete replacement request
  let invCalls = 0;
  const cleared = createCardCache(() => ++invCalls === 1 ? new Promise((_, fail) => { reject = fail; }) : Promise.resolve(card));
  const old = cleared.lookup(card.name);
  await Promise.resolve();
  cleared.clear();
  const replacement = cleared.lookup(card.name);
  reject(new Error("invalidated"));
  await old;
  assert.equal(cleared.lookup(card.name), replacement);
  assert.equal(await replacement, card);
});

// ---- Product routes & public URL compatibility ----

test("product routes preserve canonical paths, public URLs, safeNext and exact private game paths", () => {
  assert.deepEqual(parseRoute("/"), { page: "home" });
  assert.deepEqual(parseRoute("/decks"), { page: "decks" });
  assert.equal(href({ page: "home" }), "/");
  assert.equal(href({ page: "decks" }), "/decks");

  for (const deckId of [undefined, 1, 135]) {
    const route = { page: "play" as const, ...(deckId === undefined ? {} : { deckId }) };
    const url = new URL(href(route), "http://example.invalid");
    assert.deepEqual(parseRoute(url.pathname, url.search), route);
    assert.equal(isPublicRoute(route), false);
    // Old /play/preview bookmarks land on Play with their deck.
    assert.deepEqual(parseRoute("/play/preview", url.search), route);
  }
  for (const path of ["/play", "/play/preview"]) {
    for (const id of ["", "0", "-1", "1.5", "1e2", "NaN", "9007199254740992", "4oops"]) {
      assert.deepEqual(parseRoute(path, `?deck=${id}`), { page: "missing" });
    }
  }
  assert.deepEqual(parseRoute("/play/not-a-game"), { page: "missing" });

  // Existing deck, playtest and public URLs keep their identities
  assert.deepEqual(parseRoute("/deck/23"), { page: "deck", deckId: 23, review: false });
  assert.deepEqual(parseRoute("/deck/23/playtest"), { page: "playtest", deckId: 23 });
  assert.deepEqual(parseRoute("/d/saved-slug"), { page: "shared", slug: "saved-slug" });
  assert.deepEqual(parseRoute("/u/owner"), { page: "user", handle: "owner" });
  assert.equal(href({ page: "shared", slug: "saved-slug" }), "/d/saved-slug");
  assert.equal(href({ page: "user", handle: "owner" }), "/u/owner");
  assert.equal(isPublicRoute({ page: "shared", slug: "saved-slug" }), true);

  assert.equal(safeNext("/play?deck=23"), "/play?deck=23");
  assert.equal(safeNext("//outside.invalid/play"), "/");
  assert.equal(safeNext("https://outside.invalid/play"), "/");

  const gameId = "a".repeat(32), route = { page: "live-game" as const, gameId };
  assert.equal(href(route), `/play/games/${gameId}`);
  assert.deepEqual(parseRoute(href(route)), route);
  assert.equal(isPublicRoute(route), false);
  assert.equal(isApplicationPath(href(route)), true);
  assert.notEqual(routeIdentity(route), routeIdentity({ ...route, gameId: "b".repeat(32) }));
  for (const invalid of ["", "a".repeat(31), "a".repeat(33), "A".repeat(32), "../outside", `${gameId}/native`, `%61${"a".repeat(31)}`]) {
    assert.deepEqual(parseRoute(`/play/games/${invalid}`), { page: "missing" });
    assert.equal(isApplicationPath(`/play/games/${invalid}`), false);
  }
});

// ---- Deck state ordering & inbox waiting ----

test("deck state ordering prevents version rollback while allowing equal-version metadata refreshes", () => {
  const st = (id: number, revision: number, edit_version: number) => ({ deck: { id, revision, edit_version } });
  assert.equal(acceptsDeckState(7, null, st(7, 0, 0)), true);
  assert.equal(acceptsDeckState(7, null, st(8, 0, 0)), false);
  const current = st(7, 4, 8);
  assert.equal(acceptsDeckState(7, current, st(8, 90, 90)), false);
  assert.equal(acceptsDeckState(7, current, st(7, 3, 9)), false);
  assert.equal(acceptsDeckState(7, current, st(7, 5, 7)), false);
  assert.equal(acceptsDeckState(7, current, st(7, 5, 9)), true);
  assert.equal(acceptsDeckState(7, current, st(7, 4, 9)), true);
  assert.equal(acceptsDeckState(7, current, st(7, 4, 8)), true);

  const inbox = {
    proposals: [
      { deck_id: 1, status: "open", disposition: "current", items: [{ status: "pending" }, { status: "pending" }] },
      { deck_id: 1, status: "open", disposition: "current", items: [{ status: "accepted" }] },
    ],
    document_edits: [
      { id: 1, group_id: 10, deck_id: 1, status: "pending" },
      { id: 2, group_id: 10, deck_id: 1, status: "pending" },
      { id: 3, group_id: 11, deck_id: 2, status: "pending" },
    ],
  } as unknown as Inbox;
  const summary = { id: 1, pending_items: 2, pending_document_edits: 2 };
  assert.equal(waitingCount(inbox), 3);
  assert.deepEqual(deckWaitingState(summary, waitingByDeck(inbox)), { count: 2, pending: true });
  assert.deepEqual(deckWaitingState(summary, null), { count: null, pending: true });
  assert.deepEqual(deckWaitingState(summary, new Map()), { count: 0, pending: false });
  assert.deepEqual(deckWaitingState({ ...summary, pending_items: 0, pending_document_edits: 0 }, null), { count: null, pending: false });
});

// ---- Request budget ----

function fakeTime(send: typeof fetch) {
  let now = 0;
  const timers: { at: number; done(): void }[] = [];
  const budget = createGameRequestBudget({
    fetch: send,
    origin: () => "http://127.0.0.1:8080",
    now: () => now,
    wait(ms, signal) {
      return new Promise<void>((resolve, reject) => {
        const aborted = () => reject(signal.reason);
        signal.addEventListener("abort", aborted, { once: true });
        timers.push({ at: now + ms, done() { signal.removeEventListener("abort", aborted); resolve(); } });
      });
    },
  });
  async function advance(ms: number) {
    now += ms;
    for (const t of timers.filter(x => x.at <= now)) { timers.splice(timers.indexOf(t), 1); t.done(); }
    await Promise.resolve();
  }
  return { budget, advance };
}

test("request budget paces game/account slots across long polls and honors Actor-scoped 429 cooldowns", async () => {
  const policy = { count: 240, window_ms: 60_000 };
  const calls: unknown[] = [];
  let finishPoll!: (r: Response) => void;
  const poll = new Promise<Response>(r => { finishPoll = r; });
  const { budget, advance } = fakeTime(async (input, init) => { calls.push([input, init]); return calls.length === 1 ? poll : new Response(); });
  const release = budget.begin(policy);
  const events = budget.send("http://127.0.0.1:8080/api/games/01/native/v1/matches/01/events");
  const ac = new AbortController();
  const cancelled = budget.send("/api/focus", { signal: ac.signal });
  const pending = budget.send("/api/games/01/native/v1/matches/01/commands", { method: "POST", body: '{"frozen":1}' });
  const assertCancelled = assert.rejects(cancelled, { name: "AbortError" });
  ac.abort(); await assertCancelled;
  await advance(277); assert.equal(calls.length, 1);
  await advance(1); await pending;
  assert.equal(calls.length, 2, "aborted queued request is never sent");
  assert.deepEqual(calls[1], ["/api/games/01/native/v1/matches/01/commands", { method: "POST", body: '{"frozen":1}' }]);
  release(); finishPoll(new Response()); await events;

  // Only Actor-budget 429 defers background reads within its active game
  let requests = 0;
  const b2 = fakeTime(async () => new Response(null, { status: 429, headers: { "Retry-After": "3", ...(++requests === 2 ? { "X-Multiverse-UI-Limit": "1" } : {}) } }));
  const r2 = b2.budget.begin(policy), sig = new AbortController().signal;
  await b2.budget.send("/api/search");
  await b2.budget.waitForCooldown(sig);
  const res = b2.budget.send("/api/games/01/native/v1/matches/01/manifest");
  await b2.advance(278); assert.equal((await res).status, 429);
  let cooled = false;
  const waiting = b2.budget.waitForCooldown(sig).then(() => { cooled = true; });
  await b2.advance(2_999); assert.equal(cooled, false);
  await b2.advance(1); await waiting;
  r2();
});

// ---- Dice & unbiased RNG ----

test("dice pool notation, limit, decoding, unbiased rejection sampling and range validation", () => {
  const draws = (...values: number[]) => { let i = 0; return () => values[i++]!; };
  let pool: DicePool = {};
  for (const s of [20, 6, 6, 8, 6, 8] as const) pool = addDie(pool, s);
  assert.equal(poolNotation(pool), "3d6+2d8+1d20");
  assert.deepEqual(poolDice(pool), [6, 6, 6, 8, 8, 20]);
  pool = removeDie(removeDie(pool, 8), 8);
  assert.equal(poolNotation(pool), "3d6+1d20");
  assert.equal(8 in pool, false);
  let full: DicePool = {};
  for (let i = 0; i < POOL_LIMIT + 5; i++) full = addDie(full, 6);
  assert.equal(poolSize(full), POOL_LIMIT);
  assert.deepEqual(decodePool({ 6: 3, 20: 1, 7: 2, 8: -1, 10: 1.5, 12: "2" }), { 6: 3, 20: 1 });
  assert.deepEqual(decodePool({ 4: 25, 6: 25 }), { 4: 25, 6: 5 });

  const roll = rollPool({ 6: 2, 20: 1 }, draws(0, 5, 19));
  assert.equal(roll.total, 27);
  assert.deepEqual(subtotals(roll.dice), [{ sides: 6, count: 2, total: 7 }, { sides: 20, count: 1, total: 20 }]);
  for (const sides of DIE_SIDES) {
    const seen = new Set<number>();
    for (let x = 0; x < sides * 2; x++) seen.add(rollInRange({ min: 1, max: sides }, draws(x)));
    assert.equal(seen.size, sides);
  }
  const top = 2 ** 32 - 1;
  assert.equal(rollInRange({ min: 1, max: 6 }, draws(top, top - 3, 2)), 3);
  assert.equal(rollInRange({ min: 1, max: 8 }, draws(top)), 8);
  // Uniformity check with 6,000 crypto rolls
  const n = 6_000, counts = new Array(6).fill(0);
  for (let i = 0; i < n; i++) counts[rollInRange({ min: 1, max: 6 }) - 1]++;
  const chi = counts.reduce((sum, c) => sum + (c - n / 6) ** 2 / (n / 6), 0);
  assert.ok(chi < 36, `chi-square ${chi.toFixed(2)}`);

  assert.deepEqual(parseRange("1", "6"), { min: 1, max: 6 });
  assert.ok("error" in parseRange("6", "1") && "error" in parseRange("1.5", "6"));
  assert.equal(rollInRange({ min: -3, max: -3 }, draws(123)), -3);
});
