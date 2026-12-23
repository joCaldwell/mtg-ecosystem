import { test } from "node:test";
import assert from "node:assert/strict";
import { gzipSync } from "node:zlib";
import { ingestCards } from "../src/ingest.ts";
import { selectedFaces, syncImages } from "../src/image-sync.ts";
import { stageTokenCatalog } from "../src/token-catalog.ts";
import { FIXTURES } from "./fixtures.ts";
import { testDb } from "./helpers.ts";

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

test("a two-faced token's back is served beside its front", () => {
  const db = testDb(), catalog = stageTokenCatalog(db), id = face.slice(6), url = (side: string) => ({ normal: `https://cards.scryfall.io/normal/${side}/a/4/${id.replace("@", ".jpg?")}` });
  const maker = { ...FIXTURES[0]!, oracle_id: "maker", all_parts: [{ id: "t", component: "token", name: "Incubator // Phyrexian", type_line: "Token" }] };
  ingestCards(db, [...FIXTURES, maker]);
  for (const card of [...FIXTURES, maker].map((c) => ({ ...c, id: c.oracle_id }))) catalog.add(card);
  catalog.add({ id: "t", oracle_id: "t", name: "Incubator // Phyrexian", layout: "double_faced_token", type_line: "Token // Token",
    card_faces: [{ name: "Incubator", image_uris: url("front") }, { name: "Phyrexian", image_uris: url("back") }] });
  catalog.finish("2026-12-23");
  assert.deepEqual([...selectedFaces(db)], [`back/${id}`, face]);
});
