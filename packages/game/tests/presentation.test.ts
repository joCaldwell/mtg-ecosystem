import assert from 'node:assert/strict';
import test from 'node:test';
import type { SeatResume, Decision } from '@multiverse/game-server-sdk';
import type { PresentationArtifact } from '../generated/presentation.d.ts';
import opening from '../fixtures/foundations-opening/opening-seat0.json' with { type: 'json' };
import presentation from '../fixtures/foundations-opening/presentation.json' with { type: 'json' };
import { decisionSurface } from '../web/src/decisions/controls.ts';
import { decisionImage, faceOf, livePlayModel, ownOriginImages, printedSources, stackAliases } from '../web/src/presentation/live-play.ts';
import { inspectDecision, openingFixtureTable } from '../web/src/presentation/opening-fixture.ts';

const resume = opening.resume as SeatResume;
const metadata = presentation as PresentationArtifact;

test('opening fixture retains distinct handles, exact missing/ambiguous metadata, and rejects bad shapes', () => {
  const table = openingFixtureTable(resume, metadata);
  assert.equal(table.hand.length, 7);
  assert.equal(new Set(table.hand.map(c => c.inspectionId)).size, 7);
  assert.equal(new Set(table.hand.map(c => c.name)).size, 1);
  assert.deepEqual(table.seats.map(s => s.handCount), ['7', '7', '7', '7']);
  assert.equal(table.seats.flatMap(s => s.commandZone).length, 4);
  assert.ok(!JSON.stringify(table).includes('image_url'));

  const noMeta = openingFixtureTable(resume, { ...metadata, cards: [] }).commandZone[0]!;
  assert.equal(noMeta.name, null); assert.equal(noMeta.oracleText, null);
  assert.equal(noMeta.currentFacts.find(f => f.label === 'Power')?.value, '2');

  const cmdOracle = opening.resume.state.observation.view.objects.find(o => o.zone.zone === 'command' && o.owner === 0)!.oracle_id;
  const printed = metadata.cards.find(c => c.oracle_id === cmdOracle)!;
  assert.equal(table.commandZone[0]?.oracleText, '');
  const ambiguous = { ...metadata, cards: [{ ...printed, faces: [printed.faces[0]!, { ...printed.faces[0]!, face_index: 1 }] }] } as PresentationArtifact;
  assert.equal(openingFixtureTable(resume, ambiguous).commandZone[0]?.name, null);

  assert.throws(() => openingFixtureTable(resume, { ...metadata, catalog_sha256: 'other' }), /catalog/);
  assert.throws(() => openingFixtureTable({ ...resume, viewer: 1 }, metadata), /viewer/);
  assert.throws(() => openingFixtureTable({ ...resume, state: { status: 'pending' } }, metadata), /unavailable/);
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  changed.state.observation.view.objects[0]!.zone = { zone: 'graveyard', owner: 0 };
  assert.throws(() => openingFixtureTable(changed, metadata), /Unsupported opening fixture shape/);

  if (resume.state.status !== 'available') assert.fail();
  assert.equal(inspectDecision(resume.state.observation.decision)?.title, 'Opening hand');
  assert.equal(inspectDecision(null), null);
  const priority: Decision = { reason: { reason: 'priority' }, candidates: [{ candidate: 'action', action: { action: 'pass' } }], shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] }, player: 0, token: 't' };
  assert.equal(inspectDecision(priority)?.title, 'Priority');
});

