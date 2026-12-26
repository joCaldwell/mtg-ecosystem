import assert from 'node:assert/strict';
import test from 'node:test';
import { effectLine, staticLabel } from '../../game-ui/src/play-effect-model.ts';
import { groupCards } from '../../game-ui/src/play-groups.ts';
import { usedMarks } from '../../game-ui/src/play-badges.ts';
import type { LimitStop, SeatResume, Decision } from '@multiverse/game-server-sdk';
import opening from '../fixtures/foundations-opening/opening-seat0.json' with { type: 'json' };
import { decisionSurface, xCost } from '../web/src/decisions/controls.ts';
import { combatForecast, walkerForecast, type CombatForecast } from '../web/src/presentation/combat-forecast.ts';
import { faceOf, facesOf } from '../web/src/presentation/live-faces.ts';
import { goingOnWords, limitWords } from '../web/src/presentation/limit-stop.ts';
import { livePlayModel } from '../web/src/presentation/live-play.ts';
import { decisionImage, departedSource, ownOriginImages, printedCards, printedSources, type NamedSource, type VisibleKeyword } from '../web/src/presentation/live-printings.ts';
import { abilitySays, askedBy, sentenceTargets, stackAliases, triggerDoes } from '../web/src/presentation/live-stack.ts';

const kw = (name: string) => ({ name, text: name }) as VisibleKeyword;

const resume = opening.resume as SeatResume;
const metadata = resume.cards!;
test('a basic land moves straight from hand into its matching stack before confirmation', () => {
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const objects = changed.state.observation.view.objects;
  const land = objects.find(o => o.zone.zone === 'hand' && o.characteristics?.basic && o.characteristics.kind === 'land')!;
  objects.push({ ...land, handle: 'older', zone: { zone: 'battlefield' }, tapped: true });
  const table = livePlayModel(changed, metadata)!;
  const lands = table.battlefield.flat().find(lane => lane.id === 'lands')!.cards;
  const played = table.hand.cards.find(card => card.id === land.handle)!;
  assert.deepEqual(groupCards([...lands, played]).map(group => group.ids), [['older', land.handle]]);
});

test('a combat forecast says each outcome in core\'s own numbers, before and after blocks', () => {
  const says = (result: Partial<NonNullable<CombatForecast['result']>>) => [false, true].map((blocks) =>
    combatForecast({ player: 1, blocks, result: { damage: '0', life: '40', poison_added: '0', poison: '0', ...result } }, new Map([['c1', 'Emmara']]))!)
    .map(({ lead, total, note }) => `${lead ? `${lead} ` : ''}${total} / ${note}`);
  assert.deepEqual([
    says({ damage: '6', life: '33' }), says({ poison_added: '3', poison: '7' }), says({ damage: '12', life: '28', poison_added: '3', poison: '9' }),
    says({ damage: '11', life: '-2', loses: 'life' }), says({ poison_added: '3', poison: '10', loses: 'poison' }),
    says({ damage: '8', commanders: [{ designation: 'c1', damage: '22' }], loses: 'commander_damage' }), says({ damage: '8', loses: 'commander_damage' }),
  ], [
    ['→ 33 / 6 if unblocked', '→ 33 / 6 damage'], ['Poison 7 / 3 if unblocked', 'Poison 7 / 3 poison'], ['→ 28 / 12 if unblocked · Poison 9', '→ 28 / 12 damage · Poison 9'],
    ['Lethal / 11 if unblocked', 'Lethal / 11 damage'], ['Lethal / Poison 10 if unblocked', 'Lethal / Poison 10'],
    ['Lethal / Emmara 22 if unblocked', 'Lethal / Emmara 22'], ['Lethal / 8 if unblocked', 'Lethal / 8 damage'],
  ]);
});

test('an attacked planeswalker says its loyalty before and after the damage', () => {
  const card = { id: 'w', face: { name: 'Garruk' }, counters: [{ key: 'loyalty', short: '', label: 'Loyalty', value: '3' }] };
  const row = (blocks: boolean): CombatForecast => ({ player: 1, permanent: 'w', blocks, result: { damage: '12', life: '0', poison_added: '0', poison: '0' } });
  assert.deepEqual([false, true].map((blocks) => walkerForecast(card, [row(blocks)]).marks!.map(({ short, named, label }) => [short, named, label])),
    [[['3 → 0', 'if unblocked', '12 combat damage if unblocked: loyalty 0']], [['3 → 0', undefined, '12 combat damage: loyalty 0']]]);
  assert.equal(walkerForecast({ ...card, id: 'x' }, [row(false)]).marks, undefined);
});

test('a trigger says what it does, and each target the sentence it belongs to, only where the text is plain', () => {
  assert.deepEqual([
    ['Whenever you draw a card, Niv-Mizzet deals 1 damage to any target.'], ['When Niv-Mizzet, Parun dies, draw a card.', 'Niv-Mizzet, Parun'],
    ['Storm (When you cast this spell, copy it for each spell cast before it this turn.)'], ['Whenever you cast an artifact, instant, or sorcery spell, draw a card.'],
  ].map(([text, name]) => triggerDoes(text, name)), ['Niv-Mizzet deals 1 damage to any target', 'Draw a card', 'Storm: copy it for each spell cast before it this turn', undefined]);
  assert.deepEqual(sentenceTargets('Explosion deals X damage to any target. Target player draws X cards.', 2),
    [{ text: 'Explosion deals X damage to any target', targets: [0] }, { text: 'Target player draws X cards', targets: [1] }]);
  assert.equal(sentenceTargets('Destroy up to two target creatures. Target player draws a card.', 2), undefined);
  assert.deepEqual([
    ["Dispeller's Capsule", '{2}{W}, {T}, Sacrifice this artifact: Destroy target artifact or enchantment.', ['Midnight Clock']], ['Hammer', 'Equip {1} ({1}: Attach to target creature you control.)', ['Bear']],
    ['Arena', "{3}: Target creature you control fights target creature you don't control.", ['Bear', 'Ox']], ['Archive', '{2}: Target player shuffles their graveyard into their library.', ['Seat 2']], ['Bow', '{3}: Target player draws a card.', ['You']], ['Drum', '{2}: Up to two target creatures get +1/+1.', ['Bear', 'Ox']],
  ].map((row) => abilitySays(...row as [string, string, string[]])), ["Dispeller's Capsule: destroy Midnight Clock", 'Hammer: equip Bear', 'Arena: Bear fights Ox', 'Archive: Seat 2 shuffles their graveyard into their library', 'Bow → You', 'Drum → Bear, Ox']);
});

