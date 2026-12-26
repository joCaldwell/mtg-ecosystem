import { foldLines } from '../../game-ui/src/log-fold.ts';
import { ownOriginImages, printedCards, seatHandle, type View } from '../web/src/presentation/live-printings.ts';
import assert from 'node:assert/strict';
import test from 'node:test';
import { handBadge } from '@multiverse/game-ui/badges';
import type { PlayCard, PlayLogPart } from '@multiverse/game-ui';
import { decisionBudget, enqueue, heldSeat, overdue, owedBy, remainingLandings, stepBeats, toLand, withArrivals } from '../web/src/presentation/live-beats.ts';
import { castsAt, clearCasts, observeCasts, replayCasts } from '../web/src/presentation/live-casts.ts';
import { advance, live, next, skip, type Playback } from '../web/src/presentation/live-playback.ts';
import { dismissReveal, observeReveals, revealPace } from '../web/src/presentation/reveal-feed.ts';
import { outWords } from '../web/src/presentation/out-words.ts';
import { liveLogPanel, voteProgress } from '../web/src/presentation/live-log-panel.ts';
import { Recording, unpackReplay } from '../web/src/presentation/replay.ts';
import { observeLog, restoreSeatEntries, type LiveLog, type LogStep } from '../web/src/presentation/live-log.ts';
import { forgetRecording, keepChoices, keepLog, resumeRecording, takeLog } from '../web/src/session/effects/kept-table.ts';
import opening from './current-opening.ts';

// Synthetic structural samples: handles, Oracle ids and names are placeholders,
// not card facts. Each test pins what the log says for one change between views.
type VisibleObject = View['objects'][number];
type Player = View['players'][number];
type Zone = VisibleObject['zone'];
const base = opening.resume.state.observation.view as unknown as View;
const NAMES: Record<string, string> = { alpha: 'Alpha', bravo: 'Bravo', land: 'Plain Land', bolt: 'Zap', bear: 'Bear', elf: 'Elf', relic: 'Relic' };
const faces = (...names: string[]) => names.map((name) => ({ name, image_url: null as string | null, mana_cost: null, type_line: null, oracle_text: null }));
const metadata = [...Object.entries(NAMES).map(([oracle_id, name]) => ({ oracle_id, faces: faces(name) })), { oracle_id: 'room', faces: faces('Glass Door', 'Yard Door').map((f) => ({ ...f, type_line: 'Enchantment — Room' })) },
  { oracle_id: 'cathar', faces: faces('Loyal', 'Unhallowed').map((f, i) => ({ ...f, oracle_text: i ? 'Cannot block.' : 'Vigilance\nWhen this dies, return it.' })) }];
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
  ({ player, life: '40', hand_count: 7, library_count: 80, graveyard: [], mana: [], status: 'live', ...over });
function view(over: Partial<Omit<View, 'turn'>> & { turn?: number; round?: number; lands?: number; step?: View['turn']['step'] } = {}): View {
  const { turn = 3, round = 1, lands = 0, step = 'precombat_main', ...rest } = over;
  return {
    ...base, setup: null, active: 0, priority: 0, turn_owner: 0, combat: [], stack: [], objects: [], random_outcomes: [],
    players: [seat(0), seat(1)], ...rest, turn: { number: turn, round, step, lands_played: lands },
  } as View;
}
function spell(handle: string, controller = 0, extra: Partial<View['stack'][number]> = {}): View['stack'][number] {
  return { spell: handle, controller, cast_complete: true, targets: [], handle: null, ...extra };
}
let cursor = 0;
/** Live steps: core's events known, none unless a test adds them. */
const steps = (...views: View[]): LogStep[] => views.map((v) => ({ cursor: String(++cursor), observation: { ...opening.resume.state.observation, view: v } as unknown as LogStep['observation'], events: [] }));
const read = (...views: View[]) => observeLog(null, 'match', steps(...views));
/** `read` with core's drawn events: `[seat, count]` per view after the first. */
const readDraws = (draws: ([number, number] | null)[], ...views: View[]) => observeLog(null, 'match', steps(...views).map((step, i) => {
  const d = draws[i - 1];
  return d ? { ...step, events: [{ kind: 'drawn' as const, player: d[0], count: String(d[1]) }] } : step;
}));
type Event = NonNullable<LogStep['events']>[number];
/** Core's marker: the cause of the events after it. */
const by = (kind: 'resolution' | 'cost' | 'combat' | 'state_based' | 'turn', stack = 'k') => ({ kind: 'batch', cause: kind === 'resolution' || kind === 'cost' ? { kind, stack } : { kind } }) as Event;
const ended = (handle = 'k', more: object = {}) => ({ kind: 'departed', handle, outcome: { result: 'resolved' }, destination: yard(), ...more }) as Event;
const text = (part: PlayLogPart): string => (typeof part === 'string' ? part : 'word' in part ? part.word : 'more' in part ? `+${part.count}` : `[${part.name}]`);
/** Every line as text, by seat: "You: Drew [Alpha]", "Seat 2: Drew a card"; under a line that opens, what it opens to. */
function lines(log: LiveLog, v: View = log.view!): string[] {
  return liveLogPanel(log, v, metadata).turns.flatMap((row) => row.turns ?? [row]).flatMap((turn) => turn.runs().flatMap((run) =>
    run.lines.flatMap((line) => [`${run.seat ? run.name : 'You'}: ${line.parts.map(text).join('')}${line.digest ? ` · ${line.digest}` : ''}`, ...(line.details ?? []).map((d) => `  ${d.parts.map(text).join('')}`)])));
}

test('a reload keeps log lines and confirmed replay captions through backfill and Resume', () => {
  const kept = new Map<string, string>(), was = Object.getOwnPropertyDescriptor(globalThis, 'sessionStorage');
  Object.defineProperty(globalThis, 'sessionStorage', { configurable: true, value: { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => kept.set(k, v), removeItem: (k: string) => kept.delete(k) } });
  try {
    const held = view({ objects: [card('h', 'land', hand())] }), played = view({ lands: 1, objects: [card('l', 'land', field)] });
    const before = read(held, played);
    keepLog(before, []);
    const [start, next, resume] = steps(held, held, played);
    const choice = { ...next!.observation, decision: { ...next!.observation.decision!, token: 'next', reason: { reason: 'priority' as const } } };
    const replay = new Recording(), prints = printedCards(metadata);
    replay.submitChoice('first', start!.observation, { answer: 'pick', picks: [[0]] }, prints);
    replay.settleChoice('first');
    replay.submitChoice('second', choice, { answer: 'pick', picks: [[1]] }, prints);
    keepChoices('match', replay);
    const restored = resumeRecording('match');
    restored.append([{ ...resume!, observation: { ...resume!.observation, decision: null } }]);
    restored.settleChoice('second');
    restored.merge([start!, { ...next!, observation: choice }], [], false);
    const { decisions, summaries } = resumeRecording('match').timeline();
    assert.deepEqual(decisions.map(i => summaries.get(i)), choice.decision_context!.candidates!.slice(0, 2).map(c => c.text));
    const after = observeLog(takeLog('match'), 'match', steps(played, view({ lands: 1, objects: [card('l', 'land', field)], players: [seat(0, { life: '38' }), seat(1)] })));
    assert.ok(lines(before).length);
    assert.deepEqual(lines(after), [...lines(before), 'You: Lost 2 life (38)']);
    // A target that was gone while the page was away keeps the name it had.
    const aim = (current: string | null, ...on: VisibleObject[]) => view({ objects: [...on, card('s', 'bolt', stack)], stack: [spell('s', 0, { handle: 'k', targets: [{ entity: 'object', object: { announced: 'b', current } }] })] });
    keepLog(read(aim('b', card('b', 'bear', field))), []);
    const [away, end] = steps(aim(null), view());
    assert.ok(lines(observeLog(takeLog('match'), 'match', [away!, { ...end!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, ended('k', { outcome: { result: 'fizzled' } })] }])).some((line) => line.endsWith('its target, Bear, is gone')));
  } finally { forgetRecording(); if (was) Object.defineProperty(globalThis, 'sessionStorage', was); else Reflect.deleteProperty(globalThis, 'sessionStorage'); }
});

test('public ballots are visible on resume and logged once as a vote progresses', () => {
  const vote = { id: 0, turn: 3, source: { kind: 'spell' as const, oracle_id: 'bolt' }, options: ['death', 'torture'] };
  const first = { voter: 1, choice: 0 }, next = { voter: 0, choice: 1 };
  const a = view({ votes: [{ ...vote, ballots: [first] }] }), b = view({ votes: [{ ...vote, ballots: [first, next] }] });
  assert.equal(voteProgress(b, b.votes![0]!.id, new Map([[seatHandle(0), 'You']])), 'Seat 2 → death · You → torture');
  assert.deepEqual(lines(read(view(), a, a, b)), ['Seat 2: Voted for death on [Zap]', 'You: Voted for torture on [Zap]']);
  // The table tells the votes once the viewer's is in, and what comes after it.
  const more = view({ votes: [{ ...vote, ballots: [first, next, { voter: 1, choice: 1 }] }] }), told = (...views: View[]) => observeReveals(null, 'match', steps(...views)).queue.map((r) => r.vote?.ballots?.length);
  assert.deepEqual([told(view(), a), told(view(), a, b, more)], [[], [3]]);
  // Ballots that arrive with what they decided still read first, and are counted.
  const cast = { stack: [spell('s', 0, { handle: 'k' })], objects: [card('s', 'bolt', stack)] }, [asked, voted, end] = steps(view(cast), view({ ...cast, votes: a.votes! }),
    view({ votes: [{ ...vote, ballots: [first, next, { voter: 1, choice: 1 }] }] }));
  const log = observeLog(null, 'match', [asked!, { ...voted!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }] },
    { ...end!, events: [by('resolution'), { kind: 'life_changed', player: 1, previous: '40', current: '37' }, ended('k')] }]);
  assert.match(lines(log).join('\n'), /resolved · 2 votes for torture, 1 for death, Seat 2 lost 3 life/);
});

test('a card revealed, then on top of the library its search shuffled, is said to be put there', () => {
  const [was, now] = steps(view({ stack: [spell('s', 0, { handle: 'k' })], objects: [card('s', 'bolt', stack)] }), view({ known_library_positions: [{ library_owner: 0, position: 1, oracle_id: 'bear' }] }));
  const log = (shown: string, ...taken: Event[]) => lines(observeLog(null, 'match', [was!, { ...now!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'),
    { kind: 'revealed', player: 0, from: { zone: 'library', owner: 0 }, cards: [shown], source: null, looked: false }, ...taken, { kind: 'shuffled', player: 0 }, ended('k')] }])).join('\n');
  assert.match(log('bear'), /put \[?Bear\]? on top of the library/);
  assert.doesNotMatch(log('elf'), /on top/);
  // Taken to hand, with a second copy on a top this seat sees anyway.
  assert.doesNotMatch(log('bear', { kind: 'moved', from: { zone: 'library', owner: 0 }, to: hand() }), /on top/);
});

test('a look, an order and a card put from a hand into a library name only what the host sent that seat', () => {
  const cast = (viewer: number, objects: VisibleObject[] = []) => view({ viewer, players: [seat(0), seat(1), seat(2)], stack: [spell('s', 1, { handle: 'k' })], objects: [card('s', 'bolt', stack, 1), ...objects] });
  const said = (viewer: number, events: object[], held: VisibleObject[] = []) => {
    const [a, b] = steps(cast(viewer, held), view({ viewer, players: [seat(0), seat(1), seat(2)] }));
    return lines(observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1, 2] }, by('resolution'), ...events as Event[], ended()] }])).filter((line) => line.startsWith('  '));
  };
  // Seat 2 looks at your library: the others learn who and where, the looker reads the cards once.
  const looked = { kind: 'looked_at', viewer: 1, player: 0, from: { zone: 'library', owner: 0 } };
  assert.deepEqual([said(0, [looked]), said(2, [looked])], [['  Looked at your library'], ["  Looked at Seat 1's library"]]);
  assert.deepEqual(said(1, [{ kind: 'revealed', player: 0, from: { zone: 'library', owner: 0 }, cards: ['bear'], source: null, looked: true }, looked]), ["  Looked at Seat 1's library: [Bear]"]);
  // CR 701.23a: everyone knows who searched which zones, nobody what they saw.
  const searched = (owner: number, ...zones: string[]) => ({ kind: 'searched', player: 1, zones: zones.map((zone) => ({ zone, owner })) });
  assert.deepEqual([said(0, [searched(1, 'library')]), said(2, [searched(0, 'library', 'graveyard')])], [['  Searched the library'], ["  Searched Seat 1's library and graveyard"]]);
  // Only the owner who set an order is sent its cards.
  const placed = (cards: string[]) => ({ kind: 'library_placed', owner: 0, end: 'top', count: 2, cards, ordered: !!cards.length });
  assert.deepEqual([said(0, [placed(['bear', 'elf'])]), said(2, [placed([])])], [['  You put [Bear], [Elf] on top of the library, in this order'], ['  Seat 1 put 2 cards on top of the library']]);
  const put = { kind: 'moved', from: hand(1), to: { zone: 'library', owner: 1 }, previous: 'x', depth: 3 };
  assert.deepEqual([said(0, [put], [card('x', 'bear', hand(1), 1)]), said(2, [put])], [['  Put [Bear] third from the top of the library'], ['  Put a card third from the top of the library']]);
});

test('the opening replays from its tally: mulligans, keeps and the kept hand', () => {
  const setup = (players: [number, boolean, number][], phase: 'declare' | 'bottom' = 'declare', at = [seat(0), seat(1), seat(2)]) =>
    view({ players: at, setup: { round: 0, phase, players: players.map(([player, kept, mulligans_taken]) => ({ player, kept, mulligans_taken })) } as NonNullable<View['setup']> });
  const log = read(setup([[0, false, 1], [1, false, 0]]), setup([[0, false, 2], [1, true, 0]]), setup([[0, true, 2], [1, true, 0]], 'bottom'), view({ turn: 1 }));
  const [draw] = steps(view({ turn: 2, round: 2 }));
  const next = observeLog(log, log.scope, [{ ...draw!, events: [{ kind: 'drawn', player: 1, count: '2' }] }]);
  assert.deepEqual(next.rounds?.map(r => [r.round, r.seats[1]?.totals?.drawn]), [[0, 0], [1, 0], [2, 2]]);
  assert.equal(log.since, null);
  assert.deepEqual(lines(log), ['You: Mulliganed', 'You: Mulliganed', 'Seat 2: Kept 7', 'You: Kept 6']);
  // CR 103.5c: between two players no mulligan is free.
  const two = [seat(0), seat(1)];
  assert.deepEqual(lines(read(setup([[0, false, 2], [1, true, 0]], 'declare', two), setup([[0, true, 2], [1, true, 0]], 'bottom', two))).at(-1), 'You: Kept 5');
  const panel = liveLogPanel(log, log.view!, metadata);
  assert.equal(panel.turns.length, 1);
  assert.equal(panel.turns[0]!.label, 'Opening');
});

test('core\'s reveals log under the revealer and this seat\'s looks under it, with zone, cards and source as sent and queue one table beat each, never on a reload', () => {
  const a = view({ objects: [card('p1', 'relic', field)] }), b = view({ objects: [card('p1', 'relic', field)] });
  const [first, second] = steps(a, b);
  const trail = [first!, { ...second!, events: [
    { kind: 'revealed' as const, player: 1, from: { zone: 'hand' as const, owner: 1 }, cards: ['bear', 'alpha'], source: 'p1', looked: false },
    { kind: 'revealed' as const, player: 1, from: { zone: 'library' as const, owner: 1 }, cards: ['bravo'], source: null, looked: true }] }];
  assert.deepEqual(lines(observeLog(null, 'match', trail)), ['Seat 2: Revealed from hand: [Bear], [Alpha]\u00a0· [Relic]', 'You: Looked at Seat 2\'s library: [Bravo]']);
  const feed = observeReveals(null, 'match', trail);
  assert.deepEqual(feed.queue.map(({ player, from, cards, source }) => [player, from, cards, source?.handle ?? null]),
    [[1, 'hand', ['bear', 'alpha'], 'p1'], [1, 'library', ['bravo'], null]]);
  assert.deepEqual(dismissReveal(feed, 0).queue.map((r) => r.looked), [true]);
  // Brief while another waits or once its turn is over; the last one stays for the question its step asked.
  const last = dismissReveal(feed, 0), later = observeReveals(last, 'match', steps(view({ turn: 9 })));
  assert.deepEqual([revealPace(feed, null), revealPace(last, null), revealPace(later, null), revealPace(last, second!.cursor)], ['brief', undefined, 'brief', 'stay']);
  assert.deepEqual(observeReveals(null, 'match', trail.slice(1)).queue, []);
});

test('a choice made as something resolves is told under who made it, and a secret one as revealed', () => {
  const [first, second] = steps(view({}), view({}));
  const made = (secretly: boolean, ...colors: string[]) => ({ kind: 'choices_made', secretly, choices: colors.map((color) => ({ player: 1, about: null, answer: { chosen: 'color', color } })) });
  const told = lines(observeLog(null, 'match', [first!, { ...second!, events: [made(false, 'U', 'R'), made(true, 'G')] as never }]));
  assert.deepEqual(told, ['Seat 2: Chose Blue and Red', 'Seat 2: Revealed their choice: Green']);
});

