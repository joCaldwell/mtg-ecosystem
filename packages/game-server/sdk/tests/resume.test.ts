import test from 'node:test';
import assert from 'node:assert/strict';
import { GameClient, ProtocolError } from '../src/client.ts';
import { resume, stream } from '../src/validation.ts';

const fixture = () => ({ protocol_version: 2, match_id: 'abc', viewer: 0, engine_build_id: 'e'.repeat(64), server_build_id: 'f'.repeat(64),
  catalog_sha256: 'd'.repeat(64), profile: 'commander-foundations-v1', next: '18446744073709551615', state: { status: 'pending' }, lifecycle: null, outcome: null });

test('resume keeps the permitted view through lifecycle changes and rejects inconsistent viewer/state shapes', () => {
  // Minimal structural fixture, with no card facts or claimed rules legality.
  const observation = { observation_version: 16, decision: null, view: {
    active: 0, priority: 0, viewer: 0, turn_owner: 0, live_turn_order: [0, 1, 2, 3],
    turn: { number: 1, round: 1, lands_played: 0, step: 'precombat_main', schedule: { begun: [{ phase: 'beginning', added: false }, { phase: 'precombat_main', added: false }], to_come: [] } },
    players: [], combat: [], commanders: [], objects: [], stack: [],
  } };
  const value = { ...fixture(), state: { status: 'available', observation }, lifecycle: { status: 'running' } };
  assert.deepEqual(resume(value), value);
  assert.throws(() => resume({ ...value, viewer: 1 }), /different viewer/);
  assert.throws(() => resume({ ...value, state: { status: 'pending', observation } }), ProtocolError);
  assert.throws(() => resume({ ...value, state: { status: 'available' } }), ProtocolError);
});

test('resume and stream keep the same ordered mixed effects and reject private replacement keys', async () => {
  const origin = { source: { announced: 'source', current: null }, oracle_id: 'spell', controller: 0 };
  const duration = { duration: 'end_of_turn', turn: 1 };
  const effects = [
    {
      handle: 'move', kind: 'other', origin, duration,
      text: 'Exile instead of graveyard', mark: { icon: 'shift', tone: 'neutral' },
    },
    {
      handle: 'life', kind: 'player_rule', origin, duration, players: [0, 1],
      text: "Can't gain life", mark: { icon: 'nolife', tone: 'bad' },
      player_rule: { does: "can't gain life" },
    },
    {
      handle: 'damage', kind: 'other', origin, duration,
      text: "Damage can't be prevented", table: true, mark: { icon: 'bolt', tone: 'bad' },
    },
  ];
  const observation = { observation_version: 119, decision: null, view: {
    active: 0, priority: 0, viewer: 0, turn_owner: 0, live_turn_order: [0, 1],
    turn: { number: 1, round: 1, lands_played: 0, step: 'precombat_main', schedule: { begun: [{ phase: 'beginning', added: false }, { phase: 'precombat_main', added: false }], to_come: [] } },
    players: [], combat: [], commanders: [], objects: [], stack: [], effects,
  } };
  const resumed = (value: unknown) => resume({ ...fixture(), state: { status: 'available', observation: value } });
  const streamed = (value: unknown) => stream({
    protocol_version: 2, next: '1', has_more: false,
    entries: [{ cursor: '1', publication: { kind: 'view_replaced', observation: value } }],
  }, '0');
  const { state } = resumed(observation);
  const [{ publication }] = streamed(observation).entries;
  assert.equal(state.status, 'available');
  assert.equal(publication.kind, 'view_replaced');
  assert.deepEqual(state.observation.view.effects, effects);
  assert.deepEqual(publication.observation, state.observation);
  // A large table: the client reads what the host may send (`MAX_RESUME_BYTES`).
  const large = resumed({ ...observation, view: { ...observation.view,
    effects: Array.from({ length: 1_000 }, (_, i) => ({ ...effects[0], handle: `move${i}` })) } });
  const body = JSON.stringify(large);
  assert.ok(body.length > 131_072);
  const client = new GameClient({ baseURL: 'https://engine.example', matchId: large.match_id, capability: 'seat',
    fetch: async () => new Response(body, { headers: { 'content-type': 'application/json' } }) });
  assert.deepEqual(await client.resume(), large);
  const forged = { ...observation, view: { ...observation.view,
    effects: [{ ...effects[0], replacement_key: { kind: 'resolved', effect: 47 } }, ...effects.slice(1)],
  } };
  assert.throws(() => resumed(forged), ProtocolError);
  assert.throws(() => streamed(forged), ProtocolError);
});
