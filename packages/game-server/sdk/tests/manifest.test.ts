import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { GameClient, ProtocolError } from '../src/client.ts';
import { manifest } from '../src/validation.ts';

const catalog = JSON.parse(fs.readFileSync(new URL('../../../game-engine/tests/fixtures/expected-match-ir.json', import.meta.url), 'utf8'));
const deck = JSON.parse(fs.readFileSync(new URL('../../../game-engine/tests/fixtures/profiles/commander-foundations-v1.json', import.meta.url), 'utf8')).decks[0];
const fixture = () => ({
  protocol_version: 2, match_id: 'abc', engine_build_id: 'b'.repeat(64), server_build_id: 'c'.repeat(64),
  catalog_sha256: fs.readFileSync(new URL('../../../game-engine/tests/fixtures/catalogs/match.sha256', import.meta.url), 'utf8').trim(),
  profile: 'commander-foundations-v1', decks: Array.from({ length: 4 }, () => structuredClone(deck)),
  starting_player: 0, catalog: structuredClone(catalog),
});
const capability = 'private-manifest-seat-capability';
const client = fetch => new GameClient({ baseURL: 'https://engine.example', matchId: 'abc', capability, fetch });
const json = value => new Response(JSON.stringify(value), { headers: { 'content-type': 'application/json' } });

test('manifest route returns precise public catalog and four decklists through Rust-generated authority', async () => {
  const expected = fixture(); const before = JSON.stringify(expected); let call;
  const sdk = client(async (url, init) => { call = { url, init }; return json(expected); });
  assert.deepEqual(await sdk.manifest(), expected);
  assert.equal(JSON.stringify(expected), before);
  assert.equal(expected.catalog.definitions.length, catalog.definitions.length);
  assert.equal(call.url, 'https://engine.example/v1/matches/abc/manifest');
  assert(!call.url.includes(capability));
  assert.equal(call.init.method, 'GET');
  assert.equal(call.init.body, undefined);
  assert.equal(call.init.headers.Authorization, `Bearer ${capability}`);
});

test('public manifest rejects hidden metadata, nested extras and malformed typed catalogs/decks', () => {
  for (const key of ['seed', 'profile_digest', 'rng', 'snapshot', 'history', 'journal']) {
    assert.throws(() => manifest({ ...fixture(), [key]: [] }), ProtocolError);
  }
  const nestedDeck = fixture(); nestedDeck.decks[0].seed = [7];
  const nestedCatalog = fixture(); nestedCatalog.catalog.private_state = {};
  const unsafeCount = fixture(); unsafeCount.decks[0].cards[0].count = Number.MAX_SAFE_INTEGER + 1;
  const missingCardFact = fixture(); delete missingCardFact.catalog.definitions[0].characteristics;
  const shortDecks = fixture(); shortDecks.decks.pop();
  const longDecks = fixture(); longDecks.decks.push(structuredClone(deck));
  for (const invalid of [nestedDeck, nestedCatalog, unsafeCount, missingCardFact, shortDecks, longDecks]) {
    assert.throws(() => manifest(invalid), ProtocolError);
  }
});

test('manifest lookup binds match identity/version and retains strict network JSON decoding', async () => {
  for (const invalid of [{ ...fixture(), match_id: 'def' }, { ...fixture(), protocol_version: 1 }]) {
    await assert.rejects(client(async () => json(invalid)).manifest(), ProtocolError);
  }
  const duplicate = JSON.stringify(fixture()).replace('"protocol_version":2', '"protocol_version":2,"\\u0070rotocol_version":1');
  await assert.rejects(client(async () => new Response(duplicate, { headers: { 'content-type': 'application/json' } })).manifest(), /Duplicate/);
  const fractional = JSON.stringify(fixture()).replace('"starting_player":0', '"starting_player":0.000000000000000000001');
  await assert.rejects(client(async () => new Response(fractional, { headers: { 'content-type': 'application/json' } })).manifest(), /Noncanonical/);
});

test('manifest rejects retired capability tags and source metadata', () => {
  for (const tag of [
    'source_combat_restrictions_v1',
    'opponent_life_drain_v1',
    'target_group_removal_v1',
    'basic_land_search_v1',
  ]) {
    const invalid = fixture();
    invalid.catalog.definitions[0].capabilities.push(tag);
    assert.throws(() => manifest(invalid), ProtocolError);
  }

  const provenance = fixture();
  provenance.catalog.definitions[0].provenance.printed_sha256 = 'e'.repeat(64);
  assert.throws(() => manifest(provenance), ProtocolError);

  const labels = fixture();
  labels.catalog.definitions[0].source_labels.spell_modes = [];
  assert.throws(() => manifest(labels), ProtocolError);
});
