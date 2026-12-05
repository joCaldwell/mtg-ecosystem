import { after, test } from "node:test";
import assert from "node:assert/strict";
import { createApp } from "../src/app.ts";
import { cardImageSource, createCardImages } from "../src/card-images.ts";
import { OWNER } from "./actors.ts";
import { testDb } from "./helpers.ts";

const ID = "09ac862f-0a51-44dd-b86f-9412b8218b13";
const PATH = `/api/card-images/normal/front/0/9/${ID}.jpg`;
const JPEG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 4]);

test("only exact Scryfall card image paths map upstream", () => {
  assert.equal(cardImageSource(PATH, "?1791578423"), `https://cards.scryfall.io/normal/front/0/9/${ID}.jpg?1791578423`);
  assert.equal(cardImageSource(PATH, ""), `https://cards.scryfall.io/normal/front/0/9/${ID}.jpg`);
  for (const [path, search] of [
    [`/api/card-images/normal/front/1/9/${ID}.jpg`, ""], // directories must repeat the id
    [`/api/card-images/png/front/0/9/${ID}.png`, ""],
    [`/api/card-images/normal/front/0/9/${ID.toUpperCase()}.jpg`, ""],
    [`/api/card-images/normal/front/0/9/../${ID}.jpg`, ""],
    [`/api/card-images/normal/front/0/9/${ID}.jpg/x`, ""],
    [PATH, "?x=1"],
    [PATH, "?1&2"],
    ["/api/card-images/", ""],
  ] as const) assert.equal(cardImageSource(path, search), null, `${path}${search}`);
});

const upstream: Array<{ url: string; init: RequestInit }> = [];
let reply: () => Response = () => new Response(JPEG, { headers: { "Content-Type": "image/jpeg" } });
const db = testDb();
let signedIn = true;
let actorId = OWNER.user_id;
const app = createApp(db, {
  mode: "local",
  resolveUiActor: () => (signedIn ? { ...OWNER, user_id: actorId } : null),
  cardImages: { fetch: async (url, init) => { upstream.push({ url, init }); return reply(); } },
});
await new Promise<void>(r => app.server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${(app.server.address() as { port: number }).port}`;
after(async () => { await app.close(); db.close(); });

test("signed-in players get cached own-origin JPEGs; nothing else is served", async () => {
  upstream.length = 0;
  const first = await fetch(`${base}${PATH}?1791578423`);
  assert.equal(first.status, 200);
  assert.equal(first.headers.get("content-type"), "image/jpeg");
  assert.equal(first.headers.get("x-content-type-options"), "nosniff");
  // No browser cache keeps which cards a player saw after sign-out.
  assert.equal(first.headers.get("cache-control"), "no-store");
  assert.deepEqual(Buffer.from(await first.arrayBuffer()), JPEG);
  assert.equal(upstream.length, 1);
  assert.equal(upstream[0]!.url, `https://cards.scryfall.io/normal/front/0/9/${ID}.jpg?1791578423`);
  assert.equal(upstream[0]!.init.redirect, "error");
  const headers = new Headers(upstream[0]!.init.headers);
  assert.equal(headers.get("cookie"), null);
  assert.match(headers.get("user-agent") ?? "", /^mtg-ecosystem-deckbuilder\//);

  const head = await fetch(`${base}${PATH}?1791578423`, { method: "HEAD" });
  assert.equal(head.status, 200);
  assert.equal(head.headers.get("content-length"), String(JPEG.length));
  assert.equal((await head.arrayBuffer()).byteLength, 0);
  assert.equal(upstream.length, 1, "served from cache");
  // Another account never shares that entry, so its timing reveals nothing.
  actorId = 99;
  assert.equal((await fetch(`${base}${PATH}?1791578423`)).status, 200);
  assert.equal(upstream.length, 2, "another account downloads its own copy");
  actorId = OWNER.user_id;

  assert.equal((await fetch(`${base}/api/card-images/normal/front/1/9/${ID}.jpg`)).status, 404);
  assert.equal((await fetch(`${base}${PATH}`, { method: "POST" })).status, 405);
  assert.equal(upstream.length, 2);

  signedIn = false;
  assert.equal((await fetch(`${base}${PATH}?1791578423`)).status, 401);
  signedIn = true;
});

test("upstream answers that are not a bounded JPEG are refused and not cached", async () => {
  const cases: Array<() => Response> = [
    () => new Response("<html>", { headers: { "Content-Type": "text/html" } }),
    () => new Response("not a jpeg", { headers: { "Content-Type": "image/jpeg" } }),
    () => new Response(JPEG, { status: 404, headers: { "Content-Type": "image/jpeg" } }),
    () => new Response(Buffer.concat([JPEG, Buffer.alloc(3 * 1024 * 1024)]), { headers: { "Content-Type": "image/jpeg" } }),
    () => { throw new Error("offline"); },
  ];
  for (const [i, make] of cases.entries()) {
    reply = make; upstream.length = 0;
    const path = `${PATH}?${i + 1}`;
    const res = await fetch(base + path);
    assert.equal(res.status, 502, `case ${i}`);
    assert.equal(res.headers.get("cache-control"), "no-store");
    await fetch(base + path);
    assert.equal(upstream.length, 2, `case ${i} retried, not cached`);
  }
});

test("downloads in flight count against the memory budget; past it the route refuses", async () => {
  const release: Array<() => void> = [];
  const images = createCardImages({
    cacheBytes: 4 * 1024 * 1024, // room for two full-size downloads
    fetch: () => new Promise(resolve => release.push(() => resolve(new Response(JPEG, { headers: { "Content-Type": "image/jpeg" } })))),
  });
  const serve = (version: number) => {
    const out = { status: 0, headers: {} as Record<string, string> };
    const res = { setHeader: (k: string, v: string) => { out.headers[k] = v; }, writeHead: (s: number, h: Record<string, string>) => { out.status = s; Object.assign(out.headers, h); }, end: () => {} };
    return images.serve({ method: "GET" } as never, res as never, new URL(`http://x${PATH}?${version}`), "1").then(() => out);
  };
  const first = serve(1), second = serve(2);
  const third = await serve(3);
  assert.equal(third.status, 503);
  assert.equal(third.headers["Retry-After"], "1");
  release.forEach(r => r());
  assert.equal((await first).status, 200);
  assert.equal((await second).status, 200);
  // Finished downloads free their reservation.
  const fourth = serve(4); await new Promise(r => setImmediate(r)); release.at(-1)!();
  assert.equal((await fourth).status, 200);
});
