import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import { parseOracleText } from '../src/index.ts';
import { lex } from '../src/lexer.ts';
import { Cursor } from '../src/parser/cursor.ts';
import { parseSentences } from '../src/parser/effects.ts';

// Oracle text checked in the frozen source. CR609.3 (exhaustion),701.13
// (exile),701.20a/b (revealed cards stay in their zone) define these scans.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
const n = (value: number) => ({ amount: 'fixed', value });
const you = { player: 'you' };
const lib = { zone: 'library', owner: 'your' };
const scan = (matching: object, count: object = n(1), operation = 'reveal') => ({
  effect: 'scan-library', who: you, operation, library: lib, until: { count, matching },
});
function abilities(text: string, name?: string, typeLine?: string) {
  const r = parseOracleText(text, name, { typeLine, includeSourceProvenance: true });
  assert.ok(r.ok, JSON.stringify(r.lines));
  return JSON.parse(JSON.stringify(r.abilities));
}

describe('sequential library scans', () => {
  it('parses frozen Creative Technique\'s scan, exile and cast instructions', () => {
    const fixture = new URL('./fixtures/ramos/c336b735-3e6b-471e-be7a-84d7402ae2f5.json', import.meta.url);
    const row = readFileSync(fixture, 'utf8').trim();
    assert.equal(createHash('sha256').update(row).digest('hex'), '2e4c46e1c91e48f841d70660fe63a8eff53368560ae51d67123b6509538e909c');
    const { source, status } = JSON.parse(row);
    assert.equal(status, 'unsupported');
    const text: string = source.oracle_text;
    const parse = (oracle: string) => parseOracleText(oracle, source.name, { typeLine: source.type_line, includeSourceProvenance: true });
    const result = parse(text);
    assert.ok(result.ok, JSON.stringify(result.lines));
    const nonland = { nonTypes: ['land'], cls: 'card' };
    const exiledCard = { ref: 'related', number: 'singular', filter: { cls: 'card' },
      relation: { relation: 'event-result', event: 'exile', scope: 'contextual' } };
    assert.deepEqual(result.abilities, [
      { kind: 'keywords', keywords: [{ keyword: 'demonstrate' }] },
      { kind: 'spell', abilityWord: undefined, effects: [
        { steps: [{ effect: 'shuffle', who: you, library: lib }, scan(nonland)] },
        { steps: [
          { effect: 'exile', what: { ref: 'that', filter: { cls: 'card' } } },
          { effect: 'move-zone', what: { ref: 'rest' }, to: { ...lib, position: 'bottom' }, order: 'random' },
        ] },
        { steps: [{ effect: 'play-card', optional: true, instruction: {
          who: you, action: 'cast', what: exiledCard, alternativeCost: { cost: 'without-mana-cost' },
        } }] },
      ] },
    ]);

    for (const changed of [
      text.replace('Shuffle your library, then reveal', 'Reveal'),
      text.replace('Shuffle your library', "Shuffle target player's library"),
      text.replace('a nonland card.', 'two nonland cards.'),
      text.replace('a nonland card.', 'a nonland cards.'),
      text.replace('a nonland card.', 'a nonland card from your graveyard.'),
    ]) assert.equal(parse(changed).ok, false, changed);
    const plural = parse(text.replace('cast the exiled card', 'cast the exiled cards'));
    assert.ok(plural.ok);
  });
  it('keeps Treasure Hunt full revealed pool separate from its nonland stopping match', () => {
    assert.deepEqual(abilities('Reveal cards from the top of your library until you reveal a nonland card, then put all cards revealed this way into your hand.'), [{
      kind: 'spell', effects: [{ steps: [scan({ nonTypes: ['land'], cls: 'card' }), {
        effect: 'move-zone', what: { ref: 'all', filter: { cls: 'card', relation: { relation: 'event-result', event: 'reveal', scope: 'this-way' } } }, to: { zone: 'hand', owner: 'your' },
      }] }],
    }]);
  });
  it('preserves Old Stickfingers X matches, subset destinations, random remainder and intrinsic P/T', () => {
    assert.deepEqual(abilities("When you cast this spell, reveal cards from the top of your library until you reveal X creature cards. Put all creature cards revealed this way into your graveyard, then put the rest on the bottom of your library in a random order.\nOld Stickfingers's power and toughness are each equal to the number of creature cards in your graveyard.", 'Old Stickfingers', 'Legendary Creature — Horror'), [{
      kind: 'triggered', trigger: { trigger: 'cast', who: you, what: { ref: 'this', noun: 'spell' } }, effects: [
        { steps: [scan({ types: ['creature'], cls: 'card' }, { amount: 'x' })] },
        { steps: [
          { effect: 'move-zone', what: { ref: 'all', filter: { types: ['creature'], cls: 'card', relation: { relation: 'event-result', event: 'reveal', scope: 'this-way' } } }, to: { zone: 'graveyard', owner: 'your' } },
          { effect: 'move-zone', what: { ref: 'rest' }, to: { ...lib, position: 'bottom' }, order: 'random' },
        ] },
      ],
    }, {
      kind: 'static', effect: { static: 'cda-pt', what: { ref: 'self' }, stat: 'both', value: { amount: 'count', of: { types: ['creature'], cls: 'card', zone: { zone: 'graveyard', owner: 'your' } } } },
    }]);
  });
  it('keeps Territorial Bruntar exile distinct from revealing and a later timed casting permission', () => {
    assert.deepEqual(abilities('Reach\nLandfall — Whenever a land you control enters, exile cards from the top of your library until you exile a nonland card. You may cast that card this turn.', 'Territorial Bruntar', 'Creature — Beast'), [
      { kind: 'keywords', keywords: [{ keyword: 'reach' }] },
      { kind: 'triggered', abilityWord: 'Landfall', trigger: { trigger: 'enters', what: { ref: 'filter', filter: { types: ['land'], control: 'you' }, count: n(1) } }, effects: [
        { steps: [scan({ nonTypes: ['land'], cls: 'card' }, n(1), 'exile')] },
        { steps: [{ effect: 'grant-play-permission', permission: { who: you, action: 'cast', what: { ref: 'that', filter: { cls: 'card' } } }, duration: { duration: 'this-turn' } }] },
      ] },
    ]);
  });
  it('retains Balustrade Spy target identity and actor across the following move', () => {
    const target = { player: 'target-player', selectionId: 'line:1:5' };
    assert.deepEqual(abilities('Flying\nWhen this creature enters, target player reveals cards from the top of their library until they reveal a land card, then puts those cards into their graveyard.', 'Balustrade Spy', 'Creature — Vampire Rogue'), [
      { kind: 'keywords', keywords: [{ keyword: 'flying' }] },
      { kind: 'triggered', trigger: { trigger: 'enters', what: { ref: 'this', noun: 'creature' } }, effects: [{ steps: [
        { ...scan({ types: ['land'], cls: 'card' }), who: target, library: { zone: 'library', owner: 'their' } },
        { effect: 'move-zone', who: target, what: { ref: 'that', filter: { cls: 'card' }, plural: true }, to: { zone: 'graveyard', owner: 'their' } },
      ] }] },
    ]);
  });
  it('keeps zero, multiple and per-player stopping counts distinct', () => {
    for (const count of [0, 1, 4]) assert.deepEqual(abilities(`Reveal cards from the top of your library until you reveal ${count} land cards.`), [{
      kind: 'spell', effects: [{ steps: [scan({ types: ['land'], cls: 'card' }, n(count))] }],
    }]);
    assert.deepEqual(abilities('Each opponent exiles cards from the top of their library until they exile a nonland card.'), [{
      kind: 'spell', effects: [{ steps: [{ ...scan({ nonTypes: ['land'], cls: 'card' }, n(1), 'exile'), who: { player: 'each-opponent' }, library: { zone: 'library', owner: 'their' } }] }],
    }]);
  });
  it('rejects changed actor/action, implicit count, foreign pool and unsupported scan order; restores context', () => {
    for (const text of [
      'Reveal cards from the top of your library until they reveal a creature card.',
      'Each opponent reveals cards from the top of their library until you reveal a land card.',
      'Reveal cards from the top of your library until you exile a land card.',
      'Exile cards from the top of your library until you reveal a land card.',
      'Reveal cards from the top of your library until you reveal creature cards.',
      'Reveal cards from the top of your library until you reveal a creature card from your graveyard.',
      'Reveal cards from the bottom of your library until you reveal a land card.',
      'Reveal cards from the top of library until you reveal a land card.',
      'Reveal cards from the top of your library until you reveal a creature card or a land card.',
      'Reveal cards from your hand at random until you reveal a land card.',
    ]) assert.equal(parseOracleText(text).ok, false, text);
    const c = new Cursor(lex('Target opponent exiles cards from the top of their library until you reveal a land card.'));
    const ctx = { modalOptions: [], lastPlayer: you as { player: 'you' } };
    const original = JSON.stringify(ctx);
    assert.equal(parseSentences(c, ctx), null);
    assert.equal(c.pos, 0);
    assert.equal(JSON.stringify(ctx), original);
  });
});

describe('hand reveal ownership', () => {
  it('stores the revealed hand owner independently of the player performing the action', () => {
    for (const owner of ['your', 'their']) assert.deepEqual(abilities(`Target opponent reveals ${owner} hand.`), [{ kind: 'spell', effects: [{ steps: [{
      effect: 'reveal', who: { player: 'target-opponent', selectionId: 'line:0:0' }, what: { ref: 'all', filter: { cls: 'card', zone: { zone: 'hand', owner } } },
    }] }] }]);
    assert.equal(parseOracleText('Reveal hand.').ok, false);
  });
});
