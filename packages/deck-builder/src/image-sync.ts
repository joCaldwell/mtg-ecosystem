import { setTimeout as delay } from "node:timers/promises";
import { gzipSync, gunzipSync } from "node:zlib";
import type { Database } from "./sqlite.ts";
import { logging } from "./logging.ts";
import { s3Store } from "./s3-store.ts";
import { tokenStatus } from "./token-catalog.ts";

const KINDS = ["grid", "art"] as const;
const PIN = "catalog/game-faces.json.gz";
const HARD_CAP = 15_000_000_000;
const SEED_CAP = 10_000_000_000;
const MAX_IMAGE = 2 * 1024 * 1024;
const UUID = "[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}";
const NORMAL = new RegExp(`^https://cards\\.scryfall\\.io/normal/(front|back)/([a-f0-9])/([a-f0-9])/(${UUID})\\.jpg\\?(\\d{1,12})$`);
const FACE = new RegExp(`^(front|back)/(${UUID})@(\\d{1,12})$`);
const MANAGED = new RegExp(`^(grid|art)/(front|back)/${UUID}@\\d{1,12}$`);

// https://scryfall.com/docs/api/images — the bulk grid and art WebPs share
// the normal JPEG's printing, face, sharding and timestamp. Never fetch a
// catalog-supplied origin or follow redirects.
export function imageFace(normal: string): string {
  const m = NORMAL.exec(normal);
  if (!m || m[4][0] !== m[2] || m[4][1] !== m[3]) throw new Error("Invalid Scryfall image");
  return `${m[1]}/${m[4]}@${m[5]}`;
}

