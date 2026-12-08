import assert from 'node:assert/strict';
import test from 'node:test';
import type { PlayLogPart } from '@multiverse/game-ui';
import type { PresentationArtifact } from '../generated/presentation.d.ts';
import { liveLogPanel, observeLog, type LiveLog, type LogStep } from '../web/src/presentation/live-log.ts';
import type { View } from '../web/src/presentation/live-play.ts';
import { extendTrail, TRAIL_STEPS } from '../web/src/session/read-state.ts';
import opening from './current-opening.ts';

// Synthetic structural samples: handles, Oracle ids and names are placeholders,
// not card facts. Each test pins what the log says for one change between views.
type VisibleObject = View['objects'][number];
type Player = View['players'][number];
type Zone = VisibleObject['zone'];
const base = opening.resume.state.observation.view as unknown as View;
const NAMES: Record<string, string> = { alpha: 'Alpha', bravo: 'Bravo', land: 'Plain Land', bolt: 'Zap', bear: 'Bear', relic: 'Relic' };
const metadata = { cards: Object.entries(NAMES).map(([oracle_id, name]) => ({ oracle_id, faces: [{ face_index: 0, name, image_url: null, mana_cost: null, type_line: null, oracle_text: null }] })) } as unknown as PresentationArtifact;
const KIND: Record<string, string> = { alpha: 'creature', bravo: 'creature', land: 'land', bolt: 'instant', bear: 'creature', relic: 'artifact' };

const hand = (owner = 0): Zone => ({ zone: 'hand', owner });
const yard = (owner = 0): Zone => ({ zone: 'graveyard', owner });
const field: Zone = { zone: 'battlefield' }, stack: Zone = { zone: 'stack' };
function card(handle: string, oracle: string, zone: Zone, owner = 0, extra: Partial<VisibleObject> = {}): VisibleObject {
  return {
    handle, oracle_id: oracle, zone, owner, controller: owner, tapped: false, attack_ready: false, marked_damage: '0', names: [NAMES[oracle] ?? oracle],
    characteristics: { kind: KIND[oracle] ?? 'creature' } as NonNullable<VisibleObject['characteristics']>, ...extra,
  };
}
const seat = (player: number, over: Partial<Player> = {}): Player =>
  ({ player, life: '40', hand_count: 7, library_count: 80, graveyard: [], mana: {}, status: 'live', ...over });
function view(over: Partial<Omit<View, 'turn'>> & { turn?: number; lands?: number; step?: View['turn']['step'] } = {}): View {
  const { turn = 3, lands = 0, step = 'precombat_main', ...rest } = over;
  return {
    ...base, setup: null, active: 0, priority: 0, turn_owner: 0, combat: [], stack: [], objects: [], random_outcomes: [],
    players: [seat(0), seat(1)], ...rest, turn: { number: turn, step, lands_played: lands },
  } as View;
}
function spell(handle: string, controller = 0, extra: Partial<View['stack'][number]> = {}): View['stack'][number] {
  return { spell: handle, controller, cast_complete: true, targets: [], handle: null, ...extra };
}
let cursor = 0;
const steps = (...views: View[]): LogStep[] => views.map((v) => ({ cursor: String(++cursor), observation: { ...opening.resume.state.observation, view: v } as unknown as LogStep['observation'] }));
const read = (...views: View[]) => observeLog(null, 'match', steps(...views));
const text = (part: PlayLogPart) => (typeof part === 'string' ? part : `[${part.name}]`);
/** Every line as text, by seat: "You: Drew [Alpha]", "Seat 2: Drew a card". */
function lines(log: LiveLog, v: View = log.view!): string[] {
  return liveLogPanel(log, v, metadata).turns.flatMap((turn) => turn.runs().flatMap((run) =>
    run.lines.map((line) => `${run.seat ? run.name : 'You'}: ${line.parts.map(text).join('')}`)));
}

test('the opening replays from its tally: mulligans, keeps and the kept hand', () => {
  const setup = (players: [number, boolean, number][], phase: 'declare' | 'bottom' = 'declare') =>
    view({ setup: { round: 0, phase, players: players.map(([player, kept, mulligans_taken]) => ({ player, kept, mulligans_taken })) } as NonNullable<View['setup']> });
  const log = read(setup([[0, false, 1], [1, false, 0]]), setup([[0, false, 2], [1, true, 0]]), setup([[0, true, 2], [1, true, 0]], 'bottom'), view({ turn: 1 }));
  assert.equal(log.since, null);
  assert.deepEqual(lines(log), ['You: Mulliganed', 'You: Mulliganed', 'Seat 2: Kept 7', 'You: Kept 6']);
  const panel = liveLogPanel(log, log.view!, metadata);
  assert.equal(panel.turns.length, 1);
  assert.equal(panel.turns[0]!.label, 'Opening');
  assert.equal(panel.turns[0]!.summary, 'Kept 6 · 2 mulligans');
  assert.equal(panel.totals.label, 'Game');
});