test('core\'s drawn events are the draws: yours name their cards, another player\'s are a count, never a card', () => {
  const a = view({ step: 'upkeep', players: [seat(0, { hand_count: 0 }), seat(1, { hand_count: 3, library_count: 50 })] });
  const b = view({ objects: [card('h1', 'alpha', hand())], players: [seat(0, { hand_count: 1, library_count: 79 }), seat(1, { hand_count: 3, library_count: 50 })] });
  const c = view({ turn: 4, active: 1, objects: [card('h1', 'alpha', hand())], players: [seat(0, { hand_count: 1, library_count: 79 }), seat(1, { hand_count: 4, library_count: 49 })] });
  const log = readDraws([[0, 1], [1, 1]], a, b, c);
  assert.deepEqual(lines(log), ['You: Drew [Alpha]', 'Seat 2: Drew a card']);
  // Off the draw step, a drawn event is still a draw; a move without one never is.
  assert.deepEqual(lines(readDraws([[1, 2]], view({ players: [seat(0), seat(1, { hand_count: 3, library_count: 50 })] }), view({ players: [seat(0), seat(1, { hand_count: 5, library_count: 48 })] }))), ['Seat 2: Drew 2 cards']);
  assert.deepEqual(lines(read(a, b)), ['You: Put [Alpha] into hand from the library']);
  // Draw four, discard three: the discards left the hand they were drawn into.
  const lore = view({ objects: [card('d1', 'alpha', yard(1), 1), card('d2', 'bear', yard(1), 1), card('d3', 'bolt', yard(1), 1)], players: [seat(0), seat(1, { hand_count: 4, library_count: 46 })] });
  assert.deepEqual(lines(readDraws([[1, 4]], view({ players: [seat(0), seat(1, { hand_count: 3, library_count: 50 })] }), lore)), ['Seat 2: Drew 4 cards', 'Seat 2: Discarded 3: [Alpha], [Bear], [Zap]']);
  for (const entry of log.entries.filter((e) => e.player === 1)) assert.ok(entry.parts.every((p) => typeof p === 'string'));
  const prints = structuredClone(metadata);
  prints[0]!.faces[0]!.image_url = opening.resume.cards[0]!.faces[0]!.image_url;
  const panel = liveLogPanel(log, log.view!, prints, ownOriginImages('/api/card-images'));
  const drawn = panel.turns.flatMap(row => row.turns ?? [row]).flatMap(turn => turn.runs().flatMap(run => run.lines.flatMap(line => line.parts)))
    .find(part => typeof part !== 'string' && 'key' in part);
  assert.ok(drawn && typeof drawn !== 'string' && 'key' in drawn && drawn.image?.startsWith('/api/card-images/private/grid/') && drawn.preview?.()?.face.image === drawn.image);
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
    players: [seat(0, { hand_count: 0, life: '38' }), seat(1, { hand_count: 4 })] });
  // A view's lines follow core's events: the life lost before the trigger went on the stack reads first.
  const [s1, s2, s3, s4] = steps(a, b, c, d);
  const log = observeLog(null, 'match', [s1!, s2!, s3!, { ...s4!, events: [{ kind: 'life_changed', player: 0, previous: '40', current: '38' }, { kind: 'pushed', handle: 'tr', controller: 0 }] }]);
  assert.deepEqual(lines(log), ['You: Played [Plain Land]', 'You: Cast [Bear]', 'You: Resolved [Bear]', 'Seat 2: Cast [Relic]',
    'Seat 2: [Relic] left the stack for the graveyard', 'You: Lost 2 life (38)', 'You: [Alpha] triggered']);
  // CR 113.7a: a two-faced one goes by the side that prints the line it keeps, or by both where neither does.
  const sided = ['When this dies, return it.', 'Granted.'].map((line, i) => ({ ...trigger, handle: `c${i}`, triggered: { ...trigger.triggered!, oracle_id: 'cathar', text: line } }));
  assert.deepEqual(lines(read(view(), view({ stack: sided }))), ['You: [Loyal] triggered', 'You: [Loyal // Unhallowed] triggered']);
  // CR 707.5: one that enters as a copy keeps its own name and says what it copied.
  const cloned = [card('c1', 'land', field, 0, { copied_oracle_id: 'alpha' }), card('c2', 'relic', field, 0, { copied_oracle_id: 'bear' })];
  const [t1, t2] = steps(view({ objects: [card('h1', 'land', hand()), card('s1', 'relic', stack)], stack: [spell('s1', 0, { handle: 'k' })], players: [seat(0, { hand_count: 1 })] }), view({ lands: 1, objects: cloned, players: [seat(0, { hand_count: 0 })] }));
  assert.deepEqual(lines(observeLog(null, 'match', [t1!, { ...t2!, events: [ended('k', { destination: field, successor: 'c2' })] }])), ['You: [Relic] resolved as a copy of [Bear]', 'You: Played [Plain Land] as a copy of [Alpha]']);
  assert.deepEqual(lines(read(view({ objects: [card('g', 'relic', yard())] }), view({ objects: [cloned[1]!] }))), ['You: Put [Relic] onto the battlefield from the graveyard as a copy of [Bear]']);
  const grave = view({ objects: [card('g', 'bolt', yard())] });
  const pending = view({ objects: [card('s', 'bolt', stack)], stack: [spell('s', 0, { cast_complete: false })] });
  const done = view({ objects: pending.objects, stack: [spell('s', 0, { flashback: true, permission_oracle_id: 'alpha', x: '3' })] });
  assert.deepEqual(lines(read(grave, pending, done)), ['You: Cast [Zap] from the graveyard ([Alpha])\u00a0· X = 3']);
  const kicked = [{ label: 'Multikicker', times: 2, mana: { generic: '2', colored: [] } }, { label: 'Pay 4 life', times: 1 },
    { label: 'Bargain — Sacrifice an artifact, enchantment, or token', times: 1 }, { label: 'Gift a Food', times: 1, player: 1 }];
  assert.deepEqual(lines(read(grave, pending, view({ objects: pending.objects, stack: [spell('s', 0, { declared: kicked })] }))), ['You: Cast [Zap] from the graveyard\u00a0· Multikicker ×2\u00a0· Bargain\u00a0· promised Seat 2 a Food']);
  // Another player's cast from their library (their hand held steady) reads as the owner's, with no card put into hand.
  const top = view({ objects: [card('s3', 'bear', stack, 1)], stack: [spell('s3', 1, { permission_oracle_id: 'alpha' })], players: [seat(0), seat(1, { library_count: 79 })] });
  assert.deepEqual(lines(read(view(), top)), ['Seat 2: Cast [Bear] from the library ([Alpha])']);
});
test('a land played from the graveyard or the library reads as a land play from there', () => {
  const log = read(view({ objects: [card('g1', 'land', yard())] }), view({ lands: 1, objects: [card('b1', 'land', field)] }));
  assert.deepEqual(lines(log), ['You: Played [Plain Land] from the graveyard']);
  const both = read(view({ objects: [card('g2', 'land', yard()), card('h2', 'land', hand())] }), view({ lands: 1, objects: [card('b2', 'land', field), card('b3', 'land', field)] }));
  assert.deepEqual(lines(both).sort(), ['You: Played [Plain Land]', 'You: Put [Plain Land] onto the battlefield from the graveyard']);
  // Core names a card played off the library's top, never seen there.
  const [c, d] = steps(view(), view({ lands: 1, objects: [card('b4', 'land', field)] }));
  assert.deepEqual(lines(observeLog(null, 'match', [c!, { ...d!, events: [{ kind: 'moved', from: { zone: 'library', owner: 0 }, to: field, previous: 't', successor: 'b4' }] }])), ['You: Played [Plain Land] from the library']);
});
test('core\'s phasing reads where it happened: out before the spell resolves, in under the new turn, as is an upkeep trigger', () => {
  const bear = (extra = {}) => card('b1', 'bear', field, 1, extra), zap = card('g3', 'bolt', yard()), triggered = { ability: { origin: 'intrinsic' as const, index: 0 }, handle: 't', oracle_id: 'alpha', source: null };
  const [a, b, c] = steps(view({ objects: [bear(), card('s3', 'bolt', stack)], stack: [spell('s3', 0, { handle: 'k3' })] }),
    view({ objects: [bear({ phased_out: true }), zap] }), view({ turn: 4, step: 'upkeep', objects: [bear(), zap], stack: [spell('', 0, { spell: null, handle: 't', triggered })] }));
  const log = observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'phased_out', objects: ['b1'] }, { kind: 'departed', handle: 'k3', outcome: { result: 'resolved' }, destination: yard() }] },
    { ...c!, events: [{ kind: 'turn_began', player: 0, number: 4, round: 1 }, { kind: 'phased_in', objects: ['b1'] }, { kind: 'pushed', handle: 't', controller: 0, triggered }] }]);
  assert.deepEqual(lines(log), ['Seat 2: [Bear] phased out', 'You: [Zap] resolved', 'Seat 2: [Bear] phased in', 'You: [Alpha] triggered']);
  assert.deepEqual(log.entries.map((e) => e.turn), [3, 3, 4, 4]);
});
test('a trigger passed in the update that crosses a turn files under the new one once core says it began, even before its draw', () => {
  const triggered = { ability: { origin: 'intrinsic' as const, index: 0 }, handle: 't', oracle_id: 'alpha', source: null };
  const passed = (handle: string): Event[] => [{ kind: 'pushed', handle, controller: 0, triggered }, ended(handle)];
  const [a, b] = steps(view({ step: 'end' }), view({ turn: 4, turn_owner: 1, active: 1 }));
  const log = observeLog(null, 'match', [a!, { ...b!, events: [...passed('old'), { kind: 'turn_began', player: 1, number: 4, round: 1 }, ...passed('new'), by('turn'), { kind: 'drawn', player: 1, count: '1' }] }]);
  assert.deepEqual(log.entries.map((e) => e.turn), [3, 3, 4, 4, 4]);
});
test('an extra turn and a skipped turn or draw are told, with the permanent that skipped it', () => {
  const objects = [card('p', 'relic', field)], [a, b] = steps(view({ step: 'end', objects }), view({ turn: 4, objects }));
  const log = observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'skipped', player: 1, what: 'extra_turn', source: 'p', oracle_id: 'relic' }, { kind: 'turn_began', player: 0, number: 4, round: 1, extra: true }, { kind: 'skipped', player: 0, what: 'draw' }] }]);
  assert.deepEqual(lines(log), ['Seat 2: Skipped an extra turn because of [Relic]', 'You: Started an extra turn', 'You: Skipped the draw step']);
  assert.deepEqual(log.entries.map((e) => e.turn), [3, 4, 4]);
});
test('a departure the host publishes reads its outcome in its controller\'s colour and lights what it leaves', () => {
  const relic = spell('s2', 1, { handle: 'k2' }), zap = spell('s3', 0, { handle: 'k3', targets: [{ entity: 'stack', announced: 'k2', current: 'k2', legal: true }, { entity: 'object', object: { announced: 'b2', current: 'b2', legal: true } }],
    chosen_mode_labels: ['Counter target spell.', 'Tap target creature.', 'Draw a card.'], mode_targets: [[0], [1], []] });
  const a = view({ objects: [card('b2', 'bear', field), card('s2', 'relic', stack, 1), card('s3', 'bolt', stack)], stack: [relic, zap] });
  const b = view({ objects: [card('b2', 'bear', field), card('g2', 'relic', yard(1), 1), card('g3', 'bolt', yard())] });
  const [first, second] = steps(a, b);
  const log = observeLog(null, 'match', [first!, { ...second!, events: [{ kind: 'resolving', handle: 'k3', passed: [0, 1] },
    { kind: 'departed', handle: 'k2', outcome: { result: 'countered', by: 'k3' }, destination: yard(1) },
    { kind: 'departed', handle: 'k3', outcome: { result: 'resolved' }, destination: yard() }] }]);
  assert.deepEqual(lines(log), ['You: [Zap] resolved · countered Relic', "  Mode: Counter target spell → Seat 2's [Relic]", '  Mode: Tap target creature → your [Bear]', '  Mode: Draw a card', "  Seat 2's [Relic] countered by [Zap]"]);
  // CR 702.34a: a spell cast with flashback is exiled as it leaves the stack.
  assert.deepEqual(lines(observeLog(null, 'match', steps(a, b).map((step, i) => (i ? { ...step, events: [ended('k3', { destination: { zone: 'exile' } })] } : step)))).find((line) => line.startsWith('You')), 'You: [Zap] resolved, then exiled');
  // A copy resolves apart from the spell it copies (CR 707.10).
  const [held, gone] = steps(view({ objects: [card('s4', 'bolt', stack)], stack: [spell('s4', 0, { handle: 'k4', copy: true })] }), view());
  assert.deepEqual(lines(observeLog(null, 'match', [held!, { ...gone!, events: [{ kind: 'departed', handle: 'k4', outcome: { result: 'resolved' }, destination: null }] }])), ['You: [Zap] copy resolved']);
  const resolved = liveLogPanel(log, log.view!, metadata).turns.flatMap((row) => row.turns ?? [row]).flatMap((turn) => turn.runs().flatMap((run) => run.lines))[0]!;
  assert.deepEqual([resolved.details!.at(-1)!.parts.find((p) => typeof p === 'object' && 'word' in p && p.word === 'countered'), resolved.lights], [{ word: 'countered', seat: 1 }, { cards: ['b2'], seats: [] }]);
});

test('a cancelled cast leaves no line of what it sacrificed for mana and got back, and one of the life it keeps paying (CR 734.1)', () => {
  const relic = card('r', 'relic', field), held = [card('h', 'bolt', hand()), relic], cast = { stack: [spell('s', 0, { handle: 'k', cast_complete: false })] }, zap = card('s', 'bolt', stack);
  const paid = { players: [seat(0, { life: '39' }), seat(1)] }, events: Event[][] = [[], [{ kind: 'pushed', handle: 'k', controller: 0, spell: 's' }],
    [by('cost'), { kind: 'moved', from: field, to: yard(), previous: 'r', successor: 'x', sacrificed: true } as Event, { kind: 'life_changed', player: 0, previous: '40', current: '39' }],
    [ended('k', { outcome: { result: 'withdrawn' }, destination: hand() })]];
  const all = steps(view({ objects: held }), view({ ...cast, objects: [zap, relic] }), view({ ...cast, ...paid, objects: [zap, card('x', 'relic', yard())] }), view({ ...paid, objects: held })).map((step, i) => ({ ...step, events: events[i]! }));
  assert.deepEqual([3, 4].map((n) => lines(observeLog(null, 'match', all.slice(0, n))).length), [2, 1]);
  assert.deepEqual(lines(observeLog(null, 'match', all)), ['You: Lost 1 life (39)']);
  // A mana ability cancelled at its colour is no event: what it sacrificed stands again under its old handle, alone or while a cast is paid.
  const gone = { kind: 'moved', from: field, to: yard(), previous: 'r', successor: 'x', sacrificed: true } as Event, alone = card('x', 'relic', yard()), paying = { priority: null, ...cast };
  const back = (...of: [View, Event[]][]) => lines(observeLog(null, 'match', steps(...of.map(([v]) => v)).map((step, i) => ({ ...step, events: of[i]![1] }))));
  assert.deepEqual(back([view({ objects: held }), []], [view({ priority: null, objects: [held[0]!, alone] }), [gone]], [view({ objects: held }), []]), []);
  const twice = [view({ ...paying, objects: [zap, relic] }), view({ ...paying, objects: [zap, alone] })] as const;
  assert.deepEqual(back([view({ objects: held }), []], [twice[0], events[1]!], [twice[1], [gone]], [twice[0], []], [twice[1], [gone]]), ['You: Sacrificed [Relic]']);
  // One cancelled after a cast in the same resolution takes back no more than itself, and says nothing twice.
  const whole = view({ priority: null, stack: [spell('s', 0, { handle: 'k' })], objects: [zap, relic] }), added = { kind: 'mana_added', player: 0, controller: 0, source: 'r', oracle_id: 'relic', mana: [{ color: 'G', amount: '1' }] } as unknown as Event;
  assert.deepEqual(back([view({ objects: held }), []], [twice[0], events[1]!], [twice[0], [added]], [whole, []], [{ ...whole, objects: [zap, alone] }, [gone]], [whole, []]), ['You: [Relic] added {G}', 'You: Cast [Zap]']);
});

