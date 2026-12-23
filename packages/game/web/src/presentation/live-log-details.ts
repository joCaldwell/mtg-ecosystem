import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import { effectDuration, playerRules, type EffectNames, type VisibleEffect } from './live-effects.ts';
import { seatHandle, type View } from './live-printings.ts';
import { latest, type Resolving, type Under } from './log-causes.ts';
import { alike, both, cardPart, changeWords, isType, list, lower, plural, sameCard, seatOwns, seatWords, seen, shape, type Card, type Did, type LogEntry, type LogPart, type VisibleObject } from './log-lines.ts';

/* One line per action: what a resolution caused nests under its "resolved"
 * line, what a cost took under its "Cast" line and one round of combat damage
 * under "Combat damage", each with a digest of at most two phrases. The link
 * is the cause core states (log-causes), never a line's position: a result
 * core ties to nothing stays its own line. */

type StackRow = View['stack'][number];
/** A resolution core began and has not finished; it can pause for choices (CR 608.2d). */
export interface OpenResolution extends Resolving {
  /** Its stack row and the table as it began. */
  readonly row: StackRow | null;
  readonly before: View;
  /** The lines logged since, flat until it ends. */
  readonly keys: readonly string[];
  /** No event for it yet, and none missed. */
  readonly silent: boolean;
}
/** One view's line, in order: `at` is its event, `departs` the stack object it
 * reports leaving, `pushes` the one it puts there, `flat` a line no one event places. */
export interface Placed { readonly entry: LogEntry; readonly at: number | undefined; readonly departs?: string | undefined; readonly pushes?: string | undefined; readonly flat?: boolean | undefined }
export interface LogStepViews {
  readonly cursor: string;
  readonly before: View;
  readonly view: View;
  readonly events: readonly VisibleTableEvent[];
  /** What each event nests under. */
  readonly causes: readonly (Under | null)[];
  /** A stack row's name, from the objects of the view it was in. */
  readonly name: (row: StackRow, view: View) => LogPart | undefined;
}
/** One stack object's resolution as these events show it: from its `resolving`
 * (-1: earlier) to its `departed` (null: still open). */
interface Span { readonly from: number; readonly to: number | null; readonly open: OpenResolution }

/** Files a view's lines after the log's: nested under what core says caused them, else flat. */
export function fileLines(entries: readonly LogEntry[], open: OpenResolution | null, placed: readonly Placed[], step: LogStepViews): { readonly entries: readonly LogEntry[]; readonly open: OpenResolution | null } {
  const { events, causes, before, view } = step, spans = resolutions(open, step), last = spans.at(-1);
  const pausing = last?.to === null ? last : null;
  // A line no event places (a roll, a vote) belongs to a resolution only when the whole step does.
  const only: Under | null = spans.length === 1 && before.turn.number === view.turn.number ? `r:${last!.open.handle}` : null;
  const sole = only && events.every((e, i) => e.kind === 'batch' || e.kind === 'resolving' || i === last!.to || causes[i] === only) ? only : null;
  /** The line each cause's results open from, and the cause of each such line. */
  const heads = new Map<Under, Placed>(), heading = new Map<Placed, Under>();
  const declares = ({ at }: Placed) => { const kind = events[at ?? -1]?.kind; return kind === 'attackers_declared' || kind === 'blockers_declared'; };
  const ending = (p: Placed) => spans.find((s) => s.open.handle === p.departs && s.to === p.at);
  for (const p of placed) {
    const key: Under | null = ending(p) ? `r:${p.departs!}` : p.pushes !== undefined ? `c:${p.pushes}` : declares(p) ? causes[p.at!]! : null;
    if (key && !heads.has(key)) { heads.set(key, p); heading.set(p, key); }
  }
  const kids = new Map<Under, Placed[]>(), rows: (Placed | Under)[] = [], paused: LogEntry[] = [];
  for (const p of placed) {
    const key = p.flat || declares(p) ? null : p.at === undefined ? sole : causes[Math.ceil(p.at)] ?? null;
    const combat = key?.startsWith('d');
    if (key && key !== heading.get(p) && (combat || heads.has(key))) {
      if (combat && !kids.has(key)) rows.push(key);
      kids.set(key, [...kids.get(key) ?? [], p]);
      continue;
    }
    if (pausing && key === `r:${pausing.open.handle}`) paused.push(p.entry);
    rows.push(p);
  }
  const line = (p: Placed): LogEntry => {
    const key = heading.get(p), caused = key ? (kids.get(key) ?? []).map(line) : [], span = ending(p);
    if (span) return resolved(p.entry, [...entries.filter((e) => span.open.keys.includes(e.key)), ...caused].flatMap(flat), span, step);
    return caused.length ? paid(p.entry, caused, view) : p.entry;
  };
  const moved = new Set(spans.flatMap((s) => (s.to !== null && heads.has(`r:${s.open.handle}`) ? s.open.keys : [])));
  const added: LogEntry[] = [];
  let run: LogEntry[] = [];
  const flush = () => { added.push(...run.reduce(alike, [])); run = []; };
  for (const row of rows) {
    if (typeof row === 'string') { flush(); added.push(combatDamage(row, kids.get(row)!.map(line), step)); continue; }
    if (row.entry === paused[0]) flush();
    if (ending(row)) { flush(); added.push(line(row)); } else run.push(line(row));
  }
  flush();
  const shown = new Set(added.map((e) => e.key));
  return {
    entries: !added.length && !moved.size ? entries : [...(moved.size ? entries.filter((e) => !moved.has(e.key)) : entries), ...added],
    open: pausing && { ...pausing.open, keys: [...pausing.open.keys, ...paused.flatMap((e) => (shown.has(e.key) ? [e.key] : []))],
      silent: pausing.open.silent && quiet(events.slice(pausing.from + 1)), latest: latest(events, causes, pausing.open) },
  };
}
/** A line under another opens no further: what it caused reads after it. */
const flat = ({ details, digest, ...line }: LogEntry): LogEntry[] => (details ? [line, ...details] : [digest ? { ...line, digest } : line]);
/** True when core sent nothing but markers. */
const quiet = (events: readonly VisibleTableEvent[]) => events.every((e) => e.kind === 'batch');

