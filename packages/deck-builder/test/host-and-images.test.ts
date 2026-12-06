import assert from "node:assert/strict";
import test, { after } from "node:test";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createApp } from "../src/app.ts";
import { cardImageSource, createCardImages } from "../src/card-images.ts";
import { createHost } from "../src/host.ts";
import { OWNER } from "./actors.ts";
import { testDb } from "./helpers.ts";

// ---- Standalone application port (no game source / SDK / generated artifacts) ----

test("standalone public deck host starts without game source, SDK or generated artifacts", () => {
  const directory = mkdtempSync(join(tmpdir(), "standalone-deck-host-"));
  const source = fileURLToPath(new URL("../", import.meta.url));
  try {
    for (const path of ["src", "package.json", "node_modules"]) symlinkSync(join(source, path), join(directory, path));
    mkdirSync(join(directory, "private"), { mode: 0o700 });
    writeFileSync(join(directory, "probe.mjs"), `import assert from 'node:assert/strict';
import { createHost } from './src/host.ts';
const host = await createHost({ mode: 'local', port: 0, databasePath: new URL('./private/decks.sqlite', import.meta.url).pathname, dataDirectory: new URL('./private/', import.meta.url).pathname, backgroundJobs: false });
try { const { port } = await host.start(); const response = await fetch('http://127.0.0.1:'+port+'/api/decks'); assert.equal(response.status,200); assert.deepEqual(await response.json(), []); } finally { await host.close(); }\n`);
    execFileSync(process.execPath, [
      "--permission",
      `--allow-fs-read=${directory}`,
      `--allow-fs-read=${join(source, "src")}`,
      `--allow-fs-read=${join(source, "package.json")}`,
      `--allow-fs-read=${join(source, "node_modules")}`,
      `--allow-fs-write=${directory}`,
      "--allow-net",
      "probe.mjs",
    ], { cwd: directory, encoding: "utf8", timeout: 15_000, stdio: ["ignore", "pipe", "pipe"] });
  } finally { rmSync(directory, { recursive: true, force: true }); }
});

// ---- Public host lifecycle and lease cleanup ----

async function hostFixture() {
  const directory = await mkdtemp(join(tmpdir(), "multiverse-host-"));
  const webDist = join(directory, "web"); await mkdir(webDist);
  await writeFile(join(webDist, "index.html"), "<!doctype html><title>Host fixture</title>");
  return { directory, options: { webDist, databasePath: join(directory, "account.db"), dataDirectory: join(directory, "data"), backgroundJobs: false, isApplicationPath: (path: string) => path === "/" || path === "/product-fixture", mode: "local" as const, port: 0 } };
}

test("public host serves bundle/API and releases database lease on close, EADDRINUSE or startup abort", { timeout: 5_000 }, async () => {
  const { directory, options } = await hostFixture();
  const busy = createServer(); await new Promise<void>(r => busy.listen(0, "127.0.0.1", r));
  try {
    const host = await createHost(options);
    const first = await host.start(); assert.deepEqual(await host.start(), first);
    const origin = `http://127.0.0.1:${first.port}`;
    assert.equal((await fetch(origin + "/api/session").then(r => r.json())).mode, "local");
    assert.match(await fetch(origin + "/product-fixture").then(r => r.text()), /Host fixture/);
    assert.equal((await fetch(origin + "/play")).status, 404);
    await host.close(); await host.close();

    // EADDRINUSE releases lease
    const busyAddr = busy.address(); assert.ok(busyAddr && typeof busyAddr !== "string");
    const failing = await createHost({ ...options, port: busyAddr.port });
    await assert.rejects(failing.start(), /EADDRINUSE/);

    // Close during startup settles both callers and releases lease
    const aborting = await createHost(options);
    const starting = aborting.start(), closed = aborting.close();
    await Promise.all([assert.rejects(starting, /host is closed/), closed]);
    assert.equal(aborting.server.listening, false);

    const successor = await createHost(options);
    await successor.start(); await successor.close();
  } finally {
    await new Promise<void>(r => busy.close(() => r()));
    await rm(directory, { recursive: true, force: true });
  }
});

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
  release.forEach(r => r());
  assert.equal((await f1).status, 200); assert.equal((await f2).status, 200);
  const afterFree = serve(4);
  release.at(-1)!();
  assert.equal((await afterFree).status, 200, "request succeeds once in-flight budget frees");
});