test('an activation completing between views is named once unless withdrawn', () => {
  const push = { kind: 'pushed', handle: 'k', controller: 1, ability: { handle: 'k', oracle_id: 'relic',
    ability: { ability: 'printed', index: 0 }, source: { announced: 'r', current: 'r' } } } as const;
  const end = { kind: 'departed', handle: 'k', outcome: { result: 'resolved' }, destination: null } as const;
  const objects = [card('r', 'relic', field, 1)];
  const [first, aiming, last] = steps(view({ objects }), view({ objects, stack: [
    spell('', 1, { handle: 'k', spell: null, ability: push.ability, cast_complete: false }),
  ] }), view({ objects }));
  const expected = ['Seat 2: Activated [Relic]', 'Seat 2: [Relic] ability resolved'];
  assert.deepEqual(lines(observeLog(null, 'match', [first!, { ...last!, events: [push, end] }])), expected);
  assert.deepEqual(lines(observeLog(null, 'match', [first!, { ...aiming!, events: [push] }, { ...last!, events: [end] }])), expected);
  assert.deepEqual(lines(observeLog(null, 'match', [first!, { ...last!, events: [push, { ...end, outcome: { result: 'withdrawn' } }] }])), []);
  // CR 603.3c: a trigger leaves when none of its modes is chosen.
  const modal = { ...push, ability: undefined, triggered: { handle: 'k', oracle_id: 'relic', ability: { index: 0, origin: 'intrinsic' }, source: push.ability.source, text: 'At your end step, choose up to one —\n• Draw a card.' } } as never;
  assert.deepEqual(lines(observeLog(null, 'match', [first!, { ...last!, events: [modal, { ...end, outcome: { result: 'withdrawn' } }] }])), ['Seat 2: [Relic] triggered: chose no mode']);
  // Another seat's cancelled cast of a face-down exiled card: it goes back unnamed, and nothing was exiled.
  const hidden = (id: string) => view({ objects: [card(id, '', { zone: 'exile' }, 1, { face_down: true })] });
  const [exiled, casting, kept] = steps(hidden('e1'), view({ objects: [card('s1', 'bear', { zone: 'stack' }, 1)], stack: [spell('s1', 1, { handle: 'k', cast_complete: false })] }), hidden('e2'));
  assert.deepEqual(lines(observeLog(null, 'match', [exiled!, { ...casting!, events: [{ kind: 'moved', from: { zone: 'exile' }, to: { zone: 'stack' }, previous: 'e1', successor: 's1' }, { kind: 'pushed', handle: 'k', controller: 1, spell: 's1' }] },
    { ...kept!, events: [{ ...end, outcome: { result: 'withdrawn' }, destination: { zone: 'exile' } }] }])), []);
  // CR 707.2, 113.7a: its source became a copy as it resolved; the ability keeps the card it was printed on.
  const bears = view({ objects: [card('r', 'relic', field, 1, { copied_oracle_id: 'bear' })] }), became = { kind: 'became_copy', object: 'r', copied_oracle_id: 'bear' } as const;
  assert.deepEqual(lines(observeLog(null, 'match', [first!, { ...steps(view(), bears)[1]!, events: [push, by('resolution'), became, end] }])),
    [expected[0], `${expected[1]} · Relic became a copy of Bear`, '  [Relic] became a copy of [Bear]']);
  // CR 111.4, 707.2: a copied token has no printed card, so the view's name for the copy says what it became, while one copy leaves no doubt.
  const treasure = view({ objects: [card('r', 'relic', field, 1, { names: ['Treasure Token'] })] }), unnamed = { kind: 'became_copy', object: 'r' } as const;
  for (const [copies, now, name] of [[[unnamed], treasure, 'Treasure Token'], [[unnamed, unnamed], treasure, 'another permanent'], [[unnamed], view(), 'another permanent']] as const)
    assert.equal(lines(observeLog(null, 'match', [first!, { ...steps(now)[0]!, events: [push, by('resolution'), ...copies, end] }])).find((line) => line.startsWith('  [Relic]') && line.includes('copy')), `  [Relic]${copies.length > 1 ? ' ×2' : ''} became a copy of ${name}`);
  // CR 607.2a, 113.7a: a borrowed ability is printed on the exiled card; core names its source apart, so the source keeps the name after it has left.
  const departed = { ...push, ability: { ...push.ability, oracle_id: 'bear', source_oracle_id: 'relic', source: { announced: 'gone', current: null } } };
  assert.deepEqual(lines(observeLog(null, 'match', [first!, { ...last!, events: [departed, end] }])), expected);
  // Thraben Gargoyle: its transform ability turns the source over as it resolves, and keeps the name it was activated under, whenever the source turned.
  const side = (active_face: 'front' | 'back') => view({ objects: [card('r', 'gargoyle', field, 1, { faces: { layout: 'transforming', front_name: 'Thraben Gargoyle', back_name: 'Stonewing Antagonizer', active_face } })] });
  const up = { ...push, ability: { ...push.ability, oracle_id: 'gargoyle' } }, waits = (v: View) => ({ ...v, stack: [spell('', 1, { handle: 'k', spell: null, ability: up.ability })] });
  const [front, held, flipped, back] = steps(side('front'), waits(side('front')), waits(side('back')), side('back'));
  const rest = [{ ...flipped!, events: [] }, { ...back!, events: [end] }];
  for (const [seen, named] of [[[front!, { ...back!, events: [up, end] }], 2], [[front!, { ...held!, events: [up] }, ...rest], 2], [[held!, ...rest], 1]] as const) {
    assert.deepEqual(observeLog(null, 'match', seen).entries.flatMap((e) => e.parts.flatMap((p) => (typeof p === 'object' && 'object' in p ? p.object.faces!.active_face : []))), Array(named).fill('front'));
  }
  const token = { ...push, ability: { ...push.ability, oracle_id: 'bear', source_name: 'Blood Token', source: { announced: 'gone', current: null } } };
  assert.deepEqual(lines(observeLog(null, 'match', [first!, { ...last!, events: [token, end] }])), ['Seat 2: Activated Blood Token', 'Seat 2: Blood Token resolved']);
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
  assert.deepEqual(stepBeats('9', after, { ...after, view: view({ passed: [0] }) }, []), []);
});
test('a seat chip reads its hand size and life from before each beat until that beat lands', () => {
  const on = (id: string) => ({ id, seat: seatHandle(1), onStack: {} }) as unknown as PlayCard;
  const sized = (n: number) => [seat(0), seat(1, { hand_count: n })];
  const at = { view: view({ priority: 0, passed: [], players: sized(5) }), stack: [on('k2'), on('k3')] };
  const beats = stepBeats('7', at, { view: view({ players: sized(7) }), stack: [] }, [{ kind: 'resolving', handle: 'k3', passed: [0, 1] }, { kind: 'drawn', player: 1, count: '1' }, { kind: 'drawn', player: 1, count: '1' },
    { kind: 'departed', handle: 'k3', outcome: { result: 'resolved' }, destination: hand(1) }, { kind: 'resolving', handle: 'k2', passed: [0, 1] },
    { kind: 'moved', from: hand(1), to: yard(1), successor: 'g1' }, { kind: 'life_changed', player: 1, previous: '40', current: '37' },
    { kind: 'counters_changed', counter: '+1/+1', holder: { entity: 'object', object: 'b1' }, previous: '1', current: '0' },
    { kind: 'moved', from: field, to: yard(1), previous: 'b1', successor: 'g2' },
    { kind: 'token_created', creator: 1, object: 't1' },
    { kind: 'moved', from: field, to: yard(1), previous: 't1' },
    { kind: 'departed', handle: 'k2', outcome: { result: 'resolved' }, destination: yard(1) }]);
  // Cards drawn one at a time read as one total.
  assert.deepEqual(beats.flatMap((beat) => beat.lands.filter((l) => l.kind === 'drawn')), [{ kind: 'drawn', player: 1, count: 2 }]);
  const chip = { id: seatHandle(1), life: 37, counters: [handBadge('7')] };
  const read = (landed: boolean, queue = beats) => { const seat = heldSeat(chip, owedBy(queue, landed)); return [seat.life, seat.counters[0]!.value]; };
  assert.deepEqual([read(false), read(true), read(true, beats.slice(1)), read(false, [])], [[40, '5'], [40, '8'], [37, '7'], [37, '7']]);
  // A new decision on another spell or the game ending must not lose
  // the death or life change, or repeat the draw that already landed.
  assert.deepEqual(remainingLandings(beats, true), [{ kind: 'left', id: 'b1', to: yard(1), as: 'g2' }, { kind: 'life', player: 1, delta: -3 }]);
  // The pile the dead creature goes to holds it back until then.
  assert.ok(toLand(beats).has('g2') && !toLand([]).has('g2'));
  // A later step with no beat (a cast from that hidden hand) lands once the beats queued before it have.
  const cast = enqueue(beats, view({ players: sized(7) }), view({ players: sized(6) }), []);
  const held = (landed: boolean, queue = cast) => heldSeat({ ...chip, counters: [handBadge('6')] }, owedBy(queue, landed)).counters[0]!.value;
  assert.deepEqual([held(false), held(true), held(true, cast.slice(1))], ['5', '8', '6']);
});
/** A game of bot turns: each step's view, with core's events. */
const story = (...told: (readonly [View, ...Event[]])[]) => steps(...told.map(([v]) => v)).map((step, i) => ({ ...step, events: told[i]!.slice(1) as Event[] }));
const attack = (defender: number, number = 1) => Array.from({ length: number }, (_, i) => ({ attacker: `a${i}`, defender })) as unknown as View['combat'];
const attacks = { kind: 'attackers_declared' } as unknown as Event;
/** What the table shows from here to the latest view: each step and its time. */
const shows = (from: Playback) => {
  const seen: { kind: string; ms: number; cursor: string; view: View }[] = [];
  for (let at = from; at.moments.length; at = next(at, { now: at.since + seen.at(-1)!.ms, speed: 'normal' })) {
    const { kind, step, kept, ms } = at.moments[0]!;
    seen.push({ kind, ms: kept ? ms : at.until - at.since, cursor: step.cursor, view: step.observation.view });
  }
  return seen;
};
/** Stack card names match their handles in these cast sequences. */
const castCards = ({ observation: { view: { stack } } }: LogStep) =>
  stack.map((e) => ({ id: e.handle, face: { name: e.handle } }) as PlayCard);
/** What the table lists as cast once it is up to date. */
const listed = (trail: LogStep[], feed = observeCasts(null, 'match', trail)) => castsAt(feed, null, castCards).groups.map((g) => [g.name, ...g.casts.map((c) => [c.name, c.count, c.failed ?? 'resolved'].join(' '))]);
test('the bots\' turns show once and in order: each cast on the stack, then the attack that puts you out, still at the table until it is over', () => {
  const theirs = { turn: 4, turn_owner: 1, active: 1 }, combat = attack(0, 3), out = [seat(0, { life: '-4', status: 'left' }), seat(1)], on = (handle: string, more: object = {}) => view({ ...theirs, stack: [spell(handle, 1, { handle, ...more })] });
  const failed = (result: string) => ({ outcome: { result } });
  const trail = story([view()], [on('one')], [view(theirs), ended('one')], [on('back', { cast_complete: false })], [view(theirs), ended('back', failed('withdrawn'))],
    [on('two')], [view(theirs), ended('two', failed('countered'))], [view({ ...theirs, step: 'declare_attackers', combat }), attacks],
    [view({ ...theirs, step: 'combat_damage', players: out })], [view({ ...theirs, turn: 6, players: out }), ended()]);
  const shown = shows(advance(live(trail[0]), trail, { now: 0, speed: 'normal' }));
  assert.deepEqual(shown.map(({ kind, cursor }) => [kind, trail.findIndex((step) => step.cursor === cursor)]),
    [['cast', 1], ['cast', 5], ['art', 6], ['attack', 7], ['damage', 8]]);
  assert.deepEqual(shown.at(-1)!.view.players[0], seat(0, { life: '-4' }));
  assert.equal(shown.find(({ kind }) => kind === 'attack')!.ms, 1300);
  assert.deepEqual(listed(trail.slice(0, 8)), [['Seat 2', 'one 1 resolved', 'two 1 countered']]);
  // Put away while a round plays, the list still gets what is yet to show; once you are out, the next turn puts it away.
  assert.deepEqual(listed(trail.slice(0, 8), clearCasts(observeCasts(null, 'match', trail.slice(0, 8)), trail[2]!.cursor)), [['Seat 2', 'two 1 countered']]);
  assert.deepEqual(listed(trail), []);
  // An own turn without an action ends the list too, in a replay as well; an answer on another's turn does not.
  const rounds = story([view(theirs)], [on('old')], [view(theirs), ended('old')], [view({ turn_owner: 0 })], [view({ ...theirs, turn: 6 })], [on('new', { turn: 6 })], [view({ ...theirs, turn: 6 }), ended('new')]);
  const names = (upTo: number) => [listed(rounds.slice(0, upTo + 1)), replayCasts(rounds, upTo, [2, 5], -1, castCards).groups.map((g) => [g.name, ...g.casts.map((c) => `${c.name} ${c.count} resolved`)])];
  assert.deepEqual([names(3), names(6)], [[[['Seat 2', 'old 1 resolved']], [['Seat 2', 'old 1 resolved']]], [[['Seat 2', 'new 1 resolved']], [['Seat 2', 'new 1 resolved']]]]);
  // A pass in the own upkeep keeps it (CR 503).
  const upkeep = story([view(theirs)], [on('old')], [view(theirs), ended('old')], [view({ turn_owner: 0, step: 'upkeep' })], [view({ turn_owner: 0 })]);
  assert.deepEqual(replayCasts(upkeep, 4, [3], -1, castCards).groups.map((g) => g.name), ['Seat 2']);
  const late = { ...theirs, round: 2, turn: 6, players: out };
  const replay = story([view({ players: out })], [view({ ...late, stack: on('last').stack })], [view(late), ended('last', failed('countered'))]);
  assert.equal(replayCasts(replay, 2, [], -1, castCards).groups[0]?.casts[0]?.failed, 'countered');
  const earlier = replayCasts(replay, 1, [], -1, castCards).groups[0]?.casts[0];
  assert.deepEqual([earlier?.name, earlier?.failed], ['last', null]);
  // A skip goes to the attack on you, also one still to come, and shows no cast on the way.
  const pacing = { now: 0, speed: 'normal' as const }, kinds = (from: Playback) => shows(from).map(({ kind }) => kind), early = skip(advance(live(trail[0]), trail.slice(0, 3), pacing), pacing);
  assert.deepEqual([kinds(skip(skip(advance(live(trail[0]), trail, pacing), pacing), pacing)), kinds(early), kinds(advance(early, trail.slice(0, 7), pacing)), kinds(advance(advance(early, trail.slice(0, 7), pacing), trail, pacing))],
    [['art', 'attack', 'damage'], [], [], ['art', 'attack', 'damage']]);
  // Once the latest view is on the table, nothing before it shows again.
  assert.deepEqual(shows(advance(live(trail[8]), trail, { now: 0, speed: 'normal' })), []);
});
test('a round with more than fits is shortened evenly: every cast still shows and is listed, and the attack on you keeps its time', () => {
  const cards = Array.from({ length: 12 }, (_, i) => `s${i}`);
  const turn = (n: number, defender: number) => { const at = { turn: n, turn_owner: 1, active: 1 };
    return [...cards.flatMap((c) => [[view({ ...at, stack: [spell(c, 1, { handle: `${c}-${n}` })] })], [view(at), ended(`${c}-${n}`)]]),
      [view({ ...at, step: 'declare_attackers', combat: attack(defender) }), attacks]] as [View, ...Event[]][]; };
  const trail = story([view()], ...turn(4, 2), ...turn(5, 2), ...turn(6, 0));
  const shown = shows(advance(live(trail[0]), trail, { now: 0, speed: 'normal' })), casts = shown.filter(({ kind }) => kind === 'cast');
  assert.equal(Math.round(shown.reduce((sum, { kind, view: { turn, combat }, ms }) => sum + (kind === 'attack' && turn.number === 6 && combat.length ? 0 : ms), 0)), 3000);
  assert.deepEqual([casts.length, shown.at(-1)!.kind, shown.at(-1)!.ms, listed(trail)[0]!.length], [36, 'attack', 1000, 37]);
  assert.ok(Math.max(...casts.map(({ ms }) => ms)) - Math.min(...casts.map(({ ms }) => ms)) < 1);
});
test('a trigger the host and bots pass in one page arrives and resolves at speed before the viewer\'s next decision', () => {
  const trigger = { id: 'k9', seat: seatHandle(0), onStack: {} } as unknown as PlayCard;
  const at = (passed: number[], stack: PlayCard[]) => ({ view: view({ priority: 0, passed }), stack });
  const chain = [at([], []), at([], [trigger]), at([0], [trigger]), at([0, 1], [trigger]), at([], [])];
  const beats = withArrivals([], chain.slice(1).flatMap((step, i) => stepBeats(`${i}`, chain[i]!, step,
    i === 3 ? [{ kind: 'resolving', handle: 'k9', passed: [0, 1] }, { kind: 'token_created', creator: 0, object: 't1' }, { kind: 'departed', handle: 'k9', outcome: { result: 'resolved' }, destination: null }]
      : i === 0 ? [{ kind: 'pushed', handle: 'k9', controller: 0 }] : [])));
  assert.deepEqual(beats.map((b) => b.arrives), [true, false, false]);
  assert.ok(decisionBudget(beats, new Set(), 'normal') > 1000);
  assert.equal(decisionBudget(beats, new Set(['k9']), 'normal'), 250);
  // Beats with no frame left to show in are dropped, not all played in one freeze; the last few still play.
  assert.deepEqual([overdue(30, 1000), overdue(30, 400), overdue(30, -5), overdue(2, -5)], [false, true, true, false]);
});

