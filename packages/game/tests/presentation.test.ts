import assert from 'node:assert/strict';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import type { SeatResume, Decision } from '@multiverse/game-server-sdk';
import type { PresentationArtifact } from '../generated/presentation.d.ts';
import opening from '../fixtures/foundations-opening/opening-seat0.json' with { type: 'json' };
import presentation from '../fixtures/foundations-opening/presentation.json' with { type: 'json' };
import pins from '../fixtures/foundations-opening/provenance.json' with { type: 'json' };
import { inspectDecision, openingFixtureTable } from '../web/src/presentation/opening-fixture.ts';

// Digests/schema validation run in prepare:fixtures before the suite.
const resume = opening.resume as SeatResume;
const metadata = presentation as PresentationArtifact;

test('tracked fixtures preserve exact producer and HTTP capture bytes', async () => {
  for (const file of pins.files) {
    const bytes = await readFile(new URL(`../fixtures/foundations-opening/${file.path}`, import.meta.url));
    assert.equal(createHash('sha256').update(bytes).digest('hex'), file.sha256, file.path);
  }
});

test('source-qualified own hand and public commanders retain distinct object handles', () => {
  const table = openingFixtureTable(resume, metadata);
  assert.equal(table.hand.length, 7);
  assert.equal(new Set(table.hand.map(card => card.inspectionId)).size, 7);
  assert.equal(new Set(table.hand.map(card => card.name)).size, 1, 'same source name, distinct handles');
  assert.equal(table.seats.filter(seat => seat.isViewer).length, 1);
  assert.deepEqual(table.seats.map(seat => seat.handCount), ['7', '7', '7', '7']);
  assert.equal(table.commandZone.length, 1);
  assert.equal(table.seats.flatMap(seat => seat.commandZone).length, 4);
  assert.ok(table.hand.every(card => card.sourceIdentity.includes('Source SHA-256')));
  assert.ok(!JSON.stringify(table).includes('image_url'));
});

test('missing metadata keeps exact current characteristics with no invented printed text', () => {
  const table = openingFixtureTable(resume, { ...metadata, cards: [] });
  const commander = table.commandZone[0]!;
  assert.equal(commander.name, null);
  assert.equal(commander.printedType, null);
  assert.equal(commander.oracleText, null);
  assert.equal(commander.currentFacts.find(fact => fact.label === 'Power')?.value, '2');
  assert.ok(commander.sourceIdentity.includes('Presentation metadata unavailable'));
});

test('ambiguous face mapping does not assume first face; known empty text stays empty', () => {
  const commanderOracle = opening.resume.state.observation.view.objects.find(object => object.zone.zone === 'command' && object.owner === 0)!.oracle_id;
  const printed = metadata.cards.find(card => card.oracle_id === commanderOracle)!;
  const commander = openingFixtureTable(resume, metadata).commandZone[0];
  assert.equal(commander?.oracleText, '');
  assert.equal(commander?.printImage, printed.faces[0]?.image_url);
  const ambiguous = { ...metadata, cards: [{ ...printed, faces: [printed.faces[0]!, { ...printed.faces[0]!, face_index: 1 }] }] } as PresentationArtifact;
  const unknown = openingFixtureTable(resume, ambiguous).commandZone[0];
  assert.equal(unknown?.name, null);
  assert.equal(unknown?.printImage, undefined);
});

test('fixture adapter rejects mixed identities, pending state and unreviewed layouts', () => {
  assert.throws(() => openingFixtureTable(resume, { ...metadata, catalog_sha256: 'other' }), /catalog/);
  assert.throws(() => openingFixtureTable({ ...resume, viewer: 1 }, metadata), /viewer/);
  assert.throws(() => openingFixtureTable({ ...resume, state: { status: 'pending' } }, metadata), /unavailable/);
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail('expected fixture');
  changed.state.observation.view.objects[0]!.zone = { zone: 'graveyard', owner: 0 };
  assert.throws(() => openingFixtureTable(changed, metadata), /Unsupported opening fixture shape/);
});