test('live table preserves exact totals, private hand image rules, and own-origin image routing', () => {
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const card = changed.state.observation.view.objects.find(o => o.zone.zone === 'hand')!;
  card.zone = { zone: 'graveyard', owner: 0 };
  changed.state.observation.view.players[0]!.graveyard = [card.handle];
  changed.state.observation.view.players[0]!.life = '9007199254740993';
  changed.state.observation.view.players[1]!.poison_counters = '9007199254740993';
  changed.state.observation.view.players[0]!.mana = { G: '9007199254740993' };
  changed.lifecycle = { status: 'faulted' };
  const table = livePlayModel(changed, metadata)!;
  assert.equal(table.player.life, '9007199254740993');
  assert.equal(table.player.counters.find(b => b.key === 'mana-G')?.value, '9007199254740993');
  assert.equal(table.opponents?.[0]?.counters.find(b => b.key === 'poison')?.value, '9007199254740993');
  assert.ok(table.hand.cards.length > 0 && table.hand.cards.every(c => !c.face.image));
  assert.ok(table.player.zones[0]!.cards[0]?.face.image);

  const route = ownOriginImages('/api/card-images');
  const own = livePlayModel(changed, metadata, route)!;
  assert.ok(own.hand.cards.length > 0 && own.hand.cards.every(c => c.face.image?.startsWith('/api/card-images/normal/front/')));
  assert.ok(![...own.hand.cards, ...own.player.zones.flatMap(z => z.cards)].some(c => c.face.image?.includes('scryfall')));
  const id = '09ac862f-0a51-44dd-b86f-9412b8218b13';
  assert.equal(route(`https://cards.scryfall.io/normal/front/0/9/${id}.jpg?1791578423`, 'hand'), `/api/card-images/normal/front/0/9/${id}.jpg?1791578423`);
  for (const other of [`https://cards.scryfall.io/png/front/0/9/${id}.png`, `https://evil.example/normal/front/0/9/${id}.jpg`, `https://cards.scryfall.io/normal/front/0/9/${id}.jpg?x=1`]) assert.equal(route(other, 'battlefield'), null);
  for (const bad of ['https://evil.example/api', '//evil.example/api', '/\\evil.example', 'api/card-images', '/api/card-images/', '/api/../x', '/api?x', '/api#x', '']) assert.equal(ownOriginImages(bad)(`https://cards.scryfall.io/normal/front/0/9/${id}.jpg`, 'hand'), null);
  assert.equal(livePlayModel({ ...changed, state: { status: 'pending' } }, metadata), null);
  assert.ok(livePlayModel(changed, null)!.hand.cards.every(v => v.face.name === 'Unidentified card' && !v.face.image));
});

test('graveyard follows exact engine pile order and rejects missing, repeated or omitted handles', () => {
  const empty = livePlayModel(resume, metadata)!.piles.find(p => p.id === 'graveyard')!;
  assert.equal(empty.count, 0); assert.equal(empty.top, null);

  const ordered = structuredClone(resume);
  if (ordered.state.status !== 'available') assert.fail();
  const [first, second, third] = ordered.state.observation.view.objects.filter(o => o.zone.zone === 'hand').slice(0, 3);
  for (const o of [first!, second!, third!]) o.zone = { zone: 'graveyard', owner: 0 };
  ordered.state.observation.view.players[0]!.graveyard = [third!.handle, first!.handle, second!.handle];
  const pile = livePlayModel(ordered, metadata)!.piles.find(p => p.id === 'graveyard')!;
  assert.equal(pile.count, 3); assert.equal(pile.top?.id, second!.handle);

  // Missing, repeated, and omitted graveyard handles all fail closed
  const missing = structuredClone(resume);
  if (missing.state.status === 'available') missing.state.observation.view.players[1]!.graveyard = ['unknown'];
  assert.throws(() => livePlayModel(missing, metadata), /Graveyard handle/);

  const repeated = structuredClone(resume);
  if (repeated.state.status === 'available') {
    const o = repeated.state.observation.view.objects.find(x => x.zone.zone === 'hand')!;
    o.zone = { zone: 'graveyard', owner: 0 };
    repeated.state.observation.view.players[0]!.graveyard = [o.handle, o.handle];
  }
  assert.throws(() => livePlayModel(repeated, metadata), /Graveyard handle/);

  const omitted = structuredClone(resume);
  if (omitted.state.status === 'available') {
    omitted.state.observation.view.objects.find(x => x.owner === 1)!.zone = { zone: 'graveyard', owner: 1 };
  }
  assert.throws(() => livePlayModel(omitted, metadata), /Graveyard handle/);
});

