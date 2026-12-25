import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";
import { deckRecords } from "../web/src/domain/gameHistory.ts";
import { countNote, tally, type Change } from "../web/src/domain/changeReview.ts";
import type { Inbox } from "../web/src/api/client.ts";
import { href, isPublicRoute, parseRoute, safeNext } from "../web/src/app/routes.ts";
import { routeIdentity } from "../web/src/app/routeAccessibility.ts";
import { addDie, decodePool, DIE_SIDES, POOL_LIMIT, poolDice, poolNotation, poolSize, removeDie, rollPool, subtotals, type DicePool } from "../web/src/domain/dice.ts";
import { deckEdits, waitingByDeck, waitingCount } from "../web/src/domain/inbox.ts";
import { DEFAULT_FORMAT, formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { botSeats, savedBots } from "../web/src/domain/lineup.ts";
import { CopyEdit, type Copies } from "../web/src/domain/copies.ts";
import { move, pilesOf } from "../web/src/domain/sideboarding.ts";
import { parseRange, rollInRange } from "../web/src/domain/random.ts";
import { acceptsDeckState } from "../web/src/features/deck/stateOrdering.ts";
import { createDeckImageCache, selectDeckPrefetchUrls, type PrefetchImageHandle } from "../web/src/app/deck-image-cache.ts";
import { isApplicationPath } from "../src/page-paths.ts";

// ---- Card cache ----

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
  }
  const precon = { page: "play" as const, precon: 7, format: "pioneer" }, link = new URL(href(precon), "http://example.invalid");
  assert.deepEqual(parseRoute(link.pathname, link.search), precon);
  for (const id of ["", "0", "-1", "1.5", "1e2", "NaN", "9007199254740992", "4oops"]) {
    assert.deepEqual(parseRoute("/play", `?deck=${id}`), { page: "missing" });
  }
  for (const [path, isPublic] of [["/play/abcDEF123456", true], ["/play/lobbies/" + "f".repeat(32), false]] as const) {
    const route = parseRoute(path);
    assert.equal(href(route), path);
    assert.equal(isApplicationPath(path), true);
    assert.equal(isPublicRoute(route), isPublic);
  }
  assert.deepEqual(parseRoute("/play/preview"), { page: "missing" });
  assert.equal(isApplicationPath("/play/preview"), false);
  assert.deepEqual(parseRoute("/play/not-a-game"), { page: "missing" });

  // Existing deck, playtest and public URLs keep their identities
  assert.deepEqual(parseRoute("/deck/23"), { page: "deck", deckId: 23 });
  assert.deepEqual(parseRoute("/deck/23/review"), { page: "review", deckId: 23 });
  assert.deepEqual(parseRoute("/deck/23/playtest"), { page: "playtest", deckId: 23 });
  assert.deepEqual(parseRoute("/d/saved-slug"), { page: "shared", slug: "saved-slug" });
  assert.deepEqual(parseRoute("/u/owner"), { page: "user", handle: "owner" });
  assert.equal(href({ page: "shared", slug: "saved-slug" }), "/d/saved-slug");
  assert.equal(href({ page: "user", handle: "owner" }), "/u/owner");
  assert.equal(isPublicRoute({ page: "shared", slug: "saved-slug" }), true);
  // An invite link is public and served by the app; a malformed code is nothing.
  assert.deepEqual(parseRoute("/join/abcDEF123456"), { page: "join", code: "abcDEF123456" });
  assert.equal(isPublicRoute({ page: "join", code: "abcDEF123456" }), true);
  assert.equal(isApplicationPath("/join/abcDEF123456") && isApplicationPath("/playgroups/4"), true);
  assert.equal(isApplicationPath("/join/short"), false);

  assert.equal(safeNext("/play?deck=23"), "/play?deck=23");
  assert.equal(safeNext("//outside.invalid/play"), "/");
  assert.equal(safeNext("https://outside.invalid/play"), "/");

  const gameId = "a".repeat(32), route = { page: "live-game" as const, gameId };
  assert.equal(href(route), `/play/games/${gameId}`);
  assert.deepEqual(parseRoute(href(route)), route);
  assert.equal(isPublicRoute(route), false);
  assert.equal(isApplicationPath(href(route)), true);
  for (const recapRoute of [{ page: "play" as const, recap: gameId }, { page: "play" as const, recap: gameId, noReplay: true }]) {
    const u = new URL(href(recapRoute), "http://example.invalid");
    assert.deepEqual(parseRoute(u.pathname, u.search), recapRoute);
    assert.equal(isApplicationPath(u.pathname), true);
  }
  assert.deepEqual(parseRoute("/play", "?recap=bad"), { page: "missing" });
  assert.deepEqual(parseRoute("/play", "?replay=missing"), { page: "missing" });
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
      { id: 1, deck_id: 1, status: "open", disposition: "current", items: [
        { id: 1, status: "pending", action: "cut", group_id: "swap-1", reason: "" },
        { id: 2, status: "pending", action: "add", group_id: "swap-1", reason: "" },
      ] },
      { deck_id: 1, status: "open", disposition: "current", items: [{ status: "accepted" }] },
    ],
    document_edits: [
      { id: 1, group_id: 1, deck_id: 1, status: "pending", kind: "power_target", group_edits: [{ kind: "power_target" }, { kind: "thesis" }] },
      { id: 2, group_id: 1, deck_id: 1, status: "pending", kind: "thesis" },
      { id: 3, group_id: null, deck_id: 1, status: "pending", kind: "power_target", group_edits: [] },
    ],
    playgroups: { invites: [{ id: 1 }], mentions: [] },
    comments: [{ comment_id: 1 }],
  } as unknown as Inbox;
  assert.equal(waitingCount(inbox), 5, "a swap is one change; a playgroup invite and an unread comment wait too");
  const { brief, power } = deckEdits(inbox.document_edits);
  assert.deepEqual([brief.map(e => e.id), power.map(e => e.id)], [[1], [3]]);
  assert.equal(waitingByDeck(inbox).get(1), brief.length + power.length + 1);
});

