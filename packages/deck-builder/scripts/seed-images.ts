// Workstation only. Never open the operator's or the service's database.
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { frozenSource } from "../../../scripts/lib/inputs.ts";
import { readJsonArray } from "../src/json-array.ts";
import type { ScryfallCard } from "../src/ingest.ts";
import { s3Store } from "../src/s3-store.ts";

async function seed(dir: string) {
  const args = process.argv.slice(2);
  if (args.length !== 1 || !["--dry-run", "--upload"].includes(args[0])) throw new Error("Choose --dry-run or --upload");
  const dryRun = args[0] === "--dry-run";
  const { toRow } = await import("../src/ingest.ts");
  const { catalogFaces, imageFace, syncImages } = await import("../src/image-sync.ts");
  const pinned = new Set<string>();
  for await (const source of readJsonArray(frozenSource("oracle"))) {
    const card = source as ScryfallCard;
    if (!toRow(card)) continue;
    // Same printings and shared-face fallback as game-server/tools/client-artifacts.ts.
    for (const face of card.card_faces ?? [card]) {
      const images = face.image_uris ?? card.image_uris;
      const key = imageFace(images?.normal);
      if (key) pinned.add(key);
    }
  }
  const { openDb } = await import("../src/db.ts");
  const { refreshCardData } = await import("../src/refresh.ts");
  const db = openDb(join(dir, "catalog.db"));
  try {
    await refreshCardData(db);
    const catalog = catalogFaces(db);
    // Only this bucket's credentials, captured in memory. Never inherit the
    // production service environment or print CLI/SDK errors.
    const creds = JSON.parse(execFileSync("railway", ["bucket", "credentials", "--bucket",
      "98ef2608-9469-464e-92a8-aebadc573fb3", "--environment", "production", "--json"],
      { encoding: "utf8", stdio: "pipe" }));
    process.env.CARD_IMAGES_S3_ENDPOINT = creds.endpoint;
    process.env.CARD_IMAGES_S3_BUCKET = creds.bucketName;
    process.env.CARD_IMAGES_S3_ACCESS_KEY = creds.accessKeyId;
    process.env.CARD_IMAGES_S3_SECRET_KEY = creds.secretAccessKey;
    const store = await s3Store("CARD_IMAGES");
    try {
      console.log({ pinned: pinned.size, catalog: catalog.size });
      await syncImages(store, catalog, { pinned, dryRun });
    } finally {
      try {
        const objects = await store.list();
        for (const kind of ["grid", "art", "total"]) {
          const rows = kind === "total" ? objects : objects.filter(row => row.Key!.startsWith(kind + "/"));
          const bytes = rows.reduce((sum, row) => sum + row.Size!, 0);
          console.log({ kind, objects: rows.length, gb: bytes / 1e9, average_bytes: rows.length ? bytes / rows.length : null });
        }
      } finally { store.close(); }
    }
  } finally { db.close(); }
}
const scratch = mkdtempSync(join(tmpdir(), "card-images-"));
process.env.DECKBUILDER_DATA = scratch;
seed(scratch).finally(() => rmSync(scratch, { recursive: true, force: true })).catch(() => {
  console.error("Image seed failed. Check the locked inputs, Railway link, sync lock and upstream availability.");
  process.exitCode = 1;
});