test('a card begun on the battlefield from an opening hand is logged for its controller', () => {
  const setup = (objects: VisibleObject[]) => view({
    objects,
    setup: { round: 0, phase: 'opening_actions', players: [{ player: 0, kept: true, mulligans_taken: 0 }, { player: 1, kept: true, mulligans_taken: 0 }] } as unknown as NonNullable<View['setup']>,
  });
  const relic = card('r', 'relic', field, 1);
  const log = read(setup([]), setup([relic]), view({ turn: 1, step: 'upkeep', objects: [relic] }));
  assert.deepEqual(lines(log), ['You: Kept 7', 'Seat 2: Kept 7', 'Seat 2: Began with [Relic] on the battlefield']);
});

test('a card revealed from an opening hand is logged for its owner by Oracle identity', () => {
  const setup = (known: [number, string][]) => view({
    known_searched_hand: known,
    setup: { round: 0, phase: 'opening_actions', players: [{ player: 0, kept: true, mulligans_taken: 0 }, { player: 1, kept: true, mulligans_taken: 0 }] } as unknown as NonNullable<View['setup']>,
  });
  const log = read(setup([]), setup([[1, 'bear']]), setup([[1, 'bear'], [1, 'relic'], [0, 'bear']]), view({ turn: 1, step: 'upkeep', known_searched_hand: [[1, 'bear'], [1, 'relic'], [0, 'bear']] }));
  assert.deepEqual(lines(log), ['You: Kept 7', 'Seat 2: Kept 7', 'Seat 2: Revealed [Bear]', 'Seat 2: Revealed [Relic]', 'You: Revealed [Bear]']);
});

test('a table opened mid-game says where the log starts and logs nothing before it', () => {
  const log = read(view({ turn: 5, objects: [card('a', 'alpha', field)] }));
  assert.equal(log.since, 5);
  assert.deepEqual(log.entries, []);
  const panel = liveLogPanel(log, log.view!, metadata);
  assert.equal(panel.empty, 'Since turn 5');
  assert.equal(panel.totals.label, 'Since T5');
});

test('your draws name their cards; another player\'s draws are a count, never a card', () => {
  const a = view({ step: 'upkeep', players: [seat(0, { hand_count: 0 }), seat(1, { hand_count: 3, library_count: 50 })] });
  const b = view({ objects: [card('h1', 'alpha', hand())], players: [seat(0, { hand_count: 1, library_count: 79 }), seat(1, { hand_count: 3, library_count: 50 })] });
  const c = view({ turn: 4, active: 1, objects: [card('h1', 'alpha', hand())], players: [seat(0, { hand_count: 1, library_count: 79 }), seat(1, { hand_count: 4, library_count: 49 })] });
  const log = read(a, b, c);
  assert.deepEqual(lines(log), ['You: Drew [Alpha]', 'Seat 2: Drew a card']);
  for (const entry of log.entries.filter((e) => e.player === 1)) assert.ok(entry.parts.every((p) => typeof p === 'string'));
  assert.deepEqual(liveLogPanel(log, log.view!, metadata).totals.counts, { drawn: 2, lands: 0, spells: 0 });
});

test('outside a draw step a card into hand from the library is a search, not a draw', () => {
  const a = view({ objects: [card('h1', 'alpha', hand())], players: [seat(0, { hand_count: 1 }), seat(1, { hand_count: 3, library_count: 50 })] });
  const b = view({ objects: [card('h1', 'alpha', hand()), card('h2', 'bravo', hand())], players: [seat(0, { hand_count: 2, library_count: 79 }), seat(1, { hand_count: 4, library_count: 49 })] });
  const log = read(a, b);
  assert.deepEqual(lines(log), ['You: Put [Bravo] into hand from the library', 'Seat 2: Put a card into hand from the library']);
  assert.deepEqual(liveLogPanel(log, log.view!, metadata).totals.counts, { drawn: 0, lands: 0, spells: 0 });
});