// ---- Request budget ----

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

test("deck image prefetch orders commanders and high-quantity cards first, bounds concurrency, pauses on launch and clears on sign-out", async () => {
  const mk = (id: string) => `/api/card-images/private/grid/front/${id}@1783934136`;
  const cmd = mk("41b930ee-e16b-4612-87de-c03ecc6ff6db"), forest = mk("50f1b7ba-7888-4f0d-a515-23dcf96bf87e"), sol = mk("84c8189c-972e-4768-baf0-b767bfad723b"), maybe = mk("2e781bfd-f8cb-4d20-b977-4359f3a21311");
  const cards = [
    { role: "card" as const, maybe: 0, quantity: 1, image_normal: sol },
    { role: "card" as const, maybe: 0, quantity: 14, image_normal: forest },
    { role: "commander" as const, maybe: 0, quantity: 1, image_normal: cmd },
    { role: "card" as const, maybe: 1, quantity: 1, image_normal: maybe },
    { role: "card" as const, maybe: 0, quantity: 1, image_normal: "https://cards.scryfall.io/normal/front/x/y/z.jpg" },
  ];
  assert.deepEqual(selectDeckPrefetchUrls(cards), { commanders: [cmd], cards: [forest, sol] });
  const pending: Array<{ img: PrefetchImageHandle; url: string; priority: string; aborted: boolean }> = [];
  let loads = 0;
  const cache = createDeckImageCache({
    loadDeck: async () => { loads++; return { deck: { revision: 7 }, cards }; },
    concurrency: 2,
    createImage: () => {
      const handle: PrefetchImageHandle = {
        referrerPolicy: "", decoding: "", fetchPriority: "", src: "", naturalWidth: 488, onload: null, onerror: null,
        removeAttribute(name: string) { if (name === "src") { const entry = pending.find(p => p.img === handle); if (entry) entry.aborted = true; } },
      };
      Object.defineProperty(handle, "src", { get: () => pending.find(p => p.img === handle)?.url ?? "", set(url: string) { if (url) pending.push({ img: handle, url, priority: handle.fetchPriority, aborted: false }); } });
      return handle;
    },
  });
  cache.prefetchDeck(1);
  cache.prefetchDeck(1, 7);
  await Promise.resolve();
  assert.equal(loads, 1, "resolving revision keeps the in-flight prefetch run");
  assert.deepEqual(pending.map(p => [p.url, p.priority]), [[cmd, "high"], [forest, "low"]]);
  const release = cache.pause();
  cache.prefetchDeck(1, 7);
  pending[0]!.img.onload?.();
  assert.equal(pending.length, 2, "paused launch stays paused even if prefetchDeck reruns");
  assert.equal(cache.hasCachedImage(cmd), true);
  cache.cancel();
  assert.equal(pending[1]!.aborted, true, "cancelling aborts in-flight image fetches");
  release();
  assert.equal(pending.length, 2, "releasing pause after cancel queues no stray prefetch");
  cache.clear();
  pending[1]!.img.onload?.();
  assert.equal(cache.cachedCount(), 0, "sign-out clear drops cache and fences in-flight loads");
});