test('opening and priority headings describe the current supplied request', () => {
  if (resume.state.status !== 'available') assert.fail('expected fixture');
  assert.equal(inspectDecision(resume.state.observation.decision)?.title, 'Opening hand');
  assert.equal(inspectDecision(null), null);
  const priority: Decision = { reason: {reason:'priority'},candidates:[{candidate:'action',action:{action:'pass'}}],shape:{shape:'pick',slots:[{role:{role:'choice'},subject:null,allowed:[0],min:1,max:1,repeat:false}],rules:[]}, player: 0, token: 'synthetic-test-token' };
  assert.equal(inspectDecision(priority)?.title, 'Priority');
});

test('live table model uses permitted data, exact totals and keeps private hand images off third parties', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const card = changed.state.observation.view.objects.find(object => object.zone.zone === 'hand')!;
  card.zone = { zone: 'graveyard', owner: 0 };
  changed.state.observation.view.players[0]!.graveyard = [card.handle];
  changed.state.observation.view.players[0]!.life = '9007199254740993';
  changed.state.observation.view.players[1]!.poison_counters = '9007199254740993';
  changed.state.observation.view.players[0]!.mana = { G: '9007199254740993' };
  changed.lifecycle = { status: 'faulted' };
  const table = livePlayModel(changed, metadata)!;
  // Core's exact quantities are shown as given, never rounded through Number.
  assert.equal(table.player.id, 'seat:0'); assert.equal(table.player.life, '9007199254740993');
  assert.equal(table.player.counters.find(badge => badge.key === 'mana-G')?.value, '9007199254740993');
  assert.equal(table.opponents?.[0]?.counters.find(badge => badge.key === 'poison')?.value, '9007199254740993');
  assert.equal(table.opponents?.length, 3); assert.deepEqual(table.opponents?.map(seat => seat.id), ['seat:1', 'seat:2', 'seat:3']);
  const graveyard = table.piles.find(pile => pile.id === 'graveyard')!;
  assert.equal(graveyard.count, 1); assert.equal(graveyard.top?.id, card.handle);
  assert.equal(table.hand.cards.length, 6); assert.equal(table.stack?.cards.length, 0);
  assert.equal(table.handReveal, 'full');
  // Without an own-origin image route, private hand faces show text only.
  assert.ok(table.hand.cards.every(card => !card.face.image));
  assert.equal(graveyard.top?.face.image, null);
  assert.ok(table.player.zones[0]!.cards[0]?.face.image);
  // An own-origin route shows every permitted zone, the hand included.
  const { ownOriginImages } = await import('../web/src/presentation/live-play.ts');
  const route = ownOriginImages('/api/card-images');
  const own = livePlayModel(changed, metadata, route)!;
  assert.ok(own.hand.cards.length > 0 && own.hand.cards.every(card => card.face.image?.startsWith('/api/card-images/normal/front/')));
  assert.ok(![...own.hand.cards, ...own.player.zones.flatMap(zone => zone.cards)].some(card => card.face.image?.includes('scryfall')));
  const id = '09ac862f-0a51-44dd-b86f-9412b8218b13';
  assert.equal(route(`https://cards.scryfall.io/normal/front/0/9/${id}.jpg?1791578423`, 'hand'), `/api/card-images/normal/front/0/9/${id}.jpg?1791578423`);
  for (const other of [`https://cards.scryfall.io/png/front/0/9/${id}.png`, `https://evil.example/normal/front/0/9/${id}.jpg`, `https://cards.scryfall.io/normal/front/0/9/${id}.jpg?x=1`])
    assert.equal(route(other, 'battlefield'), null, other);
  // Only a same-origin, root-relative route: anything else shows text.
  const image = `https://cards.scryfall.io/normal/front/0/9/${id}.jpg`;
  for (const bad of ['https://evil.example/api', '//evil.example/api', '/\\evil.example', 'api/card-images', '/api/card-images/', '/api/../x', '/api?x', '/api#x', ''])
    assert.equal(ownOriginImages(bad)(image, 'hand'), null, bad);
  assert.equal(livePlayModel({ ...changed, state: { status: 'pending' } }, metadata), null);
  assert.ok(livePlayModel(changed, null)!.hand.cards.every(value => value.face.name === 'Unidentified card' && !value.face.image));
});

