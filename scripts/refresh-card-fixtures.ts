// Fast per-card fixture refresher and witness extractor (~1.5s for all ~900 cards).
//
//   node scripts/refresh-card-fixtures.ts              reparse stale cards in fixtures/{,witness-only/}cards/
//   node scripts/refresh-card-fixtures.ts --check      fail if any fixture card is stale
//   node scripts/refresh-card-fixtures.ts --add [--witness-only] NAME_OR_ORACLE_ID...
//                                                      add new card fixtures directly from locked oracle-source
import fs from "node:fs";
import { availableParallelism } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { isMainThread, parentPort, Worker, workerData } from "node:worker_threads";
import { buildCardNameCatalog, type CardNameSource } from "../packages/oracle-parser/src/card-names.ts";
import { archiveCardRow } from "./archive-parser.ts";
import { frozenSource } from "./lib/inputs.ts";
import { loadPaperEvidence, paperExclusion } from "./lib/paper-evidence.ts";
import { readCards, type ScryfallCard } from "./lib/scryfall.ts";
import { identity, sha256 } from "./validate-parser.ts";

const ROOT = fileURLToPath(new URL("../", import.meta.url));
const FIXTURES = path.join(ROOT, "packages/game-engine/tests/fixtures");
const CARD_DIRS = [path.join(FIXTURES, "cards"), path.join(FIXTURES, "witness-only/cards")];

interface RefreshJob {
  file: string;
  sourceIndex: number;
  source: ScryfallCard;
  excludedReason?: string;
}

function formatRow(source: ScryfallCard, sourceIndex: number, cardNames: ReturnType<typeof buildCardNameCatalog>, excludedReason?: string): string {
  const row = archiveCardRow(source, sourceIndex, cardNames, excludedReason);
  if (row.record.status === "excluded") return `${JSON.stringify(row.record)}\n`;
  const printedJson = JSON.stringify(row.printed);
  const recordJson = JSON.stringify(row.record);
  return `${recordJson.slice(0, -1)},"printed":${printedJson},"printedSha256":${JSON.stringify(sha256(printedJson))}}\n`;
}

if (!isMainThread && workerData?.kind === "refresh-fixtures") {
  const { jobs, names } = workerData as { jobs: RefreshJob[]; names: CardNameSource[] };
  const cardNames = buildCardNameCatalog(names);
  parentPort!.postMessage(jobs.map(job => ({
    file: job.file,
    line: formatRow(job.source, job.sourceIndex, cardNames, job.excludedReason),
  })));
}

async function runWorkers(jobs: RefreshJob[], names: CardNameSource[]): Promise<{ file: string; line: string }[]> {
  const shards = Math.max(1, Math.min(8, Math.floor(availableParallelism() / 2), jobs.length));
  if (shards <= 1 || jobs.length < 16) {
    const cardNames = buildCardNameCatalog(names);
    return jobs.map(job => ({ file: job.file, line: formatRow(job.source, job.sourceIndex, cardNames, job.excludedReason) }));
  }
  const buckets: RefreshJob[][] = Array.from({ length: shards }, () => []);
  for (let i = 0; i < jobs.length; i++) buckets[i % shards].push(jobs[i]);
  const workerUrl = new URL(import.meta.url);
  const results = await Promise.all(buckets.map(shard =>
    new Promise<{ file: string; line: string }[]>((resolve, reject) => {
      const worker = new Worker(workerUrl, { workerData: { kind: "refresh-fixtures", jobs: shard, names } });
      worker.once("message", resolve);
      worker.once("error", reject);
      worker.once("exit", code => { if (code !== 0) reject(new Error(`worker exited ${code}`)); });
    })));
  return results.flat();
}

function loadCorpusNames(fallback: CardNameSource[]): { names: CardNameSource[]; cards?: ScryfallCard[] } {
  try {
    const cards = readCards(fs.readFileSync(frozenSource("oracle")));
    const names: CardNameSource[] = cards.map(source => ({
      name: source.name,
      layout: source.layout,
      ...(source.oracle_id ? { oracle_id: source.oracle_id } : {}),
      ...(source.card_faces ? { card_faces: source.card_faces.map(f => ({ name: f.name, ...(f.oracle_id ? { oracle_id: f.oracle_id } : {}) })) } : {}),
    }));
    return { names, cards };
  } catch {
    return { names: fallback };
  }
}