test("a deck's record leads with the last played and counts a game without a result as neither won nor lost", () => {
  assert.deepEqual(deckRecords([
    { ended: 50, result: "won" },
    { deckId: 1, ended: 10, result: "won" }, { deckId: 2, ended: 30, result: "lost" },
    { deckId: 1, ended: 20, result: "draw" }, { deckId: 2, ended: 40, result: null },
  ]), [{ deckId: 2, last: 40, won: 0, lost: 1, drawn: 0 }, { deckId: 1, last: 20, won: 1, lost: 0, drawn: 1 }]);
});

test("the saved lineup keeps its number of players, and changing the number keeps locked opponents first", () => {
  const bots = [{ key: "deck:7", locked: true }, { key: "self", locked: false }, { key: "precon:3", locked: false }, { key: "deck:9", locked: false }, { key: "deck:4", locked: true }];
  const saved = (seats: unknown) => savedBots(JSON.parse(JSON.stringify(seats)), DEFAULT_FORMAT);
  assert.deepEqual(saved(bots), bots);
  assert.deepEqual(saved(botSeats(2, bots)), [bots[0]]);
  assert.deepEqual(botSeats(3, bots), [bots[0], bots[4]]);
  assert.deepEqual(botSeats(4, [bots[0]!]).map(seat => seat.key), ["deck:7", "", ""]);
  for (const broken of [null, [], [...bots, bots[0]]]) assert.equal(saved(broken).length, 3);
  // A one-on-one format seats one bot, whatever was saved.
  for (const seats of [bots, null, []]) assert.equal(savedBots(seats, formatOf("pioneer")).length, 1);
});

test("sideboarding counts both piles, says what is wrong with each and keeps a card whose last copy left", () => {
  const card = (oracle_id: string, deck: number, sideboard: number) => ({ oracle_id, name: oracle_id, deck, sideboard, mana_cost: null, cmc: 1, type_line: "Instant", image_normal: null });
  const pool = [card("a", 59, 0), card("b", 1, 14), card("c", 0, 1)], format = formatOf("pioneer");
  const seen = (moves: Parameters<typeof move>[0]) => { const { deck, sideboard } = pilesOf(pool, moves, format); return [deck.count, deck.problem, sideboard.count, sideboard.problem]; };
  const out = move({}, "b", "sideboard");
  assert.deepEqual(seen({}), [60, null, 15, null]);
  assert.deepEqual(seen(out), [59, "add 1", 16, "remove 1"]);
  assert.deepEqual(pilesOf(pool, out, format).deck.cards.map(({ card, count }) => [card.oracle_id, count]), [["a", 59], ["b", 0]]);
  assert.deepEqual(seen(move(out, "c", "deck")), [60, null, 15, null]);
  assert.equal(pilesOf(pool, move(move({}, "a", "sideboard"), "a", "deck"), format).sideboard.cards.some(({ card }) => card.oracle_id === "a"), true);
});