test('the graveyard top follows the engine pile order', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const { view } = changed.state.observation;
  const [first, second, third] = view.objects.filter(object => object.zone.zone === 'hand').slice(0, 3);
  for (const object of [first!, second!, third!]) object.zone = { zone: 'graveyard', owner: 0 };
  view.players[0]!.graveyard = [third!.handle, first!.handle, second!.handle];
  const pile = livePlayModel(changed, metadata)!.piles.find(pile => pile.id === 'graveyard')!;
  assert.equal(pile.count, 3);
  assert.equal(pile.top?.id, second!.handle);
});

test('the empty graveyard has no top card', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const pile = livePlayModel(resume, metadata)!.piles.find(pile => pile.id === 'graveyard')!;
  assert.equal(pile.count, 0);
  assert.equal(pile.top, null);
});

test('a graveyard handle missing from the view rejects the model', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  changed.state.observation.view.players[1]!.graveyard = ['unknown'];
  assert.throws(() => livePlayModel(changed, metadata), /Graveyard handle/);
});

test('a repeated graveyard handle rejects the model', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const { view } = changed.state.observation;
  const object = view.objects.find(object => object.zone.zone === 'hand')!;
  object.zone = { zone: 'graveyard', owner: 0 };
  view.players[0]!.graveyard = [object.handle, object.handle];
  assert.throws(() => livePlayModel(changed, metadata), /Graveyard handle/);
});

test('a visible graveyard object omitted from its pile rejects the model', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const { view } = changed.state.observation;
  const object = view.objects.find(object => object.owner === 1)!;
  object.zone = { zone: 'graveyard', owner: 1 };
  assert.throws(() => livePlayModel(changed, metadata), /Graveyard handle/);
});

test('a face-down card shows only core characteristics', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const { view } = changed.state.observation;
  const downObject = view.objects.find(object => object.zone.zone === 'hand')!;
  downObject.zone = { zone: 'battlefield' };
  downObject.face_down = true;
  downObject.characteristics = null;
  const table = livePlayModel(changed, metadata)!;
  const down = table.battlefield.flat().flatMap(lane => lane.cards).find(card => card.id === downObject.handle)!;
  assert.deepEqual(down.face, { name: 'Face-down', typeLine: null, stats: null });
  assert.equal(down.liveStats, undefined);
  // Without characteristics core does not say it is a creature.
  assert.ok(!table.battlefield[0]![0]!.cards.some(card => card.id === downObject.handle));
});

test('stack entries state their targets, X and chosen modes for a response', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const { view } = changed.state.observation;
  const target = view.objects.find(object => object.zone.zone === 'command')!;
  view.stack = [{ spell: null, controller: 1, cast_complete: true, x: '9007199254740993', chosen_modes: [1],
    targets: [{ announced: target.handle, current: target.handle }, { announced: 'gone-1', current: null }], player_targets: [2] }];
  const facts = livePlayModel(changed, metadata)!.stack!.cards[0]!.facts ?? [];
  const name = livePlayModel(changed, metadata)!.player.zones[0]!.cards[0]!.face.name;
  assert.ok(facts.includes(`Targets: ${name}, a target that is gone, Seat 3`), facts.join(' | '));
  assert.ok(facts.includes('X = 9007199254740993'));
  assert.ok(facts.includes('Chosen modes: Mode 2'));
});