test('live model handles face-down cards, stack facts/aliases, monarch/aura, turn order and printed sources', () => {
  // Face-down card shows only core characteristics and never printed art
  const route = ownOriginImages('/api/card-images');
  const printed = printedSources(metadata, route);
  const fd = structuredClone(resume);
  if (fd.state.status !== 'available') assert.fail();
  const obj = fd.state.observation.view.objects.find(o => o.zone.zone === 'hand' && printed.get(o.oracle_id)?.image)!;
  obj.zone = { zone: 'battlefield' };
  const findCard = (m: NonNullable<ReturnType<typeof livePlayModel>>) => m.battlefield.flat().flatMap(l => l.cards).find(c => c.id === obj.handle)!;
  assert.ok(decisionImage(findCard(livePlayModel(fd, metadata, route)!), printed.get(obj.oracle_id))?.startsWith('/api/card-images/'));
  obj.face_down = true; obj.characteristics = null;
  const hidden = findCard(livePlayModel(fd, metadata, route)!);
  assert.deepEqual(hidden.face, { name: 'Face-down', typeLine: null, stats: null });
  assert.equal(decisionImage(hidden, printed.get(obj.oracle_id)), null);
  assert.ok(decisionImage(undefined, printed.get(obj.oracle_id))?.startsWith('/api/card-images/'));

  // Stack targets, X, repeated modes, flashback, back face, monarch trigger, aura attachment
  const st = structuredClone(resume);
  if (st.state.status !== 'available') assert.fail();
  const v = st.state.observation.view;
  const cmd = v.objects.find(o => o.zone.zone === 'command')!;
  cmd.faces = { layout: 'modal_double_faced', front_name: 'Front Name', back_name: 'Back Name', active_face: 'back' };
  cmd.characteristics = { ...cmd.characteristics!, all_creature_types: true, subtypes: ['Shapeshifter'] };
  cmd.attached_player = 0; v.players[0]!.monarch = true;
  const spell = structuredClone(cmd); spell.handle = 'spell-1'; spell.zone = { zone: 'stack' };
  v.objects.push(spell);
  v.stack = [
    { spell: spell.handle, controller: 0, cast_complete: true, targets: [{ announced: cmd.handle, current: cmd.handle }, { announced: 'gone-1', current: null }], player_targets: [2], x: '9007199254740993', mode_mask: 5, chosen_modes: [0, 0, 2], flashback: true, handle: 's1' },
    { spell: null, controller: 0, cast_complete: true, targets: [], triggered: { handle: 'trigger-1', ability: { origin: 'rule', label: 'The monarch draws a card' } } },
  ];
  const stTable = livePlayModel(st, metadata)!;
  const stackSpell = stTable.stack!.cards[0]!;
  assert.equal(stackSpell.id, 's1'); assert.equal(stackSpell.face.name, 'Back Name');
  assert.ok(stackSpell.facts!.includes('Targets: Back Name, a target that is gone, Seat 3'));
  assert.ok(stackSpell.facts!.includes('X = 9007199254740993'));
  assert.ok(stackSpell.facts!.includes('Chosen modes: Mode 1 · Mode 1 · Mode 3'));
  assert.ok(stackSpell.facts!.includes('Cast for its flashback cost'));
  assert.ok(stackSpell.facts!.includes('All creature types'));
  assert.deepEqual(stTable.player.designations.map(d => d.key), ['monarch']);
  assert.equal(stTable.stack!.cards[1]?.face.name, 'The monarch draws a card');
  assert.ok(stTable.player.zones[0]!.cards.find(c => c.id === cmd.handle)?.facts?.includes('Attached to You'));

  // Turn order + departed pill last
  const turn = structuredClone(resume);
  if (turn.state.status !== 'available') assert.fail();
  turn.state.observation.view.viewer = 2;
  turn.state.observation.view.players.find(p => p.player === 3)!.status = 'left';
  turn.state.observation.view.live_turn_order = [0, 1, 2];
  const seats = livePlayModel(turn, null)!.opponents!;
  assert.deepEqual(seats.map(s => s.id), ['seat:0', 'seat:1', 'seat:3']);
  assert.ok(seats[2]!.out);

  // Stack aliases resolve spell object handles to stack card names; multi-face excluded from printedSources
  const aliases = stackAliases({ stack: [{ handle: 'entry-1', spell: 'object-1' }, { handle: 'entry-2', spell: 'entry-2' }, { spell: 'object-3' }] } as unknown as Parameters<typeof stackAliases>[0]);
  assert.deepEqual([...aliases], [['object-1', 'entry-1']]);
  const surf = decisionSurface({ player: 0, token: 't-x', reason: { reason: 'announce_x' }, candidates: [], shape: { shape: 'number', min: '0', max: null } } as unknown as Decision,
    [{ handle: 'entry-1', name: 'Card A' }, { handle: 'object-1', name: 'Card A' }],
    { source: { kind: 'spell', oracle_id: 'synthetic', text: 'Synthetic text', object: 'object-1' } } as unknown as Parameters<typeof decisionSurface>[2]);
  assert.ok(surf.status === 'supported' && surf.control.kind === 'quantity' && surf.control.subject?.label === 'Card A');
  const imaged = metadata.cards.find(c => c.faces.length === 1 && c.faces[0]!.image_url)!;
  assert.equal(printedSources(metadata).get(imaged.oracle_id)?.image, null);
  const twoFace: (typeof metadata.cards)[number] = { ...imaged, oracle_id: 'synthetic-two-face', faces: [imaged.faces[0]!, { ...imaged.faces[0]!, face_index: 1 }] };
  assert.equal(printedSources({ ...metadata, cards: [...metadata.cards, twoFace] }, route).has('synthetic-two-face'), false);
});