test('on another seat\'s turn, its player\'s first losses read under the turn\'s label, other players\' under their own name, yours under You', () => {
  const players = [0, 1, 2, 3].map((p) => seat(p)), at = { players, turn_owner: 1, active: 1 };
  const log = read(view({ ...at, objects: [card('p', 'alpha', field, 1), card('q', 'bravo', field, 3), card('m', 'bear', field)] }), view(at));
  assert.deepEqual(liveLogPanel(log, log.view!, metadata).turns.flatMap((r) => r.turns ?? [r]).flatMap((t) => t.runs().map((run) => run.name)), ['', 'Seat 4', 'You']);
});
test('deaths, discards, mills and tokens read by where a card came from; one view\'s like deaths read as one whatever their order', () => {
  // A token seen in a graveyard ceases to exist there (CR 704.5d): no line.
  const a = view({ objects: [card('b1', 'bear', field, 1), card('e1', 'elf', field, 1), card('b2', 'bear', field, 1), card('t0', 'relic', yard(), 0, { token: { name: 'Gem', keywords: [] } })], players: [seat(0), seat(1, { hand_count: 5, library_count: 40 })] });
  // Seat 2's hand shrank by one: one card was discarded; the other left the library.
  const b = view({ objects: [card('g1', 'bear', yard(1), 1), card('g5', 'elf', yard(1), 1), card('g4', 'bear', yard(1), 1), card('g2', 'alpha', yard(1), 1), card('g3', 'bravo', yard(1), 1),
    card('t1', 'relic', field, 0, { token: { name: 'Gem', keywords: [] } }), card('t2', 'relic', field, 0, { token: { name: 'Gem', keywords: [] } })],
  players: [seat(0), seat(1, { hand_count: 4, library_count: 39 })] });
  assert.deepEqual(lines(read(a, b)), ['Seat 2: [Bear] ×2 died', 'Seat 2: [Elf] died', 'Seat 2: Discarded [Alpha]', 'Seat 2: Put [Bravo] into the graveyard from the library', 'You: Created [Gem] ×2']);
});
test('a move the host names reads where it went, even a token\'s that ceased to exist (a return reads as any card\'s); a replaced one where it would have gone and why', () => {
  const exile: Zone = { zone: 'exile' };
  const a = view({ objects: [card('b1', 'bear', field), card('b2', 'alpha', field), card('r1', 'relic', field, 1), card('t1', 'bravo', field, 0, { token: { name: 'Bravo', keywords: [] } }), card('t3', 'relic', field, 0, { token: { name: 'Gem', keywords: [] } })] });
  const b = view({ objects: [card('e1', 'bear', exile), card('e2', 'alpha', exile), card('r1', 'relic', field, 1)] });
  const moved = (previous: string, successor: string, by: { reason: 'finality' } | { reason: 'effect'; source: string }) =>
    ({ kind: 'moved' as const, from: field, to: exile, previous, successor, replaced: { proposed: yard(), by: [by] } });
  const [first, second] = steps(a, b);
  const log = observeLog(null, 'match', [first!, { ...second!, events: [moved('b1', 'e1', { reason: 'finality' }), moved('b2', 'e2', { reason: 'effect', source: 'r1' }), { kind: 'moved', from: field, to: exile, previous: 't1', successor: 't2' }, { kind: 'moved', from: field, to: { zone: 'hand', owner: 0 }, previous: 't3', successor: 't4' }] }]);
  assert.deepEqual(lines(log), ['You: [Bear] was exiled instead of going to the graveyard (finality counter)',
    'You: [Alpha] was exiled instead of going to the graveyard ([Relic])', 'You: [Bravo] was exiled', 'You: Returned [Gem] to hand']);
});
test('off the battlefield a two-faced card goes by its front, and a copy by the side it copied', () => {
  const sides = (name: string, side: string) => ({ ...faces(name)[0]!, image_url: `https://img/${side}.jpg` });
  const dfc = [...metadata, { oracle_id: 'age', faces: [sides('The Age', 'front'), sides('Glider', 'back')] }] as typeof metadata;
  const told = (log: LiveLog) => liveLogPanel(log, log.view!, dfc).turns.flatMap((row) => row.turns ?? [row]).flatMap((turn) => turn.runs().flatMap((run) => run.lines.map((line) => line.parts.map(text).join(''))));
  const age = (handle: string, zone: Zone, active_face: 'front' | 'back' = 'front') => card(handle, 'age', zone, 0,
    { names: [active_face === 'back' ? 'Glider' : 'The Age'], faces: { layout: 'transforming', front_name: 'The Age', back_name: 'Glider', active_face } });
  const exile: Zone = { zone: 'exile' }, moved = (from: Zone, to: Zone, previous: string, successor: string) => ({ kind: 'moved' as const, from, to, previous, successor });
  const [first, turned, gone] = steps(view({ objects: [age('a', field)] }), view({ objects: [age('c', field, 'back')] }), view());
  assert.deepEqual(told(observeLog(null, 'match', [first!, { ...turned!, events: [moved(field, exile, 'a', 'b'), moved(exile, field, 'b', 'c')] },
    { ...gone!, events: [{ kind: 'moved', from: field, to: hand(), previous: 'c', successor: null }] }])),
  ['[The Age] was exiled', 'Put [The Age] onto the battlefield from exile as [Glider]', 'Returned [The Age] to hand']);
  // A werewolf's night side died as the creature it was.
  assert.deepEqual(told(read(view({ objects: [{ ...age('a', field, 'back'), characteristics: { kind: 'creature' } as never }] }), view({ objects: [age('d', yard())] }))), ['[The Age] died']);
  // Thing in the Ice: the counter came off the side that was still up.
  const [ice, awake] = steps(view({ objects: [age('a', field)] }), view({ objects: [age('a', field, 'back')] }));
  assert.deepEqual(told(observeLog(null, 'match', [ice!, { ...awake!, events: [{ kind: 'counters_changed', holder: { entity: 'object', object: 'a' }, counter: 'ice', previous: '1', current: '0' },
    { kind: 'face_changed', object: 'a', change: 'transformed' }] }])), ['[The Age] lost 1 ice counter', '[The Age] transformed into Glider']);
  assert.deepEqual(told(read(view({ objects: [card('g', 'relic', yard())] }), view({ objects: [card('r', 'relic', field, 0, { copied_oracle_id: 'age', names: ['Glider'] })] }))),
    ['Put [Relic] onto the battlefield from the graveyard as a copy of [Glider]']);
});
test('cards put onto the battlefield read by whose graveyard each left, and after their exile when they went through it; a new controller reads by whom it came from', () => {
  const back = ['bear', 'elf', 'bear'].map((oracle, i) => ({ oracle, i, owner: i ? 1 : 0 })), exile: Zone = { zone: 'exile' };
  const a = view({ objects: [...back.map(({ oracle, i, owner }) => card(`g${i}`, oracle, yard(owner), owner)), card('r1', 'relic', field, 1), card('r2', 'relic', field, 1)] });
  const b = view({ objects: [...back.map(({ oracle, i, owner }) => card(`b${i}`, oracle, field, owner, { controller: 0 })), card('r1', 'relic', field, 1, { controller: 0 }), card('r2', 'relic', field, 1, { controller: 0 })] });
  const [first, second] = steps(a, b), taken = 'You: Gained control of [Relic] ×2 from Seat 2';
  const moved = (from: Zone, to: Zone, previous: string, successor: string) => ({ kind: 'moved' as const, from, to, previous, successor });
  const control = (object: string, previous: number, controller: number) => ({ kind: 'control_changed', object, previous, controller }) as Event, stolen = [control('r1', 1, 0), control('r2', 1, 0)];
  const told = (events: Event[]) => lines(observeLog(null, 'match', [first!, { ...second!, events: [...events, ...stolen] }]));
  assert.deepEqual(told(back.map(({ i, owner }) => moved(yard(owner), field, `g${i}`, `b${i}`))),
    ['You: Put [Bear] onto the battlefield from the graveyard', "You: Put 2 onto the battlefield from Seat 2's graveyard: [Elf], [Bear]", taken]);
  assert.deepEqual(told([...back.map(({ i, owner }) => moved(yard(owner), exile, `g${i}`, `e${i}`)), ...back.map(({ i }) => moved(exile, field, `e${i}`, `b${i}`))]),
    ['You: [Bear] was exiled from the graveyard', 'Seat 2: [Elf], [Bear] were exiled from the graveyard', 'You: Put 3 onto the battlefield from exile: [Bear] ×2, [Elf]', taken]);
  // A steal nests in its resolution; control back to the owner as a player leaves follows them.
  const [x, y] = steps(view({ stack: [spell('s', 0, { handle: 'k' })], objects: [card('s', 'bolt', stack), card('r1', 'relic', field, 1)] }), view({ objects: [card('g', 'bolt', yard()), card('r1', 'relic', field, 1, { controller: 0 })] }));
  assert.deepEqual(lines(observeLog(null, 'match', [x!, { ...y!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), control('r1', 1, 0), ended('k', { successor: 'g' }), by('turn'), { kind: 'phased_out', objects: [] }] }])),
    ['You: [Zap] resolved · gained control of Relic', '  Gained control of [Relic] from Seat 2']);
  const [here, gone] = steps(view({ objects: [card('b', 'bear', field, 0, { controller: 1 })] }), view({ objects: [card('b', 'bear', field)], players: [seat(0), seat(1, { status: 'left' })] }));
  assert.deepEqual(lines(observeLog(null, 'match', [here!, { ...gone!, events: [{ kind: 'player_left', player: 1, objects: [], permanents: 0 } as unknown as Event, control('b', 1, 0)] }])), ['Seat 2: Left the game', 'You: Regained control of [Bear] from Seat 2']);
});
test('each resolution reads after its own lines, as core sends them, paused or not, even of like cards paired by guess', () => {
  const exile: Zone = { zone: 'exile' };
  const a = view({ objects: [card('b1', 'bear', field), card('b2', 'bear', field), card('s1', 'bolt', stack), card('s2', 'bolt', stack)],
    stack: [spell('s1', 0, { handle: 'k1' }), spell('s2', 0, { handle: 'k2' })] });
  const b = view({ objects: [card('e1', 'bear', exile), card('e2', 'bear', exile), card('g1', 'bolt', yard()), card('g2', 'bolt', yard())] });
  const moved = (previous: string, successor: string) => ({ kind: 'moved' as const, from: field, to: exile, previous, successor });
  const [first, second] = steps(a, b);
  const log = observeLog(null, 'match', [first!, { ...second!, events: [by('resolution', 'k2'), moved('b2', 'e1'), ended('k2'),
    { kind: 'resolving', handle: 'k1', passed: [0] }, by('resolution', 'k1'), moved('b1', 'e2'), ended('k1')] }]);
  assert.deepEqual(lines(log), ['You: [Zap] resolved · exiled Bear', '  [Bear] was exiled', 'You: [Zap] resolved · exiled Bear', '  [Bear] was exiled']);
});
test('a resolution opens to what it caused, its owner named, across a pause; one that changes nothing says so, one only partly seen never does', () => {
  const zap = { stack: [spell('s', 0, { handle: 'k' })], objects: [card('s', 'bolt', stack)] }, left = [card('g', 'bolt', yard())];
  const bears = [card('b1', 'bear', field, 1), card('b2', 'bear', field, 1), card('e1', 'elf', field)];
  const begun = { kind: 'resolving' as const, handle: 'k', passed: [0, 1] }, done = ended();
  const died = (o: VisibleObject) => ({ kind: 'moved' as const, from: field, to: yard(o.owner), previous: o.handle, successor: `x${o.handle}` });
  const hurt = { kind: 'life_changed' as const, player: 1, previous: '40', current: '38' }, players = [seat(0), seat(1, { life: '38' })];
  const [a, b, c] = steps(view({ ...zap, objects: [...zap.objects, ...bears] }), view({ ...zap, objects: [...zap.objects, ...bears], players }),
    view({ players, objects: [...left, ...bears.map((o) => card(`x${o.handle}`, o.oracle_id!, yard(o.owner), o.owner))] }));
  const paused = observeLog(null, 'match', [a!, { ...b!, events: [begun, by('resolution'), hurt] }]);
  assert.deepEqual(lines(paused), ['Seat 2: Lost 2 life (38)']);
  assert.deepEqual(lines(observeLog(paused, 'match', [{ ...c!, events: [by('resolution'), ...bears.map(died), done] }])),
    ['You: [Zap] resolved · 3 creatures died', '  Seat 2 lost 2 life (38)', "  Seat 2's [Bear] ×2 died", '  [Elf] died']);
  // A sacrifice it makes (Living Death) reads as one, apart from the creatures that died beside it.
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...c!, events: [begun, by('resolution'), ...bears.slice(0, 2).map(died), { ...died(bears[2]!), sacrificed: true }, done] }])).slice(0, 3),
    ['You: [Zap] resolved · 2 creatures died, sacrificed Elf', "  Seat 2's [Bear] ×2 died", '  Sacrificed [Elf]']);
  const [d, e, f] = steps(view(zap), view(zap), view({ objects: left, players: [seat(0, { graveyard: ['g'] } as Partial<Player>), seat(1)] }));
  const last = { ...f!, events: [by('resolution'), ended('k', { successor: 'g' })] };
  assert.deepEqual(lines(observeLog(null, 'match', [d!, { ...e!, events: [begun] }, last])), ['You: [Zap] resolved · no visible change']);
  // Extra turns and skips change no view either (CR 500.7, 614.10); core's own events tell them.
  const schedule = (player: number, change: Extract<Event, { kind: 'schedule_changed' }>['change']): Event => ({ kind: 'schedule_changed', player, change });
  const told = (...changes: Event[]) => lines(observeLog(null, 'match', [d!, { ...e!, events: [begun] }, { ...last, events: [...changes, ...last.events] }]));
  assert.deepEqual(told(schedule(0, { kind: 'extra_turns', count: 1 })), ['You: [Zap] resolved · got an extra turn', '  Got an extra turn']);
  const draw = { kind: 'skip', what: 'draw', times: { kind: 'next', count: 1 }, during: 'any' } as const;
  assert.equal(told(schedule(1, { kind: 'extra_turns', count: 2 }), schedule(0, draw), schedule(1, draw))[0], 'You: [Zap] resolved · Seat 2 got 2 extra turns, 2 players must skip next draw');
  assert.deepEqual(lines(observeLog(null, 'match', [d!, { cursor: e!.cursor, observation: e!.observation }, last])), ['You: [Zap] resolved']);
  // What it gives players, and for how long, comes from the effects it made.
  const rule = (does: string) => ({ kind: 'player_rule', handle: does, text: does, players: [0], origin: { source: { announced: 's', current: null }, oracle_id: 'bolt', controller: 0 }, duration: { duration: 'until_turn_of', player: 0 }, mark: { icon: 'shield', tone: 'good' }, player_rule: { does } });
  const [given] = steps(view({ objects: left, effects: [rule('can’t lose life'), rule('have hexproof')] as unknown as NonNullable<View['effects']> }));
  assert.deepEqual(lines(observeLog(null, 'match', [d!, { ...e!, events: [begun] }, { ...given!, cursor: last.cursor, events: last.events }])), ['You: [Zap] resolved · you can’t lose life and have hexproof until your next turn']);
  // A rule for another player is no act of theirs: what you do next is still yours.
  const [barred] = steps(view({ objects: left, effects: [{ ...rule('can’t cast spells'), players: [1] }] as unknown as NonNullable<View['effects']> }));
  assert.match(lines(observeLog(null, 'match', [d!, { ...e!, events: [begun] }, { ...barred!, cursor: last.cursor, events: [by('resolution'), { kind: 'drawn', player: 0, count: '1' }, ...last.events] }]))[0]!, /Seat 2 can’t cast spells until .*, you drew/);
  // What it does to its target comes from them too.
  const shrink = { ...rule('shrink'), kind: 'continuous', players: [], player_rule: null, cards: ['e1'], text: '−4/−4', duration: { duration: 'end_of_turn', turn: view().turn.number } };
  const [aimed, shrunk] = steps(view({ ...zap, objects: [...zap.objects, bears[2]!], stack: [spell('s', 0, { handle: 'k', targets: [{ entity: 'object', object: { announced: 'e1', current: 'e1', legal: true } }] })] }),
    view({ objects: [...left, bears[2]!], effects: [shrink] as unknown as NonNullable<View['effects']> }));
  assert.equal(lines(observeLog(null, 'match', [aimed!, { ...shrunk!, events: [begun, by('resolution'), done] }]))[0], 'You: [Zap] resolved · Elf got −4/−4 this turn');
  // One phrase for all that the same creatures got, beside what else it did; two abilities of one source that resolved in one step share what they gave.
  const both = [{ ...shrink, cards: ['b1', 'b2'], text: '+1/+0' }, { ...shrink, handle: 'g', cards: ['b2', 'b1'], text: 'Gain menace' }];
  const row = (handle: string) => spell('', 0, { handle, spell: null, ability: { source: { announced: 's' } } } as unknown as Partial<View['stack'][number]>);
  const [two, given2] = steps(view({ objects: bears, stack: [row('k'), row('l')] }), view({ objects: bears, players, effects: [...both, ...both.map((e) => ({ ...e, handle: `${e.handle}2` }))] as unknown as NonNullable<View['effects']> }));
  const gave = 'creatures Seat 2 controls got +1/+0 and gained menace this turn';
  assert.deepEqual(lines(observeLog(null, 'match', [two!, { ...given2!, events: [begun, by('resolution'), hurt, done, { ...begun, handle: 'l' }, by('resolution', 'l'), ended('l')] }])).map((l) => l.replace(/^You: .*? · /, '· ')),
    [`· ${gave}, Seat 2 lost 2 life`, '  [Bear] ×2 got +1/+0 and gained menace this turn', '  Seat 2 lost 2 life (38)', `· ${gave}`, '  [Bear] ×2 got +1/+0 and gained menace this turn']);
  // A permanent that enters is a change, and a spell pushed in an earlier view keeps its own line.
  const [paying, cast, entered] = steps(view({ ...zap, stack: [spell('s', 0, { handle: 'k', cast_complete: false })] }), view(zap), view({ objects: [card('g', 'bolt', field)] }));
  assert.deepEqual(lines(observeLog(null, 'match', [paying!, { ...cast!, events: [begun] }, { ...entered!, events: [ended('k', { destination: field, successor: 'g' })] }])),
    ['You: Cast [Zap]', 'You: [Zap] resolved']);
  const [g, h] = steps(view({ ...zap, objects: [...zap.objects, ...bears], stack: [spell('s', 0, { handle: 'k', targets: [{ entity: 'object', object: { announced: 'e1', current: 'e1', legal: true } }] })] }), view({ objects: [...left, bears[1]!] }));
  assert.deepEqual(lines(observeLog(null, 'match', [g!, { ...h!, events: [begun, by('resolution'), { ...died(bears[0]!), to: hand(1), successor: null, oracle_id: 'bear' }, { ...died(bears[2]!), to: hand(0), successor: null, oracle_id: 'elf' }, done] }])).slice(1),
    ['  Targeted your [Elf]', '  Returned [Elf] to hand', "  Returned Seat 2's [Bear] to hand"]);
});
test('a cost reads under its cast and a death under the damage it follows, even of a spell cast and gone between views; what another cause did stands alone', () => {
  const at = (zone: Zone, extra: VisibleObject[] = []) => [card(zone === stack ? 's' : 'h', 'bolt', zone), ...extra], elf = card('e', 'elf', field), bear = card('b', 'bear', field, 1), alpha = card('a', 'alpha', field);
  const died = (o: VisibleObject): Event => ({ kind: 'moved', from: field, to: yard(o.owner), previous: o.handle, successor: `x${o.handle}` });
  const gone = (o: VisibleObject) => card(`x${o.handle}`, o.oracle_id!, yard(o.owner), o.owner);
  const [held, cast, done] = steps(view({ objects: at(hand(), [elf, bear, alpha]) }), view({ objects: at(stack, [gone(elf), bear, alpha]), stack: [spell('s', 0, { handle: 'k' })] }), view({ objects: [card('g', 'bolt', yard()), ...[elf, bear, alpha].map(gone)] }));
  const paid: Event[] = [{ kind: 'pushed', handle: 'k', controller: 0, spell: 's' }, by('cost'), { ...died(elf), sacrificed: true } as Event];
  const burned: Event[] = [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), { kind: 'damage_dealt', source: 's', oracle_id: 'bolt', controller: 0, recipient: { entity: 'object', object: 'b' }, amount: '3', combat: false },
    ended('k', { successor: 'g' }), by('state_based'), died(bear), by('turn'), { kind: 'phased_out', objects: [] }, by('state_based'), died(alpha)];
  const expected = ['You: Cast [Zap] · sacrificed Elf', '  Sacrificed [Elf]', 'You: [Zap] resolved · Bear died', "  Dealt 3 damage to [Bear]", "  Seat 2's [Bear] died", 'You: [Alpha] died'];
  assert.deepEqual(lines(observeLog(null, 'match', [held!, { ...cast!, events: paid }, { ...done!, events: burned }])), expected);
  assert.deepEqual(lines(observeLog(null, 'match', [held!, { ...done!, events: [...paid, ...burned] }])), expected);
  // So does a permanent that entered and died between two updates.
  const [whole, dead] = steps(view({ objects: [card('h', 'bear', hand())] }), view({ objects: [card('g', 'bear', yard())] }));
  assert.deepEqual(lines(observeLog(null, 'match', [whole!, { ...dead!, events: [paid[0]!, ended('k', { destination: field, successor: 'b' }), by('state_based'), { ...died(bear), to: yard(), successor: 'g' } as Event] }])),
    ['You: Cast [Bear]', 'You: [Bear] resolved', 'You: [Bear] died']);
  // A choice between the damage and the end of its spell parts them into two updates.
  const [, aiming, , paused, end] = steps(held!.observation.view, cast!.observation.view, held!.observation.view, cast!.observation.view, done!.observation.view);
  assert.deepEqual(lines(observeLog(null, 'match', [held!, { ...aiming!, events: paid }, { ...paused!, events: burned.slice(0, 3) }, { ...end!, events: burned.slice(3) }])), expected);
  // The reveal breaks the link. A continuous effect restores it, even across a pause.
  const effect: Event[] = [...burned.slice(0, 3), { kind: 'revealed', player: 0, from: hand(), cards: ['elf'], source: 's', looked: false }, by('resolution')];
  for (const updates of [[{ ...end!, events: [...effect, ...burned.slice(3)] }], [{ ...paused!, events: effect }, { ...end!, events: burned.slice(3) }]]) {
    assert.deepEqual(lines(observeLog(null, 'match', [held!, { ...aiming!, events: paid }, ...updates])).slice(-2), expected.slice(-2));
  }
  // So does an answer, which is the spell's own: the death still reads under it, in one update or two.
  const asked = [...expected.slice(0, 2), 'You: [Zap] resolved · Bear died, Seat 2 declined', expected[3]!, '  Seat 2 declined', ...expected.slice(4)];
  const no: Event = { kind: 'optional_answered', player: 1, accepted: false, source: 'k' };
  assert.deepEqual(lines(observeLog(null, 'match', [held!, { ...cast!, events: paid }, { ...done!, events: [...burned.slice(0, 3), no, ...burned.slice(3)] }])), asked);
  assert.deepEqual(lines(observeLog(null, 'match', [held!, { ...aiming!, events: paid }, { ...paused!, events: [...burned.slice(0, 3), no] }, { ...end!, events: burned.slice(3) }])), asked);
});
test('answers to a "you may" read in turn before what they led to, even to a log that began after the question, and none is said for a player core names none for', () => {
  const resolving = (events: Event[], players = [seat(0), seat(1), seat(2), seat(3)], begun: Event[] = [{ kind: 'resolving', handle: 'k', passed: [0, 1] }], offer: object = {}) => {
    const [a, b] = steps(view({ players: [seat(0), seat(1), seat(2), seat(3)], stack: [spell('s', 0, { handle: 'k' })], objects: [card('s', 'bolt', stack)] }), view({ players, objects: [card('g', 'bolt', yard())] }));
    return lines(observeLog(null, 'match', [{ ...a!, observation: { ...a!.observation, ...offer } }, { ...b!, events: [...begun, ...events, ended('k', { successor: 'g' })] }]));
  };
  const says = (player: number, accepted: boolean, answer?: string): Event => ({ kind: 'optional_answered', player, accepted, source: 'k', ...(answer ? { answer } : {}) });
  assert.deepEqual(resolving([says(1, false, 'Create 2 Servos'), says(2, false)]).slice(1), ['  Seat 2 chose “Create 2 Servos”', '  Seat 3 declined']);
  const gains = (player: number): Event => ({ kind: 'life_changed', player, previous: '40', current: '43' });
  assert.deepEqual(resolving([says(1, true), says(2, false), says(3, true), by('resolution'), gains(3), gains(1)], [seat(0), seat(1, { life: '43' }), seat(2), seat(3, { life: '43' })]),
    ['You: [Zap] resolved · 2 players gained 3 life each, Seat 3 declined', '  Seat 2 said yes', '  Seat 3 declined', '  Seat 4 said yes', '  Seat 4 gained 3 life (43)', '  Seat 2 gained 3 life (43)']);
  // After another player's act, the resolving player's own is named.
  const drained: Event = { kind: 'life_changed', player: 1, previous: '40', current: '39' };
  assert.equal(resolving([by('resolution'), drained, gains(0)], [seat(0, { life: '43' }), seat(1, { life: '39' }), seat(2), seat(3)])[0], 'You: [Zap] resolved · Seat 2 lost 1 life, you gained 3 life');
  for (const begun of [undefined, []]) assert.deepEqual(resolving([says(0, false)], undefined, begun), ['You: [Zap] resolved · declined', '  Declined']);
  // This seat's own answer reads by its button, and a no that did something by what it did (fabricate's Servos).
  const offer = { decision: { candidates: [{ candidate: 'flag', flag: 'accept' }, { candidate: 'flag', flag: 'decline' }] }, decision_context: { candidates: [{ text: 'Put counters' }, { text: 'Create 2 Servos' }] } };
  // Well of Lost Dreams: a number named is no button's words.
  assert.deepEqual(resolving([{ ...says(1, true, 'X = 2'), number: '2' } as Event]).slice(1), ['  Seat 2 chose X = 2']);
  assert.deepEqual(resolving([says(0, false)], undefined, undefined, offer), ['You: [Zap] resolved · chose “Create 2 Servos”', '  Chose “Create 2 Servos”']);
  assert.equal(resolving([says(0, false), by('resolution'), gains(0)], [seat(0, { life: '43' }), seat(1), seat(2), seat(3)], undefined, offer)[0], 'You: [Zap] resolved · gained 3 life');
  // A no before a yes is not what the yes did.
  assert.equal(resolving([says(0, false), says(0, true), by('resolution'), gains(0)], [seat(0, { life: '43' }), seat(1), seat(2), seat(3)])[0], 'You: [Zap] resolved · gained 3 life, declined');
});
test('a resolution names its keyword actions once, with the cards they put somewhere', () => {
  const library: Zone = { zone: 'library', owner: 1 }, names = ['alpha', 'bear', 'elf'], yarded = names.map((o, i) => card(`m${i}`, o, yard(1), 1));
  const [a, b] = steps(view({ objects: [card('s', 'bolt', stack)], stack: [spell('s', 0, { handle: 'k' })] }), view({ objects: [card('g', 'bolt', yard()), ...yarded], players: [seat(0), seat(1, { library_count: 77 })] }));
  const put = (i: number): Event => ({ kind: 'moved', from: library, to: yard(1), successor: `m${i}` });
  const did = (act: string, objects: string[] = [], count?: number, words = '') => ({ kind: 'did', player: 1, act, words, objects, count }) as Event;
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), put(0), put(1), did('mills', ['m0', 'm1'], 2),
    put(2), did('surveils', [], undefined, ' surveiled'), { kind: 'library_placed', owner: 1, end: 'bottom', count: 1, cards: [] }, did('scries', [], 2),
    ended('k', { successor: 'g' })] }])),
    ['You: [Zap] resolved · Seat 2 milled 2 cards, Seat 2 surveiled, Seat 2 scried 2 (1 to the bottom)', '  Seat 2 milled 2 cards: [Alpha], [Bear]', '  Seat 2 surveiled, put [Elf] into the graveyard',
      '  Seat 2 scried 2, put 1 card on the bottom of the library']);
  // An action without a line of its own is told in core's words.
  assert.ok(lines(observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), did('proliferates', [], undefined, ' proliferated'), ended('k', { successor: 'g' })] }])).includes('  Seat 2 proliferated'));
});
test('one resolution reads its replaced exiles as one line, its permanent and player counters and the entry choice of a permanent', () => {
  const exile: Zone = { zone: 'exile' };
  const a = view({ objects: [card('b1', 'bear', field, 1), card('b2', 'bear', field, 1), card('a1', 'alpha', field, 1), card('x', 'bravo', field), card('r', 'relic', field), card('s', 'bolt', stack)],
    stack: [spell('s', 0, { handle: 'k' })] });
  const b = view({ objects: [card('e1', 'bear', exile, 1), card('e2', 'bear', exile, 1), card('e3', 'alpha', exile, 1), card('x', 'bravo', field), card('r', 'relic', field),
    card('g', 'bolt', yard()), card('n', 'relic', field, 0, { choices: [{ label: 'Chosen', link: 0, by: 0, value: { chosen: 'word', word: 'Khans' } }] })] });
  const moved = (previous: string, successor: string) => ({ kind: 'moved' as const, from: field, to: exile, previous, successor, replaced: { proposed: yard(1), by: [{ reason: 'effect' as const, source: 'r' }] } });
  const [first, second] = steps(a, b);
  const log = observeLog(null, 'match', [first!, { ...second!, events: [moved('b1', 'e1'), moved('b2', 'e2'), moved('a1', 'e3'),
    { kind: 'counters_changed', counter: '+1/+1', holder: { entity: 'object', object: 'x' }, previous: '0', current: '2' },
    { kind: 'counters_changed', counter: 'energy', holder: { entity: 'player', player: 0 }, previous: '0', current: '3' },
    { kind: 'departed', handle: 'k', outcome: { result: 'resolved' }, destination: yard() }] }]);
  assert.deepEqual(lines(log), ['Seat 2: [Bear] ×2, [Alpha] were exiled instead of going to the graveyard ([Relic])', 'You: Put [Relic] onto the battlefield',
    'You: [Bravo] got 2 +1/+1 counters', 'You: Chose Khans for [Relic]', 'You: Got 3 energy counters', 'You: [Zap] resolved']);
});
test('a resolution that gives counters twice sums what each card and player got in all', () => {
  const objects = [card('b1', 'bear', field, 1), card('e1', 'elf', field, 1)], stacked = { objects: [...objects, card('s', 'bolt', stack)], stack: [spell('s', 0, { handle: 'k' })] };
  const got = (holder: object): Event => ({ kind: 'counters_changed', counter: 'poison', holder, previous: '0', current: '1' }) as Event;
  const on = (object: string) => got({ entity: 'object', object }), seat2 = got({ entity: 'player', player: 1 });
  const [a, b, c] = steps(view(stacked), view(stacked), view({ objects: [...objects, card('g', 'bolt', yard())] }));
  assert.equal(lines(observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), on('b1'), on('e1'), seat2] }, { ...c!, events: [by('resolution'), on('b1'), seat2, ended()] }]))[0],
    'You: [Zap] resolved · 2 creatures got 3 poison counters, Seat 2 got 2 poison counters');
});
test('attacks, blocks, life and dice', () => {
  const objects = [card('x', 'alpha', field), card('y', 'bravo', field), card('z', 'bear', field, 1)];
  const a = view({ objects });
  const stack = [spell('', 0, { spell: null, handle: 'tr', triggered: { ability: { origin: 'intrinsic', index: 0 }, handle: 'ta', oracle_id: 'alpha', source: { announced: 'gone', current: null } } })];
  const b = view({ objects, stack, combat: [{ attacker: 'x', defender: 1, blocked: false, blockers: [] }, { attacker: 'y', defender: 1, blocked: false, blockers: [] }] });
  const c = view({ objects, stack, combat: [{ attacker: 'x', defender: 1, blocked: true, blockers: ['z'] }, { attacker: 'y', defender: 1, blocked: false, blockers: [] }],
    players: [seat(0), seat(1, { life: '37' })],
    random_outcomes: [{ kind: 'dice', id: 4, turn: 3, player: 1, source: { kind: 'effect' }, dice: [{ sides: 20, natural: 14 }] } as NonNullable<View['random_outcomes']>[number]] });
  const [s0, s1, s2] = steps(a, b, c);
  assert.deepEqual(lines(observeLog(null, 'match', [s0!, { ...s1!, events: [{ kind: 'attackers_declared', attacks: [{ attacker: 'x', defender: 1 }, { attacker: 'y', defender: 1 }] }, { kind: 'pushed', handle: 'tr', controller: 0 }] },
    { ...s2!, events: [{ kind: 'blockers_declared', blocks: [{ blocker: 'z', attacker: 'x' }] }] }])), [
    'You: Attacked Seat 2 with [Alpha], [Bravo]', 'You: [Alpha] triggered', 'Seat 2: Blocked [Alpha] with [Bear]', 'Seat 2: Lost 3 life (37)', 'Seat 2: Rolled a d20: 14',
  ]);
});