test('a land drop, a cast and its resolution; another player casts from a hidden hand', () => {
  const a = view({ objects: [card('h1', 'land', hand()), card('h2', 'bear', hand())], players: [seat(0, { hand_count: 2 }), seat(1, { hand_count: 5 })] });
  const b = view({ lands: 1, objects: [card('b1', 'land', field), card('s1', 'bear', stack)], stack: [spell('s1')], players: [seat(0, { hand_count: 0 }), seat(1, { hand_count: 5 })] });
  const c = view({ lands: 1, objects: [card('b1', 'land', field), card('b2', 'bear', field), card('s2', 'relic', stack, 1)], stack: [spell('s2', 1)],
    players: [seat(0, { hand_count: 0 }), seat(1, { hand_count: 4 })] });
  const log = read(a, b, c);
  assert.deepEqual(lines(log), ['You: Played [Plain Land]', 'You: Cast [Bear]', 'You: Resolved [Bear]', 'Seat 2: Cast [Relic]']);
  const turn = liveLogPanel(log, log.view!, metadata).turns[0]!;
  assert.deepEqual(turn.counts, { drawn: 0, lands: 1, spells: 2 });
  assert.deepEqual(turn.played.map((p) => [p.card.name, p.seat]), [['Plain Land', 0], ['Bear', 0], ['Relic', 1]]);
});

test('a spell is cast once its casting completes, from where it came; a cast taken back logs nothing', () => {
  const a = view({ objects: [card('g1', 'bolt', yard()), card('h1', 'bear', hand())] });
  const b = view({ objects: [card('s1', 'bolt', stack), card('h1', 'bear', hand())], stack: [spell('s1', 0, { cast_complete: false })] });
  const c = view({ objects: [card('s1', 'bolt', stack), card('h1', 'bear', hand())], stack: [spell('s1')] });
  assert.deepEqual(lines(read(a, b)), []);
  assert.deepEqual(lines(read(a, b, c)), ['You: Cast [Zap] from the graveyard']);
  const d = view({ objects: [card('g1', 'bolt', yard()), card('s2', 'bear', stack)], stack: [spell('s2', 0, { cast_complete: false })] });
  const back = view({ objects: [card('g1', 'bolt', yard()), card('h2', 'bear', hand())] });
  assert.deepEqual(lines(read(a, d, back)), []);
});

test('deaths, discards, mills and tokens read by where a card came from', () => {
  const a = view({ objects: [card('b1', 'bear', field, 1)], players: [seat(0), seat(1, { hand_count: 5, library_count: 40 })] });
  // Seat 2's hand shrank by one: one card was discarded; the other left the library.
  const b = view({ objects: [card('g1', 'bear', yard(1), 1), card('g2', 'alpha', yard(1), 1), card('g3', 'bravo', yard(1), 1),
    card('t1', 'relic', field, 0, { token: { name: 'Gem', keywords: [] } }), card('t2', 'relic', field, 0, { token: { name: 'Gem', keywords: [] } })],
  players: [seat(0), seat(1, { hand_count: 4, library_count: 39 })] });
  assert.deepEqual(lines(read(a, b)), ['Seat 2: [Bear] died', 'Seat 2: Discarded [Alpha]', 'Seat 2: Milled [Bravo]', 'You: Created 2 [Gem]']);
});

test('a copy of a spell names its original card but never pairs with that card\'s move', () => {
  // Core names the card a copy of a spell has the values of (CR 707.2); the
  // copy ceases to exist off the stack (CR 707.10a), so the card arriving in
  // the graveyard is the original's.
  const copied = { spell_copy: true };
  const a = view({ objects: [card('s1', 'bolt', stack)], stack: [spell('s1')] });
  const b = view({ objects: [card('c1', 'bolt', stack), card('c2', 'bolt', stack), card('s1', 'bolt', stack)],
    stack: [spell('s1'), spell('c1', 0, copied), spell('c2', 0, copied)] });
  const c = view({ objects: [card('c1', 'bolt', stack), card('g1', 'bolt', yard())], stack: [spell('c1', 0, copied)] });
  assert.deepEqual(lines(read(a, b, c)), ['You: Copied [Zap]', 'You: Copied [Zap]', 'You: Resolved [Zap]']);
});

test('a created token copy is shown with the art of the card core names; a recipe token has none', () => {
  // Core names the printed card a copy shows (CR 707.2); the log draws it like the table.
  const url = 'https://cards.scryfall.io/normal/front/0/0/00000000-0000-0000-0000-000000000000.jpg';
  const art = { cards: metadata.cards.map((c) => (c.oracle_id === 'bear' ? { ...c, faces: [{ ...c.faces[0]!, image_url: url }] } : c)) } as PresentationArtifact;
  const b = view({ objects: [card('t1', '', field, 0, { names: ['Bear'], token: { name: 'Bear', keywords: [], copied_oracle_id: 'bear' } }),
    card('t2', '', field, 0, { names: ['Gem'], token: { name: 'Gem', keywords: [] } })] });
  const log = read(view(), b);
  const parts = liveLogPanel(log, log.view!, art).turns.flatMap((turn) => turn.runs().flatMap((run) => run.lines.flatMap((line) => line.parts)))
    .filter((part) => typeof part !== 'string');
  assert.deepEqual(parts.map((part) => [part.name, part.image]), [['Bear', url], ['Gem', null]]);
});