/** A view whose events were lost: a resolution still on the stack was only partly seen. */
export const missed = (open: OpenResolution | null, view: View): OpenResolution | null =>
  open && view.stack.some((row) => row.handle === open.handle) ? { ...open, silent: false, latest: false } : null;

/** Each resolution these events show, the open one first: from its `resolving`, or
 * for one begun before the log saw it, from core's first result of it or answer in it. */
function resolutions(open: OpenResolution | null, { events, before, view }: LogStepViews): Span[] {
  const spans: Span[] = [];
  let from = -1, at = open;
  const begin = (handle: string, i: number, silent: boolean) => {
    from = i; at = { handle, row: [...before.stack, ...view.stack].find((r) => r.handle === handle) ?? null, before, keys: [], silent, latest: false };
  };
  for (const [i, e] of events.entries()) {
    if (e.kind === 'resolving') begin(e.handle, i, true);
    else if (e.kind === 'batch' && e.cause.kind === 'resolution' && !at && !spans.some((s) => s.open.handle === (e.cause as { stack: string }).stack)) begin(e.cause.stack, i, false);
    else if (e.kind === 'optional_answered' && e.source && !at) begin(e.source, i, false);
    else if (e.kind === 'departed' && at && e.handle === at.handle) { spans.push({ from, to: i, open: at }); at = null; }
  }
  if (at && view.stack.some((r) => r.handle === at!.handle)) spans.push({ from, to: null, open: at });
  return spans;
}

/** A line over what its cost took ("Cast Fling · sacrificed Bears"). */
function paid(line: LogEntry, kids: readonly LogEntry[], view: View): LogEntry {
  const took = kids.reduce(alike, []).reduce(gathered, []);
  return { ...line, digest: outcome(took, line.player, view), details: took.map((e) => worded(e, line.player, view, [])) };
}

/** "Combat damage" in the active player's run, opening to each hit, what it cost and who died of it;
 * a round that was all prevented (Fog) says so instead ("Prevented 7 combat damage from 3 attackers"). */
function combatDamage(round: Under, kids: readonly LogEntry[], { cursor, before, view }: LogStepViews): LogEntry {
  const lines = kids.reduce(alike, []).reduce((all: LogEntry[], e) => (e.did?.hits || e.did?.what === 'prevented' ? [...all, e] : gathered(all, e)), []), player = before.active ?? view.active ?? lines[0]!.player;
  const died = lines.reduce((n, { did }) => n + (did?.what === 'died' ? did.cards!.length : 0), 0), hits = lines.flatMap((e) => e.did?.hits ?? []);
  const stopped = lines.filter((e) => e.did?.what === 'prevented'), held = stopped.reduce((n, e) => n + e.did!.n!, 0);
  const sources = [...new Map(stopped.map((e) => [JSON.stringify(e.did!.by!.map((p) => (typeof p === 'object' && 'object' in p ? p.object.handle : p))), e.did!.by!])).values()];
  const attackers = sources.every(([p]) => typeof p === 'object' && 'object' in p && before.combat.some((a) => a.attacker === p.object.handle));
  const all = stopped.length === lines.length;
  const parts: LogPart[] = !all ? ['Combat damage'] : [`Prevented ${held} combat damage`, ...(sources.length === 1 && sources[0]!.length ? [' from ', ...sources[0]!] : sources.length > 1 ? [` from ${plural(sources.length, attackers ? 'attacker' : 'creature')}`] : [])];
  return {
    key: `${cursor}.${round}`, turn: lines[0]!.turn, player, parts,
    ...(all ? {} : { digest: phrases([...hitPhrases(hits, view, '', died > 0), ...(died ? [[`${died} died`]] : []), ...(held ? [[`${held} prevented`]] : [])]) }),
    details: lines.map((e) => (e.did?.hits || e.did?.what === 'prevented' ? { ...e, parts: e.parts.map((p) => (typeof p === 'string' ? p.replace(/^( \d+) combat damage/, '$1').replace(/^(Prevented \d+) combat damage/, '$1') : p)) } : worded(e, player, view, []))),
  };
}