test('a permanent says when another seat owns it, an ability of it is switched off, and its basic land types changed', () => {
  const changed = structuredClone(resume), objects = changed.state.status === 'available' ? changed.state.observation.view.objects : assert.fail();
  const land = objects.find(o => o.zone.zone === 'hand' && o.characteristics?.kind === 'land')!;
  objects.push({ ...land, handle: 'stolen', zone: { zone: 'battlefield' }, owner: 1, activation_bans: [{ name: 'Cursed Totem', text: 'No.', abilities: 'all' }] }, { ...land, handle: 'mine', zone: { zone: 'battlefield' } });
  const cards = livePlayModel(changed, metadata)!.battlefield.flat().flatMap(lane => lane.cards), card = (id: string) => cards.find(c => c.id === id)!;
  assert.deepEqual([card('stolen').owner, card('mine').owner, card('stolen').off, card('mine').off], [{ seat: 'seat:1', tone: 1 }, undefined, true, undefined]);
  assert.ok(card('stolen').facts!.includes('Owned by Seat 2'));
  // CR 305.7: a land whose basic land types were set says so, in place of its lost abilities; an added type stands beside what it has or lost.
  const nonbasic = structuredClone(metadata);
  Object.assign(nonbasic.find(c => c.oracle_id === land.oracle_id)!.faces[0]!, { type_line: 'Land' });
  const typed = (subtypes: string[], told: Partial<typeof land> = {}, cards = metadata) => {
    objects[objects.length - 1] = { ...land, handle: 'mine', zone: { zone: 'battlefield' }, characteristics: { ...land.characteristics!, subtypes }, ...told };
    return livePlayModel(changed, cards)!.battlefield.flat().flatMap(lane => lane.cards).find(c => c.id === 'mine')!.marks!.map(m => m.label);
  };
  const lost = { printed_abilities_lost: true }, set = { ...lost, basic_land_types_set: true }, abilities = 'Lost all printed abilities';
  assert.deepEqual([typed(['Mountain'], set), typed(['Plains'], set), typed(['Plains', 'Swamp']), typed(['Plains'])], [['Now a Mountain'], [abilities], ['Also a Swamp'], []]);
  assert.deepEqual([typed(['Swamp'], set, nonbasic), typed(['Swamp'], lost, nonbasic)], [['Now a Swamp'], ['Also a Swamp', abilities]]);
});