test('a card fetched from another player\'s library is not a draw', () => {
  const a = view({ players: [seat(0), seat(1, { hand_count: 5, library_count: 40 })] });
  const b = view({ objects: [card('b1', 'land', field, 1)], players: [seat(0), seat(1, { hand_count: 5, library_count: 39 })] });
  assert.deepEqual(lines(read(a, b)), ['Seat 2: Put [Plain Land] onto the battlefield']);
});

test('attacks, blocks, life and dice', () => {
  const objects = [card('x', 'alpha', field), card('y', 'bravo', field), card('z', 'bear', field, 1)];
  const a = view({ objects });
  const b = view({ objects, combat: [{ attacker: 'x', defender: 1, blocked: false, blockers: [] }, { attacker: 'y', defender: 1, blocked: false, blockers: [] }] });
  const c = view({ objects, combat: [{ attacker: 'x', defender: 1, blocked: true, blockers: ['z'] }, { attacker: 'y', defender: 1, blocked: false, blockers: [] }],
    players: [seat(0), seat(1, { life: '37' })],
    random_outcomes: [{ kind: 'dice', id: 4, turn: 3, player: 1, source: { kind: 'effect' }, dice: [{ sides: 20, natural: 14 }] } as NonNullable<View['random_outcomes']>[number]] });
  assert.deepEqual(lines(read(a, b, c)), [
    'You: Attacked Seat 2 with [Alpha], [Bravo]', 'Seat 2: Blocked [Alpha] with [Bear]', 'Seat 2: Lost 3 life (37)', 'Seat 2: Rolled a d20: 14',
  ]);
});

test('a reconnect, a repeated page or a resume at a newer cursor never repeats a line; another match starts over', () => {
  const a = view({ players: [seat(0), seat(1, { hand_count: 3, library_count: 50 })] });
  const b = view({ players: [seat(0), seat(1, { hand_count: 4, library_count: 49 })] });
  const first = steps(a, b);
  const log = observeLog(null, 'match', first);
  assert.equal(observeLog(log, 'match', first), log);
  const resumed = observeLog(log, 'match', [...first, ...steps(b)]);
  assert.deepEqual(resumed.entries, log.entries);
  assert.equal(resumed.entries.length, 1);
  assert.deepEqual(observeLog(resumed, 'other', steps(b)).entries, []);
});

test('the session trail keeps every committed view of a page, in cursor order', () => {
  const observation = opening.resume.state.observation as unknown as LogStep['observation'];
  const resume = { ...opening.resume, next: '5', state: { status: 'available', observation } } as unknown as Parameters<typeof extendTrail>[1];
  const first = extendTrail([], resume);
  assert.deepEqual(first.map((s) => s.cursor), ['5']);
  assert.equal(extendTrail(first, resume), first);
  const entry = (n: number) => ({ cursor: String(n), publication: { kind: 'view_replaced' as const, observation } });
  const page = { protocol_version: 1, next: '40', has_more: false,
    entries: [entry(4), entry(6), { cursor: '7', publication: { kind: 'lifecycle', status: {} } }, ...Array.from({ length: 33 }, (_, i) => entry(8 + i))] } as unknown as Parameters<typeof extendTrail>[2];
  const trail = extendTrail(first, resume, page);
  assert.deepEqual(trail.slice(0, 3).map((s) => s.cursor), ['5', '6', '8']);
  assert.equal(trail.length, 35);
  assert.equal(extendTrail(trail, resume, { ...page!, entries: Array.from({ length: 40 }, (_, i) => entry(41 + i)) }).length, TRAIL_STEPS);
});