test("copies in two piles save one write at a time, keep the card's limit and lose no step, move or other person's change", async () => {
  const sent: Array<Partial<Copies> & { expected: Copies }> = [], answers: ((ok: boolean) => void)[] = [];
  const edit = (quantity: number, side: number) => {
    let held = { quantity, side, revision: 1 };
    const copies = new CopyEdit(held, 4);
    copies.save = change => new Promise(resolve => {
      sent.push(change);
      answers.push(ok => {
        if (ok) held = { quantity: change.quantity ?? held.quantity, side: change.side ?? held.side, revision: held.revision + 1 };
        resolve(ok ? held : null);
      });
    });
    return copies;
  };
  const answer = async (ok = true) => { answers.shift()!(ok); await new Promise(setImmediate); };
  const shown = (copies: CopyEdit) => [copies.shown("quantity"), copies.shown("side")];
  // Two moves, then a step back to the count first saved, all while the first write is under way.
  const a = edit(2, 0);
  a.move(-1); a.move(-1); a.set("quantity", 2);
  const settled = a.flush();
  await answer(); await answer(); await settled;
  assert.deepEqual([sent.splice(0), shown(a)], [[{ quantity: 1, side: 1, expected: { quantity: 2, side: 0 } }, { quantity: 2, side: 2, expected: { quantity: 1, side: 1 } }], [2, 2]]);
  // The limit counts what the other pile was just given, and a refused number moves nothing.
  const b = edit(2, 1);
  assert.deepEqual([b.set("quantity", 3), b.set("side", 2), shown(b)], [true, false, [3, 1]]);
  b.move(1);
  await answer();
  assert.deepEqual([sent.splice(0), b.set("side", 1), b.set("quantity", 0)], [[{ quantity: 4, side: 0, expected: { quantity: 2, side: 1 } }], false, false]);
  // A failed write shows what is saved, and what waited behind it is not sent.
  const c = edit(2, 0);
  c.move(-1); c.set("side", 2);
  await answer(false);
  assert.deepEqual([sent.splice(0), shown(c), c.idle], [[{ quantity: 1, side: 1, expected: { quantity: 2, side: 0 } }], [2, 0], true]);
  // Someone else changes the other pile: it is not written over, and a slower, older answer doesn't hide it.
  const d = edit(1, 1);
  d.set("quantity", 2);
  d.sync({ quantity: 1, side: 2, revision: 2 });
  void d.flush();
  d.sync({ quantity: 2, side: 0, revision: 9 });
  await answer();
  assert.deepEqual([sent.splice(0), shown(d)], [[{ quantity: 2, expected: { quantity: 1, side: 1 } }], [2, 0]]);
  // Nor is a count sent that their change left no room for.
  const e = edit(2, 1);
  e.set("quantity", 3);
  e.sync({ quantity: 2, side: 2, revision: 2 });
  await e.flush();
  assert.deepEqual([sent.splice(0), shown(e)], [[], [2, 2]]);
  // A move right after a write with nothing to do is still sent.
  void d.flush(); d.move(-1);
  assert.deepEqual(sent.splice(0), [{ quantity: 1, side: 1, expected: { quantity: 2, side: 0 } }]);
  await answer(false);
  // Repeated syncs from multiple controls never advance a pending write's expected counts (1a).
  const dup = edit(1, 0);
  dup.set("quantity", 2);
  dup.sync({ quantity: 3, side: 0, revision: 2 });
  dup.sync({ quantity: 3, side: 0, revision: 2 });
  const settledDup = dup.flush();
  await answer(false);
  await settledDup;
  assert.deepEqual([sent.splice(0), shown(dup)], [[{ quantity: 2, expected: { quantity: 1, side: 0 } }], [3, 0]]);
  // Queued moves carry their computed counts: an unrelated card edit still succeeds (1b), while a concurrent copy add fails safely.
  const g = edit(2, 0);
  g.move(-1); g.move(-1);
  g.sync({ quantity: 2, side: 1, revision: 3 });
  const settledG = g.flush();
  await answer(); // first move resolves at 1/1
  await answer(false); // second move sends expected 1/1 (rejected by server at 2/1)
  await settledG;
  assert.deepEqual([sent.splice(0), shown(g)], [[{ quantity: 1, side: 1, expected: { quantity: 2, side: 0 } }, { quantity: 0, side: 2, expected: { quantity: 1, side: 1 } }], [2, 1]]);
  // Switching format updates the limit even while an open panel is subscribed.
  const f = new CopyEdit({ quantity: 1, side: 0, revision: 1 }, 1);
  let told = 0;
  const leave = f.subscribe(() => { told++; });
  f.sync({ quantity: 1, side: 0, revision: 2 }, 4);
  assert.deepEqual([f.idle, told, f.limit, f.range("quantity").max, f.set("quantity", 4)], [false, 1, 4, 4, true]);
  f.cancel();
  leave();
});