async function addCards(selectors: string[], witnessOnly: boolean): Promise<void> {
  if (!selectors.length) throw new Error("--add requires at least one card name or Oracle ID");
  const cards = readCards(fs.readFileSync(frozenSource("oracle")));
  const evidence = loadPaperEvidence();
  const cardNames = buildCardNameCatalog(cards);
  const targetDir = witnessOnly ? CARD_DIRS[1] : CARD_DIRS[0];
  fs.mkdirSync(targetDir, { recursive: true });
  const existing = new Set(CARD_DIRS.flatMap(dir => fs.existsSync(dir) ? fs.readdirSync(dir) : []));
  const seen = new Set<string>();
  const matched = new Map<string, { index: number; card: ScryfallCard; excluded?: string }>();
  const hits = new Map(selectors.map(s => [s, 0]));
  for (let i = 0; i < cards.length; i++) {
    const card = cards[i];
    const id = identity(card);
    const excluded = paperExclusion(card, evidence) ?? (seen.has(id) ? "duplicate" : undefined);
    if (!excluded) seen.add(id);
    for (const selector of selectors) {
      if (selector === id || selector === card.name) {
        hits.set(selector, (hits.get(selector) ?? 0) + 1);
        matched.set(id, { index: i, card, excluded });
      }
    }
  }
  for (const [selector, count] of hits) {
    if (count !== 1) throw new Error(`selector ${JSON.stringify(selector)}: expected 1 card, found ${count}`);
  }
  let added = 0;
  for (const [id, { index, card, excluded }] of matched) {
    const file = `${id}.json`;
    if (existing.has(file)) {
      console.log(`already present: ${card.name} (${id})`);
      continue;
    }
    const line = formatRow(card, index, cardNames, excluded);
    fs.writeFileSync(path.join(targetDir, file), line);
    console.log(`added: ${card.name} -> ${path.relative(ROOT, path.join(targetDir, file))}`);
    added++;
  }
  console.log(`added ${added} fixture card(s)`);
}

async function refreshAll(checkOnly: boolean): Promise<void> {
  const jobs: RefreshJob[] = [];
  const originals = new Map<string, string>();
  const fallbackNames: CardNameSource[] = [];
  for (const dir of CARD_DIRS) {
    if (!fs.existsSync(dir)) continue;
    for (const name of fs.readdirSync(dir).filter(f => f.endsWith(".json")).sort()) {
      const file = path.join(dir, name);
      const raw = fs.readFileSync(file, "utf8");
      const record = JSON.parse(raw);
      originals.set(file, raw);
      fallbackNames.push(record.source);
      jobs.push({
        file,
        sourceIndex: record.sourceIndex,
        source: record.source,
        excludedReason: record.status === "excluded" ? record.reason : undefined,
      });
    }
  }
  const { names } = loadCorpusNames(fallbackNames);
  const results = await runWorkers(jobs, names);
  const changed: string[] = [];
  for (const { file, line } of results) {
    if (originals.get(file) !== line) {
      changed.push(path.relative(ROOT, file));
      if (!checkOnly) fs.writeFileSync(file, line);
    }
  }
  if (checkOnly) {
    if (changed.length) {
      console.error(`${changed.length} fixture card(s) are out of date; run: node scripts/refresh-card-fixtures.ts`);
      for (const f of changed.slice(0, 10)) console.error(`  ${f}`);
      process.exitCode = 1;
    } else {
      console.log(`all ${jobs.length} fixture cards match the current parser`);
    }
  } else {
    console.log(`refreshed ${changed.length} of ${jobs.length} fixture cards`);
  }
}

if (isMainThread && process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  if (args.includes("--add")) {
    const witnessOnly = args.includes("--witness-only");
    const selectors = args.filter(a => a !== "--add" && a !== "--witness-only");
    addCards(selectors, witnessOnly).catch(err => { console.error(err.message); process.exitCode = 1; });
  } else {
    refreshAll(args.includes("--check")).catch(err => { console.error(err.message); process.exitCode = 1; });
  }
}
