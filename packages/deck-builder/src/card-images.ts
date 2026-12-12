/** Own-origin card images. The product serves exact Scryfall card images from
 * its own origin so a player's browser never tells a third party which cards
 * it is looking at, such as the private cards in a live game's hand. Only the
 * exact cards.scryfall.io image path shapes below are fetched; this is not a
 * general proxy.
 *
 * Image sizes and paths: https://scryfall.com/docs/api/images
 * "The direct file origins located at *.scryfall.io do not have rate limits"
 * and Scryfall asks clients to cache what they download for at least 24 hours:
 * https://scryfall.com/docs/api/rate-limits
 */
import type { IncomingMessage, ServerResponse } from "node:http";

export const CARD_IMAGE_ROUTE = "/api/card-images/";
const UUID = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
// size/face/first hex/second hex/scryfall id.jpg, the directories repeating the
// id's first two characters as Scryfall lays them out.
const PATH = new RegExp(`^(small|normal|large)/(front|back)/([0-9a-f])/([0-9a-f])/(${UUID})\\.jpg$`);
// Scryfall's cache-busting version: a bare integer query, kept in the key.
const VERSION = /^(?:\?\d{1,12})?$/;
const USER_AGENT = "mtg-ecosystem-deckbuilder/0.1";
const MAX_IMAGE_BYTES = 2 * 1024 * 1024;
const TIMEOUT_MS = 10_000;
// Give a burst of table images a chance to use the next free download
// slots before making the browser back off and retry.
const QUEUE_WAIT_MS = 500;
const MAX_WAITING = 64;

/** The exact Scryfall image a route path names, or null for any other path. */
export function cardImageSource(pathname: string, search: string): string | null {
  if (!pathname.startsWith(CARD_IMAGE_ROUTE) || !VERSION.test(search)) return null;
  const rest = pathname.slice(CARD_IMAGE_ROUTE.length);
  const match = PATH.exec(rest);
  if (!match || match[3] !== match[5]![0] || match[4] !== match[5]![1]) return null;
  return `https://cards.scryfall.io/${rest}${search}`;
}

type Fetch = (input: string, init: RequestInit) => Promise<Response>;
export interface CardImageOptions {
  fetch?: Fetch;
  /** Memory budget: cached bytes plus a full-size reservation for every
   * download in flight. Least recently used out first. */
  cacheBytes?: number;
}

/** Why an image was not served: no valid upstream JPEG, or no room to fetch one now. */
export type CardImageMiss = "unavailable" | "busy";

export function createCardImages({ fetch: get = fetch, cacheBytes = 64 * 1024 * 1024 }: CardImageOptions = {}) {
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
  async function load(source: string): Promise<Buffer | CardImageMiss> {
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
  async function image(account: string, source: string): Promise<Buffer | CardImageMiss> {
    const key = `${account}\n${source}`;
    const hit = cache.get(key);
    if (hit) { cache.delete(key); cache.set(key, hit); return hit; }
    const flight = pending.get(key);
    if (flight) return flight;
    const request = load(source);
    pending.set(key, request);
    try {
      const bytes = await request;
      if (typeof bytes !== "string") remember(key, bytes);
      return bytes;
    } finally {
      pending.delete(key);
    }
  }
  /** Serves GET/HEAD for a card image route to one signed-in account. The
   * caller authenticates and rate-limits first; nothing here touches the
   * database. */
  async function serve(req: IncomingMessage, res: ServerResponse, url: URL, account: string): Promise<void> {
    const source = cardImageSource(url.pathname, url.search);
    const fail = (status: number, error: string) => {
      res.writeHead(status, { "Content-Type": "application/json", "Cache-Control": "no-store" });
      res.end(JSON.stringify({ error }));
    };
    if (req.method !== "GET" && req.method !== "HEAD") return fail(405, "Card images are read-only");
    if (!source) return fail(404, "Card image not found");
    const bytes = await image(account, source);
    if (bytes === "busy") { res.setHeader("Retry-After", "1"); return fail(503, "Card images are busy"); }
    if (bytes === "unavailable") return fail(502, "Card image unavailable");
    // no-store: a browser cache would keep which hand cards a player saw
    // after sign-out (docs/game-client.md: no private cache). The page's own
    // image elements cover one session.
    res.writeHead(200, {
      "Content-Type": "image/jpeg", "Content-Length": String(bytes.length),
      "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff",
      "Cross-Origin-Resource-Policy": "same-origin",
    });
    res.end(req.method === "HEAD" ? undefined : bytes);
  }
  return { serve, cardImageSource };
}