export function catalogFaces(db: Database) {
  if (!tokenStatus(db).ready) throw new Error("Refresh the token catalog first");
  const faces = new Set<string>();
  const cards = db.prepare("SELECT layout, image_normal FROM cards WHERE retired = 0");
  for (const row of cards.iterate() as Iterable<{ layout: string; image_normal: string }>) {
    const face = imageFace(row.image_normal);
    faces.add(face);
    // Split, adventure and flip cards share a single image. Related tokens
    // use only the selected printing's front, including double-faced tokens.
    if (row.layout === "transform" || row.layout === "modal_dfc") faces.add(face.replace(/^front\//, "back/"));
  }
  if (!faces.size) throw new Error("Empty card catalog");
  const tokens = db.prepare("SELECT json_extract(facts_json,'$.image_normal') image FROM token_catalog");
  for (const row of tokens.iterate() as Iterable<{ image: string }>) faces.add(imageFace(row.image));
  return faces;
}

async function download(key: string) {
  const [kind, face, printing] = key.split("/");
  const [id, version] = printing.split("@");
  const url = `https://cards.scryfall.io/${kind}/${face}/${id[0]}/${id[1]}/${id}.webp?${version}`;
  for (let attempt = 0; ; attempt++) {
    try {
      const res = await fetch(url, {
        headers: { "User-Agent": "mtg-ecosystem-deckbuilder/0.1", Accept: "image/webp" },
        redirect: "error", signal: AbortSignal.timeout(15_000),
      });
      if (res.status !== 200 || res.headers.get("content-type")?.split(";")[0] !== "image/webp" || !res.body) {
        await res.body?.cancel();
        throw new Error("Unavailable WebP");
      }
      const chunks: Uint8Array[] = [];
      let size = 0;
      for await (const chunk of res.body as unknown as AsyncIterable<Uint8Array>) {
        size += chunk.length;
        if (size > MAX_IMAGE) throw new Error("Oversized image");
        chunks.push(chunk);
      }
      const data = Buffer.concat(chunks);
      // https://developers.google.com/speed/webp/docs/riff_container
      if (data.toString("ascii", 0, 4) !== "RIFF" || data.toString("ascii", 8, 12) !== "WEBP" ||
          data.readUInt32LE(4) + 8 !== size) throw new Error("Invalid WebP");
      return data;
    } catch {
      if (attempt === 3) {
        logging.event("image_download_failed", { level: "error", key });
        throw new Error("Image download failed");
      }
      await delay(1000 * 2 ** attempt);
    }
  }
}

type Store = Pick<Awaited<ReturnType<typeof s3Store>>, "list" | "read" | "upload" | "remove">;
type Seed = { pinned: Set<string>; dryRun: boolean };

/** One writer under the refresh lock, or an offline workstation seed.
 * Publish the game selection only after its images exist. Without it the
 * scheduled job cannot accidentally perform the first fill from Railway. */
export async function syncImages(store: Store, catalog: Set<string>, seed?: Seed, get = download) {
  const existing = new Map<string, number>();
  let bytes = 0;
  for (const { Key, Size } of await store.list()) {
    if (!Key || Size == null || !Number.isSafeInteger(Size) || Size < 0) throw new Error("Incomplete bucket inventory");
    existing.set(Key, Size);
    bytes += Size;
  }
  const oldPin = existing.has(PIN) ? await store.read(PIN) : null;
  if (!seed && !oldPin) throw new Error("Workstation seed required");
  const pinned: string[] = seed ? [...seed.pinned].sort() : JSON.parse(gunzipSync(oldPin!).toString());
  if (!Array.isArray(pinned) || !pinned.length || !catalog.size) throw new Error("Empty image selection");
  const index = seed ? gzipSync(JSON.stringify(pinned)) : null;
  const publish = index && !index.equals(oldPin ?? Buffer.alloc(0)) ? index : null;
  const desired = new Set<string>();
  for (const face of [...catalog, ...pinned]) {
    if (!FACE.test(face)) throw new Error("Invalid face");
    for (const kind of KINDS) desired.add(`${kind}/${face}`);
  }
  const stale = [...existing.keys()].filter(k => MANAGED.test(k) && !desired.has(k));
  const missing = [...desired].filter(k => !existing.has(k));
  const limit = seed ? SEED_CAP : HARD_CAP;
  logging.event("image_plan", { grid: desired.size / 2, art: desired.size / 2, missing: missing.length,
    stale: stale.length, stored_bytes: bytes, index_upload_bytes: publish?.length ?? 0, limit_bytes: limit });
  if (seed?.dryRun) {
    // Bulk records have no byte lengths. Sample evenly across faces instead
    // of downloading the whole catalog twice. The cap never uses estimates.
    let estimate = publish?.length ?? 0;
    for (const kind of KINDS) {
      const keys = missing.filter(key => key.startsWith(kind + "/"));
      const n = Math.min(keys.length, 16);
      let sample = 0;
      for (let i = 0; i < n; i++) {
        const data = await get(keys[Math.floor(i * keys.length / n)]).catch(() => null);
        if (!data) {
          logging.event("image_estimate", { planned_bytes: null, reason: "sample_unavailable", max_upload_bytes: Math.max(0, limit - bytes) });
          return;
        }
        sample += data.length;
      }
      if (n) estimate += Math.round(sample * keys.length / n);
    }
    logging.event("image_estimate", { planned_bytes: estimate });
    return;
  }

  function reserve(size: number) {
    if (bytes + size > limit) {
      logging.event("image_cap_refused", { level: "error", bytes, size, limit });
      throw new Error("Image storage cap reached");
    }
    bytes += size;
  }
  // Count stale objects and the replacement index until the whole run
  // succeeds. Reserve each exact body synchronously before dispatching a PUT.
  reserve(publish?.length ?? 0);
  let next = 0, uploaded = 0, stopped = false;
  // One download per worker, overlapping only its preceding S3 write.
  async function worker() {
    let writing: Promise<void> | undefined;
    try {
      while (!stopped && next < missing.length) {
        const key = missing[next++];
        const [fetchResult, putResult] = await Promise.allSettled([get(key), writing]);
        if (putResult.status === "rejected") throw putResult.reason;
        if (fetchResult.status === "rejected") throw fetchResult.reason;
        if (stopped) return;
        const data = fetchResult.value;
        reserve(data.length);
        writing = store.upload(data, key, "image/webp").then(() => {
          if (++uploaded % 1000 === 0) logging.event("image_progress", { uploaded, bytes });
        });
      }
      await writing;
    } catch (error) { stopped = true; throw error; }
  }
  const results = await Promise.allSettled(Array.from({ length: 8 }, worker));
  const failure = results.find(r => r.status === "rejected");
  if (failure) throw failure.reason;
  if (publish) await store.upload(publish, PIN, "application/gzip", true);
  if (stale.length) await store.remove(stale);
}