test('live table model states core face, creature-type and stack facts', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const { view } = changed.state.observation;
  const card = view.objects.find(object => object.zone.zone === 'command')!;
  card.faces = { layout: 'modal_double_faced', front_name: 'Front Name', back_name: 'Back Name', active_face: 'back' };
  card.characteristics = { ...card.characteristics!, all_creature_types: true, subtypes: ['Shapeshifter'] };
  const spell = structuredClone(card);
  spell.handle = 'spell-1';
  spell.zone = { zone: 'stack' };
  view.objects.push(spell);
  view.stack = [{ spell: spell.handle, controller: 0, cast_complete: true, targets: [], mode_mask: 5, flashback: true, handle: 's1' }];
  const table = livePlayModel(changed, metadata)!;
  const shown = table.player.zones[0]!.cards.find(value => value.id === card.handle)!;
  assert.equal(shown.face.name, 'Back Name');
  assert.equal(shown.face.image, null);
  assert.ok(shown.facts?.includes('Active face: Back · Back Name'));
  assert.ok(shown.facts?.includes('All creature types'));
  const stackSpell = table.stack!.cards[0]!;
  assert.equal(stackSpell.id, 's1');
  assert.equal(stackSpell.face.name, 'Back Name');
  assert.equal(stackSpell.seat, 'seat:0');
  const facts = stackSpell.facts ?? [];
  assert.ok(facts.includes('Chosen modes: Mode 1 · Mode 3'));
  assert.ok(facts.includes('Cast for its flashback cost'));
  assert.ok(facts.includes('Active face: Back · Back Name'));
  assert.ok(facts.includes('All creature types'));
  assert.ok(facts.some(fact => fact.startsWith('Now: ') && fact.endsWith('— Shapeshifter')));
});

test('live table model shows repeated printed modes to another seat', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  changed.state.observation.view.stack = [{ spell: null, controller: 1, cast_complete: true, targets: [], mode_mask: 5, chosen_modes: [0, 0, 2] }];
  const shown = livePlayModel(changed, null)!.stack!.cards[0]!;
  assert.equal(shown.seat, 'seat:1');
  assert.ok(shown.facts?.includes('Chosen modes: Mode 1 · Mode 1 · Mode 3'));
});

test('live table model shows a monarch trigger without a card source and an Aura attached to seat one', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const { view } = changed.state.observation;
  view.players[0]!.monarch = true;
  const card = view.objects.find(object => object.zone.zone === 'command')!;
  card.attached_player = 0;
  view.stack = [{ spell: null, controller: 0, cast_complete: true, targets: [],
    triggered: { handle: 'trigger-1', ability: { origin: 'rule', label: 'The monarch draws a card' } } }];
  const table = livePlayModel(changed, null)!;
  assert.deepEqual(table.player.designations.map(d => d.key), ['monarch']);
  assert.equal(table.stack!.cards[0]?.face.name, 'The monarch draws a card');
  assert.ok(table.player.zones[0]!.cards.find(value => value.id === card.handle)?.facts?.includes('Attached to You'));
});

test('live seats follow the engine turn order from the viewer, and a departed seat keeps its pill last', async () => {
  const { livePlayModel } = await import('../web/src/presentation/live-play.ts');
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const { view } = changed.state.observation;
  view.viewer = 2;
  view.live_turn_order = [0, 1, 2, 3];
  assert.deepEqual(livePlayModel(changed, null)!.opponents!.map(seat => seat.id), ['seat:3', 'seat:0', 'seat:1']);
  view.players.find(player => player.player === 3)!.status = 'left';
  view.live_turn_order = [0, 1, 2];
  const seats = livePlayModel(changed, null)!.opponents!;
  assert.deepEqual(seats.map(seat => seat.id), ['seat:0', 'seat:1', 'seat:3']);
  assert.ok(seats[2]!.out);
});

