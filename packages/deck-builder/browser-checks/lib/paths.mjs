// Where the browser checks keep what they build. Every checkout shares one
// CHECKS_ROOT, so a built thing is named by what it was built from: checkouts
// with different code use different names, and checkouts with the same code
// share one. A build writes under a name only its own process uses, then
// renames; it never replaces or deletes a built thing another checkout may
// name, except one nobody has used for KEEP_MS. Readers get every path here.
//
// Left out of the seed's name: the Node and SQLite versions, installed
// node_modules beyond what the lockfile names, and the web build (each suite
// run builds its own).

import { createHash, randomBytes } from "node:crypto";
import { existsSync, linkSync, readFileSync, readdirSync, renameSync, rmSync, statSync, utimesSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const CHECKS_ROOT = resolve(process.env.CHECKS_ROOT ?? join(homedir(), ".cache", "deck-builder-browser-checks"));

const CHECKS = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const PKG = resolve(CHECKS, "..");
const SRC = join(PKG, "src");
const LOCK = resolve(PKG, "..", "..", "inputs.lock.json");

export const ORACLE = "oracle-source-6d478a565f622ff23d8373e31914fe5bcc141b521d5a2f4d23fcdfee90aa20f4.json";
export const DEFAULT_CARDS = "default-cards-20261208.jsonl";
/** Related token printings the default-cards pin lacks, as exact Scryfall records. */
export const RELATED = join(CHECKS, "fixtures", "related-token-printings.json");
export const CACHE = join(CHECKS_ROOT, "cache");
const SEEDS = join(CHECKS_ROOT, "seeds");
/** A built thing unused for this long is deleted by the next build of its kind. */
const KEEP_MS = 2 * 86_400_000;
/** What the card database is a function of, besides the two pins and RELATED. src/db.ts carries the schema version. */
const CARD_CODE = [
  ...["db", "sqlite", "ingest", "json-array", "token-catalog", "prices", "refresh", "scryfall"].map(m => join(SRC, `${m}.ts`)),
  join(CHECKS, "lib", "cards.ts"),
  join(CHECKS, "lib", "determinism.ts"),
];

export function lockedInputs() {
  return JSON.parse(readFileSync(LOCK, "utf8")).inputs;
}

function filesUnder(dir) {
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile())
    .map(entry => join(entry.parentPath, entry.name))
    .sort();
}

/** 16 hex characters of SHA-256 over `parts`, then each file's path in the package and bytes. */
function digest(parts, files) {
  const hash = createHash("sha256");
  for (const part of parts) hash.update(part).update("\0");
  for (const file of files) hash.update(relative(PKG, file)).update("\0").update(readFileSync(file)).update("\0");
  return hash.digest("hex").slice(0, 16);
}

function cardKey() {
  const lock = lockedInputs();
  return digest([lock[ORACLE].sha256, lock[DEFAULT_CARDS].sha256], [RELATED, ...CARD_CODE]);
}

/** The seed pair is a function of the card database, all of src/ (the build runs the capability layer) and its locked dependencies, its builders and its deck lists. */
function seedKey() {
  return digest([cardKey()], [
    ...filesUnder(SRC),
    join(PKG, "package-lock.json"),
    join(CHECKS, "seed.ts"),
    join(CHECKS, "seed-long-notes.ts"),
    ...filesUnder(join(CHECKS, "fixtures", "decks")),
    ...filesUnder(join(PKG, "test", "fixtures", "moxfield")),
  ]);
}

/** Marks a built thing used now, so no build deletes it for KEEP_MS. */
function touch(path) {
  const now = new Date();
  try { utimesSync(path, now, now); } catch (error) { if (error.code !== "ENOENT") throw error; }
}

/** This checkout's card database (lib/cards.ts builds it), marked used if it exists. */
export function cardDatabasePath() {
  const path = join(CACHE, `cards-${cardKey()}.db`);
  touch(path);
  return path;
}

/** This checkout's seed pair (seed.ts builds both at once), marked used if it exists. */
export function seedPaths() {
  const dir = join(SEEDS, seedKey());
  touch(dir);
  return {
    dir,
    default: join(dir, "seed", "seed.db"),
    longNotes: join(dir, "long-notes", "seed.db"),
    coverage: join(dir, "long-notes", "coverage.json"),
  };
}

/** A name beside `path` that only this process writes. */
export function privateName(path) {
  return `${path}.${process.pid}-${randomBytes(4).toString("hex")}.partial`;
}

/**
 * Puts a finished private build at `target` unless a build of the same name
 * got there first, in which case that one stays and this one is discarded:
 * both builds succeed. A file is linked, never renamed over, so neither path
 * replaces anything.
 */
export function publish(partial, target) {
  try {
    if (statSync(partial).isDirectory()) renameSync(partial, target);
    else linkSync(partial, target);
  } catch (error) {
    if (!["EEXIST", "ENOTEMPTY"].includes(error.code) || !existsSync(target)) throw error;
  }
  rmSync(partial, { recursive: true, force: true });
  touch(target);
}

/** Deletes `dir`'s entries matching `pattern`, other than `keep`, unused for KEEP_MS. */
function prune(dir, pattern, keep) {
  const cutoff = Date.now() - KEEP_MS;
  for (const name of existsSync(dir) ? readdirSync(dir) : []) {
    if (!pattern.test(name) || name === keep) continue;
    const path = join(dir, name);
    try {
      if (statSync(path).mtimeMs < cutoff) rmSync(path, { recursive: true, force: true });
    } catch (error) { if (error.code !== "ENOENT") throw error; }
  }
}

export function pruneCardDatabases(keep) {
  prune(CACHE, /^cards-[0-9a-f]{16}\.db(\.\d+-[0-9a-f]{8}\.partial(-wal|-shm|-journal)?)?$/, keep);
}

export function pruneSeeds(keep) {
  prune(SEEDS, /^[0-9a-f]{16}(\.\d+-[0-9a-f]{8}\.partial)?$/, keep);
}

export function pruneWebBuilds(keep) {
  prune(join(CHECKS_ROOT, "build"), /^web-[0-9a-f]{16}(\.\d+-[0-9a-f]{8}\.partial)?$/, keep);
}