/** A stack object's "resolved" line over what it caused. */
function resolved(line: LogEntry, kids: readonly LogEntry[], { from, to, open }: Span, step: LogStepViews): LogEntry {
  const { events, view } = step, departed = events[to!] as Extract<VisibleTableEvent, { kind: 'departed' }>, { row, before } = open;
  const caused = kids.reduce(alike, []).reduce(gathered, []);
  // A permanent entering is the change (CR 608.3).
  if (!caused.length && departed.outcome.result === 'resolved' && departed.destination?.zone !== 'battlefield' && open.silent && quiet(events.slice(from + 1, to!))
    && unchanged(before, view, [departed.handle, row?.spell, departed.successor])) return { ...line, digest: ['no visible change'] };
  const targets = row ? targeted(row, step, before) : [];
  const told = (key: string, parts: LogPart[], cards: readonly Card[] = []): LogEntry => ({ key: `${line.key}.${key}`, turn: line.turn, player: line.player, parts, did: { what: 'targeted', cards } });
  const modes = (row?.chosen_mode_labels ?? []).map((label) => label.replace(/\.$/, ''));
  // Targets, modes and X as it went on the stack (CR 601.2b-c), each mode with its own targets (CR 700.2c); X alone already reads on its Cast line.
  const listed = (own: typeof targets): LogPart[] => own.flatMap((t, i) => [...(i ? [', '] : []), ...t.parts]), cardsOf = (own: typeof targets) => own.flatMap((t) => (t.object ? [t.object] : []));
  const aims = listed(targets), aimed = cardsOf(targets), loose = targets.filter((t) => !t.modes.length);
  const set = [...(loose.length ? [told('t', ['Targeted ', ...listed(loose)], cardsOf(loose))] : []), ...modes.map((label, i) => {
    const own = targets.filter((t) => t.modes.includes(i));
    return told(`m${i}`, [`Mode: ${label}`, ...(own.length ? [' → ', ...listed(own)] : [])], cardsOf(own));
  })];
  const made = row ? madeBy(before, view, row) : [], given = rules(made, view);
  const details = [...set, ...given.map((parts, i) => told(`g${i}`, parts)), ...(row?.x != null && (set.length || caused.length) ? [told('x', [`X = ${row.x}`])] : []), ...caused.map((e) => worded(e, line.player, view, aimed))];
  if (!details.length) return line;
  // A card its own effect names is what dealt the damage: the line says so already.
  const own = line.parts[0], mine = (p: LogPart | undefined) => typeof p === 'object' && typeof own === 'object' && idOf(p) !== null && idOf(p) === idOf(own);
  const trimmed = details.map((e) => (e.did?.hits && mine(e.parts[0]) && e.parts[1] === ' dealt' ? { ...e, parts: ['Dealt', ...e.parts.slice(2)] } : e));
  const digest = outcome(caused, line.player, view);
  // What it gave players, alone, reads on its own line and opens to nothing more.
  if (!digest.length && given[0]) {
    const [who, ...does] = given[0], said = [typeof who === 'string' ? lower(who) : who!, ...does];
    return details.length === 1 ? { ...line, digest: said } : { ...line, details: trimmed.filter((e) => e.key !== `${line.key}.g0`), digest: said };
  }
  // A mutating spell merges with its target, whose handle stays (CR 702.140c), or enters by itself once that is illegal
  // (CR 702.140b); any other permanent spell is new, or fizzles.
  if (row?.spell && row.targets.length && departed.destination?.zone === 'battlefield') {
    const merged = before.objects.some((o) => o.handle === departed.successor);
    const alone = row.targets.every((t) => t.legal === false || !before.objects.some((o) => o.handle === t.current));
    if (merged) {
      // The merged creature lists its cards topmost first; two alike on top and bottom don't say which way it went.
      const pile = view.objects.find((o) => o.handle === departed.successor)?.merged ?? [], own = before.objects.find((o) => o.handle === row.spell)?.oracle_id;
      const over = !!own && pile[0]?.oracle_id === own, below = !!own && pile.at(-1)?.oracle_id === own;
      return { ...line, details: trimmed, digest: [`merged ${over === below ? 'with' : over ? 'over' : 'under'} `, ...aims] };
    }
    if (alone) return { ...line, details: aimed.length ? trimmed : trimmed.filter((e) => e.key !== `${line.key}.t`), digest: [`entered as its own creature, its target was ${aimed.length ? 'illegal' : 'gone'}`] };
  }
  const change = aimed.length === targets.length ? changes(made, aimed, view) : '';
  return { ...line, details: trimmed, digest: digest.length ? digest : change ? [...aims, `: ${change}`] : aims.length ? ['targeted ', ...aims] : [`chose ${modes.join(', ')}`] };
}
/** The effects this stack object made, as core lists them once it resolved. */
function madeBy(before: View, view: View, row: StackRow): VisibleEffect[] {
  const own = row.spell ?? (row.ability ?? row.triggered)?.source?.announced, had = new Set((before.effects ?? []).map((e) => e.handle));
  return (view.effects ?? []).filter((e) => e.kind !== 'delayed_trigger' && e.origin.source?.announced === own && !had.has(e.handle));
}
/** The names an effect's words need here. */
function effectNames(view: View): EffectNames {
  const players = view.players.flatMap((p) => p.status === 'left' ? [] : [p.player]), nothing = () => null;
  return { viewer: view.viewer, turn: view.turn.number, active: view.active, players, object: nothing, zone: nothing, oracle: nothing,
    player: (p) => (p === view.viewer ? 'You' : seatWords(view, p)), source: () => ({ name: '' }) };
}
/** What these effects do to every one of its targets, for how long ("−4/−4 this turn"). */
function changes(made: readonly VisibleEffect[], aimed: readonly VisibleObject[], view: View): string {
  return made.filter((e) => e.kind === 'continuous' && aimed.length > 0 && aimed.every((o) => e.cards?.includes(o.handle)))
    .map((e) => (e.duration.duration === 'indefinite' ? e.text : `${e.text} ${effectDuration(e, effectNames(view)).inline}`)).join(', ');
}
/** What these effects give or forbid players, for how long ("You have hexproof this turn"). */
function rules(made: readonly VisibleEffect[], view: View): LogPart[][] {
  const names = effectNames(view);
  return playerRules(made, names).map(({ players: whom, every, does, lasts }) => [
    ...(every ? ['Players'] : whom.flatMap((p, i): LogPart[] => [...(i ? [i === whom.length - 1 ? ' and ' : ', '] : []), p === view.viewer ? names.player(p) : { word: names.player(p), player: p }])),
    ` ${does} ${lasts}`]);
}
const idOf = (p: LogPart) => (typeof p !== 'object' ? null : 'object' in p ? p.object.oracle_id ?? null : 'oracle_id' in p ? p.oracle_id : null);