const gem = { token: { name: 'Gem', keywords: [] } } as Partial<VisibleObject>;
const exile: Zone = { zone: 'exile' };
test('a card never pairs with one in its own zone, and a token pairs only by handle', () => {
  // A flicker: no card came from the battlefield onto it.
  assert.deepEqual(lines(read(view({ objects: [card('b1', 'bear', field)] }), view({ objects: [card('b2', 'bear', field)] }))),
    ['You: [Bear] left the battlefield', 'You: Put [Bear] onto the battlefield']);
  // One Gem sacrificed, another made.
  assert.deepEqual(lines(read(view({ objects: [card('t1', 'relic', field, 0, gem)] }), view({ objects: [card('t2', 'relic', field, 0, gem)] }))),
    ['You: [Gem] left the battlefield', 'You: Created [Gem]']);
  // A land drop while an identical land is destroyed.
  const a = view({ objects: [card('h1', 'land', hand()), card('f1', 'land', field)], players: [seat(0, { hand_count: 1 }), seat(1)] });
  const b = view({ lands: 1, objects: [card('f2', 'land', field), card('g1', 'land', yard())], players: [seat(0, { hand_count: 0 }), seat(1)] });
  const log = read(a, b);
  assert.deepEqual(lines(log), ['You: Played [Plain Land]', 'You: [Plain Land] went to the graveyard']);
  assert.deepEqual(liveLogPanel(log, log.view!, metadata).totals.counts, { drawn: 0, lands: 1, spells: 0 });
});

test('face-down cards pair by a shared identity, or as a face-down spell resolving', () => {
  const down = { face_down: true } as Partial<VisibleObject>;
  // Another player's morph: no identity, but it resolves face down.
  const a = view({ active: 1, objects: [card('s1', '', stack, 1, down)], stack: [spell('s1', 1)] });
  const b = view({ active: 1, objects: [card('b1', '', field, 1, down)] });
  assert.deepEqual(lines(read(a, b)).map((l) => l.replace(/\[.*\]/, '[card]')), ['Seat 2: Resolved [card]']);
  // Your foretold card, cast from exile.
  const c = view({ objects: [card('e1', 'bolt', exile, 0, down)] });
  const d = view({ objects: [card('s2', 'bolt', stack)], stack: [spell('s2')] });
  assert.deepEqual(lines(read(c, d)), ['You: Cast [Zap] from exile']);
  // A card guessed to leave the library never cancels a draw the counts show.
  const e = view({ turn: 4, active: 1, step: 'upkeep', players: [seat(0), seat(1, { hand_count: 3, library_count: 50 })] });
  const f = view({ turn: 4, active: 1, objects: [card('x1', '', field, 1, down)], players: [seat(0), seat(1, { hand_count: 4, library_count: 49 })] });
  assert.deepEqual(lines(read(e, f)).map((l) => l.replace(/\[.*\]/, '[card]')), ['Seat 2: Drew a card', 'Seat 2: Put [card] onto the battlefield']);
});

test('a resume after a gap marks it and starts a new comparison, guessing no moves', () => {
  const a = view({ objects: [card('b1', 'bear', field)] });
  const log = read(a, a);
  const gap = view({ objects: [card('g1', 'bear', yard())], players: [seat(0, { life: '31' }), seat(1)] });
  const resumed = observeLog(log, 'match', steps(gap).map((s) => ({ ...s, resume: true as const })));
  assert.deepEqual(lines(resumed), ['You: Reconnected']);
  // A resume that shows nothing new adds nothing.
  assert.deepEqual(observeLog(resumed, 'match', steps(gap).map((s) => ({ ...s, resume: true as const }))).entries, resumed.entries);
  // The next view compares with the resumed one.
  assert.deepEqual(lines(observeLog(resumed, 'match', steps(view({ objects: [card('g1', 'bear', yard())], players: [seat(0, { life: '30' }), seat(1)] })))),
    ['You: Reconnected', 'You: Lost 1 life (30)']);
});

test('a card that stops showing in another player\'s hand logs nothing', () => {
  const a = view({ objects: [card('r1', 'alpha', hand(1), 1)], players: [seat(0), seat(1, { hand_count: 4 })] });
  const b = view({ players: [seat(0), seat(1, { hand_count: 4 })] });
  assert.deepEqual(lines(read(a, b)), []);
});

test('one view across cleanup and the next turn\'s draw files each line under its turn', () => {
  const a = view({ step: 'end', objects: [card('h1', 'alpha', hand())], players: [seat(0, { hand_count: 8 }), seat(1, { hand_count: 3, library_count: 50 })] });
  const b = view({ turn: 4, active: 1, objects: [card('g1', 'alpha', yard())], players: [seat(0, { hand_count: 7 }), seat(1, { hand_count: 4, library_count: 49 })] });
  const panel = liveLogPanel(read(a, b), b, metadata);
  assert.deepEqual(panel.turns.map((t) => [t.label, t.runs().flatMap((r) => r.lines.map((l) => l.parts.map(text).join('')))]),
    [['Turn 3', ['Discarded [Alpha]']], ['Turn 4', ['Drew a card']]]);
});