test("proposal review counts only main-deck moves, and Recap offers Rematch after the source deck is deleted", () => {
  const moved: Change = {
    key: "1:g", proposalId: 1, kind: "swap", why: [],
    cuts: [{ id: 1, action: "cut", oracle_id: "elf", card_name: "Llanowar Elves", side: 0, to_maybe: 0 } as any],
    adds: [{ id: 2, action: "add", oracle_id: "elf", card_name: "Llanowar Elves", side: 1, to_maybe: 0 } as any],
    items: [],
  };
  const { after } = tally([moved], new Map([["1:g", "keep"]]), 60, () => 2);
  assert.deepEqual([after, countNote(formatOf("modern"), 60, after)?.warn], [59, true]);

  const code = ts.transpileModule(readFileSync(new URL("../web/src/features/play/Recap.tsx", import.meta.url), "utf8"),
    { compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ES2022 } }).outputText;
  const tag = (type: string) => (props: Record<string, unknown>) => ({ type, props });
  const recapData = {
    game: { id: "g1", format: "modern", deck: { deck_id: 99 }, seats: [0, 1], state: "completed" },
    item: { id: "g1", viewer: 0, result: "won", deckId: 99, outcome: { kind: "win", winner: 0 }, seats: [{ art: [] }, { art: [] }] },
    rounds: [], cards: [], rematch: true,
  };
  const exports: Record<string, any> = {};
  vm.runInNewContext(code, { exports, require: (id: string) => {
    if (id === "react") return { useEffect: () => {}, useRef: (v: unknown) => ({ current: v }), useState: (v: unknown) => [v, () => {}] };
    if (id === "react/jsx-runtime") return { jsx: (type: unknown, props: unknown) => ({ type, props }), jsxs: (type: unknown, props: unknown) => ({ type, props }), Fragment: "Fragment" };
    if (id.endsWith(".css")) return { __esModule: true, default: {} };
    if (id.endsWith("useQuery.ts")) return { useQuery: () => ({ data: recapData, error: null, reload: () => {} }) };
    if (id.endsWith("Folders.tsx")) return { useFolders: () => ({ decks: { data: [] } }) };
    if (id.endsWith("PlaySetup.tsx")) return { usePlaySetup: () => ({ resetLineup: () => {} }) };
    if (id.endsWith("ui/index.ts")) return { Button: tag("Button"), Dialog: tag("Dialog"), ErrorLine: tag("ErrorLine"), ErrorPanel: tag("ErrorPanel"), Icon: tag("Icon"), IconButton: tag("IconButton"), Loading: tag("Loading"), Segmented: tag("Segmented"), TextField: tag("TextField"), Toolbar: tag("Toolbar"), useToast: () => ({ toast: () => {} }) };
    if (id.endsWith("mtg/index.ts")) return { DeckArt: tag("DeckArt"), ManaCost: tag("ManaCost") };
    if (id.endsWith("RecapGraph.tsx")) return { RecapGraph: tag("RecapGraph") };
    if (id.endsWith("GameLaunch.tsx")) return { matchScore: () => null, seatNames: () => [], useReport: () => ({ form: null }) };
    if (id.endsWith("game-host.ts")) return { gameBrowserHost: { gameHref: () => "/games/g1" } };
    return new Proxy({}, { get: () => () => null });
  } });
  const render = (node: any): any => !node || typeof node !== "object" ? node
    : Array.isArray(node) ? node.map(render)
    : typeof node.type === "function" ? render(node.type(node.props))
    : { ...node, props: { ...node.props, children: render(node.props?.children) } };
  const buttons = (n: any): string[] => !n ? [] : Array.isArray(n) ? n.flatMap(buttons)
    : n.type === "Button" ? [JSON.stringify(n.props.children)] : typeof n === "object" ? buttons(n.props?.children) : [];
  assert.ok(buttons(render(exports.Recap({ gameId: "g1", onClose: () => {} }))).some(b => b.includes("Rematch")));
});