test('a life total an effect set reads as what it became and was, never as a loss or a gain (CR 119.5)', () => {
  const [a, b] = steps(view({ objects: [card('s', 'bolt', stack)], stack: [spell('s', 0, { handle: 'k' })] }), view({ objects: [card('g', 'bolt', yard())], players: [seat(0), seat(1, { life: '17' })] }));
  const life = (previous: string, current: string, more = {}): Event => ({ kind: 'life_changed', player: 1, previous, current, ...more });
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [by('resolution'), life('33', '20', { set: true }), ended('k', { successor: 'g' }), by('turn'), life('20', '17')] }])),
    ['You: [Zap] resolved · Seat 2 went to 20 life', '  Seat 2 went to 20 life (was 33)', 'Seat 2: Lost 3 life (17)']);
});

test('triggers about different players or creatures read apart, each naming what it is about, going on the stack and resolving', () => {
  const about = (handle: string, player: number) => spell('', 0, { spell: null, handle, triggered: { ability: { origin: 'intrinsic', index: 0 }, handle, oracle_id: 'alpha', source: { announced: 'gone', current: null } },
    event_reads: [{ kind: 'player', label: 'Defending player', player, role: 'defending' }] });
  const [a, b, c] = steps(view(), view({ stack: [about('t1', 1), about('t2', 0)] }), view());
  assert.deepEqual(lines(observeLog(null, 'match', [a!, b!, { ...c!, events: [ended('t2'), ended('t1')] }])), [
    'You: [Alpha] triggered\u00a0· Defending player: Seat 2', 'You: [Alpha] triggered\u00a0· Defending player: you',
    'You: [Alpha] trigger resolved\u00a0· Defending player: you', 'You: [Alpha] trigger resolved\u00a0· Defending player: Seat 2',
  ]);
  const attacked = (handle: string, object: string) => spell('', 0, { ...about(handle, 1), event_reads: [{ kind: 'object', label: 'Attacked', object, role: 'subject' }] });
  const [d, e] = steps(view({ objects: [card('b1', 'bear', field)] }), view({ objects: [card('b1', 'bear', field)], stack: [attacked('t3', 'b1'), attacked('t4', 'gone')] }));
  assert.deepEqual(lines(read(d!.observation.view as View, e!.observation.view as View)), ['You: [Alpha] triggered\u00a0· Attacked: [Bear]', 'You: [Alpha] triggered']);
  // CR 707.2, 113.7a: Bear died as a copy of Alpha; the card it became is its own, not another object.
  const died = { ...attacked('t5', 'b2'), event_reads: [{ kind: 'object' as const, label: 'Became', object: 'b2', role: 'zone_change_successor' }] };
  const trigger = { ...died, triggered: { ...died.triggered!, source: { announced: 'b1', current: null } } };
  assert.deepEqual(lines(read(view({ objects: [card('b1', 'bear', field, 0, { copied_oracle_id: 'alpha', names: ['Alpha'] })] }), view({ objects: [card('b2', 'bear', yard())], stack: [trigger] }))).filter((line) => line.includes('triggered')), ['You: [Alpha] triggered']);
  // CR 400.7: a creature and the card it became are one thing that died.
  const both = { ...attacked('t6', 'b1'), event_reads: ['subject', 'zone_change_successor'].map((role, i) => ({ kind: 'object' as const, label: 'Died', object: `b${i + 1}`, role })) };
  assert.deepEqual(lines(read(view({ objects: [card('b1', 'bear', field)] }), view({ objects: [card('b2', 'bear', yard())], stack: [both] }))).filter((line) => line.includes('triggered')), ['You: [Alpha] triggered\u00a0· Died: [Bear]']);
  // CR 608.2h, 708.9: one that left between views, or that was face down in the last one, goes by what it was.
  const was = (object: string, more: object) => ({ ...attacked(object, object), event_reads: [{ kind: 'object' as const, label: 'Attacked', object, role: 'subject', gone: true as const, was: { name: 'Bear', ...more } }] });
  assert.deepEqual(lines(read(view({ objects: [card('down', '', field, 0, { face_down: true })] }), view({ stack: [was('down', { oracle_id: 'bear' }), was('never', { power: '6', toughness: '6' })] }))).filter((line) => line.includes('triggered')), ['You: [Alpha] triggered\u00a0· Attacked: [Bear]', 'You: [Alpha] triggered\u00a0· Attacked: Bear (6/6)']);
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

test('a gap (a resume or a skipped stretch: no events) names no move, says once that plays are missing and keeps counts', () => {
  const players = (cards: number, life = '40') => [seat(0), seat(1, { hand_count: cards, life })];
  const [a, b] = steps(view({ active: 1, players: players(3) }), view({ active: 1, players: players(2, '37'), objects: [card('g1', 'bear', yard(1), 1)] }));
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { cursor: b!.cursor, observation: b!.observation }])), ['Seat 2: Some plays aren\'t listed', 'Seat 2: Lost 3 life (37)']);
  const replay = new Recording();
  replay.append([a!]);
  replay.remember(observeLog(null, 'match', [a!]));
  replay.append([a!, b!]);
  assert.deepEqual(lines(replay.at(1).log), ['Seat 2: Discarded [Bear]', 'Seat 2: Lost 3 life (37)']);
  // Rewinding must also remove the later card identity and damage from the log.
  assert.deepEqual(lines(replay.at(0).log), []);
  assert.equal(replay.at(0).step.observation.view.players[1]!.life, '40');
});

