import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test, { after } from "node:test";
import { createApp } from "../src/app.ts";
import { cardImageSource, createCardImages } from "../src/card-images.ts";
import { OWNER } from "./actors.ts";
import { testDb } from "./helpers.ts";
// ---- Public host lifecycle and lease cleanup ----

// ---- Card image proxy (privacy, caching, bounded JPEG validation, memory budget) ----

const ID = "09ac862f-0a51-44dd-b86f-9412b8218b13";
const IMG_PATH = `/api/card-images/normal/front/0/9/${ID}.jpg`;
const JPEG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 4]);

const upstream: Array<{ url: string; init: RequestInit }> = [];
let reply: () => Response = () => new Response(JPEG, { headers: { "Content-Type": "image/jpeg" } });
const db = testDb();
let signedIn = true, actorId = OWNER.user_id;
const app = createApp(db, {
  mode: "local",
  resolveUiActor: () => (signedIn ? { ...OWNER, user_id: actorId } : null),
  cardImages: { fetch: async (url, init) => { upstream.push({ url, init }); return reply(); } },
});
await new Promise<void>(r => app.server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${(app.server.address() as { port: number }).port}`;
after(async () => { await app.close(); db.close(); });

test("card images allow only exact Scryfall paths, isolate cache per account, reject bad bodies and bound memory", async () => {
  assert.equal(cardImageSource(IMG_PATH, "?1791578423"), `https://cards.scryfall.io/normal/front/0/9/${ID}.jpg?1791578423`);
  for (const [p, q] of [
    [`/api/card-images/normal/front/1/9/${ID}.jpg`, ""], [`/api/card-images/png/front/0/9/${ID}.png`, ""],
    [`/api/card-images/normal/front/0/9/${ID.toUpperCase()}.jpg`, ""], [`/api/card-images/normal/front/0/9/../${ID}.jpg`, ""],
    [IMG_PATH, "?x=1"], ["/api/card-images/", ""],
  ] as const) assert.equal(cardImageSource(p, q), null);

  upstream.length = 0;
  const first = await fetch(`${base}${IMG_PATH}?1791578423`);
  assert.equal(first.status, 200);
  assert.equal(first.headers.get("content-type"), "image/jpeg");
  assert.equal(first.headers.get("cache-control"), "no-store");
  assert.equal(first.headers.get("x-content-type-options"), "nosniff");
  assert.deepEqual(Buffer.from(await first.arrayBuffer()), JPEG);
  assert.equal(upstream[0]!.url, `https://cards.scryfall.io/normal/front/0/9/${ID}.jpg?1791578423`);
  assert.equal(upstream[0]!.init.redirect, "error");
  assert.ok(new Headers(upstream[0]!.init.headers).get("user-agent"));
  assert.equal(new Headers(upstream[0]!.init.headers).get("cookie"), null);
  const head = await fetch(`${base}${IMG_PATH}?1791578423`, { method: "HEAD" });
  assert.equal(head.status, 200);
  assert.equal(head.headers.get("content-length"), String(JPEG.length));
  assert.equal(upstream.length, 1, "cached for same account");
  actorId = 99;
  assert.equal((await fetch(`${base}${IMG_PATH}?1791578423`)).status, 200);
  assert.equal(upstream.length, 2, "isolated cache for other account");
  actorId = OWNER.user_id;
  signedIn = false; assert.equal((await fetch(`${base}${IMG_PATH}?1791578423`)).status, 401); signedIn = true;
  assert.equal((await fetch(`${base}${IMG_PATH}`, { method: "POST" })).status, 405);
  assert.equal((await fetch(`${base}/api/card-images/normal/front/1/9/${ID}.jpg`)).status, 404);

  const badCases: Array<() => Response> = [
    () => new Response("<html>", { headers: { "Content-Type": "text/html" } }),
    () => new Response("not a jpeg", { headers: { "Content-Type": "image/jpeg" } }),
    () => new Response(JPEG, { status: 404, headers: { "Content-Type": "image/jpeg" } }),
    () => new Response(Buffer.concat([JPEG, Buffer.alloc(3 * 1024 * 1024)]), { headers: { "Content-Type": "image/jpeg" } }),
    () => { throw new Error("offline"); },
  ];
  for (const [i, make] of badCases.entries()) {
    reply = make; upstream.length = 0;
    const res = await fetch(`${base}${IMG_PATH}?${i + 1}`);
    assert.equal(res.status, 502);
    assert.equal(res.headers.get("cache-control"), "no-store");
    await fetch(`${base}${IMG_PATH}?${i + 1}`);
    assert.equal(upstream.length, 2, "not cached");
  }

  // In-flight memory budget
  const release: Array<() => void> = [];
  const images = createCardImages({
    cacheBytes: 4 * 1024 * 1024,
    fetch: () => new Promise(resolve => release.push(() => resolve(new Response(JPEG, { headers: { "Content-Type": "image/jpeg" } })))),
  });
  const serve = (v: number) => {
    const out = { status: 0, headers: {} as Record<string, string> };
    const res = { setHeader: (k: string, val: string) => { out.headers[k] = val; }, writeHead: (s: number, h: Record<string, string>) => { out.status = s; Object.assign(out.headers, h); }, end: () => {} };
    return images.serve({ method: "GET" } as never, res as never, new URL(`http://x${IMG_PATH}?${v}`), "1").then(() => out);
  };
  const f1 = serve(1), f2 = serve(2);
  const full = await serve(3);
  assert.equal(full.status, 503);
  assert.equal(full.headers["Retry-After"], "1");
  const queued = serve(4), duplicate = serve(4);
  release[0]!();
  assert.equal((await f1).status, 200);
  release[1]!();
  release.at(-1)!();
  assert.equal((await f2).status, 200);
  assert.equal((await queued).status, 200, "a short burst waits for a free slot");
  assert.equal((await duplicate).status, 200);
  assert.equal(release.length, 3, "one upstream request for the queued image and none for the expired one");
});

// ---- Unknown client routes ----

test("an unknown page address gets the app with a 404 status while API paths stay JSON", async () => {
  const dist = mkdtempSync(join(tmpdir(), "dist-"));
  writeFileSync(join(dist, "index.html"), "<!doctype html><div id=root></div>");
  const pages = createApp(db, { mode: "local", webDist: dist, isApplicationPath: p => p === "/decks", resolveUiActor: () => OWNER });
  await new Promise<void>(r => pages.server.listen(0, "127.0.0.1", r));
  const origin = `http://127.0.0.1:${(pages.server.address() as { port: number }).port}`;
  try {
    for (const [path, status, type] of [["/decks", 200, "text/html"], ["/foo", 404, "text/html"], ["/api/foo", 404, "application/json"]] as const) {
      const res = await fetch(origin + path);
      assert.equal(res.status, status, path);
      assert.match(res.headers.get("content-type") ?? "", new RegExp(type), path);
    }
  } finally { await pages.close(); rmSync(dist, { recursive: true, force: true }); }
});
