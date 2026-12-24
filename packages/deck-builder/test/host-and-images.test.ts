import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { get as httpGet } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test, { after } from "node:test";
import { brotliCompressSync, brotliDecompressSync, gunzipSync, gzipSync } from "node:zlib";
import { createApp } from "../src/app.ts";
import { PIN } from "../src/image-sync.ts";
import { createCardImages } from "../src/card-images.ts";
import { OWNER } from "./actors.ts";
import { testDb } from "./helpers.ts";
// ---- Public host lifecycle and lease cleanup ----

// ---- Card image proxy (privacy, caching, bounded JPEG validation, memory budget) ----

const ID = "09ac862f-0a51-44dd-b86f-9412b8218b13";
const IMG_PATH = `/api/card-images/private/grid/front/${ID}@1791578423`;
const WEBP = Buffer.from("UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA", "base64");
const reads: string[] = [];
const JPEG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 4]);

const upstream: Array<{ url: string; init: RequestInit }> = [];
let reply: () => Response = () => new Response(JPEG, { headers: { "Content-Type": "image/jpeg" } });
const db = testDb();
db.prepare("UPDATE cards SET image_normal = ? WHERE oracle_id='id-forest'").run(`https://cards.scryfall.io/normal/front/0/9/${ID}.jpg?1791578423`);
let signedIn = true, actorId = OWNER.user_id;
const app = createApp(db, {
  mode: "local",
  resolveUiActor: () => (signedIn ? { ...OWNER, user_id: actorId } : null),
  cardImages: { store: {
    async read(key) {
      reads.push(key);
      if (key === PIN) return gzipSync(JSON.stringify([`front/${ID}@1791578424`]));
      if (key.startsWith("art/")) return WEBP;
      throw Error("Missing");
    },
    close() {},
  }, fetch: async (url, init) => { upstream.push({ url, init }); return reply(); } },
});
await new Promise<void>(r => app.server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${(app.server.address() as { port: number }).port}`;
after(async () => { await app.close(); db.close(); });

test("only exact catalog images reach the bucket and public art is immutable", async () => {
  signedIn = false;
  const path = IMG_PATH.replace("private/grid", "public/art");
  const res = await fetch(base + path);
  assert.equal(res.headers.get("cache-control"), "public, max-age=31536000, immutable");
  assert.equal(res.headers.get("content-type"), "image/webp");
  assert.deepEqual(Buffer.from(await res.arrayBuffer()), WEBP);
  for (const other of [path + "0", path + "?x=1", path.replace("front", "back"), path.replace(ID, ID.toUpperCase()), "/api/card-images/public/catalog/sync.lock"])
    assert.equal((await fetch(base + other)).status, 404);
  assert.deepEqual(reads.filter(k => !k.startsWith("catalog/")), [`art/front/${ID}@1791578423`]);
  assert.equal(upstream.length, 0);
  assert.equal((await fetch(base + IMG_PATH)).status, 401);
  signedIn = true;
  const privateArt = path.replace("/public/", "/private/");
  assert.equal((await fetch(base + privateArt)).headers.get("cache-control"), "no-store");
  assert.equal(reads.filter(k => k.startsWith("art/")).length, 2, "public bytes never warm the private cache");
  // A game pin also in the printing index still has a WebP in the bucket.
  db.prepare("INSERT INTO printing_catalog VALUES (?, 'id-forest', 'TEST', '1', 1791578424, NULL, '{}')").run(ID);
  const pinned = await fetch(base + path.replace("1791578423", "1791578424"));
  assert.equal(pinned.headers.get("content-type"), "image/webp");
});

test("a bucket miss falls back per account with bounded downloads and no private browser cache", async () => {
  upstream.length = 0;
  const first = await fetch(`${base}${IMG_PATH}`);
  assert.equal(first.status, 200);
  assert.equal(reads.at(-1), `grid/front/${ID}@1791578423`);
  assert.equal(first.headers.get("content-type"), "image/jpeg");
  assert.equal(first.headers.get("cache-control"), "no-store");
  assert.equal(first.headers.get("x-content-type-options"), "nosniff");
  assert.deepEqual(Buffer.from(await first.arrayBuffer()), JPEG);
  assert.equal(upstream[0]!.url, `https://cards.scryfall.io/normal/front/0/9/${ID}.jpg?1791578423`);
  assert.equal(upstream[0]!.init.redirect, "error");
  assert.ok(new Headers(upstream[0]!.init.headers).get("user-agent"));
  assert.equal(new Headers(upstream[0]!.init.headers).get("cookie"), null);
  const head = await fetch(`${base}${IMG_PATH}`, { method: "HEAD" });
  assert.equal(head.status, 200);
  assert.equal(head.headers.get("content-length"), String(JPEG.length));
  assert.equal(upstream.length, 1, "cached for same account");
  actorId = 99;
  assert.equal((await fetch(`${base}${IMG_PATH}`)).status, 200);
  assert.equal(upstream.length, 2, "isolated cache for other account");
  actorId = OWNER.user_id;
  signedIn = false; assert.equal((await fetch(`${base}${IMG_PATH}`)).status, 401); signedIn = true;
  assert.equal((await fetch(`${base}${IMG_PATH}`, { method: "POST" })).status, 405);

  const badCases: Array<() => Response> = [
    () => new Response("<html>", { headers: { "Content-Type": "text/html" } }),
    () => new Response("not a jpeg", { headers: { "Content-Type": "image/jpeg" } }),
    () => new Response(JPEG, { status: 404, headers: { "Content-Type": "image/jpeg" } }),
    () => new Response(Buffer.concat([JPEG, Buffer.alloc(3 * 1024 * 1024)]), { headers: { "Content-Type": "image/jpeg" } }),
    () => { throw new Error("offline"); },
  ];
  for (const [i, make] of badCases.entries()) {
    actorId = 100 + i; reply = make; upstream.length = 0;
    const res = await fetch(`${base}${IMG_PATH}`);
    assert.equal(res.status, 502);
    assert.equal(res.headers.get("cache-control"), "no-store");
    await fetch(`${base}${IMG_PATH}`);
    assert.equal(upstream.length, 2, "not cached");
  }

  // In-flight memory budget
  const release: Array<() => void> = [];
  const images = createCardImages(db, async work => work(), () => false, {
    cacheBytes: 4 * 1024 * 1024,
    fetch: () => new Promise(resolve => release.push(() => resolve(new Response(JPEG, { headers: { "Content-Type": "image/jpeg" } })))),
  });
  const serve = (v: number) => {
    const out = { status: 0, headers: {} as Record<string, string> };
    const res = { setHeader: (k: string, val: string) => { out.headers[k] = val; }, writeHead: (s: number, h: Record<string, string>) => { out.status = s; Object.assign(out.headers, h); }, end: () => {} };
    return images.serve({ method: "GET" } as never, res as never, new URL(`http://x${IMG_PATH}`), v).then(() => out);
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

test("immutable assets negotiate pre-compressed br/gz, refuse raw siblings, and serve images across catalog refreshes", async () => {
  const dist = mkdtempSync(join(tmpdir(), "dist-"));
  mkdirSync(join(dist, "assets"));
  const body = Buffer.from("export const payload = " + JSON.stringify("x".repeat(4096)) + ";\n");
  writeFileSync(join(dist, "assets", "chunk.js"), body);
  writeFileSync(join(dist, "assets", "chunk.js.br"), brotliCompressSync(body));
  writeFileSync(join(dist, "assets", "chunk.js.gz"), gzipSync(body));
  const pages = createApp(db, { mode: "local", webDist: dist, resolveUiActor: () => OWNER });
  await new Promise<void>(r => pages.server.listen(0, "127.0.0.1", r));
  const port = (pages.server.address() as { port: number }).port;
  const rawGet = (path: string, acceptEncoding?: string) => new Promise<{ status: number; headers: Record<string, string | string[] | undefined>; body: Buffer }>((resolve, reject) => {
    const req = httpGet({ host: "127.0.0.1", port, path, headers: acceptEncoding ? { "Accept-Encoding": acceptEncoding } : {} }, res => {
      const chunks: Buffer[] = [];
      res.on("data", c => chunks.push(c));
      res.on("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers, body: Buffer.concat(chunks) }));
    });
    req.on("error", reject);
  });
  try {
    const br = await rawGet("/assets/chunk.js", "gzip, deflate, br");
    assert.equal(br.headers["content-encoding"], "br");
    assert.equal(br.headers.vary, "Accept-Encoding");
    assert.deepEqual(brotliDecompressSync(br.body), body);
    const gz = await rawGet("/assets/chunk.js", "br;q=0, gzip");
    assert.equal(gz.headers["content-encoding"], "gzip");
    assert.deepEqual(gunzipSync(gz.body), body);
    const plain = await rawGet("/assets/chunk.js", "identity");
    assert.equal(plain.headers["content-encoding"], undefined);
    assert.deepEqual(plain.body, body);
    assert.equal((await rawGet("/assets/chunk.js.br", "br")).status, 404);
  } finally { await pages.close(); rmSync(dist, { recursive: true, force: true }); }

  const images = createCardImages(db, async work => work(), () => false, {
    fetch: async () => new Response(JPEG, { headers: { "Content-Type": "image/jpeg" } }),
  });
  const call = () => {
    let status = 0;
    const res = { setHeader() {}, writeHead(s: number) { status = s; }, end() {} };
    return images.serve({ method: "GET" } as never, res as never, new URL(`http://x${IMG_PATH}`), 1).then(() => status);
  };
  assert.equal(await call(), 200);
  assert.equal(await call(), 200);
  db.prepare("INSERT INTO meta (key, value) VALUES ('last_ingest', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value").run("2026-12-12T00:00:00Z");
  assert.equal(await call(), 200);
});