test('a resolution says the library end core proves, the cards put there it names, and what it tapped', () => {
  const k = spell('', 0, { handle: 'k', spell: null, ability: { handle: 'k', oracle_id: 'relic', ability: { ability: 'printed', index: 0 }, source: { announced: 'r', current: 'r' } } });
  const [a, b] = steps(view({ stack: [k], objects: [card('r', 'relic', field), card('b', 'bear', field, 1)] }), view({ objects: [card('r', 'relic', field, 0, { tapped: true })] }));
  const events = [by('resolution'), { kind: 'moved', from: field, to: { zone: 'library', owner: 1 }, previous: 'b', position: 'bottom' },
    { kind: 'library_placed', owner: 0, end: 'top', count: 2, cards: ['bolt'] }, { kind: 'tap_changed', objects: ['r'], tapped: true }, ended('k', { destination: null }), { kind: 'kept_tapped', player: 0, objects: ['r'] }] as Event[];
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events }])), ['You: [Relic] ability resolved · put Bear on the bottom of the library, put Zap and 1 more on top of the library, tapped Relic',
    "  Seat 2's [Bear] was put on the bottom of the library", '  Put [Zap] and 1 more on top of the library', '  Tapped [Relic]', 'You: Kept [Relic] tapped']);
  // CR 401.7: at neither end, cards that went in together share a depth, in no order: one line, its summary saying it too.
  const [c, d] = steps(view({ stack: [k], objects: [card('b', 'bear', field, 1), card('e', 'elf', field, 1)] }), view());
  const deep = [by('resolution'), ...['b', 'e'].map((previous) => ({ kind: 'moved', from: field, to: { zone: 'library', owner: 1 }, previous, depth: 4 })), ended('k', { destination: null })] as Event[];
  assert.deepEqual(lines(observeLog(null, 'match', [c!, { ...d!, events: deep }])), ['You: [Relic] ability resolved · put 2 creatures fourth from the top',
    "  Seat 2's [Bear], [Elf] were put fourth from the top"]);
});

test('one resolution\'s like moves from hidden zones read in APNAP order, its public results in core\'s, and its shuffles as one line', () => {
  const order = { active: 1, live_turn_order: [0, 1, 2], players: [seat(0), seat(1), seat(2)] };
  const a = view({ ...order, stack: [spell('', 1, { handle: 'k', spell: null, ability: { handle: 'k', oracle_id: 'relic', ability: { ability: 'printed', index: 0 }, source: { announced: 'r', current: 'r' } } })], objects: [card('r', 'relic', field, 1)] });
  const lands = [card('l0', 'land', field, 0), card('l1', 'land', field, 1), card('l2', 'land', field, 2)];
  const b = view({ ...order, objects: [card('r', 'relic', field, 1), ...lands], players: [seat(0), seat(1), seat(2)] });
  const put = (successor: string, owner: number) => ({ kind: 'moved' as const, from: { zone: 'library' as const, owner }, to: field, successor });
  const [first, second] = steps(a, b);
  assert.deepEqual(lines(observeLog(null, 'match', [first!, { ...second!, events: [by('resolution'), put('l0', 0), put('l2', 2), put('l1', 1), ...[0, 1, 2].map((player) => ({ kind: 'shuffled' as const, player })), ended('k', { destination: null })] }])), ['Seat 2: [Relic] ability resolved · put 3 lands onto the battlefield, each player shuffled their library',
    '  Put [Plain Land] onto the battlefield from the library', '  Seat 3 put [Plain Land] onto the battlefield from the library',
    '  You put [Plain Land] onto the battlefield from the library', '  Each player shuffled their library']);
  // Public results keep core's order of players, each player's alike cards together.
  const gems = [2, 1, 2].map((p, i) => card(`t${i}`, 'relic', field, p, { token: { name: 'Gem', keywords: [] } }));
  const [full, wiped] = steps({ ...a, objects: [...a.objects, ...gems] }, { ...a, stack: [] });
  assert.deepEqual(lines(observeLog(null, 'match', [full!, { ...wiped!, events: [by('resolution'), ...gems.map((t) => ({ kind: 'moved' as const, from: field, to: yard(t.owner), previous: t.handle })),
    ended('k', { destination: null })] }])), ['Seat 2: [Relic] ability resolved · 3 artifacts went to the graveyard', "  Seat 3's [Gem] ×2 went to the graveyard", '  [Gem] went to the graveyard']);
});
test("core's marks: goaded, monstrous, and a Room's door by its printed half (CR 701.15a, 701.37a, 709.5e)", () => {
  const objects = [card('b1', 'bear', field, 1), card('b2', 'bear', field, 1), card('a1', 'alpha', field), card('r1', 'room', field), card('r2', 'relic', field, 0, { copied_oracle_id: 'room' }), card('e1', 'elf', { zone: 'exile' })];
  // A Room merged under a creature keeps its doors; a copy of that pile names only the creature (CR 709.5, 731.2).
  objects.push(card('m1', 'bear', field, 0, { merged: [{ oracle_id: 'bear' }, { oracle_id: 'room' }] }), card('m2', 'elf', field, 0, { copied_oracle_id: 'bear' }));
  const [p, q] = steps(view({ objects }), view({ objects }));
  const marked = (object: string, name: string, half?: string, lost?: boolean) => ({ kind: 'marked', player: 0, lost, holder: { entity: 'object', object }, mark: { name, half } }) as Event;
  assert.deepEqual(lines(observeLog(null, 'match', [p!, { ...q!, events: [marked('b1', 'goaded'), marked('b2', 'goaded'), marked('a1', 'monstrous'), marked('r1', 'unlocked', 'right'), marked('r2', 'unlocked', 'right'), marked('m1', 'unlocked', 'left'), marked('m2', 'unlocked', 'left'), marked('r1', 'unlocked', 'left', true), marked('b1', 'suspected'), marked('b1', 'suspected', undefined, true), { kind: 'plotted', player: 0, object: 'e1' }] }])),
    ['You: Goaded [Bear] ×2', 'You: [Alpha] became monstrous', 'You: Unlocked [Yard Door] ×2', 'You: Unlocked [Glass Door]', 'You: Unlocked [Bear (left door)]', 'You: Locked [Glass Door]', 'You: [Bear] became suspected', 'You: [Bear] is no longer suspected', 'You: [Elf] became plotted']);
});
test('turning face up and transforming read once, a transformed card by both its faces, never a name this seat was not sent', () => {
  const down = card('m', '', field, 1, { face_down: true, names: [] }), [from, to] = steps(view({ objects: [down, card('w', 'elf', field)] }), view({ objects: [card('m', 'bear', field, 1), card('w', 'alpha', field)] }));
  const changed = (object: string, change: 'turned_face_up' | 'transformed') => ({ kind: 'face_changed', object, change }) as Event;
  assert.deepEqual(lines(observeLog(null, 'match', [from!, { ...to!, events: [changed('m', 'turned_face_up'), changed('w', 'transformed')] }])), ['Seat 2: [Bear] was turned face up', 'You: [Elf] transformed into Alpha']);
  // One resolution that does both says both, each of the card it happened to.
  const zap = { stack: [spell('s', 0, { handle: 'k' })] }, [b, c] = steps(view({ ...zap, objects: [down, card('w', 'elf', field), card('s', 'bolt', stack)] }), view({ objects: [card('m', 'bear', field, 1), card('w', 'alpha', field), card('g', 'bolt', yard())] }));
  assert.equal(lines(observeLog(null, 'match', [b!, { ...c!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), changed('m', 'turned_face_up'), changed('w', 'transformed'), ended()] }]))[0], 'You: [Zap] resolved · Bear was turned face up, Elf transformed into Alpha');
  // A face-down spell has its name for the player core sends it to, and for no other seat.
  const cast = (oracle: string, owner: number) => read(view(), view({ objects: [card('f', oracle, stack, owner, { face_down: true, names: [] })], stack: [spell('f', owner)] }));
  assert.deepEqual([lines(cast('bear', 0)), lines(cast('', 1))], [['You: Cast [Bear (face down)]'], ['Seat 2: Cast [Face-down]']]);
});

test('day and night read under the turn they came in, whoever it is, or under what made it so (CR 732)', () => {
  const [a, b, c] = steps(view({ stack: [spell('s', 0, { handle: 'k' })], objects: [card('s', 'bolt', stack)] }), view({ objects: [card('g', 'bolt', yard())] }), view({ turn: 4, turn_owner: 1, active: 1, objects: [card('g', 'bolt', yard())] }));
  const became = (to: 'day' | 'night') => ({ kind: 'day_night_changed', to }) as Event;
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), became('day'), ended()] },
    { ...c!, events: [{ kind: 'turn_began', player: 1, number: 4, round: 1 }, by('turn'), became('night')] }])), ['You: [Zap] resolved · it became day', ': It became night'], 'the first run of a player’s own turn is unnamed');
  // Daybound cards turn as the ability pauses for a choice: core ties them to nothing, and they read after it (CR 702.145c).
  const wolf = (oracle: string) => card('w', oracle, field, 1), zap = { stack: [spell('s', 0, { handle: 'k' })] }, other = { kind: 'batch', cause: { kind: 'other' } } as Event;
  const [p, q, r] = steps(view({ ...zap, objects: [wolf('elf'), card('s', 'bolt', stack)] }), view({ ...zap, objects: [wolf('alpha'), card('s', 'bolt', stack)] }), view({ objects: [wolf('alpha'), card('g', 'bolt', yard())] }));
  const turned = observeLog(null, 'match', [p!, { ...q!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), became('night'), other, { kind: 'face_changed', object: 'w', change: 'transformed' }] }]);
  assert.deepEqual(lines(observeLog(turned, 'match', [{ ...r!, events: [ended()] }])), ['You: [Zap] resolved · it became night', 'Seat 2: [Elf] transformed into Alpha']);
});

test('a spell or ability with no target left names what it had, killed before or as it resolved (CR 608.2b); one never seen goes unnamed', () => {
  const aim = (current: string | null) => ({ stack: [spell('s', 0, { handle: 'k', targets: [{ entity: 'object', object: { announced: 'b', current } }] })] }), bear = card('b', 'bear', field, 1), zap = card('s', 'bolt', stack);
  const dead = [card('x', 'bear', yard(1), 1), zap], died = { kind: 'moved', from: field, to: yard(1), previous: 'b', successor: 'x' } as Event;
  const fizzled = [{ kind: 'resolving', handle: 'k', passed: [0, 1] } as Event, ended('k', { outcome: { result: 'fizzled' } })], after = view({ objects: [dead[0]!, card('g', 'bolt', yard())] });
  const last = (...of: [View, Event[]][]) => { const at = steps(...of.map(([v]) => v)); return lines(observeLog(null, 'match', at.map((s, i) => ({ ...s, events: of[i]![1] })))).find((line) => line.includes('fizzled')); };
  const whole = view({ ...aim('b'), objects: [bear, zap] }), left = view({ ...aim(null), objects: dead });
  assert.deepEqual([last([whole, []], [left, [died]], [after, fizzled]), last([whole, []], [after, [died, ...fizzled]]), last([left, []], [after, fizzled])],
    ['You: [Zap] fizzled · its target, Bear, is gone', 'You: [Zap] fizzled · its target, Bear, is gone', 'You: [Zap] fizzled · its target is gone']);
});
test('a token made and gone between two views is counted and its end is said', () => {
  const [a, b] = steps(view({ objects: [card('s', 'bolt', stack)], stack: [spell('s', 0, { handle: 'k' })] }), view({ objects: [card('g', 'bolt', yard()), card('t1', '', field, 0, { names: ['Servo'], token: { creator_oracle_id: 'bolt', name: 'Servo', keywords: [] } as never })] }));
  const made = (object: string) => ({ kind: 'token_created', creator: 0, object }) as Event;
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [by('resolution'), made('t1'), made('t2'), ended(), by('state_based'), { kind: 'moved', from: field, to: yard(), previous: 't2', successor: 't3' }] }])),
    ['You: [Zap] resolved · created 2 tokens, lost a token to the graveyard', '  Created [Servo]', '  Created a token', '  Lost a token to the graveyard']);
  // Core names one no view showed.
  const named = lines(observeLog(null, 'match', [a!, { ...b!, events: [by('resolution'), made('t1'), { ...made('t2'), name: 'Soldier Token' } as Event, ended(), by('state_based'), { kind: 'moved', from: field, to: yard(), previous: 't2', successor: 't3' }] }]));
  assert.deepEqual(named.slice(2), ['  Created Soldier Token', '  Lost Soldier Token to the graveyard']);
});
test('what core sends no event for is still said: a search that finds nothing, and a card drawn and discarded at once', () => {
  const held = { objects: [card('s', 'bolt', stack), card('r', 'relic', field), card('b', 'bear', field)], stack: [spell('s', 0, { handle: 'k', targets: [{ entity: 'object', object: { announced: 'b', current: 'b' } }] })] }, after = [card('g', 'bolt', yard())];
  held.objects.push(card('gy', 'elf', yard()));
  const read = (offer: object, to: View, ...events: Event[]) => { const [p, q] = steps(view(held), to); return lines(observeLog(null, 'match', [{ ...p!, observation: { ...p!.observation, ...offer } }, { ...q!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), ...events, ended()] }])); };
  const shuffled = { kind: 'shuffled', player: 0 } as Event, kept = [...after, ...held.objects.slice(1)];
  const search = (min: number, ...candidates: object[]) => ({ decision: { player: 0, reason: { reason: 'search_library' }, candidates, shape: { shape: 'pick', slots: [{ min }] } }, decision_context: { candidates: [] } });
  const found = { kind: 'moved', from: { zone: 'library', owner: 0 }, to: hand(), previous: 'q', successor: 'q2' } as Event, open = (min: number) => search(min, { candidate: 'object', object: 'q' });
  const asked = (offer: object, ...events: Event[]) => read(offer, view({ objects: kept }), ...events, shuffled).filter((line) => /^  .*(Found no|find nothing)/.test(line));
  // A search that must find one can put it back unseen, as Vampiric Tutor does.
  assert.deepEqual([asked(search(0)), asked(open(0)), asked(open(0), found), asked(search(0), found), asked(open(1))], [['  Found no matching cards'], ['  Chose to find nothing'], [], [], []]);
  // Searched with the graveyard too, a card taken from there is something found.
  const both = search(0, { candidate: 'object', object: 'q' }, { candidate: 'object', object: 'gy' });
  assert.deepEqual([asked(both), asked(both, { kind: 'moved', from: yard(), to: hand(), previous: 'gy', successor: 'gy2' } as Event)], [['  Chose to find nothing'], []]);
  const cycled = read({}, view({ objects: [...kept, card('e2', 'elf', yard())] }), { kind: 'drawn', player: 0, count: '1' }, { kind: 'moved', from: hand(), to: yard(), previous: 'e1', successor: 'e2', discarded: true } as Event);
  assert.ok(cycled.includes('  Drew [Elf]'), cycled.join('\n'));
});
test('a card another player searched for and showed is named by its move, and one not shown is only counted', () => {
  const [a, b] = steps(view({ stack: [spell('s', 1, { handle: 'k' })], objects: [card('s', 'bolt', stack, 1)] }), view({ objects: [card('g', 'bolt', yard(1), 1)], players: [seat(0), seat(1, { hand_count: 8, library_count: 79 })] }));
  const read = (...events: object[]) => lines(observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'resolving', handle: 'k', passed: [0, 1] }, by('resolution'), ...events as Event[], { kind: 'shuffled', player: 1 } as Event, ended()] }]))
    .filter((line) => /Put/.test(line) && line.startsWith('  '));
  assert.deepEqual([read({ kind: 'moved', from: { zone: 'library', owner: 1 }, to: hand(1), oracle_id: 'elf' }), read()], [['  Put [Elf] into hand from the library'], ['  Put a card into hand from the library']]);
});

