import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { producePresentation, producePresentationFromCatalogBytes } from '@multiverse/game-server-sdk/presentation-producer';
import type { PublicManifest } from '../generated/protocol-types.js';
import { canonical, presentation, sha256 } from '../../tools/client-artifacts.ts';
import { PRESENTATION_PRODUCER_SHA256, PRESENTATION_SCHEMA_SHA256 } from '../generated/presentation-identity.ts';
const catalog = JSON.parse(fs.readFileSync(new URL('../../../game-engine/tests/fixtures/expected-match-ir.json', import.meta.url), 'utf8'));
function fixture(): PublicManifest {
  return { protocol_version: 2, match_id: 'abc', engine_build_id: 'b'.repeat(64), server_build_id: 'c'.repeat(64), catalog_sha256: sha256(canonical(catalog)), profile: 'commander-foundations-v1', decks: Array.from({ length: 4 }, () => ({ commanders: [catalog.definitions[0].oracle_id], cards: [] })) as PublicManifest['decks'], starting_player: 0, catalog: structuredClone(catalog) };
}
test('public Node producer packages original source authority and exact allowlisted bytes', async () => {
  const value = fixture(), result = await producePresentation(value, value);
  assert.equal(new TextDecoder().decode(result.bytes), canonical(presentation(value.catalog)) + '\n');
  assert.equal(result.descriptor.producer_sha256, PRESENTATION_PRODUCER_SHA256);
  assert.equal(result.descriptor.producer_sha256, sha256(fs.readFileSync(new URL('../../tools/client-artifacts.ts', import.meta.url))));
  assert.equal(result.descriptor.presentation_schema_sha256, PRESENTATION_SCHEMA_SHA256);
  assert.equal(result.descriptor.path, `/presentation/${sha256(result.bytes)}.json`);
  const catalogBytes = canonical(value.catalog);
  const fromCatalog = await producePresentationFromCatalogBytes(catalogBytes, value.catalog_sha256);
  assert.deepEqual(fromCatalog.descriptor, result.descriptor);
  assert.deepEqual(fromCatalog.bytes, result.bytes);
  await assert.rejects(producePresentationFromCatalogBytes(catalogBytes, '0'.repeat(64)), /digest mismatch/);
  const build = JSON.parse(fs.readFileSync(new URL('../dist/build.json', import.meta.url), 'utf8'));
  for (const path of ['../tools/client-artifacts.ts', '../tools/presentation.schema.json', 'src/presentation-producer.mjs']) assert.ok(build.sources.some(row => row.path === path));
  assert.ok(build.node_runtime_inputs.includes('../tools/client-artifacts.ts'));
  assert.ok(!build.runtime_inputs.includes('src/presentation-producer.mjs'));
  assert.equal(fs.readFileSync(new URL('../dist/presentation.schema.json', import.meta.url), 'utf8'), fs.readFileSync(new URL('../../tools/presentation.schema.json', import.meta.url), 'utf8'));
});
test('faces without their own art use the card-level shared image', () => {
  const value = structuredClone(catalog), definition = value.definitions[0], source = JSON.parse(definition.provenance.source_json);
  source.card_faces = [{ name: 'A' }, { name: 'B', image_uris: { normal: 'https://img.invalid/b.jpg' } }];
  source.image_uris = { normal: 'https://img.invalid/shared.jpg' };
  definition.provenance.source_json = JSON.stringify(source); definition.provenance.source_sha256 = sha256(definition.provenance.source_json);
  assert.deepEqual(presentation(value).cards[0].faces.map((face: { image_url: string | null }) => face.image_url), ['https://img.invalid/shared.jpg', 'https://img.invalid/b.jpg']);
});