/** A stack row's targets in order with their shares of a divided amount
 * (CR 601.2d) and the chosen modes each is for, as the table words them
 * (live-stack `targetsOf`, `modesOf`). */
function targeted(row: StackRow, { name }: LogStepViews, before: View): { readonly parts: LogPart[]; readonly object?: VisibleObject; readonly modes: readonly number[] }[] {
  const owner = (player: number): LogPart[] => (player === before.viewer ? ['your '] : [{ word: seatOwns(before, player), player }, ' ']);
  const note = (t: StackRow['targets'][number]) => (t.legal === false ? [' (illegal)'] : []);
  const object = (t: StackRow['targets'][number]) => {
    const o = t.current ? before.objects.find((x) => x.handle === t.current) : undefined;
    return o ? { parts: [...owner(o.zone.zone === 'battlefield' ? o.controller : o.owner), { object: o }, ...note(t)], object: o } : { parts: ['a target that is gone'] };
  };
  const player = (p: number) => ({ parts: [seatWords(before, p)] });
  const onStack = (t: StackRow['targets'][number]) => {
    const target = t.current ? before.stack.find((r) => r.handle === t.current) : undefined;
    return { parts: target ? [...owner(target.controller), name(target, before) ?? 'ability', ...note(t)] : ['a stack target that is gone'] };
  };
  const lists = { targets: row.targets.map(object), player_targets: (row.player_targets ?? []).map(player), stack_targets: (row.stack_targets ?? []).map(onStack),
    entity_targets: (row.entity_targets ?? []).map((t) => (t.entity === 'player' ? player(t.player) : object(t.object))) };
  return (['targets', 'player_targets', 'stack_targets', 'entity_targets'] as const).flatMap((list) => lists[list].map((t, index) => ({ ...t,
    modes: (row.mode_targets ?? []).flatMap((refs, mode) => (refs.some((ref) => ref.list === list && ref.index === index) ? [mode] : [])) })))
    .map((t, i) => (row.divided?.[i] ? { ...t, parts: [...t.parts, ` (${row.divided[i]})`] } : t));
}

