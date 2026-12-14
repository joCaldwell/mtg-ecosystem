import { ownOriginImages, seatHandle } from '../web/src/presentation/live-play.ts';
import assert from 'node:assert/strict';
import test from 'node:test';
import { handBadge } from '@multiverse/game-ui/badges';
import type { PlayCard, PlayLogPart } from '@multiverse/game-ui';
import type { PresentationArtifact } from '../generated/presentation.d.ts';
import { decisionBudget, heldSeat, owedBy, stepBeats, withArrivals } from '../web/src/presentation/live-beats.ts';
import { dismissReveal, observeReveals } from '../web/src/presentation/reveal-feed.ts';
import { liveLogPanel, observeLog, voteProgress, type LiveLog, type LogStep } from '../web/src/presentation/live-log.ts';
import type { View } from '../web/src/presentation/live-play.ts';
import opening from './current-opening.ts';
import presentation from '../fixtures/foundations-opening/presentation.json' with { type: 'json' };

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
const text = (part: PlayLogPart) => (typeof part === 'string' ? part : 'word' in part ? part.word : `[${part.name}]`);
/** Every line as text, by seat: "You: Drew [Alpha]", "Seat 2: Drew a card". */
function lines(log: LiveLog, v: View = log.view!): string[] {
  return liveLogPanel(log, v, metadata).turns.flatMap((row) => row.turns ?? [row]).flatMap((turn) => turn.runs().flatMap((run) =>
    run.lines.map((line) => `${run.seat ? run.name : 'You'}: ${line.parts.map(text).join('')}`)));
}

test('public ballots are visible on resume and logged once as a vote progresses', () => {
  const vote = { id: 0, turn: 3, source: { kind: 'spell' as const, oracle_id: 'bolt' }, options: ['death', 'torture'] };
  const first = { voter: 1, choice: 0 }, next = { voter: 0, choice: 1 };
  const a = view({ votes: [{ ...vote, ballots: [first] }] }), b = view({ votes: [{ ...vote, ballots: [first, next] }] });
  assert.equal(voteProgress(b, new Map([[seatHandle(0), 'You']])), 'Seat 2 → death · You → torture');
  assert.deepEqual(lines(read(view(), a, a, b)), ['Seat 2: Voted for death on [Zap]', 'You: Voted for torture on [Zap]']);
});

test('the opening replays from its tally: mulligans, keeps and the kept hand', () => {
  const setup = (players: [number, boolean, number][], phase: 'declare' | 'bottom' = 'declare') =>
    view({ setup: { round: 0, phase, players: players.map(([player, kept, mulligans_taken]) => ({ player, kept, mulligans_taken })) } as NonNullable<View['setup']> });
  const log = read(setup([[0, false, 1], [1, false, 0]]), setup([[0, false, 2], [1, true, 0]]), setup([[0, true, 2], [1, true, 0]], 'bottom'), view({ turn: 1 }));
  assert.equal(log.since, null);
  assert.deepEqual(lines(log), ['You: Mulliganed', 'You: Mulliganed', 'Seat 2: Kept 7', 'You: Kept 6']);
  const panel = liveLogPanel(log, log.view!, metadata);
  assert.equal(panel.turns.length, 1);
  assert.equal(panel.turns[0]!.label, 'Opening');
  assert.equal(panel.turns[0]!.summary, 'Kept 6, 2 mulligans');
  assert.equal(panel.totals.label, 'Game');
});

test('a card revealed from an opening hand is logged for its owner by Oracle identity', () => {
  const setup = (known: [number, string][]) => view({
    known_searched_hand: known,
    setup: { round: 0, phase: 'opening_actions', players: [{ player: 0, kept: true, mulligans_taken: 0 }, { player: 1, kept: true, mulligans_taken: 0 }] } as unknown as NonNullable<View['setup']>,
  });
  const log = read(setup([]), setup([[1, 'bear']]), setup([[1, 'bear'], [1, 'relic'], [0, 'bear']]), view({ turn: 1, step: 'upkeep', known_searched_hand: [[1, 'bear'], [1, 'relic'], [0, 'bear']] }));
  assert.deepEqual(lines(log), ['You: Kept 7', 'Seat 2: Kept 7', 'Seat 2: Revealed [Bear]', 'Seat 2: Revealed [Relic]', 'You: Revealed [Bear]']);
});