test('live table preserves exact totals, private hand image rules, and own-origin image routing', () => {
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const card = changed.state.observation.view.objects.find(o => o.zone.zone === 'hand')!;
  card.zone = { zone: 'graveyard', owner: 0 };
  changed.state.observation.view.players[0]!.graveyard = [card.handle];
  changed.state.observation.view.players[0]!.life = '9007199254740993';
  changed.state.observation.view.players[1]!.counters = { poison: '9007199254740993' };
  changed.state.observation.view.players[0]!.mana = [{ key: 'G', color: 'G', amount: '9007199254740992' }, { key: 'G~Turn', color: 'G', amount: '1', until: 'turn' }];
  changed.state.observation.view.players[1]!.mana = [{ key: 'R#0', color: 'R', amount: '2', rule: { key: '0', label: 'Spend only to cast creature spells', short_label: 'creature spells' } }];
  changed.lifecycle = { status: 'resource_paused' };
  const table = livePlayModel(changed, metadata)!;
  assert.equal(table.player.life, '9007199254740993');
  assert.equal(table.player.pool?.mana.G, '9007199254740993');
  assert.deepEqual(table.player.pool?.kinds?.map(k => k.text), ['1 stays until end of turn']);
  const kind = table.opponents?.[0]?.pool?.kinds?.[0];
  assert.ok(kind?.color === 'R' && kind.restricted && kind.text === '2 only to cast creature spells');
  assert.equal(table.opponents?.[0]?.counters.find(b => b.key === 'poison')?.value, '9007199254740993');
  assert.ok(table.hand.cards.length > 0 && table.hand.cards.every(c => !c.face.image));
  assert.equal(table.player.zones[0]!.cards[0]?.face.image, null);

  const route = ownOriginImages('/api/card-images');
  const own = livePlayModel(changed, metadata, route)!;
  assert.ok(own.hand.cards.length > 0 && own.hand.cards.every(c => c.face.image?.startsWith('/api/card-images/private/grid/front/')));
  assert.ok(![...own.hand.cards, ...own.player.zones.flatMap(z => z.cards)].some(c => c.face.image?.includes('scryfall')));
  const id = '09ac862f-0a51-44dd-b86f-9412b8218b13';
  assert.equal(route(`https://cards.scryfall.io/normal/front/0/9/${id}.jpg?1791578423`, 'hand'), `/api/card-images/private/grid/front/${id}@1791578423`);
  for (const other of [`https://cards.scryfall.io/png/front/0/9/${id}.png`, `https://evil.example/normal/front/0/9/${id}.jpg`, `https://cards.scryfall.io/normal/front/0/9/${id}.jpg?x=1`]) assert.equal(route(other, 'battlefield'), null);
  for (const bad of ['/api/card-images/public', 'https://evil.example/api', '//evil.example/api', '/\\evil.example', 'api/card-images', '/api/card-images/', '/api/../x', '/api?x', '/api#x', '']) assert.equal(ownOriginImages(bad)(`https://cards.scryfall.io/normal/front/0/9/${id}.jpg?1791578423`, 'hand'), null);
  assert.equal(livePlayModel({ ...changed, state: { status: 'pending' } }, metadata), null);
  assert.ok(livePlayModel(changed, [])!.hand.cards.every(v => v.face.name === 'Unidentified card' && !v.face.image));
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
  // Exile is public (CR 406.3): its pile shows the last-issued handle face up, which core lists last.
  for (const o of [first!, second!]) o.zone = { zone: 'exile' };
  ordered.state.observation.view.players[0]!.graveyard = [third!.handle];
  assert.equal(livePlayModel(ordered, metadata)!.piles.find(p => p.id === 'exile')!.top?.id, second!.handle);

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

test("an opponent's piles ride its seat: candidate handles, a top core says the viewer knows, and a target's pile", () => {
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const v = changed.state.observation.view;
  const dead = v.objects.find(o => o.zone.zone === 'hand')!;
  Object.assign(dead, { owner: 1, controller: 1, zone: { zone: 'graveyard', owner: 1 } }); v.players[1]!.graveyard = [dead.handle];
  const known = metadata.find(c => c.faces.length === 1)!;
  v.known_library_positions = [{ library_owner: 1, position: 1, oracle_id: known.oracle_id }, { library_owner: 0, position: 2, oracle_id: known.oracle_id }];
  v.stack = [{ spell: null, controller: 0, cast_complete: true, targets: [{ entity: 'object', object: { announced: dead.handle, current: dead.handle } }], handle: 'k1',
    triggered: { handle: 't1', ability: { origin: 'room', dungeon: 'Dungeon', room: 'Hall', label: 'Return target card.' } } }];
  const table = livePlayModel(changed, metadata)!;
  const piles = table.opponents!.find(seat => seat.id === 'seat:1')!.piles!;
  assert.deepEqual(piles.map(p => [p.id, p.seat, p.ids ?? null, p.top ? p.top.id === dead.handle : null, Boolean(p.revealed)]), [
    ['seat:1:library', 'seat:1', null, false, true], ['seat:1:graveyard', 'seat:1', [dead.handle], true, false], ['seat:1:exile', 'seat:1', [], null, false]]);
  assert.equal(piles[0]!.top!.face.name, known.faces[0]!.name);
  assert.equal(table.piles.find(p => p.id === 'library')!.top, undefined, 'only position 1 is a top');
  const library = table.pileCards.get('library')!;
  assert.deepEqual([library.length, ...library.slice(0, 3).map(c => c.faceDown ? null : c.face.name)], [v.players[0]!.library_count, null, known.faces[0]!.name, null]);
  assert.equal(library[0]!.sleeved, true);
  assert.equal(table.pileCards.get('seat:1:library')![1]!.sleeved, false);
  assert.equal(table.stack!.cards[0]!.face.name, 'Hall — Dungeon');
  assert.equal(table.stack!.cards[0]!.onStack!.targets![0]!.pile, 'seat:1:graveyard');
});

test("a card the view shows in another player's hand marks that seat's chip", () => {
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const shown = changed.state.observation.view.objects.find(o => o.zone.zone === 'hand')!;
  Object.assign(shown, { owner: 1, controller: 1, zone: { zone: 'hand', owner: 1 } });
  const seats = livePlayModel(changed, metadata)!.opponents!;
  assert.deepEqual(seats.map(seat => [seat.id, seat.revealed?.map(card => card.id) ?? null]), seats.map(seat => [seat.id, seat.id === 'seat:1' ? [shown.handle] : null]));
});
test('each of two identical permanents links only its own exile, with a return only when core says so', () => {
  const read = structuredClone(resume);
  if (read.state.status !== 'available') assert.fail();
  const { objects } = read.state.observation.view;
  const source = objects.find(o => o.zone.zone === 'hand')!;
  source.zone = { zone: 'battlefield' };
  objects.push({ ...source, handle: 'second' });
  read.state.observation.view.links = [source.handle, 'second'].map((to, i) => {
    const from = 'held-' + i;
    objects.push({ ...source, zone: { zone: 'exile' }, handle: from });
    return { kind: i === 0 ? 'until_source_leaves' : 'linked_exile', from, to, gives: [] };
  });
  read.state.observation.view.links.push({ kind: 'paired', from: source.handle, to: 'second', gives: [{ by: 'second', text: 'Both creatures have flying.' }] });
  const groups = livePlayModel(read, metadata)!.linkedCards!;
  assert.deepEqual(groups.map(group => [group.host.id, ...group.others.map(l => l.id)]),
    [[source.handle, 'held-0'], ['second', 'held-1'], ['second', source.handle]]);
  const cards = livePlayModel(read, metadata)!.objects;
  assert.deepEqual([source.handle, 'second', 'held-0', 'held-1'].map(id => cards.get(id)!.links?.map(l => [l.id, !!l.consequence])),
    [[['held-0', false], ['second', true]], [['held-1', false], [source.handle, true]], [[source.handle, true]], [['second', false]]]);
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
  const pick = '00000000-0000-0000-0000-000000000001@123';
  fd.state.observation.card_looks = { [obj.handle]: pick };
  const twin = { ...obj, handle: 'second-copy' };
  fd.state.observation.view.objects.push(twin);
  const model = livePlayModel(fd, metadata, route)!;
  const other = model.battlefield.flat().flatMap(l => l.cards).find(c => c.id === twin.handle)!;
  assert.equal(decisionImage(findCard(model), printed.get(obj.oracle_id)), `/api/card-images/private/grid/front/${pick}`);
  assert.equal(other.face.image, printed.get(obj.oracle_id)?.image);
  assert.equal(findCard(model).face.fallbackImage, other.face.image);
  assert.notEqual(findCard(model).stackKey, other.stackKey);
  fd.state.observation.view.objects.pop();
  // CR 308.1: the execution type is primary, but Kindred prints first.
  const kindred = facesOf({ ...obj, oracle_id: '', characteristics: {
    ...obj.characteristics!, kind: 'enchantment', additional_types: ['kindred'], subtypes: ['Treefolk', 'Aura'], legendary: false, basic: false, snow: false,
  } }, printedCards([]), route);
  assert.equal(kindred.face.typeLine, 'Kindred Enchantment — Treefolk Aura');
  obj.face_down = true; obj.characteristics = null;
  const hidden = findCard(livePlayModel(fd, metadata, route)!);
  assert.deepEqual(hidden.face, { name: 'Face-down', typeLine: null, stats: null });
  assert.equal(hidden.hiddenFace?.name, printed.get(obj.oracle_id)?.name, 'its controller sees a face-down card (CR 708.5)');
  assert.equal(decisionImage(hidden, printed.get(obj.oracle_id)), null);
  // A pile names only what this seat may see.
  obj.merged = [{ oracle_id: '', face_down: true }, { oracle_id: 'under', name: 'Under' }, { oracle_id: '', face_down: true }];
  assert.deepEqual(findCard(livePlayModel(fd, metadata, route)!).covered?.map(c => [c.face.name, c.hiddenFace]), [['Under', undefined], ['Face-down card', undefined]]);
  obj.merged = [];
  assert.ok(decisionImage(undefined, printed.get(obj.oracle_id))?.startsWith('/api/card-images/private/grid/'));
  // CR 406.3, 702.143a: a foretold card is a card back to every seat, its face only to its owner, marked for all.
  const ex = structuredClone(fd);
  if (ex.state.status !== 'available') assert.fail();
  const exView = ex.state.observation.view, foretold = exView.objects.find(o => o.handle === obj.handle)!;
  Object.assign(foretold, { zone: { zone: 'exile' }, exile_permission: { player: foretold.owner, designation: 'foretold', after_turn: exView.turn.number } });
  const exiled = () => livePlayModel(ex, metadata, route)!.pileCards.get('exile')!.find(c => c.id === obj.handle)!;
  assert.deepEqual([exiled().face, exiled().hiddenFace?.name, exiled().marks?.map(m => [m.short, m.tone])],
    [{ name: 'Face-down card' }, printed.get(obj.oracle_id)?.name, [['Foretold', 'neutral']]]);
  Object.assign(foretold, { oracle_id: '', names: [] });
  exView.turn.number += 1;
  assert.deepEqual([exiled().hiddenFace, exiled().marks?.map(m => m.tone)], [undefined, ['accent']], 'an opponent sees only the mark, ready from the next turn');
  // CR 707.9: a copy shows the copied card as its exceptions change it.
  const legend = metadata.find(c => c.faces.length === 1 && c.faces[0]!.type_line?.startsWith('Legendary Creature — '))!;
  Object.assign(obj, { face_down: false, copied_oracle_id: legend.oracle_id, copy_exceptions: {
    added_types: ['artifact'], removed_supertypes: ['legendary'], added_keywords: ['haste'], added_abilities: ['Sacrifice this token.'], no_mana_cost: true, recolored: ['B'] } });
  obj.gained_abilities = [{ oracle_id: obj.oracle_id, location: { kind: 'activated', index: 0 } }];
  fd.state.observation.view.objects.push({ ...twin, handle: 'linked', zone: { zone: 'exile' }, characteristics: null,
    face_down: true });
  fd.state.observation.view.links = [{ kind: 'until_source_leaves', from: 'linked', to: obj.handle, gives: [] }];
  obj.keywords = [kw('haste'), kw('first strike')];
  obj.keyword_changes = { gained: [kw('first strike')], lost: [kw('flying')], gained_qualities: ['artifacts'],
    lost_qualities: ['Demons', 'Dragons'] };
  const linked = livePlayModel(fd, metadata, route)!, source = findCard(linked), copy = source.face;
  assert.deepEqual(source.facts?.filter(f => /^(Gained|Lost|Keywords now):/.test(f)), ['Gained: First strike, protection from artifacts']);
  assert.deepEqual(source.marks?.filter(m => m.struck).map(m => [m.short, m.label]),
    [['Flying', 'Lost flying'], ['Protection', 'Lost protection from Demons and from Dragons']]);
  // CR 613.1f: with every printed ability lost, one mark says so and what it has now is all gained.
  obj.printed_abilities_lost = true;
  const stripped = findCard(livePlayModel(fd, metadata, route)!);
  assert.deepEqual(stripped.marks?.filter(m => m.struck).map(m => m.short), ['Abilities']);
  assert.ok(stripped.facts?.includes('Gained: Haste, first strike'));
  delete obj.printed_abilities_lost;
  delete obj.keyword_changes;
  assert.ok(source.facts?.includes(`Gained an activated ability from ${printed.get(obj.oracle_id)?.name}`));
  // CR 406.3: the public link shows the back. The authorized viewer can still inspect the card itself.
  const back = linked.pileCards.get('exile')!.find(c => c.id === 'linked')!;
  assert.deepEqual([source.links?.[0]?.face, back.face, back.hiddenFace?.name, back.links?.[0]?.face.name],
    [{ name: 'Face-down card' }, { name: 'Face-down card' }, printed.get(twin.oracle_id)?.name, copy.name]);
  assert.ok(back.links?.[0]?.consequence?.includes('the face-down card'));
  assert.equal(copy.typeLine, legend.faces[0]!.type_line!.replace('Legendary Creature', 'Artifact Creature'));
  assert.ok(copy.text?.endsWith('Haste'));
  assert.ok(source.rules?.includes('Sacrifice this token.'));
  assert.equal(copy.manaCost, null, 'CR 202.3a: a copy with no mana cost shows none');
  assert.deepEqual(copy.colors, ['B'], 'CR 702.128a: a colour the exception sets shows as an indicator');
  // A token from a recipe reads its keywords as text; a phased-out one is a ghost (CR 702.26b).
  Object.assign(obj, { oracle_id: '', copied_oracle_id: null, token: { name: 'Spirit', keywords: [kw('flying'), kw('first strike')] }, keywords: [kw('flying'), kw('first strike'), kw('haste')], phased_out: true });
  const spirit = findCard(livePlayModel(fd, metadata, route)!);
  assert.deepEqual([spirit.face.name, spirit.face.text, spirit.phasedOut], ['Spirit', 'Flying, first strike', true]);
  // Emmara's Soldier under Glorious Anthem still shows the printed 1/1's art.
  const creator = 'c65ba242-3369-48a9-864f-1b1f85238f67', art = '/api/card-images/private/grid/front/1774c68a-3d76-4fe1-b741-e6acf6b9214c@1783916674';
  const soldier = { oracle_id: 'a5ab7f2d-a434-4342-a178-754bdd0181b6', name: 'Soldier', type_line: 'Token Creature — Soldier', oracle_text: 'Lifelink', power: '1', toughness: '1', colors: 'W', keywords: ['Lifelink'], image_normal: art };
  Object.assign(obj, { token: { name: 'Soldier Token', keywords: [kw('lifelink')], creator_oracle_id: creator }, keywords: [kw('lifelink')], copy_exceptions: null, phased_out: false,
    characteristics: { kind: 'creature', subtypes: ['Soldier'], power: '2', toughness: '2' } });
  const made = findCard(livePlayModel(fd, metadata, route, new Map([[creator, [soldier]]]))!).face;
  assert.deepEqual([made.name, made.image, made.text, made.stats], ['Soldier Token', art, 'Lifelink', '2/2']);
  assert.equal(findCard(livePlayModel(fd, metadata, route, new Map([[creator, [soldier, { ...soldier, oracle_id: 'other' }]]]))!).face.image, null);

  // CR 111.10i: an Incubator shows the face that is up, by its printed name and art, and turns to the other; on the battlefield it moves to its new type's row.
  const incubator = { oracle_id: 'i', name: 'Incubator // Phyrexian', type_line: 'Token Artifact — Incubator // Token Artifact Creature — Phyrexian', oracle_text: 'Incubator\n{2}: Transform this artifact.\n//\nPhyrexian\n', power: null, toughness: null, colors: '', image_normal: '/front', image_back: '/back' };
  const facing = (up: 'front' | 'back') => {
    Object.assign(obj, { token: { name: 'Incubator Token', keywords: [], creator_oracle_id: creator }, names: [up === 'back' ? 'Phyrexian Token' : 'Incubator Token'], plus_one_counters: '3',
      faces: { layout: 'transforming', front_name: 'Incubator Token', back_name: 'Phyrexian Token', active_face: up },
      characteristics: up === 'back' ? { kind: 'creature', additional_types: ['artifact'], subtypes: ['Phyrexian'], power: '3', toughness: '3' } : { kind: 'artifact', subtypes: ['Incubator'], power: null, toughness: null } });
    const model = livePlayModel(fd, metadata, (url) => url, new Map([[creator, [incubator]]]))!, { id, face, otherFace, counters } = findCard(model);
    return [face.name, face.image, face.text, face.stats, otherFace?.name, otherFace?.image, counters?.map(({ short, value }) => `${short} ${value}`), model.battlefield.flat().find(({ cards }) => cards.some((c) => c.id === id))?.id];
  };
  assert.deepEqual([facing('front'), facing('back')], [
    ['Incubator', '/front', '{2}: Transform this artifact.', null, 'Phyrexian', '/back', ['+1/+1 3'], 'permanents'],
    ['Phyrexian', '/back', '', '3/3', 'Incubator', '/front', ['+1/+1 3'], 'creatures']]);
  // One that became a copy of another token no longer shows either of its own pictures.
  Object.assign(obj, { names: ['Soldier Token'] });
  assert.equal(findCard(livePlayModel(fd, metadata, route, new Map([[creator, [incubator]]]))!).face.image, null);
  Object.assign(obj, { faces: null, names: null, plus_one_counters: undefined });

  // Wurmcoil's two Wurm printings from the locked default_cards. Recipe
  // keywords distinguish them even when both gain the other's ability.
  const engine = 'd1a60f44-7696-49ee-91fb-cab5b3102962';
  const wurm = { name: 'Wurm', type_line: 'Token Artifact Creature — Wurm', colors: '', power: '3', toughness: '3' };
  const lifelink = '/api/card-images/private/grid/front/a6ee0db9-ac89-4ab6-ac2e-8a7527d9ecbd@1783930224';
  const deathtouch = '/api/card-images/private/grid/front/1f27a3e2-bfd6-4d01-aef1-0bdb09e41ee0@1783938791';
  const prints = printedCards([], new Map([[engine, [
    { ...wurm, oracle_id: '1b9ccdd7-4935-45e2-bb16-b09870dd965d', keywords: ['Lifelink'], oracle_text: 'Lifelink', image_normal: lifelink },
    { ...wurm, oracle_id: '5e3f41f7-9b42-437a-a9f9-f09250b083db', keywords: ['Deathtouch'], oracle_text: 'Deathtouch', image_normal: deathtouch },
  ]]]));
  Object.assign(obj, { keywords: [kw('deathtouch'), kw('lifelink')], characteristics: { kind: 'creature', subtypes: ['Phyrexian', 'Wurm'], colors: [], power: '4', toughness: '4' } });
  assert.deepEqual((['deathtouch', 'lifelink'] as const).map((keyword) => facesOf({ ...obj,
    token: { name: 'Phyrexian Wurm Token', keywords: [kw(keyword)], creator_oracle_id: engine } }, prints, route).face.image), [deathtouch, lifelink]);

  // Stack targets, X, repeated modes, flashback, back face, monarch trigger, aura attachment
  const st = structuredClone(resume);
  if (st.state.status !== 'available') assert.fail();
  const v = st.state.observation.view;
  const cmd = v.objects.find(o => o.zone.zone === 'command')!;
  cmd.faces = { layout: 'modal_double_faced', front_name: 'Front Name', back_name: 'Back Name', active_face: 'back' };
  cmd.characteristics = { ...cmd.characteristics!, all_creature_types: true, subtypes: ['Shapeshifter'] };
  cmd.attached_player = 0; v.players[0]!.marks = [{ name: 'monarch' }];
  cmd.plus_one_counters = '2'; cmd.loyalty_counters = '3'; cmd.counters = [{ kind: 'shield', count: '1' }, { kind: 'charge', count: '1' }]; cmd.restrictions = [{ kind: 'cant_block', label: "Can't block" }]; cmd.choices = [{ label: 'Chosen color', link: 0, by: 0, value: { chosen: 'color', color: 'R' } }];
  v.commanders[0]!.next_tax = '4'; v.commanders[1]!.history.combat_damage = { 0: '16' };
  const spell = structuredClone(cmd); spell.handle = 'spell-1'; spell.zone = { zone: 'stack' };
  v.objects.push(spell);
  v.passed = [3, 0];
  v.stack = [
    { spell: spell.handle, controller: 0, cast_complete: true, targets: [{ entity: 'object', object: { announced: cmd.handle, current: cmd.handle, legal: false } }, { entity: 'object', object: { announced: 'gone-1', current: null, legal: false } }, { entity: 'player', player: 2 }], x: '9007199254740993',
      paid_costs: { objects: [{ action: 'convoke', handle: 'a', name: 'Rat Token' }, { action: 'convoke', handle: 'b', name: 'Rat Token' },
        { action: 'sacrifice', handle: 'retired', name: 'Relentless Rats' }, { action: 'return_to_hand', handle: 'old', name: 'Treasure Token' }, { action: 'discard' }],
      counters: [{ on: 'source', removed: true, counter: 'quest', count: '3' }], life: '4' },
      mana_value: '9007199254740995', declared: [{ label: 'Multikicker', times: 2, mana: { generic: '1', colored: ['G'] } }], hybrid_colors: ['U', 'pay_two_life'], flashback: true, cant_be_countered: true, divided: ['1', '1', '2'], handle: 's1', tax: '2' },
    { spell: null, controller: 0, cast_complete: true, targets: [], triggered: { handle: 'trigger-1', ability: { origin: 'rule', name: 'The Monarch', label: 'The monarch draws a card' } } },
    { spell: spell.handle, controller: 0, cast_complete: true, copy: true, targets: [{ entity: 'player', player: 2 }, { entity: 'object', object: { announced: cmd.handle, current: cmd.handle, legal: true } }], x: '2', handle: 'c1', mode_chooser: 1, chosen_mode_labels: ['Target player gains 3 life.', 'Draw a card.', 'Tap target creature.'],
      mode_targets: [[0], [], [1]], bound: { objects: [{ announced: cmd.handle, current: cmd.handle }], amount: null, action: { exile: { from: 'graveyard' } } } },
    // A sacrificed Blood token's ability keeps the token's name (CR 111.4) and creator.
    { spell: null, controller: 0, cast_complete: true, targets: [], handle: 'b1', bound: { objects: [{ announced: cmd.handle, current: cmd.handle }], amount: null, action: 'discard' }, ability: { handle: 'b1', oracle_id: '', source_name: 'Blood Token', creator_oracle_id: creator, ability: { ability: 'printed', index: 0 }, source: { announced: 'gone-2', current: null } } },
    { spell: null, controller: 1, cast_complete: true, targets: [], handle: 'curse', event_reads: [{ kind: 'stack', stack: 'b1' }, { kind: 'object', label: 'Died', object: 'gone-3', role: 'subject' }, { kind: 'object', label: 'Died', object: cmd.handle, role: 'zone_change_successor' },
      { kind: 'object', label: 'Attacked', object: 'gone-4', role: 'subject', gone: true, was: { name: 'Bear', power: '3', toughness: '3' } }], triggered: { handle: 'curse', text: 'Rule.', ability: { origin: 'intrinsic', index: 0 }, oracle_id: cmd.oracle_id, source: { announced: cmd.handle, current: cmd.handle } } },
    { spell: null, controller: 0, cast_complete: true, targets: [], handle: 'back', triggered: { handle: 'back', text: 'Return those cards.', ability: { origin: 'followup', about: [cmd.handle, cmd.handle] }, oracle_id: 'other', source: { announced: 'gone-6', current: null } } },
  ];
  const grantor = metadata.find((c) => c.oracle_id !== spell.oracle_id && c.faces.length === 1)!;
  v.stack[0]!.permission_oracle_id = grantor.oracle_id;
  const bloods = new Map([[creator, [{ ...soldier, name: 'Blood', type_line: 'Token Artifact — Blood' }]]]);
  const stTable = livePlayModel(st, metadata, route, bloods)!;
  const stackSpell = stTable.stack!.cards[0]!;
  assert.equal(stackSpell.id, 's1'); assert.equal(stackSpell.face.name, 'Back Name');
  assert.deepEqual(stTable.passed, ['seat:3', 'seat:0']);
  // A trigger's question names what it saw, as its stack row does.
  assert.equal(askedBy('Curse', { kind: 'triggered', oracle_id: cmd.oracle_id, text: 'Rule.' }, v, stTable.stack!.cards), 'Curse · Ability: Blood Token · Attacked: Bear (3/3)');
  // A created trigger names the cards it is about.
  assert.deepEqual(stTable.stack!.cards.find((c) => c.id === 'back')!.onStack!.saw, ['About: Back Name ×2']);
  assert.equal(stackSpell.onStack!.targets![0]!.legal, false);
  assert.ok(stackSpell.facts!.includes('Targets: Back Name (illegal) (1), a target that is gone (1), Seat 3 (2)'));
  // The drawer draws an arrow to each live target, at its card or its seat; a gone one has neither.
  assert.deepEqual(stackSpell.onStack!.targets!.map(t => [t.card ?? null, Boolean(t.seat), Boolean(t.gone)]), [[cmd.handle, true, false], [null, false, true], [null, true, false]]);
  assert.ok(stackSpell.facts!.includes('X = 9007199254740993'));
  assert.ok(stackSpell.facts!.includes('Mana value: 9007199254740995') && stackSpell.facts!.includes('Multikicker {1}{G} ×2'));
  assert.ok(stackSpell.facts!.includes('Payment choices: Blue'));
  assert.ok(stackSpell.onStack!.lines!.includes('Convoked by 2 Rats'));
  // A row says X and the extra costs paid first; convoke only paid the mana.
  const said = stackSpell.onStack!.paid!.map((i) => stackSpell.onStack!.lines![i]!);
  assert.deepEqual([said[0], said.includes('Paid 4 life'), said.includes('Convoked by 2 Rats')], ['X = 9007199254740993', true, false]);
  for (const line of ['Sacrificed Relentless Rats', 'Returned Treasure Token to hand', 'Discarded hidden card', 'Removed 3 quest counters', 'Paid 4 life']) {
    assert.ok(stackSpell.onStack!.lines!.includes(line), line);
  }
  assert.ok(stackSpell.facts!.includes(`Flashback (${grantor.faces[0]!.name})`));
  assert.ok(stackSpell.facts!.includes("Can't be countered"));
  // A copy reads as one and is never "being cast" (CR 707.10).
  const copied = stTable.stack!.cards[2]!.onStack!;
  assert.deepEqual([copied.copy, copied.lines, copied.casting], [true, ['Copy', 'Seat 2 chose the mode: Draw a card', 'X = 2', 'Original exiled Back Name from graveyard'], undefined]);
  // CR 700.2c: each targeted mode is paired with its own target, whatever list holds it.
  assert.deepEqual(copied.modes!.map((m) => m.targets.map((i) => copied.targets![i]!.card ?? copied.targets![i]!.seat)), [['seat:2'], [cmd.handle]]);
  assert.ok(stackSpell.facts!.includes('All creature types'));
  assert.deepEqual(stTable.player.designations.map(d => d.key), ['monarch']);
  const monarch = stTable.stack!.cards[1]!;
  assert.deepEqual([monarch.face.name, monarch.onStack?.does], ['The Monarch', 'The monarch draws a card']);
  const { name, image } = stTable.stack!.cards[3]!.face;
  assert.deepEqual([name, image], ['Blood Token: ability', art]);
  // An attacker of a planeswalker stands apart and names it by its type.
  const field = structuredClone(st), seen = field.state.status === 'available' ? field.state.observation.view : assert.fail();
  const unit = (handle: string, extra: object) => ({ ...structuredClone(spell), handle, zone: { zone: 'battlefield' as const }, faces: null, attached_player: null, controller: 1, owner: 1, oracle_id: '', ...extra });
  const bear = { token: { name: 'Bear Token', keywords: [] }, characteristics: { kind: 'creature', subtypes: ['Bear'], power: '2', toughness: '2' } };
  seen.objects = [unit('b1', bear), unit('b2', bear), unit('jace', { controller: 0, owner: 0, token: { name: 'Jace Token', keywords: [] }, characteristics: { kind: 'planeswalker', subtypes: ['Jace'] } })] as typeof seen.objects;
  seen.stack = [];
  seen.combat = [{ attacker: 'b1', defender: 0, blocked: false, blockers: [] }, { attacker: 'b2', defender: 0, planeswalker: 'jace', blocked: false, blockers: [] }];
  const attackers = livePlayModel(field, metadata, route)!.opponents!.flatMap(seat => seat.battlefield!.flat().flatMap(lane => groupCards(lane.cards)));
  assert.deepEqual(attackers.flatMap(group => group.attacks.map(a => [a.attack.short, a.count])), [['→ You', 1], ['→ Jace', 1]]);
  // Another seat's equal attackers lie in one stack whomever they attack. The viewer's leaves it as their blocks begin, a blocked one until combat ends.
  const raid = structuredClone(field), fight = raid.state.status === 'available' ? raid.state.observation.view : assert.fail();
  fight.objects = ['t1', 't2', 't3', 't4'].map((handle) => unit(handle, bear)) as typeof fight.objects;
  fight.priority = null;
  const attacked = [0, 2, 3, 2], stacks = (step: string, chooser: number | null, blocked = '') => {
    fight.turn = { ...fight.turn, step: step as typeof fight.turn.step };
    fight.choosing = chooser === null ? null : { chooser, member: chooser };
    fight.combat = step === 'postcombat_main' ? [] : attacked.map((defender, i) => ({ attacker: `t${i + 1}`, defender, blocked: blocked === `t${i + 1}`, blockers: [] }));
    return livePlayModel(raid, metadata, route)!.opponents!.flatMap(seat => seat.battlefield!.flat().flatMap(lane => groupCards(lane.cards))).map(({ ids }) => ids.join(' '));
  };
  assert.deepEqual([stacks('declare_attackers', null), stacks('declare_blockers', 2), stacks('declare_blockers', 0), stacks('combat_damage', null, 't3'), stacks('postcombat_main', null)],
    [['t1 t2 t3 t4'], ['t1 t2 t3 t4'], ['t2 t3 t4', 't1'], ['t2 t4', 't3', 't1'], ['t1 t2 t3 t4']]);
  // Two equal ones attack the viewer and a spell targets the first: it stands alone, so the arrow ends on it.
  attacked.fill(0); fight.stack = [{ spell: null, controller: 0, cast_complete: true, targets: [{ entity: 'object', object: { announced: 't1', current: 't1' } }], handle: 'k1',
    triggered: { handle: 'k2', ability: { origin: 'rule', name: 'Rule', label: 'A trigger' } } }];
  assert.ok(stacks('declare_blockers', 0).includes('t1'));
  // CR 602.5b: a permanent says which of its abilities are used up, and stands apart from a copy that differs in it.
  const row = (kind: 'activated' | 'mana', used: boolean, text?: string, once = true) => ({ ability: { kind, index: 0 }, once, used, ...(text ? { text } : {}) });
  const spent = structuredClone(field), at = spent.state.status === 'available' ? spent.state.observation.view : assert.fail(); at.combat = [];
  const kept = [['activated', false, 'Exhaust — {U}: Draw.'], ['mana', true, 'Exhaust — {G}: Add.']] as const, bearing = (handle: string, limited_abilities: object[]) => unit(handle, { ...bear, limited_abilities });
  at.objects = [bearing('c1', kept.map(([kind, used, text]) => row(kind, used, text))), bearing('c2', kept.map(([kind, used, text]) => row(kind, used, text))), bearing('c3', kept.map(([kind, , text]) => row(kind, false, text))),
    bearing('c4', [row('activated', true, undefined, false)]),
    // CR 607.2d: and which modes.
    bearing('c5', [0, 1, 2].map((index) => ({ ability: { kind: 'mode', link: 0, index }, once: true, used: index === 1, text: ['Draw.', 'Tap it.', 'Gain 3 life.'][index] })))] as typeof at.objects;
  const piles = livePlayModel(spent, metadata, route)!.opponents!.flatMap(seat => seat.battlefield!.flat().flatMap(lane => groupCards(lane.cards)));
  assert.deepEqual(piles.map(({ ids, card }) => [ids, usedMarks(card.limited).map((m) => [m.short, m.value, m.label])]), [[['c1', 'c2'], [['Exhaust', '1/2 used', 'Used: Exhaust — green: Add']]],
    [['c3'], []], [['c4'], [['Ability used', undefined, 'Used this turn: Ability 1']]],
    [['c5'], [['Mode', '1/3 used', 'Used: Mode — Tap it']]]]);
  // A blocked attacker says so on its card.
  seen.combat[0] = { ...seen.combat[0]!, blocked: true, blockers: ['jace'] };
  const marked = livePlayModel(field, metadata, route)!.opponents!.flatMap(seat => seat.battlefield!.flat().flatMap(lane => lane.cards));
  assert.equal(marked.find(c => c.id === 'b1')!.marks?.find(b => b.key === 'blocked')?.label, 'Blocked by Jace Token');
  // Only an object named by its source says what it is.
  assert.deepEqual(stTable.stack!.cards.map(c => c.onStack!.kind), [undefined, undefined, undefined, 'ability', 'trigger', undefined]);
  // A pass the host logged names the same token once its ability has left, and a borrowed ability's own source, by the face it showed.
  const face = grantor.faces[0]!, twoFaced: typeof grantor = { ...grantor, oracle_id: 'two-faced', faces: [{ ...face, name: 'Day' }, { ...face, name: 'Night' }] };
  const passed = (named: NamedSource) => departedSource(named, printedCards([...metadata, twoFaced], bloods), route);
  const blood = passed({ oracle_id: '', source_name: 'Blood Token', creator_oracle_id: creator });
  assert.deepEqual([blood?.name, blood?.image], ['Blood Token', art]);
  assert.equal(passed({ oracle_id: grantor.oracle_id, source_oracle_id: 'two-faced', names: ['Night'] })?.name, 'Night');
  // CR 709.5: a Room with both doors locked has no name.
  const half = { ...face, type_line: 'Enchantment — Room' }, locked: typeof grantor = { ...grantor, oracle_id: 'room', faces: [{ ...half, name: 'Attic' }, { ...half, name: 'Cellar' }] };
  assert.equal(departedSource({ oracle_id: 'room', names: [] }, printedCards([locked]), route)?.name, 'Locked Room');
  // An emblem's trigger is named by the card that made the emblem, never by its text.
  assert.equal(departedSource({ oracle_id: '', emblem: 'Lose 2 life.' }, printedCards(metadata), route, [{ owner: 0, creator: grantor.oracle_id, abilities: ['Lose 2 life.'] }])?.name, `${face.name} emblem`);
  assert.deepEqual(stTable.stack!.cards[3]!.onStack!.lines, ['Discarded Back Name']);
  // A trigger names the ability its event saw (ward's, CR 702.21a), a Curse's whom it enchants.
  assert.deepEqual(stTable.stack!.cards[4]!.onStack!.lines, ['Ability: Blood Token', 'Died: Back Name', 'Attacked: Bear (3/3)', 'Enchanted player: You']);
  const cmdCard = stTable.player.zones[0]!.cards.find(c => c.id === cmd.handle)!;
  assert.ok(cmdCard.facts?.includes('Attached to You'));
  assert.ok(cmdCard.facts?.includes("Can't block") && cmdCard.facts.includes('Chosen color: Red'));
  // Each opponent's commander sits in its seat's Command zone (CR 408.2).
  assert.deepEqual(stTable.opponents!.map((seat) => seat.zones?.map((z) => [z.label, z.cards.length])), [[['Command', 1]], [['Command', 1]], [['Command', 1]]]);
  assert.deepEqual(cmdCard.counters?.map(b => [b.key, b.value, b.icon, b.label]), [['p1p1', '2', undefined, '+1/+1 counters'],
    ['loyalty', '3', 'loyalty', 'Loyalty counters'], ['shield', '1', 'shield', 'Shield counter'], ['charge', '1', undefined, 'Charge counter']]);
  assert.deepEqual([cmdCard, stackSpell].map(card => card.marks?.map(b => [b.key, b.value])), [[['tax', '4']], [['tax', '2']]]);
  assert.deepEqual(stTable.player.damage?.map(b => [b.value, b.tone]), [['16', 'bad']]);
  assert.deepEqual(stTable.opponents!.map(s => s.damage.map(b => b.value)), [['0'], ['0'], ['0']]);

  // Turn order + departed pill last
  const turn = structuredClone(resume);
  if (turn.state.status !== 'available') assert.fail();
  turn.state.observation.view.viewer = 2;
  turn.state.observation.view.players.find(p => p.player === 3)!.status = 'left';
  turn.state.observation.view.live_turn_order = [0, 1, 2];
  const seats = livePlayModel(turn, [])!.opponents!;
  assert.deepEqual(seats.map(s => s.id), ['seat:0', 'seat:1', 'seat:3']);
  assert.ok(seats[2]!.out);
  Object.assign(turn.state.observation.view.players.find(p => p.player === 2)!, { status: 'left', lost: 'conceded' });
  const gone = livePlayModel(turn, [])!;
  assert.deepEqual(gone.player.out, { label: 'You conceded', short: 'You, out' });
  // A seat that has left holds no pool.
  assert.equal(gone.player.pool, undefined);

  // Stack aliases resolve spell object handles to stack card names; multi-face excluded from printedSources
  const aliases = stackAliases({ stack: [{ handle: 'entry-1', spell: 'object-1' }, { handle: 'entry-2', spell: 'entry-2' }, { spell: 'object-3' }] } as unknown as Parameters<typeof stackAliases>[0]);
  assert.deepEqual([...aliases], [['object-1', 'entry-1']]);
  const surf = decisionSurface({ player: 0, token: 't-x', reason: { reason: 'announce_x' }, candidates: [], shape: { shape: 'number', min: '0', max: null } } as unknown as Decision,
    [{ handle: 'entry-1', name: 'Card A' }, { handle: 'object-1', name: 'Card A' }],
    { source: { kind: 'spell', oracle_id: 'synthetic', text: 'Synthetic text', object: 'object-1' } } as unknown as Parameters<typeof decisionSurface>[2]);
  assert.ok(surf.status === 'supported' && surf.control.kind === 'quantity' && surf.control.subject?.label === 'Card A');
  // X beside its own cost: the spell's (Toxic Deluge's is additional), or the ability's (Chatterfang, Squirrel General).
  const ability = { kind: 'activated', oracle_id: '', text: '{B}, Sacrifice X Squirrels: Target creature gets +X/-X until end of turn.' } as const;
  assert.deepEqual([xCost({ ...ability, kind: 'spell' }, '{X}{R}'), xCost({ ...ability, kind: 'spell' }, '{X}{X}{R}', [{ label: 'Surge {X}{R}', instead: true }]), xCost({ ...ability, kind: 'spell' }, '{2}{B}'), xCost({ ...ability, kind: 'spell', text: 'As an additional cost to cast this spell, pay X life.\nAll creatures get -X/-X until end of turn.' }, '{2}{B}'), xCost(ability, '{2}{G}'), xCost({ ...ability, text: 'Cycling {X}{U} ({X}{U}, Discard this card: Draw a card.)' }, null)],
    ['{X}{R}', '{X}{R}', null, 'X life', '{B}, Sacrifice X Squirrels', null]);
  const imaged = metadata.find(c => c.faces[0]!.name === 'Plains')!;
  assert.equal(printedSources(metadata).get(imaged.oracle_id)?.image, null);
  const twoFace: (typeof metadata)[number] = { ...imaged, oracle_id: 'synthetic-two-face', faces: [imaged.faces[0]!, { ...imaged.faces[0]! }] };
  assert.equal(printedSources([...metadata, twoFace], route).has('synthetic-two-face'), false);
  // CR 709.4: a split card off the stack is both halves; the preview turns to the other one.
  const halves: typeof twoFace = { ...twoFace, faces: [{ ...imaged.faces[0]!, name: 'Left' }, { ...imaged.faces[0]!, name: 'Right' }] };
  const sp = structuredClone(resume);
  if (sp.state.status !== 'available') assert.fail();
  const inHand = sp.state.observation.view.objects.find(o => o.zone.zone === 'hand')!;
  Object.assign(inHand, { oracle_id: halves.oracle_id, faces: { layout: 'split', front_name: 'Left', back_name: 'Right', active_face: null } });
  // A trigger whose source has gone names every face of its printed card.
  sp.state.observation.view.stack = [{ spell: null, controller: 0, cast_complete: true, targets: [], handle: 'tr',
    triggered: { handle: 'ta', ability: { origin: 'intrinsic', index: 0 }, oracle_id: halves.oracle_id, source: { announced: 'gone', current: null } } }];
  sp.state.observation.view.effects = [{ kind: 'prevent_damage', handle: 'fog', text: 'Prevent all combat damage', affects: 'everyone', table: true,
    origin: { source: { announced: 'gone', current: null }, oracle_id: imaged.oracle_id, controller: 0 },
    duration: { duration: 'end_of_turn', turn: sp.state.observation.view.turn.number }, mark: { icon: 'shield', tone: 'good' } }];
  const spModel = livePlayModel(sp, [...metadata, halves], route)!;
  const splitCard = spModel.hand.cards.find(c => c.id === inHand.handle)!;
  assert.deepEqual([splitCard.face.name, splitCard.otherFace?.name], ['Left // Right', 'Right']);
  // CR 702.102b: a fused split spell on the stack is both halves.
  const fused = { ...inHand, zone: { zone: 'stack' }, faces: { ...inHand.faces!, active_face: 'fused' } } as typeof inHand;
  const worded: typeof halves = { ...halves, faces: [{ ...halves.faces[0]!, oracle_text: 'Left text.\nFuse', mana_cost: '{1}{R}' }, { ...halves.faces[1]!, oracle_text: 'Right text.\nFuse', mana_cost: '{W}' }] };
  const roomPrint: typeof halves = { ...worded, faces: [{ ...worded.faces[0]!, type_line: 'Enchantment — Room' }, { ...worded.faces[1]!, type_line: 'Enchantment — Room' }] };
  const fusedFace = facesOf(fused, printedCards([...metadata, worded]), route).face;
  assert.deepEqual([fusedFace.name, fusedFace.text, fusedFace.manaCost], ['Left // Right', 'Left text.\nRight text.\nFuse', '{1}{R} // {W}']);
  // CR 709.5: a Room is named by the doors core lists unlocked; each locked one is marked with its printed cost, and Rooms locked apart never group.
  const door = (unlocked: string[], handle: string) => ({ ...inHand, handle, zone: { zone: 'battlefield' }, names: unlocked.map((h) => h === 'left' ? 'Left' : 'Right'),
    marks: unlocked.map((half) => ({ name: 'unlocked', half })), characteristics: { ...inHand.characteristics!, subtypes: ['Room'] } }) as typeof inHand;
  const rooms = structuredClone(sp);
  if (rooms.state.status !== 'available') assert.fail();
  // A one-faced card that became a copy of the Room sends no faces of its own, and is named the same (CR 707.2).
  const roomCopy = { ...door([], 'copy-1'), faces: null, oracle_id: imaged.oracle_id, copied_oracle_id: halves.oracle_id };
  rooms.state.observation.view.objects.push(door(['right'], 'room-1'), door([], 'room-2'), door(['left', 'right'], 'room-3'), roomCopy);
  const fielded = livePlayModel(rooms, [...metadata, roomPrint], route)!.battlefield.flat().flatMap((l) => l.cards);
  const roomCards = fielded.filter((c) => c.id.startsWith('room-')), mirrored = fielded.find((c) => c.id === 'copy-1')!;
  assert.deepEqual([mirrored.face.name, mirrored.doors?.map((d) => d.locked), mirrored.facts?.[0]], ['Locked Room', [true, true], `${imaged.faces[0]!.name}, as a copy`]);
  assert.deepEqual(roomCards.map((c) => [c.face.name, c.face.manaCost, c.doors?.map((d) => `${d.name} ${d.locked ? `locked ${d.cost}` : 'open'}`)]),
    [['Right', '{W}', ['Left locked {1}{R}', 'Right open']], ['Locked Room', null, ['Left locked {1}{R}', 'Right locked {W}']], ['Left // Right', '{1}{R} // {W}', undefined]]);
  assert.equal(new Set(roomCards.map((c) => c.stackKey)).size, 3);
  // Urza, Prince of Kroog copying a transformed card: named by the face that is up, its added type stated beside art that lacks it.
  Object.assign(inHand, { oracle_id: '', copied_oracle_id: halves.oracle_id, zone: { zone: 'battlefield' }, token: { name: 'Left', keywords: [] }, names: ['Right'], copy_exceptions: { added_subtypes: ['Soldier'] },
    faces: { layout: 'transforming', front_name: 'Left', back_name: 'Right', active_face: 'back' }, characteristics: { kind: 'creature', colors: ['W', 'B'], subtypes: ['Gargoyle', 'Soldier'], power: '1', toughness: '1' } });
  const turned = livePlayModel(sp, [...metadata, halves], route)!.battlefield.flat().flatMap(l => l.cards).find(c => c.id === inHand.handle)!;
  assert.deepEqual([turned.face.name, turned.otherFace?.name, turned.facts?.includes(turned.imageFact!), turned.imageFact, turned.face.typeLine], ['Right', 'Left', true, 'Now: white and black creature — Gargoyle Soldier', 'Creature — Gargoyle Soldier']);
  // CR 707.2: a two-faced card that became a copy still sends its own faces, and is named as what it copies.
  const { token: _, copy_exceptions: __, ...plain } = inHand;
  const became = (copied: string, name: string) => faceOf({ ...plain, faces: { ...plain.faces!, active_face: 'front' }, oracle_id: halves.oracle_id, copied_oracle_id: copied, names: [name] },
    printedCards([...metadata, halves]), route).name;
  // Another card, and the same card's other face.
  assert.deepEqual([became(imaged.oracle_id, imaged.faces[0]!.name), became(halves.oracle_id, 'Right')], [imaged.faces[0]!.name, 'Right']);
  const privatePrint = printed.get(imaged.oracle_id)!.image!;
  assert.match(privatePrint, /^\/api\/card-images\/private\/grid\//);
  assert.deepEqual([splitCard.face.image, spModel.stack?.cards[0]?.face.image, spModel.effects?.[0]?.source.image], [privatePrint, privatePrint, privatePrint]);
  assert.equal(route(privatePrint.replace('/private/', '/public/'), 'hand'), null);
  assert.equal(spModel.stack?.cards[0]?.face.name, 'Left // Right: trigger');
  // Every visible object off the stack is named for decision options.
  assert.equal(spModel.objects.size, sp.state.observation.view.objects.filter(o => o.zone.zone !== 'stack').length);
});
test('the bar at a limit names its cause only when told it, the room Go on makes, and the most a game holds', () => {
  const go_on = { to: 1024, next: 1024, player: 0 };
  assert.deepEqual(([
    [{ limit: 'tokens', number: 512, go_on }, 'Krenko'], [{ limit: 'tokens', number: 512, go_on }, null], [{ limit: 'tokens', number: 2048 }, null],
    [{ limit: 'things_at_once', number: 2048, go_on }, 'Krenko'], [{ limit: 'damage', number: 8192 }, 'Krenko'], [{ limit: 'view' }, null], [{ limit: 'other' }, null],
  ] as [LimitStop, string | null][]).map(([stop, card]) => { const { label, prompt } = limitWords(stop, card); return `${label}: ${prompt}`; }), [
    'Game paused: Krenko would bring the table past 512 tokens and copies.', 'Game paused: This would pass 512 tokens and copies.',
    'Game stopped: This would pass 2,048 tokens and copies, the most a game can hold.', 'Game paused: Krenko would make more than 2,048 things happen at once.',
    'Game stopped: Krenko would deal damage more than 8,192 times at once, the most a game can hold.',
    'Game stopped: The table has grown too big to send to your screen.', 'Game stopped: This is more than a game can hold.',
  ]);
  assert.partialDeepStrictEqual(goingOnWords('things_at_once', { ...go_on, next: 4096 }),
    { prompt: 'Making room for 4,096 things at once.', note: 'This may take several seconds. You can look round the table.' }, 'the time goes by the room, not by the limit’s own number');
});

test('static condition answers reach each row, null and absent show nothing, and different answers stay apart', () => {
  const changed = structuredClone(resume);
  if (changed.state.status !== 'available') assert.fail();
  const card = changed.state.observation.view.objects.find(o => o.zone.zone === 'hand')!;
  const lines = [
    { index: 0, text: 'Coven — As long as you control three or more creatures with different powers, you may cast creature spells from the top of your library.', holds: false },
    { index: 1, text: 'As long as you have 30 or more life, this creature gets +5/+5 and has flying.', holds: true },
    { index: 2, text: 'You may play lands from the top of your library.', holds: null },
    { index: 3, text: 'You may look at the top card of your library any time.' },
  ];
  Object.assign(card, { zone: { zone: 'battlefield' }, statics: lines });
  const rows = livePlayModel(changed, metadata)!.effects!.filter(e => e.endsLabel === 'Static abilities');
  assert.deepEqual(rows.map(e => e.holds), [false, true, undefined, undefined]);
  assert.deepEqual([staticLabel(lines[0]!.text), staticLabel(lines[1]!.text), staticLabel('Gets +2/+2 as long as you control an artifact.'), staticLabel('Creatures you control have vigilance.')],
    ['Coven', 'As long as you have 30 or more life', 'As long as you control an artifact', 'Creatures you control have vigilance.']);
  const fx = (id: string, holds?: boolean | null) => ({ id, text: 'Same', ends: 'ongoing' as const, endsLabel: 'Static abilities', duration: 'printed', source: { name: 'Card' }, cards: [id], ...(holds !== undefined ? { holds } : {}) });
  const all = [fx('t1', true), fx('f1', false), fx('t2', true), fx('n1', null), fx('u1')];
  assert.deepEqual([effectLine(all, 't1')!.cards, effectLine(all, 'f1')!.cards, effectLine(all, 'n1')!.cards], [['t1', 't2'], ['f1'], ['n1', 'u1']]);
});
