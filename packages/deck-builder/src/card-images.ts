/** Only the offline sync populates the bucket. Filling a miss on demand
 * would reveal earlier private requests through subsequent response times.
 * The browser uses our origin for both catalog hits and server-side fallback.
 *
 * Image sizes and paths: https://scryfall.com/docs/api/images
 * "The direct file origins located at *.scryfall.io do not have rate limits"
 * and Scryfall asks clients to cache what they download for at least 24 hours:
 * https://scryfall.com/docs/api/rate-limits
 */
import { catalogFace } from "./printings.ts";
import type { IncomingMessage, ServerResponse } from "node:http";
import { gunzipSync } from "node:zlib";
import { CARD_IMAGE_ROUTE, FACE, MANAGED, scryfallImage, validWebp } from "./image-source.ts";
import { PIN, selectedFaces } from "./image-sync.ts";
import { s3Store } from "./s3-store.ts";
import type { Database } from "./sqlite.ts";
import { profileWithheld } from "./safety.ts";

const USER_AGENT = "mtg-ecosystem-deckbuilder/0.1";
const MAX_IMAGE_BYTES = 2 * 1024 * 1024;
const TIMEOUT_MS = 10_000;
// Give a burst of table images a chance to use the next free download
// slots before making the browser back off and retry.
const QUEUE_WAIT_MS = 500;
const MAX_WAITING = 64;

type Store = Pick<Awaited<ReturnType<typeof s3Store>>, "read" | "close">;
type Gate = <T>(work: () => T) => Promise<T>;
type Offered = (account: number, source: string) => boolean;

function published(db: Database, source: string, printing: string) {
  const matches = db.prepare(`SELECT u.id FROM users u JOIN cards c
    ON (u.avatar_oracle_id = c.oracle_id AND u.avatar_printing_id = ? AND u.avatar_art_crop = ? AND trim(u.avatar_artist) <> '')
    OR (u.banner_oracle_id = c.oracle_id AND u.banner_printing_id = ? AND u.banner_art_crop = ? AND trim(u.banner_artist) <> '')
    WHERE u.id > 0 AND u.deleted_at IS NULL`).all(printing, source, printing, source) as { id: number }[];
  return matches.some(row => !profileWithheld(db, row.id));
}

function imageCatalog(db: Database, gate: Gate, offered: Offered, store: Promise<Store | null>) {
  let revisionQuery: ReturnType<Database["prepare"]> | undefined;
  let current: Set<string> | undefined, revision: string | null | undefined, loading: Promise<Set<string>> | undefined;
  let pins: Set<string> | undefined, refresh: Promise<void> | undefined, expires = 0;
  const currentRevision = () => ((revisionQuery ??= db.prepare(
    "SELECT group_concat(value, '/' ORDER BY key) revision FROM meta WHERE key IN ('last_ingest','tokens_as_of','token_catalog_version')",
  )).get() as { revision: string | null }).revision;
  async function gameFaces() {
    const bucket = await store;
    if (!bucket) return new Set<string>();
    const data = gunzipSync(await bucket.read(PIN), { maxOutputLength: 8 * 1024 * 1024 });
    const faces: unknown = JSON.parse(data.toString());
    if (!Array.isArray(faces) || !faces.every(f => typeof f === "string" && FACE.test(f))) throw Error("Invalid game face index");
    return new Set<string>(faces);
  }

  return async (key: string, account: number | null) => {
    const face = key.slice(key.indexOf("/") + 1);
    // Avoid queueing concurrent image requests behind the write gate once
    // selectedFaces is warm; a single-row read on meta detects ingest/token
    // updates immediately, and concurrent refreshes share one gated load.
    let faces: Set<string>;
    if (!loading && current && revision === currentRevision()) {
      faces = current;
    } else {
      loading ??= gate(() => {
        const latest = currentRevision();
        if (!current || revision !== latest) {
          current = selectedFaces(db);
          revision = latest;
        }
        return current;
      }).finally(() => { loading = undefined; });
      faces = await loading;
    }
    if (faces.has(face)) return "store";
    // Only the first read waits. A reseed replaces the last validated
    // catalog atomically, and a transient failure keeps that catalog usable.
    if (!refresh && Date.now() >= expires) {
      refresh = gameFaces().then(faces => {
        pins = faces;
        expires = Date.now() + 3600_000;
      }, () => { expires = Date.now() + 60_000; }).finally(() => { refresh = undefined; });
    }
    if (!pins) await refresh;
    if (pins?.has(face)) return "store";
    if (await gate(() => catalogFace(db, face))) return "fallback";
    if (!key.startsWith("art/front/")) return null;
    const source = scryfallImage(key, false);
    const printing = face.slice("front/".length, face.indexOf("@"));
    if ((account !== null && offered(account, source)) || await gate(() => published(db, source, printing))) return "fallback";
    return null;
  };
}