test('an in-game hand reveal is logged and shown once; a returning cast or the viewer\'s own look is not', () => {
  const known = (...rows: [number, string][]) => view({ known_searched_hand: rows });
  const casting = view({ known_searched_hand: [[1, 'bear']], objects: [card('s1', 'relic', stack, 1)], stack: [spell('s1', 1, { cast_complete: false })] });
  const mine = view({ known_searched_hand: [[1, 'bear'], [0, 'bear']], stack: [spell('s9', 0)] });
  // Seat 2 reveals a Bear, then Relic leaves its hand to be cast and the cast reverses; you reveal; your spell shows you Seat 2's Alpha.
  const trail = steps(known(), known([1, 'bear']), casting, known([1, 'bear'], [1, 'relic']), mine, view({ known_searched_hand: [[1, 'bear'], [0, 'bear'], [1, 'alpha']] }));
  assert.deepEqual(lines(observeLog(null, 'match', trail)), ['Seat 2: Revealed [Bear]', 'You: Revealed [Bear]']);
  const feed = observeReveals(null, 'match', trail);
  assert.deepEqual(feed.queue.map(({ player, from, cards }) => ({ player, from, cards })),
    [{ player: 1, from: 'hand', cards: ['bear'] }, { player: 0, from: 'hand', cards: ['bear'] }]);
  assert.deepEqual(dismissReveal(feed, 0).queue.map((r) => r.player), [0]);
  // Across a resume gap another player's new row may be your private look: nothing shows.
  assert.deepEqual(observeReveals(null, 'match', [trail[0]!, { ...trail[1]!, cursor: String(BigInt(trail[1]!.cursor) + 2n) }]).queue, []);
});