test("guest card edits forward expected card counts so the server enforces the same guard", async () => {
  const code = ts.transpileModule(readFileSync(new URL("../web/src/api/guest-client.ts", import.meta.url), "utf8"),
    { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  class ApiError extends Error { status: number; constructor(status: number, msg: string) { super(msg); this.status = status; } }
  const actions: any[] = [];
  let stored: any = null;
  const exports: Record<string, any> = {};
  vm.runInNewContext(code, {
    exports,
    window: { addEventListener: () => {}, removeEventListener: () => {}, dispatchEvent: () => {} },
    Event: class { type: string; constructor(type: string) { this.type = type; } },
    BroadcastChannel: class { postMessage() {} addEventListener() {} removeEventListener() {} },
    require: (id: string) => {
      if (id.endsWith("transport.ts")) return {
        ApiError, localError: (e: unknown) => e,
        request: async (_m: string, _p: string, body: any) => {
          actions.push(body.action);
          return { state: { deck: {}, log: [] }, snapshot: body.deck, summary: { created_at: "", edited_at: "", commanders: [], commander_art: [], card_count: 1, color_identity: "" } };
        },
      };
      if (id.endsWith("guest-library.ts")) return {
        snapshot: (d: unknown) => d,
        createGuestDeck: async (c: any) => (stored = { ...c, id: "00000000-0000-4000-8000-000000000001", revision: 1 }),
        saveGuestDeck: async (d: any) => (stored = { ...d, revision: d.revision + 1 }),
        readGuestDeck: async () => stored, listGuestDecks: async () => stored ? [stored] : [],
      };
      return {};
    },
  });
  const guest = exports.guestMethods({});
  const { state: created } = await guest.createDeck("Mine", "modern");
  const id = created.deck.id;
  await guest.removeCard(id, "id-forest", { quantity: 0, side: 0, maybe: true });
  await guest.updateCard(id, "id-forest", { quantity: 2, expected: { quantity: 1, side: 0 } });
  assert.deepEqual(JSON.parse(JSON.stringify(actions.slice(1))), [
    { kind: "remove", oid: "id-forest", expected: { quantity: 0, side: 0, maybe: true } },
    { kind: "patch", oid: "id-forest", patch: { quantity: 2, expected: { quantity: 1, side: 0 } } },
  ]);
});
