// The card database every browser-check seed starts from, built only from the
// inputs.lock.json pins and tracked code: the Oracle Cards snapshot through
// ingestFromFile, then prices and the token catalog from the default-cards
// file through stagePrintings (src/refresh.ts), the staging the app's own
// refresh runs. No database is a source and nothing is downloaded.
//
// Pins resolve through scripts/lib/inputs.ts, as scripts/build-paper-evidence.ts
// does. The default-cards file is Scryfall's JSONL bulk file, unzipped
// (https://scryfall.com/docs/api/bulk-data); the Oracle snapshot is a JSON array.

import { createHash } from "node:crypto";
import { createReadStream, existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { inputPath } from "../../../../scripts/lib/inputs.ts";
import type { TokenPrinting } from "../../src/token-catalog.ts";
import { installSqliteClock } from "./determinism.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const SRC = resolve(HERE, "..", "..", "src");
const LOCK = resolve(HERE, "..", "..", "..", "..", "inputs.lock.json");
const ORACLE = "oracle-source-f8cb9da28e34b01dbd72504f059e012bda62db7d332acd2e3b43e75570e92738.json";
const DEFAULT_CARDS = "default-cards-20261010.jsonl";
/** Related token printings the default-cards pin lacks, as exact Scryfall records. */
export const RELATED = resolve(HERE, "..", "fixtures", "related-token-printings.json");
/** Everything the card database is a function of, besides the pins and RELATED. */
const CODE = [
  ...["db", "sqlite", "ingest", "json-array", "token-catalog", "prices", "refresh", "scryfall"].map(m => join(SRC, `${m}.ts`)),
  fileURLToPath(import.meta.url),
  join(HERE, "determinism.ts"),
];

interface Pin { sha256: string; origin: string; updatedAt?: string }

/** The stored file for a pin, or an error that says how to put it back. */
function pinned(name: string, pin: Pin): string {
  try {
    return inputPath(name);
  } catch {
    const how = /^https:\/\/.*\.gz$/.test(pin.origin)
      ? `Download ${pin.origin}, unzip it, then run`
      : `It has no download (${pin.origin}); import its exact bytes (SHA-256 ${pin.sha256}) with`;
    throw new Error(`Locked input ${name} is not in the input store. ${how}: python3 scripts/inputs.py import --name ${name} <file>`);
  }
}

/** Builds (or reuses) cache/cards-<key>.db under `cacheDir` and returns its path. */
export async function cardDatabase(cacheDir: string): Promise<string> {
  const lock = JSON.parse(readFileSync(LOCK, "utf8")).inputs as Record<string, Pin>;
  const { SCHEMA_VERSION, openDb } = await import("../../src/db.ts");
  const key = createHash("sha256");
  for (const part of [lock[ORACLE].sha256, lock[DEFAULT_CARDS].sha256, String(SCHEMA_VERSION)]) key.update(part).update("\0");
  for (const file of [RELATED, ...CODE]) key.update(readFileSync(file)).update("\0");
  const name = `cards-${key.digest("hex").slice(0, 16)}.db`;
  const target = join(cacheDir, name);
  if (existsSync(target)) return target;

  const oracle = pinned(ORACLE, lock[ORACLE]);
  const printings = pinned(DEFAULT_CARDS, lock[DEFAULT_CARDS]);
  const asOf = lock[DEFAULT_CARDS].updatedAt;
  if (!asOf) throw new Error(`inputs.lock.json gives ${DEFAULT_CARDS} no updatedAt`);
  const related = new Map((JSON.parse(readFileSync(RELATED, "utf8")).cards as TokenPrinting[]).map(card => [card.id, card]));
  async function* lookup(ids: string[]): AsyncGenerator<TokenPrinting> {
    const missing = ids.filter(id => !related.has(id));
    const unused = [...related.keys()].filter(id => !ids.includes(id));
    if (missing.length || unused.length)
      throw new Error(`${RELATED} must hold exactly the related token printings the pins lack: ` +
        `add ${missing.join(", ") || "none"} (from https://api.scryfall.com/cards/<id>), drop ${unused.join(", ") || "none"}`);
    for (const id of ids) yield related.get(id)!;
  }

  const { ingestFromFile } = await import("../../src/ingest.ts");
  const { stagePrintings } = await import("../../src/refresh.ts");
  const { jsonLines } = await import("../../src/scryfall.ts");
  mkdirSync(cacheDir, { recursive: true });
  const tmp = target + ".partial";
  for (const ext of ["", "-wal", "-shm"]) rmSync(tmp + ext, { force: true });
  const db = openDb(tmp);
  try {
    installSqliteClock(db as any);
    // Rows the first migration made carry the real clock; give them the fixed one.
    for (const { name: table } of db.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").all() as { name: string }[])
      for (const col of db.prepare(`PRAGMA table_info("${table}")`).all() as { name: string; dflt_value: string | null }[])
        if (col.dflt_value === "datetime('now')") db.exec(`UPDATE "${table}" SET "${col.name}" = datetime('now')`);
    await ingestFromFile(db, oracle);
    await stagePrintings(db, jsonLines(createReadStream(printings)) as AsyncIterable<any>, lookup, asOf);
    // Rollback journal, so a read-only reader of the cache leaves no -wal or -shm beside it.
    db.exec("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE");
  } finally { db.close(); }
  for (const ext of ["-wal", "-shm"]) rmSync(tmp + ext, { force: true });
  renameSync(tmp, target);
  // Only this builder's own earlier outputs are replaced.
  for (const old of readdirSync(cacheDir)) if (/^cards-[0-9a-f]{16}\.db$/.test(old) && old !== name) rmSync(join(cacheDir, old));
  return target;
}