test('review #615 item 9: a spell object handle finds the stack card that shows it', async () => {
  const { stackAliases } = await import('../web/src/presentation/live-play.ts');
  const { decisionSurface } = await import('../web/src/decisions/controls.ts');
  // Opaque handles: the stack card is keyed by its entry handle, the decision names the spell object.
  const view = { stack: [{ handle: 'entry-1', spell: 'object-1' }, { handle: 'entry-2', spell: 'entry-2' }, { spell: 'object-3' }] } as unknown as Parameters<typeof stackAliases>[0];
  const aliases = stackAliases(view);
  assert.deepEqual([...aliases], [['object-1', 'entry-1']]);
  // The table adds an alias label per stack card, so the source resolves to its name.
  const labels = [{ handle: 'entry-1', name: 'Card A' }, ...[...aliases].map(([object]) => ({ handle: object, name: 'Card A' }))];
  const request = { player: 0, token: 't-x', reason: { reason: 'announce_x' }, candidates: [], shape: { shape: 'number', min: '0', max: null } } as unknown as Decision;
  const surface = decisionSurface(request, labels, { source: { kind: 'spell', oracle_id: 'synthetic', text: 'Synthetic text', object: 'object-1' } } as unknown as Parameters<typeof decisionSurface>[2]);
  assert.ok(surface.status === 'supported' && surface.control.kind === 'quantity');
  assert.equal(surface.control.subject?.label, 'Card A');
  assert.equal(surface.control.subject?.object, 'object-1');
});

test('printed sources name single-face cards by oracle id; with no object the image follows the private-zone rule', async () => {
  const { printedSources, ownOriginImages } = await import('../web/src/presentation/live-play.ts');
  const plain = printedSources(metadata);
  for (const card of metadata.cards) {
    const entry = plain.get(card.oracle_id);
    if (card.faces.length !== 1) { assert.equal(entry, undefined, 'a multi-face card is left out'); continue; }
    assert.equal(entry?.name, card.faces[0]!.name);
    assert.equal(entry?.image, null, 'no third-party image without a known public zone');
  }
  const own = printedSources(metadata, ownOriginImages('/api/card-images'));
  const imaged = metadata.cards.find((card) => card.faces.length === 1 && card.faces[0]!.image_url);
  assert.ok(imaged, 'the fixture has a single-face card with an image');
  assert.match(own.get(imaged.oracle_id)?.image ?? '', /^\/api\/card-images\//);
  // Every fixture card has one face: a test-local two-face entry, synthetic names only.
  const face = imaged.faces[0]!;
  const twoFace: (typeof metadata.cards)[number] = { ...imaged, oracle_id: 'synthetic-two-face', faces: [{ ...face, name: 'Synthetic front' }, { ...face, face_index: 1, name: 'Synthetic back' }] };
  const withTwo = printedSources({ ...metadata, cards: [...metadata.cards, twoFace] }, ownOriginImages('/api/card-images'));
  assert.equal(withTwo.has('synthetic-two-face'), false, 'which face applies is unknown without its object');
  assert.equal(withTwo.has(imaged.oracle_id), true);
});

test('a source object the table shows keeps its own image decision: a face-down card never shows printed art', async () => {
  const { livePlayModel, printedSources, ownOriginImages, decisionImage } = await import('../web/src/presentation/live-play.ts');
  const route = ownOriginImages('/api/card-images');
  const printed = printedSources(metadata, route);
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const object = changed.state.observation.view.objects.find((o) => o.zone.zone === 'hand' && printed.get(o.oracle_id)?.image)!;
  assert.ok(object, 'the fixture has a hand card with printed art');
  object.zone = { zone: 'battlefield' };
  const cards = (model: NonNullable<ReturnType<typeof livePlayModel>>) => model.battlefield.flat().flatMap((lane) => lane.cards);
  const shown = cards(livePlayModel(changed, metadata, route)!).find((card) => card.id === object.handle)!;
  assert.ok(decisionImage(shown, printed.get(object.oracle_id))?.startsWith('/api/card-images/'));
  object.face_down = true;
  const hidden = cards(livePlayModel(changed, metadata, route)!).find((card) => card.id === object.handle)!;
  assert.equal(hidden.face.name, 'Face-down');
  assert.equal(decisionImage(hidden, printed.get(object.oracle_id)), null);
  // Only when no table object resolves does the printed card stand in.
  assert.ok(decisionImage(undefined, printed.get(object.oracle_id))?.startsWith('/api/card-images/'));
});