/** True when two views differ in nothing but the stack object that left. */
function unchanged(before: View, after: View, own: readonly (string | null | undefined)[]): boolean {
  const mine = new Set(own.filter(Boolean)), rows = new Set(before.stack.map((r) => r.handle));
  const rest = ({ stack, priority: _, passed: __, ...view }: View) => JSON.stringify([view, stack.filter((r) => rows.has(r.handle))], (_key, value: unknown) =>
    Array.isArray(value) ? value.filter((v: unknown) => !mine.has(typeof v === 'object' && v && 'handle' in v ? v.handle as string : v as string)) : value);
  return rest(before) === rest(after);
}

/** The words after `n` cards that lead a line, from one card's. */
const led = ([first, ...rest]: readonly LogPart[], n: number, each: boolean): LogPart[] =>
  [n > 1 && typeof first === 'string' ? `${first.replace(/^ was /, ' were ')}${each ? ' each' : ''}` : first!, ...rest];
/** One player's cards that met one end, and one source's equal hits on cards,
 * read as one list in a run of lines that say the same of any player ("Seat 2's
 * Grizzly Bears ×3, Llanowar Elves died"). A card twice stays two lines. */
function gathered(entries: LogEntry[], entry: LogEntry): LogEntry[] {
  const said = ({ did }: LogEntry) => (did?.cards?.length && did.words ? shape([did.what, ...did.words])
    : did?.hits?.every((h) => typeof h.to !== 'number') ? JSON.stringify([did.by!.map((p) => idOf(p) ?? p), did.hits[0]!.n]) : null);
  const now = said(entry);
  let j = entries.length - 1;
  while (now && j >= 0 && said(entries[j]!) === now && !entry.did!.hits && entries[j]!.player !== entry.player) j--;
  const prev = entries[j], cardsOf = (did: Did) => did.cards ?? did.hits!.map((h) => h.to as VisibleObject);
  if (!now || !prev || said(prev) !== now) return [...entries, entry];
  const did = both(prev.did!, entry.did!), cards = cardsOf(did), handles = cards.flatMap((c) => (seen(c) ? [c.handle] : []));
  if (new Set(handles).size < handles.length) return [...entries, entry];
  const parts = did.hits ? [...did.by!, ` ${did.hits[0]!.n} damage each to `, ...list(cards)] : [...list(cards), ...led(did.words!, cards.length, did.what === 'counters')];
  const on = prev.on || entry.on ? { on: [...prev.on ?? [], ...entry.on ?? []] } : {};
  return entries.map((e, i) => (i === j ? { ...prev, parts, did, ...on } : e));
}

/** A caused line under another player's: whose it is leads, their cards'
 * ("Seat 2's Angel died") unless the target line named that card. */
function worded(entry: LogEntry, by: number, view: View, aimed: readonly Card[]): LogEntry {
  const { player, parts, did } = entry, [first, ...rest] = parts, you = player === view.viewer;
  if (did?.hits || did?.what === 'prevented') return entry;
  // The digest above counts the tokens.
  const words = typeof first === 'string' ? first.replace(/^Created \d+: $/, 'Created ') : null;
  if (player === by) return words === null ? entry : { ...entry, parts: [words, ...rest] };
  const whose: LogPart[] = you ? ['Your '] : [{ word: seatOwns(view, player), player }, ' '], yours = you ? ['your '] : whose;
  const named = did?.cards?.length === 1 && aimed.some((t) => seen(t) && (t.controller === player || t.owner === player) && sameCard(t, did.cards![0]!));
  // The effect returned or exiled these, not the player they belong to.
  if (did?.what === 'returned') return named ? entry : { ...entry, parts: / to hand/.test(words!) ? [words!.replace(/hand.*/, ''), ...yours, words!.replace(/.*?(?=hand)/, ''), ...rest] : [first!, ...yours, ...rest] };
  if (did?.what === 'exiled' && words !== null) return { ...entry, parts: parts.map((p) => (typeof p === 'string' ? p.replace('from the library', `from ${you ? 'your' : seatOwns(view, player)} library`) : p)) };
  if (words !== null && did?.what !== 'countered') return { ...entry, parts: [`${you ? 'You' : seatWords(view, player)} ${lower(words)}`, ...rest] };
  return named ? entry : { ...entry, parts: [...whose, ...parts] };
}

