import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { join, relative } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { Worker } from 'node:worker_threads';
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
const sha = (value: string | Buffer) => createHash('sha256').update(value).digest('hex');

// A pass is a pure function of the files hashed here: this test and its worker,
// the parser (src imports only node: builtins and reads no files), Node and
// every fixture the test reads. An identical key reuses the recorded pass;
// delete the deletable generated/ cache to force a full run.
const worker = new URL('./support/archive-reparse-worker.ts', import.meta.url);
const parserSources = fileURLToPath(new URL('../src/', import.meta.url));
const passes = new URL('../../../generated/check-cache/engine-archive-agreement.json', import.meta.url);
function inputKey() {
  const hash = createHash('sha256').update(`node ${process.version}\0`);
  const add = (name: string, bytes: string | Buffer) => hash.update(`${name}\0${sha(bytes)}\0`);
  add('test', readFileSync(new URL(import.meta.url)));
  add('worker', readFileSync(worker));
  const parser = readdirSync(parserSources, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile())
    .map(entry => relative(parserSources, join(entry.parentPath, entry.name)))
    .sort();
  for (const name of parser) add(`src/${name}`, readFileSync(join(parserSources, name)));
  const provenance = JSON.parse(read('provenance.json'));
  const archives = JSON.parse(read('accepted-archives.json'));
  for (const name of ['provenance.json', 'accepted-archives.json',
    ...archives.map((archive: { manifest_file: string }) => archive.manifest_file),
    ...provenance.records.map((witness: { file: string }) => witness.file)]) add(name, read(name));
  return hash.digest('hex');
}
const recordedPass = () => {
  try { return JSON.parse(readFileSync(passes, 'utf8')).key; } catch { return null; }
};
function recordPass(key: string) {
  mkdirSync(new URL('.', passes), { recursive: true });
  const temporary = `${fileURLToPath(passes)}.${process.pid}`;
  writeFileSync(temporary, `${JSON.stringify({ key })}\n`);
  renameSync(temporary, passes);
}

// Reparse in interleaved shards; parsing ~1,400 faces is ~6 s on one thread.
async function reparse(jobs: ReparseJob[]) {
  const shards = Math.max(1, Math.min(8, Math.floor(availableParallelism() / 2), jobs.length));
  const results = await Promise.all(Array.from({ length: shards }, (_, shard) =>
    new Promise<(string | null)[]>((resolve, reject) => {
      const thread = new Worker(worker, { workerData: jobs.filter((_, index) => index % shards === shard) });
      thread.once('message', resolve);
      thread.once('error', reject);
      thread.once('exit', code => reject(new Error(`reparse worker exited ${code}`)));
    })));
  return jobs.map((_, index) => results[index % shards][Math.floor(index / shards)]);
}

test('retained archive hashes agree with JavaScript and source parser', async t => {
  const key = inputKey();
  if (recordedPass() === key) {
    t.diagnostic(`unchanged inputs ${key} passed before; reused`);
    return;
  }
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
  assert.ok(provenance.records.length > 0);
  assert.deepEqual(provenance.records.map((witness: { record_sha256: string }) => witness.record_sha256).sort(),
    archive.record_sha256);
  const migrated = new Set([
    '26e4b49e-77e7-41d9-94c5-924669a82591',
    '2da5aa33-3794-4f83-936c-9d8640833d86',
    '867379cb-a084-4c84-97ee-557fb60814cd',
    'abf4dcd8-5176-4f4a-b7c1-5ce24ff181bf',
    'e4ab5ee4-4683-4219-9e15-31975e69efbb',
  ]);
  const jobs: ReparseJob[] = [];
  const archived: unknown[] = [];
  for (const witness of provenance.records) {
    assert.equal(witness.archive, archive.manifest_file, witness.file);
    assert.equal(witness.file, `cards/${witness.oracle_id}.json`);
    const raw = read(witness.file);
    const record = JSON.parse(raw);
    assert.equal(sha(raw.trimEnd()), witness.record_sha256);
    assert.ok(archive.record_sha256.includes(witness.record_sha256));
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
  const parsed = await reparse(jobs);
  for (const [index, job] of jobs.entries()) {
    const abilities = parsed[index];
    assert.ok(abilities !== null, job.name);
    // Archive interchange omits optional undefined properties.
    assert.deepEqual(JSON.parse(abilities), archived[index], job.name);
  }
  recordPass(key);
});