test('a pair-less copy of a several-faced card is drawn as the one face named exactly as it', () => {
  // A copy of a spell cast as its card's second part has only that face
  // (CR 707.10, 715.3c): core names the card and the face's name, no pair.
  const route = ownOriginImages('/api/card-images');
  const copy = structuredClone(resume);
  if (copy.state.status !== 'available') assert.fail();
  const obj = copy.state.observation.view.objects.find(o => o.zone.zone === 'hand' && printedSources(metadata, route).get(o.oracle_id)?.image)!;
  const printedCard = metadata.cards.find(c => c.oracle_id === obj.oracle_id)!;
  const front = printedCard.faces[0]!;
  const adventurer: (typeof metadata.cards)[number] = { ...printedCard, oracle_id: 'synthetic-adventurer',
    faces: [{ ...front, name: 'Creature Part' }, { ...front, face_index: 1, name: 'Adventure Part', image_url: front.image_url!.replace('/front/', '/back/') }] };
  const printed = new Map([...metadata.cards, adventurer].map(c => [c.oracle_id, c]));
  Object.assign(obj, { zone: { zone: 'stack' }, oracle_id: 'synthetic-adventurer', faces: undefined, token: undefined });
  const drawn = (names: string[] | null) => { obj.names = names; return faceOf(obj, printed, route); };

  const adventure = drawn(['Adventure Part']);
  assert.equal(adventure.name, 'Adventure Part');
  assert.ok(adventure.image?.includes('/back/'));
  // No exact match, or more than one, is no face; never array order or text.
  for (const names of [['adventure part'], ['Creature Part', 'Adventure Part'], [], null]) {
    const none = drawn(names);
    assert.equal(none.name, 'Unidentified card');
    assert.equal(none.image, null);
  }
});