test('the log says what core now tells: what an attack cost, what attached, a counter that failed and the card that won', () => {
  const was = view({ stack: [spell('s', 0, { handle: 'k' }), spell('t', 1, { handle: 't' })], objects: [card('s', 'bolt', stack), card('t', 'bear', stack, 1), card('r', 'relic', field), card('b', 'bear', field), card('a', 'alpha', field)] });
  const now = view({ stack: was.stack.slice(1), objects: [card('g', 'bolt', yard()), card('t', 'bear', stack, 1), card('r', 'relic', field, 0, { attached_to: 'b' }), card('b', 'bear', field), card('a', 'alpha', field)] });
  const [p, q] = steps(was, now);
  const log = observeLog(null, 'match', [p!, { ...q!, events: [by('resolution'), { kind: 'attached', object: 'r', to: { entity: 'object', object: 'b' } }, { kind: 'counter_failed', handle: 't', by: 'k' }, ended(), by('turn'),
    { kind: 'attackers_declared', attacks: [{ attacker: 'a', defender: 1 }], paid: { mana: { generic: '2', colored: [] } } }, { kind: 'game_won', player: 0, oracle_id: 'alpha' }] as Event[] }]);
  const said = lines(log).join('\n'), end = liveLogPanel(log, now, metadata, undefined, undefined, 0).turns.flatMap((row) => row.turns ?? [row]).flatMap((turn) => turn.runs()).flatMap((run) => run.lines).at(-1)!;
  assert.match(said, /Attached \[Relic\] to \[Bear\]/);
  assert.match(said, /couldn't counter \[Bear\]/);
  assert.match(said, /Paid \{2\} to attack/);
  assert.equal(end.parts.map(text).join(''), 'Won the game with [Alpha]');
});

test('a mutating spell says what it merged with or that it entered alone, and a merged creature says where each card went (CR 702.140, 731.3)', () => {
  const merged = [{ oracle_id: 'alpha', name: 'Alpha' }, { oracle_id: 'bear', name: 'Bear' }], aim = { announced: 'b', current: 'b', legal: true, role: null };
  const host = card('b', 'bear', field), cast = [card('s', 'alpha', stack)], pile = card('b', 'alpha', field, 0, { merged });
  const after = (from: View, to: View, ...events: unknown[]) => { const [p, q] = steps(from, to); return lines(observeLog(null, 'match', [p!, { ...q!, events: events as Event[] }])); };
  const lands = (successor: string) => [by('resolution', 's'), ended('s', { destination: field, successor })], went = (to: Zone) => ['alpha', 'bear'].map((oracle_id) => ({ kind: 'moved', from: field, to, previous: 'b', oracle_id }));
  const aimed = [spell('s', 0, { handle: 's', targets: [{ entity: 'object', object: aim }] as never })];
  assert.deepEqual(after(view({ objects: [host, ...cast], stack: aimed }), view({ objects: [pile] }), ...lands('b')), ['You: [Alpha] resolved · merged over your Bear', '  Targeted your [Bear]']);
  assert.deepEqual(after(view({ objects: [host, ...cast], stack: aimed }), view({ objects: [card('b', 'bear', field, 0, { merged: [...merged].reverse() })] }), ...lands('b')), ['You: [Alpha] resolved · merged under your Bear', '  Targeted your [Bear]']);
  assert.deepEqual(after(view({ objects: cast, stack: aimed }), view({ objects: [card('n', 'alpha', field)] }), ...lands('n')), ['You: [Alpha] resolved · entered as its own creature, its target was gone']);
  assert.deepEqual(after(view({ objects: [pile] }), view(), ...went(hand())), ['You: Returned 2 to hand: [Alpha], [Bear]']);
  assert.deepEqual(after(view({ objects: [pile] }), view(), ...went(yard())), ['You: [Alpha] died', 'You: [Bear] went to the graveyard']);
  assert.deepEqual(after(view({ objects: [pile] }), view(), ...went(yard()).map((e) => ({ ...e, sacrificed: true }))), ['You: Sacrificed [Alpha]', 'You: [Bear] went to the graveyard']);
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
  // A prepared card's copy, cast from exile (CR 723.3a).
  const copy = { copied_oracle_id: 'bolt' } as Partial<VisibleObject>;
  assert.deepEqual(lines(read(view({ objects: [card('e3', 'bolt', exile, 0, copy)] }), view({ objects: [card('s5', 'bolt', stack, 0, copy)], stack: [spell('s5')] }))), ['You: Cast a copy of [Zap] from exile']);
  // Its creation names the copy in exile, or the permanent when the copy is unseen (CR 723.3c).
  for (const [seen, name] of [[true, 'Zap'], [false, 'Bear']] as const) {
    const [p, q] = steps(view({ objects: [card('p1', 'bear', field)] }), view({ objects: [card('p1', 'bear', field), ...(seen ? [card('e4', 'bolt', exile, 0, copy)] : [])] }));
    assert.deepEqual(lines(observeLog(null, 'match', [p!, { ...q!, events: [{ kind: 'prepare_copy_created', creator: 0, source: 'p1', object: 'e4' }] }])), [`You: Created a prepare copy of [${name}]`]);
  }
  // Another player's foretold card and a flashback: core's move to the stack names each source, one line a cast.
  const g = view({ active: 1, objects: [card('e2', '', exile, 1, down), card('g2', 'bolt', yard(1), 1)] });
  const h = view({ active: 1, objects: [card('s3', 'bolt', stack, 1), card('g2', 'bolt', yard(1), 1)], stack: [spell('s3', 1)] });
  const i = view({ active: 1, objects: [card('s3', 'bolt', stack, 1), card('s4', 'bolt', stack, 1)], stack: [spell('s3', 1), spell('s4', 1)] });
  const cast = (from: Zone, previous: string, successor: string) => [{ kind: 'moved' as const, from, to: stack, previous, successor }, { kind: 'pushed' as const, handle: successor, controller: 1, spell: successor }];
  const [sg, sh, si] = steps(g, h, i);
  assert.deepEqual(lines(observeLog(null, 'match', [sg!, { ...sh!, events: cast(exile, 'e2', 's3') }, { ...si!, events: cast(yard(1), 'g2', 's4') }])),
    ['Seat 2: Cast [Zap] from exile', 'Seat 2: Cast [Zap] from the graveyard']);
  // A card guessed to leave the library never cancels a draw the counts show.
  const e = view({ turn: 4, active: 1, step: 'upkeep', players: [seat(0), seat(1, { hand_count: 3, library_count: 50 })] });
  const f = view({ turn: 4, active: 1, objects: [card('x1', '', field, 1, down)], players: [seat(0), seat(1, { hand_count: 4, library_count: 49 })] });
  assert.deepEqual(lines(readDraws([[1, 1]], e, f)).map((l) => l.replace(/\[.*\]/, '[card]')), ['Seat 2: Drew a card', 'Seat 2: Put [card] onto the battlefield']);
  // A face-down source revealed as it left names its trigger by the card the row names (CR 708.9), after the reveal.
  const trigger = { kind: 'pushed' as const, handle: 't', controller: 1, triggered: { handle: 't', oracle_id: 'bear', ability: { origin: 'intrinsic' as const, index: 0 }, source: { announced: 'x2', current: null } } };
  const [up, gone] = steps(view({ active: 1, objects: [card('x2', '', field, 1, down)] }),
    view({ active: 1, objects: [card('e3', 'bear', exile, 1)], stack: [spell('', 1, { handle: 't', spell: null, triggered: trigger.triggered })] }));
  const reveal = { kind: 'revealed' as const, player: 1, from: { zone: 'battlefield' as const }, cards: ['bear'], source: null, looked: false };
  assert.deepEqual(lines(observeLog(null, 'match', [up!, { ...gone!, events: [reveal, trigger] }])).filter((l) => /triggered|Revealed/.test(l)),
    ['Seat 2: Revealed from the battlefield: [Bear]', 'Seat 2: [Bear] triggered']);
});
test('core\'s damage reads per hit before the life it costs, a line per life change; one source\'s alike hits in a resolution say each; a face-down exile reads the zone core names, and the card to a seat that may look at it (CR 406.3)', () => {
  const objects = [card('x', 'alpha', field), card('w', 'alpha', field), card('v', 'alpha', field), card('y', 'bravo', field)], down = { face_down: true } as Partial<VisibleObject>, exile: Zone = { zone: 'exile' };
  const hit = (source: string, amount: number, recipient: { entity: 'player', player: number } | { entity: 'object', object: string }, controller = 0, combat = true) =>
    ({ kind: 'damage_dealt' as const, source, ...(source === 'z' && { oracle_id: 'bolt' }), controller, recipient, amount: String(amount), combat });
  const [a, b] = steps(view({ objects: [...objects, card('u', 'bear', field, 1)] }), view({ objects: [...objects, card('g', 'bear', yard(1), 1)], players: [seat(0), seat(1, { life: '37' })] }));
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [by('combat'), hit('x', 1, { entity: 'player', player: 1 }), hit('w', 1, { entity: 'player', player: 1 }), hit('v', 1, { entity: 'player', player: 1 }), hit('y', 2, { entity: 'player', player: 1 }),
    by('state_based'), { kind: 'moved', from: field, to: yard(1), previous: 'u', successor: 'g' }, by('turn'), hit('z', 3, { entity: 'object', object: 'x' }, 1, false), hit('q', 2, { entity: 'object', object: 'w' }, 1, false), hit('q', 2, { entity: 'object', object: 'y' }, 1, false), hit('q', 2, { entity: 'object', object: 'v' }, 1, false),
    { kind: 'life_changed', player: 1, previous: '40', current: '38' }, { kind: 'life_changed', player: 1, previous: '38', current: '37' }] }])), [
    "You: Combat damage · Seat 2's Bear died, 5 to Seat 2", "  Seat 2's [Bear] died", '  [Alpha] ×3 dealt 1 each to Seat 2', '  [Bravo] dealt 2 to Seat 2', 'Seat 2: [Zap] dealt 3 damage to [Alpha]', 'Seat 2: Dealt 2 damage each to [Alpha] ×2', 'Seat 2: Dealt 2 damage to [Bravo]', 'Seat 2: Lost 2 life (38)', 'Seat 2: Lost 1 life (37)',
  ]);
  for (const owner of [0, 1]) {
    const [c, d] = steps(view(), view({ objects: [card('e1', owner ? '' : 'bear', exile, owner, down)], players: [seat(0, { library_count: 80 - (owner ? 0 : 1) }), seat(1, { library_count: 80 - owner })] }));
    const event: NonNullable<LogStep['events']>[number] = { kind: 'moved', from: { zone: 'library', owner }, to: exile, successor: 'e1' };
    assert.deepEqual(lines(observeLog(null, 'match', [c!, { ...d!, events: [event] }])), [owner ? 'Seat 2: Exiled [Face-down card] from the library' : 'You: Exiled [Bear] from the library']);
  }
});
test('the line for a player who is out names the cards that dealt the damage, most first and three at most; a hit core leaves unnamed keeps the player alone', () => {
  const [step] = steps(view({ players: [seat(0, { life: '-3', status: 'left', lost: 'life' } as Partial<Player>), seat(1)] }));
  const out = (...hits: [source: string, oracle_id: string | null, n: number][]) => outWords({ ...step!, events: hits.map(([source, oracle_id, n]) => ({ kind: 'damage_dealt', source, ...(oracle_id && { oracle_id }), controller: 1, recipient: { entity: 'player', player: 0 }, amount: String(n), combat: true })) }, step!.observation.view, 0,
    (player) => (player ? 'Seat 2' : 'you'), (oracle) => NAMES[oracle])!;
  const told = (words: ReturnType<typeof out>) => words.took?.map((part) => (typeof part === 'string' ? part : part.name)).join('');
  assert.equal(told(out(['e', 'elf', 3], ['b', 'bear', 10], ['f', 'elf', 3])), 'Seat 2 took you out: 16 damage from Bear (10) and Elf ×2 (6)');
  assert.equal(told(out(['b', 'bear', 1], ['e', 'elf', 9], ['r', 'relic', 1], ['a', 'alpha', 5], ['z', 'bolt', 4], ['s', 'relic', 1])), 'Seat 2 took you out: 21 damage from Elf (9), Alpha (5), Zap (4) and 3 more');
  const unnamed = out(['b', 'bear', 2], ['x', null, 2]);
  assert.deepEqual([told(unnamed), unnamed.n, unnamed.text], [undefined, 4, 'combat damage from Seat 2']);
});
test('prevented combat hits fold into one line holding each hit', () => {
  const objects = [card('x', 'alpha', field), card('w', 'alpha', field)];
  const stop = (source: string) => ({ kind: 'damage_prevented', source, controller: 0, recipient: { entity: 'player', player: 1 }, amount: '2', combat: true }) as Event;
  const [a, b] = steps(view({ objects }), view({ objects }));
  const fog = lines(observeLog(null, 'match', [a!, { ...b!, events: [by('combat'), stop('x'), stop('w')] }]));
  assert.deepEqual([fog.length, fog.filter((l) => l.startsWith('  ')).length], [3, 2]);
});
test('mana a trigger added for another player reads under its source\'s controller; a resolution\'s reads on its line', () => {
  const [a, b] = steps(...[0, 1].map(() => view({ objects: [card('x', 'relic', field)], stack: [spell('s', 1, { handle: 'k' })] })));
  const added = (player: number, controller: number, mana: object[], named: object) => ({ kind: 'mana_added', player, controller, mana, ...named }) as Event;
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [added(1, 0, [{ color: 'G', amount: '1' }], { source: 'x', oracle_id: 'relic' }), added(1, 1, [{ color: 'U', amount: '2' }], {})] }])),
    ['You: [Relic] added {G} for Seat 2', 'Seat 2: Added {U}{U}']);
});
test('a creature growing a counter at a time folds whatever its size; another copy of it keeps its own line', () => {
  const size = (n: number) => ({ token: { creator_oracle_id: 'relic', name: 'Gem', keywords: [] }, characteristics: { kind: 'creature', power: n, toughness: n } }) as unknown as Partial<VisibleObject>;
  const views = [1, 2, 3, 4, 5].map((n) => view({ objects: [card('t', '', field, 0, size(Math.min(n, 4))), card('u', '', field, 0, size(n < 5 ? 3 : 4))] }));
  const got = (object: string) => [{ kind: 'counters_changed' as const, counter: '+1/+1', holder: { entity: 'object' as const, object }, previous: '0', current: '1' }];
  const log = observeLog(null, 'match', steps(...views).map((s, i) => ({ ...s, events: i ? got(i < 4 ? 't' : 'u') : [] })));
  const folded = (l: LiveLog) => foldLines(liveLogPanel(l, l.view!, metadata).turns.flatMap((r) => r.turns ?? [r]).at(-1)!.runs()[0]!.lines).map((line) => line.parts.map(text).join(''));
  assert.deepEqual(folded(log), ['[Gem] got 1 +1/+1 counter (×3)', '[Gem] got 1 +1/+1 counter']);
  const [a, b] = steps(views[3]!, views[4]!);
  assert.deepEqual(folded(observeLog(null, 'match', [a!, { ...b!, events: ['t', 'u', 'u', 't'].flatMap(got) }])), ['[Gem] ×2 got 1 +1/+1 counter each (×2)']);
  // Folded resolutions say what they share once: six triggers with one target name it once.
  const resolved = { key: 'r', parts: ['Gem trigger resolved'], details: [['Targeted your Gem'], ['Gained 1 life (41)']].map((parts, i) => ({ key: `d${i}`, parts })) };
  assert.deepEqual(foldLines(Array(6).fill(resolved))[0]!.details!.map((line) => line.parts.join('')), ['Targeted your Gem ×6', 'Gained 1 life ×6 (41)']);
});
test('cards core names as they go to another player\'s hand read by name, the rest as a count, a face-down one included', () => {
  const [a, b] = steps(view({ objects: [card('b1', '', field, 1, { face_down: true })], players: [seat(0), seat(1, { hand_count: 3, library_count: 50 })] }), view({ players: [seat(0), seat(1, { library_count: 46 })] }));
  const moved = (oracle_id: string, from: Zone, previous?: string) => ({ kind: 'moved' as const, from, to: hand(1), oracle_id, ...(previous && { previous }) });
  const library: Zone = { zone: 'library', owner: 1 };
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [moved('bear', library), moved('alpha', library), moved('elf', field, 'b1')] }])),
    ['Seat 2: Put 3 into hand from the library: [Bear], [Alpha] and 1 more', 'Seat 2: Returned [Elf] to hand']);
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [{ ...moved('elf', field, 'b1'), to: library }] }])).at(-1), 'Seat 2: [Elf] was put into the library');
});
test('a card that stops showing in another player\'s hand logs nothing', () => {
  const a = view({ objects: [card('r1', 'alpha', hand(1), 1)], players: [seat(0), seat(1, { hand_count: 4 })] });
  const b = view({ players: [seat(0), seat(1, { hand_count: 4 })] });
  assert.deepEqual(lines(read(a, b)), []);
});
test('a player leaving reads after the life it cost, with the permanents removed and no line per card (CR 800.4a)', () => {
  const objects = [card('l1', 'land', field, 1), card('l2', 'land', field, 1)];
  const [a, b] = steps(view({ objects, players: [seat(0), seat(1, { life: '3' })] }), view({ players: [seat(0), seat(1, { life: '-2', status: 'left', lost: 'life' })] }));
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'life_changed', player: 1, previous: '3', current: '-2' },
    { kind: 'player_left', player: 1, objects: ['l1', 'l2'], permanents: 2 }] }])), ['Seat 2: Lost 5 life (-2)', 'Seat 2: Lost at -2 life\u00a0· 2 permanents removed']);
  // CR 903.10a: each commander's damage counts apart, and the most is the one named.
  const dealt = (oracle_id: string, n: string) => ({ designation: oracle_id, oracle_id, next_tax: '0', history: { owner: 0, casts: {}, combat_damage: { 1: n } } });
  const out = (biggest: string) => lines(read(view(), view({ players: [seat(0), seat(1, { status: 'left', lost: 'commander_damage' })], commanders: [dealt('alpha', '9'), dealt(biggest, '28')] as unknown as View['commanders'] })));
  assert.deepEqual([out('bravo'), out('unprinted')], [['Seat 2: Lost to 28 commander damage from [Bravo]'], ['Seat 2: Lost to 28 commander damage']]);
  assert.deepEqual(lines(read(view(), view({ players: [seat(0), seat(1, { status: 'left', lost: 'effect', lost_to_oracle_id: 'bravo' })] }))), ['Seat 2: Lost to an effect from [Bravo]']);
});
test('a player leaving reveals their face-down cards by name, once (CR 708.9)', () => {
  const earlier = { owner: 2, oracle_id: 'elf' }, shown = { owner: 1, oracle_id: 'bear' }, gone = [seat(0), seat(1, { status: 'left' }), seat(2, { status: 'left' })];
  const [a, b, c] = steps(view({ players: [seat(0), seat(1), gone[2]!], revealed_face_down: [earlier] }), view({ players: gone, revealed_face_down: [earlier, shown, shown] }), view({ players: gone, revealed_face_down: [earlier, shown, shown] }));
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [{ kind: 'player_left', player: 1, objects: ['f1', 'f2'], permanents: 2 }] }, c!])),
    ['Seat 2: Left the game\u00a0· 2 permanents removed', 'Seat 2: Revealed face-down cards: [Bear] ×2']);
});
test('the monarch, the city\'s blessing, speed and an emblem read once gained', () => {
  const emblems = [{ owner: 0, creator: 'alpha', abilities: ['Fly.'] }, { owner: 0, name: 'The Ring', abilities: ['Tempt.'] }], gains = ['monarch', 'citys_blessing'].map((name) => ({ kind: 'marked', player: 1, holder: { entity: 'player', player: 0 }, mark: { name } }) as Event);
  gains.push({ kind: 'marked', player: 1, holder: { entity: 'player', player: 0 }, mark: { name: 'speed', number: 2 } } as Event);
  const [a, b, c] = steps(view({ emblems: [{ ...emblems[0]!, owner: 1 }] }), view({ emblems }), view({ emblems }));
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: gains }, c!])), ['You: Became the monarch', "You: Got the city's blessing", 'You: Speed is now 2', 'You: Got an emblem from [Alpha]', 'You: Got an emblem named The Ring']);
  // Its trigger goes by the emblem from the stack to its end, never by its text.
  const row = (label: string) => ({ ...spell('', 0, { handle: label }), spell: null, triggered: { handle: label, ability: { origin: 'emblem', label } } }) as unknown as View['stack'][number];
  const [quiet, both, over] = steps(view({ emblems }), view({ emblems, stack: [row('Fly.'), row('Tempt.')] }), view({ emblems }));
  assert.deepEqual(lines(observeLog(null, 'match', [quiet!, both!, { ...over!, events: [ended('Tempt.', { destination: null }), ended('Fly.', { destination: null })] }])),
    ['You: [Alpha] emblem triggered — Fly.', 'You: The Ring triggered — Tempt.', 'You: The Ring trigger resolved', 'You: [Alpha] emblem trigger resolved']);
});
test('a spell half paid as its player leaves was never cast; what one cause tapped reads as one line', () => {
  const paying = view({ objects: [card('s', 'bolt', stack)], stack: [spell('s', 0, { handle: 'k', cast_complete: false })] });
  const [open, left] = steps(paying, view({ players: [seat(0, { status: 'left', lost: 'conceded' }), seat(1)] }));
  assert.deepEqual(lines(observeLog(null, 'match', [open!, { ...left!, events: [ended('k', { outcome: { result: 'removed' }, destination: null })] }])), ['You: Conceded']);
  // Paid with the last of its player's life, it was.
  const [last, dead] = steps(paying, view({ players: [seat(0, { status: 'left', lost: 'life', life: '0' }), seat(1)] }));
  assert.deepEqual(lines(observeLog(null, 'match', [last!, { ...dead!, events: [ended('k', { outcome: { result: 'removed' }, destination: null })] }])).slice(0, 2), ['You: Cast [Zap]', 'You: [Zap] left the stack']);
  // Another player's card goes to exile instead.
  const theirs = view({ objects: [card('s', 'bolt', stack, 1)], stack: [spell('s', 0, { handle: 'k', cast_complete: false })] }), exile = { zone: 'exile' as const, owner: 1 };
  const [mid, out] = steps(theirs, view({ players: [seat(0, { status: 'left', lost: 'conceded' }), seat(1)], objects: [card('x', 'bolt', exile, 1)] }));
  assert.deepEqual(lines(observeLog(null, 'match', [mid!, { ...out!, events: [{ kind: 'moved', from: { zone: 'stack' }, to: exile, previous: 's', successor: 'x' }, ended('k', { outcome: { result: 'removed' }, destination: exile, successor: 'x' })] as Event[] }])), ['You: Conceded']);
  const k = spell('', 0, { handle: 'k', spell: null, ability: { handle: 'k', oracle_id: 'relic', ability: { ability: 'printed', index: 0 }, source: { announced: 'r', current: 'r' } } });
  const objects = [card('r', 'relic', field), ...['bear', 'elf', 'alpha'].map((name) => card(name, name, field, 1))];
  const [a, b] = steps(view({ stack: [k], objects }), view({ objects }));
  assert.deepEqual(lines(observeLog(null, 'match', [a!, { ...b!, events: [by('resolution'), ...['bear', 'elf', 'alpha'].map((handle) => ({ kind: 'tap_changed' as const, objects: [handle], tapped: true })), ended('k', { destination: null })] }])),
    ['You: [Relic] ability resolved · tapped Bear, Elf and Alpha', '  Tapped [Bear], [Elf], [Alpha]']);
});

