import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, tmpdir } from 'node:os';
import { join, relative } from 'node:path';
import { test, type TestContext } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { Worker } from 'node:worker_threads';
import type { CardNameSource } from '../src/card-names.ts';
import type { ReparseJob } from './support/archive-reparse-worker.ts';

// The one honest check that fixture cards under packages/game-engine/tests/fixtures/
// agree with the current parser: every card's record hashes and parsed abilities
// must match this parser. When a parser edit changes a fixture card, run:
//   node scripts/refresh-card-fixtures.ts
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

function inputKey(fixture: (name: string) => string, sets: typeof retained) {
  const hash = createHash('sha256').update(`node ${process.version}\0`);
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

async function reparse(jobs: ReparseJob[], names: CardNameSource[]) {
  const shards = Math.max(1, Math.min(8, Math.floor(availableParallelism() / 2), jobs.length));
  const results = await Promise.all(Array.from({ length: shards }, (_, shard) =>
    new Promise<(string | null)[]>((resolve, reject) => {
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
    return cards.map(name => ({ name, raw: read(base + 'cards/' + name) }));
  });
  const jobs: ReparseJob[] = [];
  const archived: unknown[] = [];
  const names: CardNameSource[] = [];
  for (const { name, raw } of records) {
    const record = JSON.parse(raw);
    names.push(record.source);
    assert.equal(record.oracleIdentity + '.json', name);
    if (record.status !== 'excluded') {
      assert.equal(sha(JSON.stringify(record.printed)), record.printedSha256);
      assert.equal(record.printed.faces.length, record.faces.length);
    } else {
      assert.equal(Object.hasOwn(record, 'printed'), false);
      assert.equal(Object.hasOwn(record, 'printedSha256'), false);
    }
    assert.equal(sha(JSON.stringify(record.source)), record.sourceSha256);
    for (const key of ['binding', 'bindingSha256', 'resolution', 'resolutionSha256'])
      assert.equal(Object.hasOwn(record, key), false, key);
    if (record.astSha256 != null) {
      assert.equal(sha(JSON.stringify(record.faces.map((face: any) => face.result.abilities))), record.astSha256);
    }
    if (record.status !== 'parsed') continue;
    assert.ok(record.astSha256, name);
    const faces = record.source.card_faces ?? [record.source];
    assert.equal(record.faces.length, faces.length, record.source.name);
    for (const [index, face] of faces.entries()) {
      assert.equal(record.faces[index].sourceFaceIndex, index, face.name);
      jobs.push({ name: face.name, text: face.oracle_text, layout: record.source.layout,
        typeLine: face.type_line ?? record.source.type_line });
      archived.push(record.faces[index].result.abilities);
    }
  }
  const parsed = await reparse(jobs, names);
  for (const [index, job] of jobs.entries()) {
    const abilities = parsed[index];
    assert.ok(abilities !== null, `${job.name}: parser no longer parses fixture card (run: node scripts/refresh-card-fixtures.ts)`);
    assert.deepEqual(JSON.parse(abilities), archived[index],
      `${job.name}: fixture AST is out of date (run: node scripts/refresh-card-fixtures.ts)`);
  }
}