type Phrase = readonly LogPart[];
const phrases = (all: readonly Phrase[]): LogPart[] => all.slice(0, 2).flatMap((p, i) => [...(i ? [', '] : []), ...p]);
/** What several cards are, in one word. */
function noun(cards: readonly Card[], fallback: string): string {
  return ['creature', 'land', 'artifact', 'enchantment', 'planeswalker'].find((type) => cards.length && cards.every((c) => seen(c) && isType(c, type))) ?? fallback;
}
/** Damage by who took it ("4 to Seat 2", "2 damage each to 3 players"), creatures after players; `brief`: all players in one phrase. */
function hitPhrases(hits: NonNullable<Did['hits']>, view: View, unit: ' damage' | '', brief = !!unit): Phrase[] {
  const total = (some: typeof hits) => some.reduce((n, h) => n + h.n, 0), taken = new Map<number, number>();
  for (const { to, n } of hits) if (typeof to === 'number') taken.set(to, (taken.get(to) ?? 0) + n);
  const cards = hits.flatMap((h) => (typeof h.to === 'number' ? [] : [{ n: h.n, to: h.to }])), struck = [...new Map(cards.map((h) => [h.to.handle, h.to])).values()];
  const each = new Set(taken.values()).size === 1, same = struck.length === cards.length && new Set(cards.map((h) => h.n)).size === 1;
  const players: Phrase[] = taken.size > 2 || (brief && taken.size > 1)
    ? [[each ? `${[...taken.values()][0]}${unit} each to ${taken.size} players` : `${[...taken.values()].reduce((a, b) => a + b, 0)}${unit} to ${taken.size} players`]]
    : [...taken].map(([player, n]) => [`${n}${unit} to ${seatWords(view, player)}`]);
  if (!struck.length || (!unit && players.length)) return players;
  return [...players, struck.length === 1 ? [`${total(cards)}${unit} to `, cardPart(struck[0]!)]
    : [`${same ? cards[0]!.n : total(cards)}${unit}${same ? ' each' : ''} to ${plural(struck.length, noun(struck, 'permanent'))}`]];
}

const LEADS = new Set<Did['what']>(['died', 'graveyard', 'exiled', 'returned', 'library', 'battlefield', 'control', 'command', 'left', 'countered', 'sacrificed']);
const LAST = new Set<Did['what']>(['revealed', 'piles', 'shuffled', 'voted', 'accepted', 'declined']);
/** What a resolution came to: where cards went first, then the rest in rules order. */
function outcome(caused: readonly LogEntry[], by: number, view: View): LogPart[] {
  const groups = new Map<string, LogEntry[]>();
  for (const e of caused) {
    const key = !e.did || e.did.what === 'keyword' || e.did.what === 'mana' || e.did.what === 'piles' ? e.key : e.did.what === 'life' ? `life ${e.did.phrase?.join('') ?? e.did.n! > 0}` : e.did.what === 'counters' ? `counters ${e.did.counter} ${e.did.n! > 0} ${!e.did.cards}` : e.did.what === 'scheduled' ? `scheduled ${changeWords(e.did.change!, 1)}` : e.did.what === 'kept' || e.did.what === 'turned' ? `${e.did.what} ${e.did.words?.join('')}` : e.did.what;
    groups.set(key, [...groups.get(key) ?? [], e]);
  }
  const rank = ([first]: LogEntry[]) => (!first!.did ? 1 : LEADS.has(first!.did.what) ? 0 : LAST.has(first!.did.what) ? 2 : 1);
  const ordered = [...groups.values()].map((g, i) => [g, i] as const).sort(([a, i], [b, j]) => rank(a) - rank(b) || i - j).map(([g]) => g);
  // Life another player gained or lost beside a card's end, or lost to damage already said, can wait for the details.
  // So can cards exiled only to come back, where more than that happened.
  const back = new Set(groups.size > 2 ? caused.flatMap((e) => (e.did?.what === 'battlefield' ? e.did.cards!.flatMap((c) => (seen(c) ? [c.handle] : [])) : [])) : []);
  const leads = ordered.some((g) => !rank(g)), hits = caused.flatMap((e) => e.did?.hits ?? []), hurt = new Set(hits.map((h) => h.to));
  // So can the counters on a card that explored or connived, which the action put there, and damage that did no more than kill its targets.
  const acted = new Set(caused.flatMap((e) => (e.did?.what === 'keyword' ? e.did.cards!.flatMap((c) => (seen(c) ? [c.handle] : [])) : [])));
  const dead = caused.flatMap((e) => (e.did?.what === 'died' ? e.did.cards! : [])), struck = [...hurt].flatMap((to) => (typeof to === 'number' ? [] : [to]));
  const fatal = struck.length === hurt.size && struck.length <= dead.length && struck.every((o) => dead.some((d) => sameCard(d, o)));
  const aside = (e: LogEntry) => e.did?.what === 'life' && ((leads && e.player !== by) || (e.did.n! < 0 && hurt.has(e.player)));
  // What an answer led its player to do says it, a yes or a no ("create 2 Servos"); only answers alone read in full.
  const answer = (e: LogEntry) => e.did?.what === 'accepted' || e.did?.what === 'declined', only = caused.every(answer);
  // It led to what that player did before their next answer and the digest says; a card that moved tells nothing of who moved it.
  const told = (e: LogEntry) => {
    const after = caused.slice(caused.indexOf(e) + 1).filter((next) => next.player === e.player), next = after.findIndex(answer);
    return after.slice(0, next < 0 ? undefined : next).some((act) => act.did && !LEADS.has(act.did.what) && !aside(act));
  };
  const out: Phrase[] = [];
  // After another player's act the line's own player is named too: "you lost 1 life, Seat 1 gained 1 life".
  let other = false;
  for (const group of ordered) {
    const did = group[0]!.did;
    if (did?.what === 'accepted' && !only) continue;
    if (did?.what === 'damage' && fatal) continue;
    const kept = did?.what === 'life' ? group.filter((e) => !aside(e))
      : did?.what === 'counters' ? group.filter((e) => !e.did!.cards?.every((c) => seen(c) && acted.has(c.handle)))
      : did?.what === 'declined' ? group.filter((e) => !told(e))
      : did?.what === 'exiled' ? group.filter((e) => !e.did!.cards!.every((c) => seen(c) && back.has(c.handle))) : group;
    if (!kept.length) continue;
    const said: Phrase[] = did?.what === 'damage' ? hitPhrases(hits, view, ' damage') : [phrase(kept, other ? null : by, view, !out.length)];
    const actor = typeof said[0]?.[0] === 'string' ? /^(you|Seat \d+|\d+ players) /.exec(said[0][0])?.[1] : undefined;
    if (actor) other = actor !== seatWords(view, by);
    out.push(...said);
  }
  return phrases(out);
}