test('your draws name their cards; another player\'s draws are a count, never a card', () => {
  const a = view({ step: 'upkeep', players: [seat(0, { hand_count: 0 }), seat(1, { hand_count: 3, library_count: 50 })] });
  const b = view({ objects: [card('h1', 'alpha', hand())], players: [seat(0, { hand_count: 1, library_count: 79 }), seat(1, { hand_count: 3, library_count: 50 })] });
  const c = view({ turn: 4, active: 1, objects: [card('h1', 'alpha', hand())], players: [seat(0, { hand_count: 1, library_count: 79 }), seat(1, { hand_count: 4, library_count: 49 })] });
  const log = read(a, b, c);
  assert.deepEqual(lines(log), ['You: Drew [Alpha]', 'Seat 2: Drew a card']);
  for (const entry of log.entries.filter((e) => e.player === 1)) assert.ok(entry.parts.every((p) => typeof p === 'string'));
  const prints = structuredClone(metadata);
  prints.cards[0]!.faces[0]!.image_url = presentation.cards[0]!.faces[0]!.image_url;
  const panel = liveLogPanel(log, log.view!, prints, ownOriginImages('/api/card-images'));
  const drawn = panel.turns.flatMap(row => row.turns ?? [row]).flatMap(turn => turn.runs().flatMap(run => run.lines.flatMap(line => line.parts)))
    .find(part => typeof part !== 'string' && 'key' in part);
  assert.ok(drawn && typeof drawn !== 'string' && 'key' in drawn && drawn.image?.startsWith('/api/card-images/private/grid/') && drawn.preview?.()?.face.image === drawn.image);
  assert.deepEqual(panel.totals.counts, { drawn: 2, lands: 0, spells: 0 });
});
test('a land drop, a cast and its resolution; another player casts from a hidden hand', () => {
  const a = view({ objects: [card('h1', 'land', hand()), card('h2', 'bear', hand())], players: [seat(0, { hand_count: 2 }), seat(1, { hand_count: 5 })] });
  const b = view({ lands: 1, objects: [card('b1', 'land', field), card('s1', 'bear', stack)], stack: [spell('s1')], players: [seat(0, { hand_count: 0 }), seat(1, { hand_count: 5 })] });
  const c = view({ lands: 1, objects: [card('b1', 'land', field), card('b2', 'bear', field), card('s2', 'relic', stack, 1)], stack: [spell('s2', 1)],
    players: [seat(0, { hand_count: 0 }), seat(1, { hand_count: 4 })] });
  // Relic leaves the stack for the graveyard (countered, say); a trigger
  // whose source is gone names its printed card.
  const trigger = spell('', 0, { spell: null, handle: 'tr', triggered: { ability: { origin: 'intrinsic', index: 0 }, handle: 'ta', oracle_id: 'alpha', source: { announced: 'gone', current: null } } });
  const d = view({ lands: 1, objects: [card('b1', 'land', field), card('b2', 'bear', field), card('g1', 'relic', yard(1), 1)], stack: [trigger],
    players: [seat(0, { hand_count: 0 }), seat(1, { hand_count: 4 })] });
  const log = read(a, b, c, d);
  assert.deepEqual(lines(log), ['You: Played [Plain Land]', 'You: Cast [Bear]', 'You: Resolved [Bear]', 'Seat 2: Cast [Relic]',
    'Seat 2: [Relic] left the stack for the graveyard', 'You: [Alpha] triggered']);
  const turn = liveLogPanel(log, log.view!, metadata).turns[0]!;
  assert.deepEqual(turn.counts, { drawn: 0, lands: 1, spells: 2 });
  assert.deepEqual(turn.played.map((p) => [p.card.name, p.seat]), [['Plain Land', 0], ['Bear', 0], ['Relic', 1]]);
});
test('a departure the host publishes reads its outcome in its controller\'s colour and lights what it leaves', () => {
  const relic = spell('s2', 1, { handle: 'k2' }), zap = spell('s3', 0, { handle: 'k3', targets: [{ announced: 'b2', current: 'b2' }] });
  const a = view({ objects: [card('b2', 'bear', field), card('s2', 'relic', stack, 1), card('s3', 'bolt', stack)], stack: [relic, zap] });
  const b = view({ objects: [card('b2', 'bear', field), card('g2', 'relic', yard(1), 1), card('g3', 'bolt', yard())] });
  const [first, second] = steps(a, b);
  const log = observeLog(null, 'match', [first!, { ...second!, events: [{ kind: 'resolving', handle: 'k3', passed: [0, 1] },
    { kind: 'departed', handle: 'k2', outcome: { result: 'countered', by: 'k3' }, destination: yard(1) },
    { kind: 'departed', handle: 'k3', outcome: { result: 'resolved' }, destination: yard() }] }]);
  assert.deepEqual(lines(log), ['Seat 2: [Relic] countered by [Zap]', 'You: [Zap] resolved']);
  const [countered, resolved] = liveLogPanel(log, log.view!, metadata).turns.flatMap((row) => row.turns ?? [row]).flatMap((turn) => turn.runs().flatMap((run) => run.lines));
  assert.deepEqual([countered!.parts[2], resolved!.lights], [{ word: 'countered', seat: 1 }, { cards: ['b2'] }]);
});

