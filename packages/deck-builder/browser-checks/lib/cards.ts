// The card database every browser-check seed starts from, built only from the
// inputs.lock.json pins and tracked code: the Oracle Cards snapshot through
// ingestFromFile, then prices and the token catalog from the default-cards
// file through stagePrintings (src/refresh.ts), the staging the app's own
// refresh runs. No database is a source and nothing is downloaded.
//
// Pins resolve through scripts/lib/inputs.ts, as scripts/build-paper-evidence.ts
// does. The default-cards file is Scryfall's JSONL bulk file, unzipped
// (https://scryfall.com/docs/api/bulk-data); the Oracle snapshot is a JSON array.

import { createReadStream, existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { basename } from "node:path";
import { inputPath } from "../../../../scripts/lib/inputs.ts";
import type { TokenPrinting } from "../../src/token-catalog.ts";
import { installSqliteClock } from "./determinism.ts";
import { CACHE, DEFAULT_CARDS, ORACLE, RELATED, cardDatabasePath, lockedInputs, privateName, publish, pruneCardDatabases } from "./paths.mjs";

interface Pin { sha256: string; origin: string; updatedAt?: string }

/** The stored file for a pin, or an error that says how to put it back. */
function pinned(name: string, pin: Pin): string {
  try {
    return inputPath(name);
  } catch (error) {
    // scripts/inputs.py input_path: "<name>: missing from <store>" is the only missing-pin error.
    const said = String((error as { stderr?: unknown }).stderr ?? (error as Error).message);
    if (!said.includes(`${name}: missing from `)) throw error;
    const how = /^https:\/\/.*\.gz$/.test(pin.origin)
      ? `Download ${pin.origin}, unzip it, then run`
      : `It has no download (${pin.origin}); import its exact bytes (SHA-256 ${pin.sha256}) with`;
    throw new Error(`Locked input ${name} is not in the input store. ${how}: python3 scripts/inputs.py import --name ${name} <file>`);
  }
}

/** Builds (or reuses) this checkout's card database under CACHE (lib/paths.mjs names it) and returns its path. */
export async function cardDatabase(): Promise<string> {
  const lock = lockedInputs() as Record<string, Pin>;
  const target = cardDatabasePath();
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

  const { openDb } = await import("../../src/db.ts");
  const { ingestFromFile } = await import("../../src/ingest.ts");
  const { stagePrintings } = await import("../../src/refresh.ts");
  const { jsonLines } = await import("../../src/scryfall.ts");
  mkdirSync(CACHE, { recursive: true });
  const tmp = privateName(target);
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
  } catch (error) {
    db.close();
    for (const ext of ["", "-wal", "-shm", "-journal"]) rmSync(tmp + ext, { force: true });
    throw error;
  }
  db.close();
  for (const ext of ["-wal", "-shm"]) rmSync(tmp + ext, { force: true });
  publish(tmp, target);
  pruneCardDatabases(basename(target));
  return target;
}
