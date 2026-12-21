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

// The engine retains exact archived records as Card IR sources. Their archive
// headers, record hashes and parsed abilities must agree with this parser.
const fixtures = new URL('../../game-engine/tests/fixtures/', import.meta.url);
const texts = new Map<string, string>();
const read = (name: string) => {
  let text = texts.get(name);
  if (text === undefined) texts.set(name, text = readFileSync(new URL(name, fixtures), 'utf8'));
  return text;
};
const fresh = (name: string) => readFileSync(new URL(name, fixtures), 'utf8');
const sha = (value: string | Buffer) => createHash('sha256').update(value).digest('hex');

// A pass is a pure function of the files hashed here: this test and its worker,
// the parser (src imports only node: builtins and reads no files), Node and
// every fixture the test reads. An identical key reuses the recorded pass;
// delete the deletable generated/ cache to force a full run. The key is taken
// again after the run, with fixtures read fresh (the memo pins the bytes the
// assertions see), and a pass is recorded only if both keys agree.
const worker = new URL('./support/archive-reparse-worker.ts', import.meta.url);
const parserSources = fileURLToPath(new URL('../src/', import.meta.url));
const passes = new URL('../../../generated/check-cache/engine-archive-agreement.json', import.meta.url);
function fixtureFiles() {
  return ['', 'witness-only/'].map(base => ({
    base,
    pins: readdirSync(new URL(base + 'provenance/', fixtures)).sort(),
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
  for (const { base, pins, cards } of sets) {
    const archives = JSON.parse(fixture(base + 'accepted-archives.json'));
    for (const name of ['provenance.json', 'accepted-archives.json',
      ...archives.map((archive: { manifest_file: string }) => archive.manifest_file),
      ...pins.map(name => 'provenance/' + name), ...cards.map(name => 'cards/' + name)]) {
      add(base + name, fixture(base + name));
    }
  }
  return hash.digest('hex');
}

// Runs `check` unless `record` holds `key`; records a pass only when `rehash`
// still yields `key`, so an edit made during the run (and later reverted)
// cannot stamp a state the check never saw. The final pre-merge gate sets
// MTG_ENGINE_GATE_NO_CACHE=1: then it always checks and reads and writes no record.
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

// Reparse in interleaved shards; parsing ~1,400 faces is ~6 s on one thread.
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

// Sets the switch for one test, whatever the gate running these tests set.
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
  // A fix lands while the check runs on the failing state, then is reverted.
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

test('retained archive hashes agree with JavaScript and source parser', t =>
  passOnce(t, passes, inputKey(read, retained), () => inputKey(fresh, fixtureFiles()), agreement));

async function agreement() {
  const provenance = JSON.parse(read('provenance.json'));
  const archives = JSON.parse(read('accepted-archives.json'));
  assert.equal(archives.length, 1);
  const [archive] = archives;
  const raw = read(archive.manifest_file);
  const header = JSON.parse(raw);
  assert.equal(archive.cut, 'r7');
  assert.equal(sha(raw.trimEnd()), archive.manifest_sha256);
  assert.match(archive.parser_revision, /^[0-9a-f]{40}$/);
  assert.equal(header.schemaVersion, 5);
  assert.equal(header.cut, archive.cut);
  assert.deepEqual(Object.keys(header.parser), ['sourceSha256']);
  assert.equal(header.rules.sha256, provenance.rules_sha256);
  assert.equal(header.printed.schemaVersion, 1);
  assert.equal(header.printed.schemaSha256, archive.r6.printed_schema_sha256);
  assert.equal(header.printed.vocabularySha256, archive.r6.printed_vocabulary_sha256);
  assert.equal(header.printed.generatorSha256, archive.r6.printed_generator_sha256);
  assert.equal(header.printed.recordsSha256, archive.r6.printed_records_sha256);
  assert.equal(header.nameCatalog.sha256, archive.r6.name_catalog_sha256);
  assert.equal(header.nameCatalog.names, archive.r6.name_catalog_names);
  assert.equal(header.inputRecords, archive.r6.input_records);
  assert.equal(header.corpus.canonicalRecordsSha256, archive.r6.canonical_records_sha256);
  assert.deepEqual(Object.keys(header), ['recordType', 'artifactKind', 'schemaVersion', 'executable', 'corpus',
    'paperEvidence', 'parser', 'rules', 'scope', 'inputRecords', 'excluded', 'cardsChecked', 'cardsOk',
    'linesChecked', 'linesOk', 'cut', 'printed', 'nameCatalog', 'printedSummary', 'baseline']);
  assert.deepEqual(Object.keys(header.rules), ['edition', 'url', 'sha256']);
  assert.deepEqual(Object.keys(header.baseline), ['cut', 'manifestSha256', 'fileSha256']);
  assert.deepEqual(header.baseline, archive.baseline);
  assert.equal(header.parser.sourceSha256, archive.parser_source_sha256);
  assert.equal(header.corpus.sha256, archive.corpus_sha256);
  const records = retained.flatMap(({ base, pins, cards }) => {
    assert.deepEqual(JSON.parse(read(base + 'provenance.json')), provenance);
    assert.deepEqual(JSON.parse(read(base + 'accepted-archives.json')), archives);
    assert.equal(read(base + archive.manifest_file), raw);
    assert.ok(pins.length > 0);
    assert.deepEqual(pins, cards);
    return pins.map(name => {
      const witness = JSON.parse(read(base + 'provenance/' + name));
      assert.equal(name, witness.oracle_id + '.json');
      assert.equal(witness.file, 'cards/' + name);
      return { base, witness };
    });
  });
  const migrated = new Set([
    '26e4b49e-77e7-41d9-94c5-924669a82591',
    '2da5aa33-3794-4f83-936c-9d8640833d86',
    '867379cb-a084-4c84-97ee-557fb60814cd',
    'abf4dcd8-5176-4f4a-b7c1-5ce24ff181bf',
    'e4ab5ee4-4683-4219-9e15-31975e69efbb',
  ]);
  const jobs: ReparseJob[] = [];
  const archived: unknown[] = [];
  const names: CardNameSource[] = [];
  for (const { base, witness } of records) {
    assert.equal(witness.archive, archive.manifest_file, witness.file);
    const raw = read(base + witness.file);
    const record = JSON.parse(raw);
    names.push(record.source);
    assert.equal(sha(raw.trimEnd()), witness.record_sha256);
    assert.equal(record.oracleIdentity, witness.oracle_id);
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
    assert.equal(record.sourceSha256, witness.source_sha256);
    assert.equal(record.astSha256 ?? null, witness.ast_sha256);
    if (record.astSha256 != null) {
      assert.equal(sha(JSON.stringify(record.faces.map((face: any) => face.result.abilities))), record.astSha256);
    }
    // Extraction also preserves unparsed records for rejection witnesses.
    if (record.status !== 'parsed') continue;
    migrated.delete(witness.oracle_id);
    const faces = record.source.card_faces ?? [record.source];
    assert.equal(record.faces.length, faces.length, record.source.name);
    for (const [index, face] of faces.entries()) {
      assert.equal(record.faces[index].sourceFaceIndex, index, face.name);
      jobs.push({ name: face.name, text: face.oracle_text, layout: record.source.layout,
        typeLine: face.type_line ?? record.source.type_line });
      archived.push(record.faces[index].result.abilities);
    }
  }
  assert.deepEqual([...migrated], [], 'reparse every witness retained from the former cut tree');
  const parsed = await reparse(jobs, names);
  for (const [index, job] of jobs.entries()) {
    const abilities = parsed[index];
    assert.ok(abilities !== null, job.name);
    // Archive interchange omits optional undefined properties.
    assert.deepEqual(JSON.parse(abilities), archived[index], job.name);
  }
}