test('stack beats play events in order: a counter after its counterspell, tagged on top; a run of passes fills its dots', () => {
  const on = (id: string, seat: number) => ({ id, seat: seatHandle(seat), onStack: {} }) as unknown as PlayCard;
  const before = { view: view({ priority: 0, passed: [] }), stack: [on('k2', 1), on('k3', 0)] }, after = { view: view(), stack: [] };
  const beats = stepBeats('7', before, after, [{ kind: 'resolving', handle: 'k3', passed: [0, 1] },
    { kind: 'departed', handle: 'k2', outcome: { result: 'countered', by: 'k3' }, destination: yard(1) }, { kind: 'token_created', creator: 0, object: 't1' },
    { kind: 'departed', handle: 'k3', outcome: { result: 'resolved' }, destination: yard() }]);
  assert.deepEqual(beats.map((b) => [b.departing?.id, b.departing?.outcome, b.stack.map((c) => c.onStack?.outcome ?? c.id), b.fills, b.lands]),
    [['k3', 'resolved', ['k2', 'k3'], [0, 1], [{ kind: 'appear', id: 't1', creator: 0 }]], ['k2', 'countered', ['countered'], [], []]]);
  const passes = stepBeats('8', { ...before, view: view({ passed: [0] }) }, { ...before, view: view({ passed: [0, 1] }) }, []);
  assert.deepEqual(passes.map((b) => [b.passes, b.fills]), [[true, [1]]]);
});
test('a seat chip reads its hand size and life from before each beat until that beat lands', () => {
  const on = (id: string) => ({ id, seat: seatHandle(1), onStack: {} }) as unknown as PlayCard;
  const sized = (n: number) => [seat(0), seat(1, { hand_count: n })];
  const at = { view: view({ priority: 0, passed: [], players: sized(5) }), stack: [on('k2'), on('k3')] };
  const beats = stepBeats('7', at, { view: view({ players: sized(7) }), stack: [] }, [{ kind: 'resolving', handle: 'k3', passed: [0, 1] }, { kind: 'drawn', player: 1, count: '2' },
    { kind: 'departed', handle: 'k3', outcome: { result: 'resolved' }, destination: hand(1) }, { kind: 'resolving', handle: 'k2', passed: [0, 1] },
    { kind: 'moved', from: hand(1), to: yard(1), successor: 'g1' }, { kind: 'life_changed', player: 1, previous: '40', current: '37' },
    { kind: 'departed', handle: 'k2', outcome: { result: 'resolved' }, destination: yard(1) }]);
  const chip = { id: seatHandle(1), life: 37, counters: [handBadge('7')] };
  const read = (landed: boolean, queue = beats) => { const seat = heldSeat(chip, owedBy(queue, landed)); return [seat.life, seat.counters[0]!.value]; };
  assert.deepEqual([read(false), read(true), read(true, beats.slice(1)), read(false, [])], [[40, '5'], [40, '8'], [37, '7'], [37, '7']]);
  // A draw whose hidden put-backs were not published (another seat's Brainstorm) holds nothing.
  const hidden = stepBeats('8', { view: view({ players: sized(0) }), stack: [] }, { view: view({ players: sized(1) }), stack: [] }, [{ kind: 'drawn', player: 1, count: '3' }]);
  assert.deepEqual(read(false, hidden), [37, '7']);
});
test('a trigger the host and bots pass in one page arrives and resolves at speed before the viewer\'s next decision', () => {
  const trigger = { id: 'k9', seat: seatHandle(0), onStack: {} } as unknown as PlayCard;
  const at = (passed: number[], stack: PlayCard[]) => ({ view: view({ priority: 0, passed }), stack });
  const chain = [at([], []), at([], [trigger]), at([0], [trigger]), at([0, 1], [trigger]), at([], [])];
  const beats = withArrivals([], chain.slice(1).flatMap((step, i) => stepBeats(`${i}`, chain[i]!, step,
    i === 3 ? [{ kind: 'resolving', handle: 'k9', passed: [0, 1] }, { kind: 'token_created', creator: 0, object: 't1' }, { kind: 'departed', handle: 'k9', outcome: { result: 'resolved' }, destination: null }]
      : i === 0 ? [{ kind: 'pushed', handle: 'k9' }] : [])));
  assert.deepEqual(beats.map((b) => b.arrives), [true, false, false]);
  assert.ok(decisionBudget(beats, new Set(), 'normal', false) > 1000);
  assert.equal(decisionBudget(beats, new Set(['k9']), 'normal', false), 250);
});