type Fetch = (input: string, init: RequestInit) => Promise<Response>;
export interface CardImageOptions {
  fetch?: Fetch;
  store?: Store;
  /** Memory budget: cached bytes plus a full-size reservation for every
   * download in flight. Least recently used out first. */
  cacheBytes?: number;
}

/** Why an image was not served: no valid upstream image, or no room to fetch one now. */
export type CardImageMiss = "unavailable" | "busy";

export function createCardImages(db: Database, gate: Gate, offered: Offered,
  { fetch: get = fetch, cacheBytes = 64 * 1024 * 1024, store }: CardImageOptions = {}) {
  const bucket = store ? Promise.resolve(store) : process.env.CARD_IMAGES_S3_BUCKET
    ? s3Store("CARD_IMAGES").catch(() => null) : Promise.resolve(null);
  const admit = imageCatalog(db, gate, offered, bucket);
  // Keyed by account and source, never by source alone. A shared entry would
  // answer fast for a card another player just looked at, so response timing
  // would tell one account which private cards another holds. Per-account
  // keys cost repeat downloads of public cards across players, which
  // Scryfall's file origin allows (no rate limits), and stay within the same
  // total budget. In-flight downloads are shared on the same key for the same
  // reason.
  const cache = new Map<string, Buffer>();
  const pending = new Map<string, Promise<Buffer | CardImageMiss>>();
  const waiting = new Set<() => void>();
  // Bytes held: cached images plus MAX_IMAGE_BYTES for each download in
  // flight, so concurrent downloads can never take memory past cacheBytes.
  let held = 0;
  function evictTo(limit: number) {
    while (held > limit && cache.size) {
      const [oldest, value] = cache.entries().next().value!;
      cache.delete(oldest); held -= value.length;
    }
  }
  function remember(key: string, bytes: Buffer) {
    if (cache.has(key)) return;
    evictTo(cacheBytes - bytes.length);
    if (held + bytes.length > cacheBytes) return;
    cache.set(key, bytes); held += bytes.length;
  }
  async function download(source: string): Promise<Buffer | null> {
    // Nothing identifying the viewer goes upstream: no cookies, referrer or
    // forwarded headers, only the application's own User-Agent.
    const res = await get(source, {
      headers: { "User-Agent": USER_AGENT, Accept: "image/jpeg" },
      redirect: "error", credentials: "omit", referrerPolicy: "no-referrer",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (res.status !== 200 || res.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase() !== "image/jpeg" || !res.body) {
      await res.body?.cancel(); return null;
    }
    const declared = Number(res.headers.get("content-length") ?? 0);
    if (declared > MAX_IMAGE_BYTES) { await res.body.cancel(); return null; }
    const chunks: Uint8Array[] = []; let size = 0;
    for await (const chunk of res.body as unknown as AsyncIterable<Uint8Array>) {
      size += chunk.length;
      if (size > MAX_IMAGE_BYTES) return null;
      chunks.push(chunk);
    }
    // A JPEG starts with its SOI marker; anything else is not served as one.
    const bytes = Buffer.concat(chunks);
    return bytes.length > 2 && bytes[0] === 0xff && bytes[1] === 0xd8 ? bytes : null;
  }
  async function load(source: string, object: string | null): Promise<Buffer | CardImageMiss> {
    evictTo(cacheBytes - MAX_IMAGE_BYTES);
    if (held + MAX_IMAGE_BYTES <= cacheBytes) held += MAX_IMAGE_BYTES;
    else {
      if (cacheBytes < MAX_IMAGE_BYTES || waiting.size >= MAX_WAITING) return "busy";
      const granted = await new Promise<boolean>(resolve => {
        const admit = () => { clearTimeout(timer); resolve(true); };
        const timer = setTimeout(() => { waiting.delete(admit); resolve(false); }, QUEUE_WAIT_MS);
        waiting.add(admit);
      });
      if (!granted) return "busy";
    }
    try {
      if (object) {
        const store = await bucket;
        const data = await store?.read(object, MAX_IMAGE_BYTES).catch(() => null);
        if (data && data.length <= MAX_IMAGE_BYTES && validWebp(data)) return data;
      }
      return await download(source) ?? "unavailable";
    } catch {
      return "unavailable";
    } finally {
      // Hand the full reservation directly to the oldest waiter. A new
      // request cannot take it before the waiting download resumes.
      const next = waiting.values().next().value;
      if (next) { waiting.delete(next); next(); }
      else held -= MAX_IMAGE_BYTES;
    }
  }
  async function image(account: string, source: string, object: string | null): Promise<Buffer | CardImageMiss> {
    const key = `${account}\n${source}`;
    const hit = cache.get(key);
    if (hit) { cache.delete(key); cache.set(key, hit); return hit; }
    const flight = pending.get(key);
    if (flight) return flight;
    const request = load(source, object);
    pending.set(key, request);
    try {
      const bytes = await request;
      if (typeof bytes !== "string") remember(key, bytes);
      return bytes;
    } finally {
      pending.delete(key);
    }
  }
  async function serve(req: IncomingMessage, res: ServerResponse, url: URL, viewer: number | null): Promise<void> {
    const fail = (status: number, error: string) => {
      res.writeHead(status, { "Content-Type": "application/json", "Cache-Control": "no-store" });
      res.end(JSON.stringify({ error }));
    };
    if (req.method !== "GET" && req.method !== "HEAD") return fail(405, "Card images are read-only");
    const path = url.pathname.slice(CARD_IMAGE_ROUTE.length);
    const scope = path.split("/", 1)[0];
    const key = path.slice(scope.length + 1);
    if (scope === "private" && viewer === null) return fail(401, "Sign in is required");
    if ((scope !== "private" && scope !== "public") || url.search || !MANAGED.test(key))
      return fail(404, "Card image not found");
    const from = await admit(key, scope === "private" ? viewer : null);
    if (!from) return fail(404, "Card image not found");
    const bytes = await image(scope + "/" + (viewer ?? "anonymous"), scryfallImage(key, false), from === "store" ? key : null);
    if (bytes === "busy") { res.setHeader("Retry-After", "1"); return fail(503, "Card images are busy"); }
    if (bytes === "unavailable") return fail(502, "Card image unavailable");
    // no-store: a browser cache would keep which hand cards a player saw
    // after sign-out (docs/game-client.md: no private cache). The page's own
    // image elements cover one session.
    res.writeHead(200, {
      "Content-Type": bytes[0] === 0xff ? "image/jpeg" : "image/webp", "Content-Length": String(bytes.length),
      "Cache-Control": scope === "public" ? "public, max-age=31536000, immutable" : "no-store",
      "X-Content-Type-Options": "nosniff",
      "Cross-Origin-Resource-Policy": "same-origin",
    });
    res.end(req.method === "HEAD" ? undefined : bytes);
  }
  return { serve, async close() { (await bucket)?.close(); } };
}