test('rounds read as the views give them, after the first player leaves and in a log that starts mid-game', () => {
  const players = (left: boolean) => [seat(0, left ? { status: 'left' } : {}), seat(1), seat(2)];
  const at = (turn: number, owner: number, round: number, over: Partial<View> = {}) => view({ ...over as object, turn, round, turn_owner: owner, active: owner, players: players(turn > 3), live_turn_order: turn > 3 ? [1, 2] : [0, 1, 2] });
  const owners = [0, 1, 2, 1, 2, 1], given = [1, 1, 1, 2, 2, 3];
  const log = readDraws(owners.map((o) => [o, 1]), at(1, 0, 1), ...owners.map((o, i) => at(i + 1, o, given[i]!)));
  assert.deepEqual(liveLogPanel(log, log.view!, metadata).turns.map((row) => [row.label, row.turns?.length]), [['Round 1', 3], ['Round 2', 2], ['Round 3', 1]]);
  const rolled = [{ kind: 'dice', id: 0, turn: 13, player: 1, source: { kind: 'effect' }, dice: [{ sides: 20, natural: 14 }] }] as unknown as View['random_outcomes'];
  const [first, after] = steps(at(12, 1, 6), at(14, 1, 7, { random_outcomes: rolled! })), { events: _missed, ...gap } = after!;
  const late = liveLogPanel(observeLog(null, 'match', [first!, gap]), after!.observation.view, metadata);
  assert.equal(late.since, 'Since round 6');
  assert.deepEqual(late.turns.map((row) => row.label), ['Round 7'], 'a roll in a turn no view showed takes the next turn\'s round');
});

test('a card shuffled away and drawn again is drawn, not returned to hand', () => {
  const [was, now] = steps(view({ objects: [card('g', 'land', yard())] }), view({ objects: [card('n', 'land', hand())] }));
  const out = lines(observeLog(null, 'match', [was!, { ...now!, events: [by('resolution'), { kind: 'moved', previous: 'g', from: yard(), to: { zone: 'library', owner: 0 } }, { kind: 'shuffled', player: 0 }, { kind: 'drawn', player: 0, count: '1' }] }])).join('\n');
  assert.match(out, /Drew \[Plain Land\]/);
  assert.doesNotMatch(out, /to hand/);
});

test('replay marks confirmed choices once and skips cancelled answers', () => {
  const [a, b, c] = steps(view(), view(), view());
  const decision = a!.observation.decision!;
  const cancelled = { ...c!.observation, decision: { ...decision, token: 'cancelled', cancel: true } };
  const replay = new Recording();
  replay.append([a!, b!, { ...c!, observation: cancelled }]);
  const prints = printedCards(metadata);
  replay.submitChoice('pick', a!.observation, { answer: 'pick', picks: [[0]] }, prints);
  replay.settleChoice('pick');
  replay.submitChoice('cancel', cancelled, { answer: 'cancel' }, prints);
  replay.settleChoice('cancel');
  const { decisions, summaries } = replay.timeline();
  assert.deepEqual(decisions, [1]);
  assert.equal(summaries.get(1), a!.observation.decision_context!.candidates![0]!.text);
  const quiet = new Recording();
  const pass = (i: number, life = '40') => ({ cursor: String(i), events: [], observation: { ...a!.observation,
    decision: null, decision_context: null, view: view({ priority: i % 2, passed: i % 2 ? [0] : [], players: [seat(0, { life }), seat(1)] }) } });
  quiet.append([pass(1), pass(2), pass(3)]);
  quiet.append([pass(3), pass(4, '39'), pass(5)]);
  assert.deepEqual(quiet.steps.map(step => step.observation.view.players[0]?.life), ['40', '39', '40']);
  // A long resolving stack on a crowded board must still let us rewind to the earlier choice.
  const objects = Array.from({ length: 647 }, (_, i) => card('o' + i, 'bear', field));
  const pile = Array.from({ length: 321 }, (_, i) => spell('s' + i));
  const resolving = steps(...pile.map((_, i) => view({ round: 2, turn: 5, objects, stack: pile.slice(i) })));
  const card_looks = Object.fromEntries(objects.map((o, i) => [o.handle, `look${i % 3}`]));
  replay.append(resolving.map(s => ({ ...s, observation: { ...s.observation, decision: null, decision_context: null, card_looks } })));
  const packed = replay.pack({ protocol_version: 2, match_id: 'm1', viewer: 0, engine_build_id: 'e', server_build_id: 's', profile: 'p', next: resolving.at(-1)!.cursor, state: { status: 'available', observation: c!.observation }, lifecycle: null, outcome: { outcome: 'win', player: 0 } }, opening.resume.cards)!;
  assert.match(packed.cards[0]!.faces[0]!.image_url!, /^\/api\/card-images\/private\/grid\//);
  const restored = unpackReplay(packed)!;
  assert.deepEqual(restored.recording.timeline().decisions, [1]);
  assert.equal(restored.recording.at(restored.recording.timeline().rounds.get(2)!).step.observation.view.stack[0]!.spell, 's0');
  assert.equal(restored.recording.steps.at(-1)!.observation.view.stack[0]!.spell, 's320');
  assert.deepEqual(restored.recording.steps.at(-1)!.observation.card_looks, card_looks);
  assert.equal(restored.recording.steps[0]!.observation.card_looks, undefined);
  assert.equal(packed.pools.looks!.length, objects.length);
  assert.equal(restored.recording.steps[0]!.observation.decision?.token, decision.token);
});

test('replay thins quiet mana/tap steps before cutting rounds, merges checkpoints without gaps, and marks incomplete archives partial', () => {
  // 1) Quiet mana-tap / payment steps thin out before early rounds are cut.
  const setupStep: LogStep = { cursor: '1', events: [], observation: { ...opening.resume.state.observation, decision: null, decision_context: null, view: { ...base, objects: [], stack: [], players: [seat(0), seat(1)] } } as unknown as LogStep['observation'] };
  const land = (tapped: boolean) => ({ ...card('l1', 'land', field), tapped });
  const r1 = new Recording();
  const baseObs = setupStep.observation;
  const makeStep = (c: number, round: number, tapped: boolean, hasMana: boolean, events: Event[] = []): LogStep => ({
    cursor: String(c), events,
    observation: {
      ...baseObs, decision: null, decision_context: null,
      view: view({ round, turn: round, objects: [land(tapped)], players: [seat(0, { mana: (hasMana ? [{ color: 'G' }] : []) as unknown as Player['mana'] }), seat(1)] }),
    },
  });
  // First step (setup) + round 1 anchor + many quiet land-tap/mana steps in round 1 + round 2 anchor.
  const longBatch: LogStep[] = [setupStep, makeStep(2, 1, false, false)];
  for (let i = 3; i <= 5900; i++) longBatch.push(makeStep(i, 1, i % 2 === 1, i % 2 === 1));
  longBatch.push(makeStep(5901, 2, false, false, [{ kind: 'turn_began', number: 2, round: 2, player: 1 }]));
  r1.append(longBatch);
  assert.equal(r1.isTrimmed, false, 'quiet mana-tap steps thin before any round is cut');
  assert.deepEqual([...r1.timeline().rounds.keys()], [0, 1, 2]);
  assert.equal(r1.timeline().partial, false);
  // 2) Merging a restored checkpoint + ring bridge replaces the resumed cursor without a gap.
  const [s1, s2, s3, s4] = [
    setupStep,
    makeStep(2, 1, false, false, [{ kind: 'turn_began', number: 1, round: 1, player: 0 }]),
    makeStep(3, 1, true, true, []),
    makeStep(4, 2, false, false, [{ kind: 'turn_began', number: 2, round: 2, player: 1 }]),
  ];
  const live = new Recording();
  // Turning on rules from a playtest board starts in play, without opening hands.
  assert.equal(Recording.restore([makeStep(1, 1, false, false), s2], [], false).timeline().partial, false);
  // Live tab resumed at cursor 3 (no events) then saw cursor 4 live.
  live.append([{ cursor: s3.cursor, observation: s3.observation }, s4]);
  assert.equal(live.timeline().partial, true);
  // Restore checkpoint [s1] then bridge [s2, s3(with events)] -> zero gap, full log from opening.
  assert.equal(live.merge([s1], [], false), true);
  assert.equal(live.merge([s2, s3], [], false), true);
  assert.equal(live.timeline().partial, false);
  assert.deepEqual(live.steps.map(s => s.cursor), ['1', '2', '3', '4']);
  // Incomplete archive (stopped before a completed game ended) unpacks as partial.
  const midPacked = live.pack({ protocol_version: 2, match_id: 'm1', viewer: 0, engine_build_id: 'e', server_build_id: 's', profile: 'p', next: '4', state: { status: 'available', observation: s4.observation }, lifecycle: null, outcome: null }, opening.resume.cards)!;
  assert.equal(unpackReplay(midPacked, false)!.recording.timeline().partial, false);
  assert.equal(unpackReplay(midPacked, true)!.recording.timeline().partial, true);
  // 3) Restoring seat handover lines anchors each after its prior entry by key (even within one turn), falling back by turn only if gone.
  const entry = (key: string, turn: number): LiveLog['entries'][number] => ({ key, turn, player: 0, parts: [key] });
  const emptyLog: LiveLog = { scope: 'm', cursor: '4', view: null, since: null, rolled: -1, casting: {}, called: new Map(), aimed: new Map(), turns: {}, entries: [], open: null, offer: {}, begun: null };
  const rebuilt: LiveLog = { ...emptyLog, entries: [entry('t2:a', 2), entry('t3:play1', 3), entry('t3:play2', 3), entry('t4:end', 4)] };
  const prev: LiveLog = { ...emptyLog, entries: [entry('t2:gone', 2), entry('seat:away', 2), entry('t3:play1', 3), entry('seat:back', 3), entry('t3:play2', 3)] };
  assert.deepEqual(restoreSeatEntries(rebuilt, prev).entries.map(e => e.key), ['t2:a', 'seat:away', 't3:play1', 'seat:back', 't3:play2', 't4:end']);
});
