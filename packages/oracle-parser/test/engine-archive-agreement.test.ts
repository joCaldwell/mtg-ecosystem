import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, homedir, tmpdir } from 'node:os';
import { join, relative } from 'node:path';
import { test, type TestContext } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { Worker } from 'node:worker_threads';
import type { CardNameSource } from '../src/card-names.ts';
import type { CardRecordSource, ReparseJob, ReparseResult } from './support/archive-reparse-worker.ts';

// The one honest check that fixture cards under packages/game-engine/tests/fixtures/
// agree with the current parser: every fixture row's status, hashes, faces, and
// printed evidence (when the locked Scryfall corpus is present) must match this
// parser. When a parser edit changes any fixture card, run:
//   node scripts/refresh-card-fixtures.ts
const repoRoot = fileURLToPath(new URL('../../../', import.meta.url));
const fixtures = new URL('../../game-engine/tests/fixtures/', import.meta.url);
const texts = new Map<string, string>();
const read = (name: string) => {
  let text = texts.get(name);
  if (text === undefined) texts.set(name, text = readFileSync(new URL(name, fixtures), 'utf8'));
  return text;
};
const fresh = (name: string) => readFileSync(new URL(name, fixtures), 'utf8');
const sha = (value: string | Buffer) => createHash('sha256').update(value).digest('hex');

const worker = new URL('./support/archive-reparse-worker.ts', import.meta.url);
const parserSources = fileURLToPath(new URL('../src/', import.meta.url));
const passes = new URL('../../../generated/check-cache/engine-archive-agreement.json', import.meta.url);
function fixtureFiles() {
  return ['', 'witness-only/'].map(base => ({
    base,
    cards: readdirSync(new URL(base + 'cards/', fixtures)).sort(),
  }));
}
const retained = fixtureFiles();

function lockedOraclePath(): string | null {
  try {
    const lock = JSON.parse(readFileSync(join(repoRoot, 'inputs.lock.json'), 'utf8')) as {
      inputs?: Record<string, { sha256?: string }>;
    };
    const entry = Object.entries(lock.inputs ?? {}).find(([k]) => k.startsWith('oracle-source-') && k.endsWith('.json'));
    const digest = entry?.[1]?.sha256;
    if (!digest) return null;
    const store = process.env.MTG_INPUT_STORE || join(homedir(), '.local/share/mtg-ecosystem/inputs');
    const path = join(store, 'sha256', digest);
    return existsSync(path) ? path : null;
  } catch {
    return null;
  }
}

function loadCorpusNames(fallback: CardNameSource[]): { names: CardNameSource[]; fullCorpus: boolean } {
  const oraclePath = lockedOraclePath();
  if (!oraclePath) return { names: fallback, fullCorpus: false };
  const raw = JSON.parse(readFileSync(oraclePath, 'utf8')) as Array<{
    name: string;
    layout: string;
    oracle_id?: string;
    card_faces?: Array<{ name: string; oracle_id?: string }>;
  }>;
  return {
    fullCorpus: true,
    names: raw.map(source => ({
      name: source.name,
      layout: source.layout,
      ...(source.oracle_id ? { oracle_id: source.oracle_id } : {}),
      ...(source.card_faces ? { card_faces: source.card_faces.map(f => ({ name: f.name, ...(f.oracle_id ? { oracle_id: f.oracle_id } : {}) })) } : {}),
    })),
  };
}

function inputKey(fixture: (name: string) => string, sets: typeof retained) {
  const hash = createHash('sha256').update(`node ${process.version}\0corpus:${lockedOraclePath() ? '1' : '0'}\0`);
  const add = (name: string, bytes: string | Buffer) => hash.update(`${name}\0${sha(bytes)}\0`);
  add('test', readFileSync(new URL(import.meta.url)));
  add('worker', readFileSync(worker));
  const parser = readdirSync(parserSources, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile())
    .map(entry => relative(parserSources, join(entry.parentPath, entry.name)))
    .sort();
  for (const name of parser) add(`src/${name}`, readFileSync(join(parserSources, name)));
  for (const { base, cards } of sets) {
    for (const name of cards.map(name => 'cards/' + name)) {
      add(base + name, fixture(base + name));
    }
  }
  return hash.digest('hex');
}

const NO_CACHE = 'MTG_ENGINE_GATE_NO_CACHE';
async function passOnce(t: TestContext, record: URL, key: string, rehash: () => string, check: () => Promise<void>) {
  if (process.env[NO_CACHE] === '1') return check();
  try {
    if (JSON.parse(readFileSync(record, 'utf8')).key === key) {
      t.diagnostic(`unchanged inputs ${key} passed before; reused`);
      return;
    }
  } catch { /* no usable record: run the check */ }
  await check();
  if (rehash() !== key) {
    t.diagnostic('inputs changed during the run; pass not recorded');
    return;
  }
  mkdirSync(new URL('.', record), { recursive: true });
  const temporary = `${fileURLToPath(record)}.${process.pid}`;
  writeFileSync(temporary, `${JSON.stringify({ key })}\n`);
  renameSync(temporary, record);
}

async function reparse(jobs: ReparseJob[], names: CardNameSource[]): Promise<ReparseResult[]> {
  const shards = Math.max(1, Math.min(8, Math.floor(availableParallelism() / 2), jobs.length));
  const results = await Promise.all(Array.from({ length: shards }, (_, shard) =>
    new Promise<ReparseResult[]>((resolve, reject) => {
      const thread = new Worker(worker, {
        workerData: { jobs: jobs.filter((_, index) => index % shards === shard), names },
      });
      thread.once('message', resolve);
      thread.once('error', reject);
      thread.once('exit', code => reject(new Error(`reparse worker exited ${code}`)));
    })));
  return jobs.map((_, index) => results[index % shards][Math.floor(index / shards)]);
}