/** One kind of outcome as a phrase: one card by name, several as a count; acts of player `by` go unnamed. */
function phrase(group: readonly LogEntry[], by: number | null, view: View, first: boolean): Phrase {
  const { did, player, parts } = group[0]!, who = (p: number) => (p === by ? '' : `${seatWords(view, p)} `);
  const own = (): Phrase => (typeof parts[0] === 'string' ? [`${who(player)}${lower(parts[0])}`, ...parts.slice(1)] : parts);
  if (!did) return own();
  const cards = group.flatMap((e) => e.did!.cards ?? []), n = group.reduce((sum, e) => sum + (e.did!.n ?? e.did!.cards?.length ?? 0), 0);
  /** An act by its players: "Seat 2 drew 2 cards", "3 players drew 7 cards each". */
  const acted = (words: (n: number, each: string) => Phrase, uneven: string): Phrase => {
    const each = new Map<number, number>();
    for (const e of group) each.set(e.player, (each.get(e.player) ?? 0) + Math.abs(e.did!.n ?? e.did!.cards?.length ?? 1));
    if (each.size === 1) return [who(player), ...words([...each.values()][0]!, '')];
    return [`${each.size} players `, ...(new Set(each.values()).size === 1 ? words([...each.values()][0]!, ' each') : [uneven])];
  };
  const some = (kind: string): LogPart => (cards.length === 1 && n === 1 ? cardPart(cards[0]!) : plural(n, kind));
  const card = (kind: string, count: number, each: string): LogPart => (count === 1 && cards.length === 1 && !each ? cardPart(cards[0]!) : `${plural(count, kind)}${each}`);
  switch (did.what) {
    case 'exiled': return ['exiled ', some(noun(cards, 'card'))];
    case 'returned': return ['returned ', some(noun(cards, 'card')), ' to hand'];
    case 'library': {
      // CR 401.7: a depth they all share is said, in the words of their own lines.
      const deep = group.every((e) => e.did!.words?.[0] === did.words?.[0]) ? /^ was put (.+ from the top)$/.exec(String(did.words?.[0]))?.[1] : undefined;
      return ['put ', some(noun(cards, 'card')), deep ? ` ${deep}` : ' into the library'];
    }
    case 'battlefield': return ['put ', some(noun(cards, 'permanent')), ' onto the battlefield'];
    case 'control': return acted((x, each) => ['gained control of ', card(noun(cards, 'permanent'), x, each)], 'gained control of permanents');
    case 'countered': return ['countered ', cards.length === 1 ? cardPart(cards[0]!) : group.length === 1 ? 'an ability' : plural(group.length, 'spell')];
    case 'copied': return cards.length === 1 ? own() : [plural(cards.length, noun(cards, 'permanent')), ' became copies'];
    case 'created': return by === null ? acted((x, each) => [`created ${plural(x, 'token')}${each}`], 'created tokens') : [`${first ? 'created ' : ''}${plural(n, 'token')}`];
    case 'life': return did.phrase ? acted(() => did.phrase!, did.phrase.join('')) : acted((x, each) => [`${did.n! > 0 ? 'gained' : 'lost'} ${x} life${each}`], did.n! > 0 ? 'gained life' : 'lost life');
    case 'drew': return acted((x, each) => [`drew ${x === 1 ? 'a card' : `${x} cards`}${each}`], 'drew cards');
    case 'discarded': return acted((x, each) => ['discarded ', card('card', x, each)], 'discarded cards');
    case 'sacrificed': return acted((x, each) => ['sacrificed ', card(noun(cards, 'permanent'), x, each)], 'sacrificed permanents');
    case 'milled': return acted((x, each) => [`milled ${plural(x, 'card')}${each}`], 'milled cards');
    case 'binned': return acted((x, each) => ['put ', card('card', x, each), ' into the graveyard'], 'put cards into the graveyard');
    case 'hand': return acted((x, each) => ['put ', x === 1 && !cards.length ? `a card${each}` : card('card', x, each), ' into hand'], 'put cards into hand');
    case 'accepted': case 'declined': return did.phrase && group.length === 1 ? [who(player), ...did.phrase]
      : acted(() => [did.what === 'declined' ? 'declined' : 'said yes'], did.what === 'declined' ? 'declined' : 'said yes');
    case 'counters': {
      const got = (x: number, each: string) => `${did.n! > 0 ? 'got' : 'lost'} ${plural(x, `${did.counter} counter`)}${each}`;
      if (!did.cards) return acted((x, each) => [got(x, each)], got(Math.abs(n), ''));
      // A card that got some twice (proliferate twice) counts once, with all it got.
      const on = new Map<string, { readonly card: Card; n: number }>();
      for (const { did: d } of group) for (const c of d!.cards!) {
        const key = seen(c) ? c.handle : c.oracle_id, at = on.get(key) ?? { card: c, n: 0 };
        on.set(key, { ...at, n: at.n + Math.abs(d!.n!) / d!.cards!.length });
      }
      const each = [...on.values()], same = each.every((o) => o.n === each[0]!.n);
      if (each.length === 1) return [cardPart(each[0]!.card), ` ${got(each[0]!.n, '')}`];
      return [`${plural(each.length, noun(cards, 'permanent'))} ${same ? got(each[0]!.n, ' each') : got(Math.abs(n), '')}`];
    }
    case 'scheduled': return acted((x, each) => [changeWords(did.change!, x, each)], changeWords(did.change!));
    case 'prevented': return [`${n} damage prevented`];
    case 'voted': return group.length === 1 ? own() : [`${group.length} players voted`];
    case 'keyword': case 'mana': return typeof did.phrase![0] === 'string' ? [who(player), ...did.phrase!] : did.phrase!;
    // Several players' shuffles lead with their own names.
    case 'shuffled': return did.phrase ?? own();
    case 'revealed': case 'piles': return did.phrase ? [who(player), ...did.phrase] : own();
    default: return did.words ? [cards.length === 1 ? cardPart(cards[0]!) : plural(cards.length, did.what === 'died' ? 'creature' : noun(cards, 'permanent')), ...led(did.words, cards.length, false).slice(0, 1)] : own();
  }
}

/** What pointing at a line lights: its cards on the battlefield and the seats
 * its life or damage changed, an opened line's all together. */
export function lit(entry: LogEntry, here: ReadonlySet<string>): { readonly cards: readonly string[]; readonly seats: readonly string[] } {
  const all = [entry, ...entry.details ?? []];
  const cards = all.flatMap(({ did }) => [...did?.cards ?? [], ...(did?.hits ?? []).flatMap((h) => (typeof h.to === 'number' ? [] : [h.to]))].flatMap((c) => (seen(c) && here.has(c.handle) ? [c.handle] : [])));
  const seats = all.flatMap(({ did, player }) => [...(did?.what === 'life' ? [player] : []), ...(did?.hits ?? []).flatMap((h) => (typeof h.to === 'number' ? [h.to] : []))]);
  return { cards: [...new Set([...entry.lights ?? [], ...cards])], seats: [...new Set(seats.map(seatHandle))] };
}