test('a token copy is drawn as the card core names, with the face core names; other tokens are not', () => {
  const route = ownOriginImages('/api/card-images');
  const copy = structuredClone(resume);
  if (copy.state.status !== 'available') assert.fail();
  const v = copy.state.observation.view;
  const obj = v.objects.find(o => o.zone.zone === 'hand' && printedSources(metadata, route).get(o.oracle_id)?.image)!;
  const printedCard = metadata.cards.find(c => c.oracle_id === obj.oracle_id)!;
  obj.zone = { zone: 'battlefield' };
  const copied = obj.oracle_id;
  obj.oracle_id = '';
  const findCard = () => livePlayModel(copy, withTwoFace, route)!.battlefield.flat().flatMap(l => l.cards).find(c => c.id === obj.handle)!;
  // A two-faced printed card with its back face up (CR 707.8a).
  const front = printedCard.faces[0]!;
  const twoFace: (typeof metadata.cards)[number] = { ...printedCard, oracle_id: 'synthetic-two-face',
    faces: [{ ...front, name: 'Front Face' }, { ...front, face_index: 1, name: 'Back Face', image_url: front.image_url!.replace('/front/', '/back/') }] };
  const withTwoFace = { ...metadata, cards: [...metadata.cards, twoFace] } as PresentationArtifact;

  obj.token = { name: front.name, keywords: [], copied_oracle_id: copied };
  const drawn = findCard();
  assert.equal(drawn.face.name, front.name);
  assert.ok(drawn.face.image?.startsWith('/api/card-images/'));

  obj.token = { name: front.name, keywords: [] };
  assert.equal(findCard().face.image, null);

  obj.token = { name: 'Back Face', keywords: [], copied_oracle_id: 'synthetic-two-face' };
  obj.faces = { layout: 'transforming', front_name: 'Front Face', back_name: 'Back Face', active_face: 'back' };
  const back = findCard();
  assert.equal(back.face.name, 'Back Face');
  assert.ok(back.face.image?.includes('/back/'));
});

test('seat chips name each player’s commanders from the commander list', () => {
  const isamaru = 'Isamaru, Hound of Konda', yargle = 'Yargle and Multani';
  const partners = structuredClone(resume);
  if (partners.state.status !== 'available') assert.fail();
  const view = partners.state.observation.view;
  const yargleId = view.commanders.find(c => c.history.owner === 1)!.oracle_id;
  view.commanders.push({ ...structuredClone(view.commanders[0]!), designation: 'v0-c4', oracle_id: yargleId });
  const table = livePlayModel(partners, metadata)!;
  // Partners join in commander order; each opponent keeps its own.
  assert.equal(table.player.commander, `${isamaru} & ${yargle}`);
  assert.deepEqual(table.opponents!.map(s => s.commander), [yargle, isamaru, yargle]);

  // A commander out of the command zone keeps its name on the chip.
  const moved = structuredClone(resume);
  if (moved.state.status !== 'available') assert.fail();
  const object = moved.state.observation.view.objects.find(o => o.handle === 'v0-o0')!;
  object.zone = { zone: 'graveyard', owner: 0 };
  moved.state.observation.view.players[0]!.graveyard = [object.handle];
  const after = livePlayModel(moved, metadata)!;
  assert.equal(after.player.commander, isamaru);
  assert.equal(after.piles.find(p => p.id === 'graveyard')!.top?.id, object.handle);

  // A partner missing from the presentation metadata is left out; a seat
  // with no named commander shows none.
  const unnamed = { ...metadata, cards: metadata.cards.filter(c => c.oracle_id !== yargleId) };
  const partial = livePlayModel(partners, unnamed)!;
  assert.equal(partial.player.commander, isamaru);
  assert.equal(partial.opponents![0]!.commander, undefined);
  assert.equal(livePlayModel(partners, null)!.player.commander, undefined);
});
