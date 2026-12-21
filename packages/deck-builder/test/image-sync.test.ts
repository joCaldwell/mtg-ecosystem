import { test } from "node:test";
import assert from "node:assert/strict";
import { gzipSync } from "node:zlib";
import { syncImages } from "../src/image-sync.ts";

const face = "front/a471b306-4941-4e46-a0cb-d92895c16f8a@1783907750";
const old = "grid/" + face.replace(/@.+$/, "@1");
const index = gzipSync(JSON.stringify([face]));

/** The stale version and an unrelated object both count against the cap. */
function bucket(bytes: number) {
  const keys = new Map([["catalog/game-faces.json.gz", index.length], [old, 10], ["other", bytes]]);
  return {
    keys,
    async list() { return [...keys].map(([Key, Size]) => ({ Key, Size })); },
    async read() { return index; },
    async upload(body: string | Buffer, key: string) { keys.set(key, body.length); },
    async remove(expired: string[]) { for (const key of expired) keys.delete(key); },
  };
}

test("image cap counts in-flight uploads and leaves prior objects intact on refusal", async () => {
  const store = bucket(15_000_000_000 - 10 - index.length - 5);
  await assert.rejects(syncImages(store, new Set([face]), undefined, async () => Buffer.alloc(5)));
  assert.deepEqual([...store.keys.keys()], ["catalog/game-faces.json.gz", old, "other", "grid/" + face]);
});

test("successful image sync prunes only stale keys, preserving pinned game faces", async () => {
  const store = bucket(1);
  const current = face.replace("front", "back");
  await syncImages(store, new Set([current]), undefined, async () => Buffer.alloc(5));
  assert.deepEqual(new Set(store.keys.keys()), new Set(["catalog/game-faces.json.gz", "other",
    "grid/" + current, "art/" + current, "grid/" + face, "art/" + face]));
});
