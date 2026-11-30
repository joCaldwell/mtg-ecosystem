import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { parseOracleText } from '../src/index.ts';

// The engine retains exact archived records as Card IR sources. Their archive
// headers, record hashes and parsed abilities must agree with this parser.
const fixtures = new URL('../../game-engine/tests/fixtures/', import.meta.url);
const read = (name: string) => readFileSync(new URL(name, fixtures), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

test('retained archive hashes agree with JavaScript and source parser', () => {
  const provenance = JSON.parse(read('provenance.json'));
  const archives = JSON.parse(read('accepted-archives.json'));
  for (const archive of archives) {
    if (archive.pending) {
      assert.ok(['r6', 'r7'].includes(archive.cut));
      assert.equal(archive.file_sha256, null);
      assert.deepEqual(archive.record_sha256, []);
      continue;
    }
    const raw = read(archive.manifest_file);
    const header = JSON.parse(raw);
    assert.equal(sha(raw.trimEnd()), archive.manifest_sha256);
    if (archive.candidate) {
      // A candidate cut is measured but authorizes no tracked fixture rows.
      assert.ok(['r6', 'r7'].includes(archive.cut));
      assert.deepEqual(archive.record_sha256, []);
    }
    if (archive.cut === 'r6' || archive.cut === 'r7') {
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
      if (archive.cut === 'r7') {
        assert.deepEqual(Object.keys(header), ['recordType', 'artifactKind', 'schemaVersion', 'executable', 'corpus',
          'paperEvidence', 'parser', 'rules', 'scope', 'inputRecords', 'excluded', 'cardsChecked', 'cardsOk',
          'linesChecked', 'linesOk', 'cut', 'printed', 'nameCatalog', 'printedSummary', 'baseline']);
        assert.deepEqual(Object.keys(header.rules), ['edition', 'url', 'sha256']);
        assert.deepEqual(Object.keys(header.baseline), ['cut', 'manifestSha256', 'fileSha256']);
        assert.equal(header.baseline.cut, 'r6');
        assert.ok(archives.some((entry: typeof archive) => entry.cut === 'r6' &&
          entry.manifest_sha256 === header.baseline.manifestSha256 && entry.file_sha256 === header.baseline.fileSha256));
      }
    } else {
      assert.equal(archive.cut, 'r5');
      assert.equal(header.schemaVersion, 4);
      assert.equal(header.parser.revision, archive.parser_revision);
    }
    assert.equal(header.parser.sourceSha256, archive.parser_source_sha256);
    assert.equal(header.corpus.sha256, archive.corpus_sha256);
  }
  assert.ok(provenance.records.length > 0);
  // A card's witness from a later registered cut supersedes its earlier ones:
  // those stay byte-verified frozen evidence, and only the newest must agree
  // with the current parser (a grammar cut may change a witness's reading).
  const cutOrder = (witness: any) => archives.findIndex((a: any) => a.manifest_file === witness.archive);
  const card = (witness: any) => witness.file.split('/').at(-1);
  const newest = new Map<string, number>();
  for (const witness of provenance.records) newest.set(card(witness), Math.max(newest.get(card(witness)) ?? -1, cutOrder(witness)));
  for (const witness of provenance.records) {
    const archive = archives.find((a: any) => a.manifest_file === witness.archive);
    assert.ok(archive && !archive.pending, witness.file);
    const raw = read(witness.file);
    const record = JSON.parse(raw);
    assert.equal(sha(raw.trimEnd()), witness.record_sha256);
    assert.ok(archive.record_sha256.includes(witness.record_sha256));
    if (['r6', 'r7'].includes(archive.cut) && record.status !== 'excluded') {
      assert.equal(sha(JSON.stringify(record.printed)), record.printedSha256);
      assert.equal(record.printed.faces.length, record.faces.length);
    } else {
      assert.equal(Object.hasOwn(record, 'printed'), false);
      assert.equal(Object.hasOwn(record, 'printedSha256'), false);
    }
    assert.equal(sha(JSON.stringify(record.source)), record.sourceSha256);
    if (archive.cut === 'r7') {
      for (const key of ['binding', 'bindingSha256', 'resolution', 'resolutionSha256'])
        assert.equal(Object.hasOwn(record, key), false, key);
    }
    if (record.binding != null) assert.equal(sha(JSON.stringify(record.binding)), record.bindingSha256);
    else assert.equal(record.bindingSha256, undefined);
    if (record.resolution != null) assert.equal(sha(JSON.stringify(record.resolution)), record.resolutionSha256);
    assert.equal(record.sourceSha256, witness.source_sha256);
    assert.equal(record.astSha256 ?? null, witness.ast_sha256);
    if (record.astSha256 != null) {
      assert.equal(sha(JSON.stringify(record.faces.map((face: any) => face.result.abilities))), record.astSha256);
    }
    // Extraction also preserves unparsed records for rejection witnesses.
    if (record.status !== 'parsed' || cutOrder(witness) < newest.get(card(witness))!) continue;
    const faces = record.source.card_faces ?? [record.source];
    assert.equal(record.faces.length, faces.length, record.source.name);
    for (const [index, face] of faces.entries()) {
      const archived = record.faces[index];
      assert.equal(archived.sourceFaceIndex, index, face.name);
      const parsed = parseOracleText(face.oracle_text, face.name, {
        layout: record.source.layout,
        typeLine: face.type_line ?? record.source.type_line,
        includeSourceProvenance: true,
      });
      assert.ok(parsed.ok, face.name);
      // Archive interchange omits optional undefined properties.
      assert.deepEqual(JSON.parse(JSON.stringify(parsed.abilities)), archived.result.abilities, face.name);
    }
  }
});