test('deaths, discards, mills and tokens read by where a card came from', () => {
  const a = view({ objects: [card('b1', 'bear', field, 1)], players: [seat(0), seat(1, { hand_count: 5, library_count: 40 })] });
  // Seat 2's hand shrank by one: one card was discarded; the other left the library.
  const b = view({ objects: [card('g1', 'bear', yard(1), 1), card('g2', 'alpha', yard(1), 1), card('g3', 'bravo', yard(1), 1),
    card('t1', 'relic', field, 0, { token: { name: 'Gem', keywords: [] } }), card('t2', 'relic', field, 0, { token: { name: 'Gem', keywords: [] } })],
  players: [seat(0), seat(1, { hand_count: 4, library_count: 39 })], revealed_library_cards: [[1, 'relic']] });
  assert.deepEqual(lines(read(a, b)), ['Seat 2: [Bear] died', 'Seat 2: Discarded [Alpha]', 'Seat 2: Milled [Bravo]', 'You: Created 2 [Gem]',
    'Seat 2: Revealed [Relic] from the library']);
});
test('a move the host says was replaced reads where it would have gone and why', () => {
  const exile: Zone = { zone: 'exile' };
  const a = view({ objects: [card('b1', 'bear', field), card('b2', 'alpha', field), card('r1', 'relic', field, 1)] });
  const b = view({ objects: [card('e1', 'bear', exile), card('e2', 'alpha', exile), card('r1', 'relic', field, 1)] });
  const moved = (previous: string, successor: string, by: { reason: 'finality' } | { reason: 'effect'; source: string }) =>
    ({ kind: 'moved' as const, from: field, to: exile, previous, successor, replaced: { proposed: yard(), by: [by] } });
  const [first, second] = steps(a, b);
  const log = observeLog(null, 'match', [first!, { ...second!, events: [moved('b1', 'e1', { reason: 'finality' }), moved('b2', 'e2', { reason: 'effect', source: 'r1' })] }]);
  assert.deepEqual(lines(log), ['You: [Bear] was exiled instead of going to the graveyard (finality counter)',
    'You: [Alpha] was exiled instead of going to the graveyard ([Relic])']);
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

test('a resume after other seats moved logs their moves, filed by round and player', () => {
  const players = (c1: number, c2: number) => [seat(0), seat(1, { hand_count: c1, library_count: 50 - c1 }), seat(2, { hand_count: c2, library_count: 50 - c2 })];
  const a = view({ turn: 1, live_turn_order: [0, 1, 2], players: [...players(3, 3)] });
  // The resume after the viewer acted skips turn 2: seat 3 drew on turn 3.
  const b = view({ turn: 3, turn_owner: 2, active: 2, live_turn_order: [0, 1, 2], players: players(3, 4) });
  const c = view({ turn: 4, turn_owner: 0, live_turn_order: [0, 1, 2], players: players(3, 4), objects: [card('h1', 'alpha', hand())] });
  const log = read(a, b, c);
  assert.deepEqual(lines(log), ['Seat 3: Drew a card', 'You: Drew [Alpha]']);
  const rounds = liveLogPanel(log, log.view!, metadata).turns;
  assert.deepEqual(rounds.map((r) => [r.label, r.turns?.map((t) => t.label)]), [['Round 1', ['Seat 3']], ['Round 2', ['You']]]);
});
const exile: Zone = { zone: 'exile' };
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
test('a card that stops showing in another player\'s hand logs nothing', () => {
  const a = view({ objects: [card('r1', 'alpha', hand(1), 1)], players: [seat(0), seat(1, { hand_count: 4 })] });
  const b = view({ players: [seat(0), seat(1, { hand_count: 4 })] });
  assert.deepEqual(lines(read(a, b)), []);
});