function cacheSwitch(t: TestContext, value: string | undefined) {
  const saved = process.env[NO_CACHE];
  const set = (to: string | undefined) => to === undefined ? delete process.env[NO_CACHE] : (process.env[NO_CACHE] = to);
  set(value);
  t.after(() => set(saved));
}

test('a pass is recorded only for inputs unchanged across the run', async t => {
  cacheSwitch(t, undefined);
  const directory = mkdtempSync(join(tmpdir(), 'archive-pass-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const input = join(directory, 'input');
  const record = pathToFileURL(join(directory, 'record.json'));
  const inputHash = () => sha(readFileSync(input));
  let checks = 0;
  writeFileSync(input, 'failing state');
  await passOnce(t, record, inputHash(), inputHash, async () => { checks++; writeFileSync(input, 'fixed state'); });
  writeFileSync(input, 'failing state');
  await passOnce(t, record, inputHash(), inputHash, async () => { checks++; });
  assert.equal(checks, 2, 'the reverted state is checked again, not reused');
  await passOnce(t, record, inputHash(), inputHash, async () => { checks++; });
  assert.equal(checks, 2, 'a pass on unchanged inputs is reused');
});

test('MTG_ENGINE_GATE_NO_CACHE=1 always checks and reads and writes no record', async t => {
  cacheSwitch(t, '1');
  const directory = mkdtempSync(join(tmpdir(), 'archive-pass-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const record = pathToFileURL(join(directory, 'record.json'));
  const key = sha('state');
  let checks = 0;
  writeFileSync(record, `${JSON.stringify({ key })}\n`);
  await passOnce(t, record, key, () => key, async () => { checks++; });
  assert.equal(checks, 1, 'a matching record is not reused');
  rmSync(record);
  await passOnce(t, record, key, () => key, async () => { checks++; });
  assert.equal(checks, 2);
  assert.ok(!existsSync(record), 'a pass is not recorded');
});

test('retained fixture cards agree with the current parser', t =>
  passOnce(t, passes, inputKey(read, retained), () => inputKey(fresh, fixtureFiles()), agreement));

async function agreement() {
  const records = retained.flatMap(({ base, cards }) => {
    assert.ok(cards.length > 0);
    return cards.map(name => ({ file: `${base}cards/${name}`, name, raw: read(base + 'cards/' + name) }));
  });
  const jobs: ReparseJob[] = [];
  const expected: Array<{ file: string; record: Record<string, unknown> }> = [];
  const fallbackNames: CardNameSource[] = [];
  for (const { file, name, raw } of records) {
    const record = JSON.parse(raw) as Record<string, unknown> & {
      oracleIdentity: string;
      status: string;
      source: CardRecordSource & CardNameSource;
      sourceSha256: string;
      faces?: Array<{ sourceFaceIndex: number; status: string; result?: { abilities?: unknown } }>;
      astSha256?: string;
      printed?: { faces: unknown[] };
      printedSha256?: string;
    };
    fallbackNames.push(record.source);
    assert.equal(record.oracleIdentity + '.json', name);
    assert.equal(sha(JSON.stringify(record.source)), record.sourceSha256);
    for (const key of ['binding', 'bindingSha256', 'resolution', 'resolutionSha256'])
      assert.equal(Object.hasOwn(record, key), false, key);
    if (record.status === 'excluded') {
      assert.equal(Object.hasOwn(record, 'printed'), false);
      assert.equal(Object.hasOwn(record, 'printedSha256'), false);
      assert.equal(Object.hasOwn(record, 'astSha256'), false);
      continue;
    }
    assert.equal(sha(JSON.stringify(record.printed)), record.printedSha256);
    assert.equal(record.printed!.faces.length, record.faces!.length);
    if (record.status === 'parsed') {
      assert.ok(record.astSha256, file);
      assert.equal(sha(JSON.stringify(record.faces!.map(face => face.result!.abilities))), record.astSha256);
    } else {
      assert.equal(record.status, 'unsupported', file);
      assert.equal(Object.hasOwn(record, 'astSha256'), false, file);
    }
    jobs.push({ file, source: record.source });
    expected.push({ file, record });
  }
  const { names, fullCorpus } = loadCorpusNames(fallbackNames);
  const parsed = await reparse(jobs, names);
  for (let i = 0; i < jobs.length; i++) {
    const actual = parsed[i];
    const { file, record } = expected[i];
    const hint = 'run: sh scripts/engine-env.sh node scripts/refresh-card-fixtures.ts';
    assert.equal(actual.status, record.status, `${file}: status differs (${hint})`);
    assert.equal(actual.astSha256 ?? null, (record.astSha256 as string | undefined) ?? null, `${file}: astSha256 differs (${hint})`);
    assert.deepEqual(JSON.parse(actual.facesJson), record.faces, `${file}: parsed faces differ (${hint})`);
    if (fullCorpus) {
      assert.equal(actual.printedSha256, record.printedSha256, `${file}: printedSha256 differs (${hint})`);
      assert.deepEqual(JSON.parse(actual.printedJson), record.printed, `${file}: printed evidence differs (${hint})`);
    }
  }
}
