import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import { seatHandle, type View } from './live-play.ts';
import { alike, both, cardPart, isType, list, plural, sameCard, seatOwns, seatWords, seen, shape, type Card, type Did, type LogEntry, type LogPart, type VisibleObject } from './log-lines.ts';

/* One line per action: what a resolution caused nests under its "resolved"
 * line, and one round of combat hits under "Combat damage", each with a
 * digest of at most two phrases. The link is core's own bracket, `resolving`
 * to `departed`, never a line's position, so what follows `departed` (a
 * state-based death, CR 704.3) stays its own line. */

type StackRow = View['stack'][number];
/** A resolution core began and has not finished; it can pause for choices (CR 608.2d). */
export interface OpenResolution {
  readonly handle: string;
  /** Its stack row and the table as it began. */
  readonly row: StackRow | null;
  readonly before: View;
  /** The lines logged since, flat until it ends. */
  readonly keys: readonly string[];
  /** No event for it yet, and none missed. */
  readonly silent: boolean;
}
/** One view's line, in order: `at` is its event, `departs` the stack object it
 * reports leaving, `flat` a line no one event places. */
export interface Placed { readonly entry: LogEntry; readonly at: number | undefined; readonly departs?: string | undefined; readonly flat?: boolean | undefined }
export interface LogStepViews {
  readonly cursor: string;
  readonly before: View;
  readonly view: View;
  readonly events: readonly VisibleTableEvent[];
  /** A stack row's name, from the objects of the view it was in. */
  readonly name: (row: StackRow, view: View) => LogPart | undefined;
}
/** Where core places a line: in a resolution, or among one round of combat hits. */
interface Span { readonly from: number; readonly to: number | null; readonly open?: OpenResolution; readonly kids: LogEntry[] }

/** Files a view's lines after the log's: nested where core bracketed them, else flat. */
export function fileLines(entries: readonly LogEntry[], open: OpenResolution | null, placed: readonly Placed[], step: LogStepViews): { readonly entries: readonly LogEntry[]; readonly open: OpenResolution | null } {
  const { events, before, view } = step, spans = resolutions(open, step), hits = combatRounds(events, spans);
  // A line no event places (a roll, a vote) belongs to a resolution only when the whole step does.
  const sole = spans.length === 1 && (spans[0]!.from < 0 || spans[0]!.from === 0) && (spans[0]!.to === null || spans[0]!.to === events.length - 1)
    && before.turn.number === view.turn.number ? spans[0]! : null;
  const inside = (span: Span, at: number) => at > span.from && at <= (span.to ?? Infinity);
  const parents = new Map(spans.flatMap((span) => placed.flatMap((p) => (p.departs === span.open!.handle && p.at === span.to ? [[p, span] as const] : []))));
  const rows: (LogEntry | Span)[] = [], starts = new Map<Span, LogEntry>(), paused: LogEntry[] = [];
  for (const p of placed) {
    const own = parents.get(p);
    if (own) { rows.push(own); starts.set(own, p.entry); continue; }
    const span = p.flat ? null : p.at === undefined ? sole : [...spans, ...hits].find((s) => inside(s, p.at!));
    if (span?.to === null) paused.push(p.entry);
    if (span && !span.open && !span.kids.length) rows.push(span);
    if (span && (!span.open || [...parents.values()].includes(span))) span.kids.push(p.entry);
    else rows.push(p.entry);
  }
  const moved = new Set(spans.flatMap((span) => (starts.has(span) ? span.open!.keys : [])));
  const added: LogEntry[] = [];
  let run: LogEntry[] = [];
  const flush = () => { added.push(...run.reduce(alike, [])); run = []; };
  for (const row of rows) {
    if (!('kids' in row)) { if (row === paused[0]) flush(); run.push(row); continue; }
    flush();
    added.push(row.open ? resolved(starts.get(row)!, [...entries.filter((e) => row.open!.keys.includes(e.key)), ...row.kids], row, step) : combatDamage(row, step));
  }
  flush();
  const last = spans.at(-1), shown = new Set(added.map((e) => e.key));
  return {
    entries: !added.length && !moved.size ? entries : [...(moved.size ? entries.filter((e) => !moved.has(e.key)) : entries), ...added],
    open: last?.to === null ? { ...last.open!, keys: [...last.open!.keys, ...paused.flatMap((e) => (shown.has(e.key) ? [e.key] : []))],
      silent: last.open!.silent && events.length <= last.from + 1 } : null,
  };
}

/** A view whose events were lost: a resolution still on the stack was only partly seen. */
export const missed = (open: OpenResolution | null, view: View): OpenResolution | null =>
  open && view.stack.some((row) => row.handle === open.handle) ? { ...open, silent: false } : null;

/** Each stretch of core's events from a stack object's `resolving` to its `departed`, the open one first. */
function resolutions(open: OpenResolution | null, { events, before, view }: LogStepViews): Span[] {
  const spans: Span[] = [];
  let from = -1, at = open;
  for (const [i, e] of events.entries()) {
    if (e.kind === 'resolving') {
      const row = [...before.stack, ...view.stack].find((r) => r.handle === e.handle) ?? null;
      from = i; at = { handle: e.handle, row, before, keys: [], silent: true };
    } else if (e.kind === 'departed' && at && e.handle === at.handle) { spans.push({ from, to: i, open: at, kids: [] }); at = null; }
  }
  if (at && view.stack.some((r) => r.handle === at!.handle)) spans.push({ from, to: null, open: at, kids: [] });
  return spans;
}

/** Each round of combat hits (CR 510.2, 510.4) with what they cost the hit
 * or gained their source's controller (CR 120.3): the life and counters core
 * reports straight after them. */
function combatRounds(events: readonly VisibleTableEvent[], resolving: readonly Span[]): Span[] {
  const rounds: Span[] = [];
  for (let i = 0; i < events.length; i++) {
    const from = i - 1, players = new Set<number>(), objects = new Set<string>();
    for (let e = events[i]; e?.kind === 'damage_dealt' && e.combat; e = events[++i]) {
      players.add(e.controller);
      if (e.recipient.entity === 'player') players.add(e.recipient.player); else objects.add(e.recipient.object);
    }
    if (i - 1 === from) continue;
    const result = (e: VisibleTableEvent | undefined) => (e?.kind === 'life_changed' && players.has(e.player))
      || (e?.kind === 'counters_changed' && (e.holder.entity === 'player' ? players.has(e.holder.player) : objects.has(e.holder.object)));
    while (result(events[i])) i++;
    const to = --i;
    if (!resolving.some((s) => from >= s.from && from < (s.to ?? Infinity))) rounds.push({ from, to, kids: [] });
  }
  return rounds;
}

/** "Combat damage" in the active player's run, opening to each hit and what it cost. */
function combatDamage({ from, kids }: Span, { cursor, before, view }: LogStepViews): LogEntry {
  const lines = kids.reduce(alike, []), player = before.active ?? view.active ?? lines[0]!.player;
  return {
    key: `${cursor}.d${from + 1}`, turn: lines[0]!.turn, player, parts: ['Combat damage'],
    digest: phrases(hitPhrases(lines.flatMap((e) => e.did?.hits ?? []), view, '')),
    details: lines.map((e) => (e.did?.hits ? { ...e, parts: e.parts.map((p) => (typeof p === 'string' ? p.replace(/^( \d+) combat damage/, '$1') : p)) } : worded(e, player, view, []))),
  };
}

/** A stack object's "resolved" line over what it caused. */
function resolved(line: LogEntry, kids: readonly LogEntry[], { from, to, open }: Span, step: LogStepViews): LogEntry {
  const { events, view } = step, departed = events[to!] as Extract<VisibleTableEvent, { kind: 'departed' }>, { row, before } = open!;
  const caused = kids.reduce(alike, []).reduce(gathered, []);
  // A permanent entering is the change (CR 608.3).
  if (!caused.length && departed.outcome.result === 'resolved' && departed.destination?.zone !== 'battlefield' && open!.silent && to === from + 1
    && unchanged(before, view, [departed.handle, row?.spell, departed.successor])) return { ...line, digest: ['no visible change'] };
  const targets = row ? targeted(row, step, before) : [];
  const told = (key: string, parts: LogPart[], cards: readonly Card[] = []): LogEntry => ({ key: `${line.key}.${key}`, turn: line.turn, player: line.player, parts, did: { what: 'targeted', cards } });
  const aims = targets.flatMap((t, i) => [...(i ? [', '] : []), ...t.parts]), aimed = targets.flatMap((t) => (t.object ? [t.object] : []));
  const modes = (row?.chosen_mode_labels ?? []).map((label) => label.replace(/\.$/, ''));
  // Targets, modes and X as it went on the stack (CR 601.2b-c); X alone already reads on its Cast line.
  const set = [...(aims.length ? [told('t', ['Targeted ', ...aims], aimed)] : []), ...modes.map((label, i) => told(`m${i}`, [`Mode: ${label}`]))];
  const details = [...set, ...(row?.x != null && (set.length || caused.length) ? [told('x', [`X = ${row.x}`])] : []), ...caused.map((e) => worded(e, line.player, view, aimed))];
  if (!details.length) return line;
  // A card its own effect names is what dealt the damage: the line says so already.
  const own = line.parts[0], mine = (p: LogPart | undefined) => typeof p === 'object' && typeof own === 'object' && idOf(p) !== null && idOf(p) === idOf(own);
  const trimmed = details.map((e) => (e.did?.hits && mine(e.parts[0]) && e.parts[1] === ' dealt' ? { ...e, parts: ['Dealt', ...e.parts.slice(2)] } : e));
  const digest = outcome(caused, line.player, view);
  return { ...line, details: trimmed, digest: digest.length ? digest : aims.length ? ['targeted ', ...aims] : [`chose ${modes.join(', ')}`] };
}
const idOf = (p: LogPart) => (typeof p !== 'object' ? null : 'object' in p ? p.object.oracle_id ?? null : 'oracle_id' in p ? p.oracle_id : null);

/** A stack row's targets in order with their shares of a divided amount
 * (CR 601.2d), as the table words them (live-play `targetsOf`). */
function targeted(row: StackRow, { name }: LogStepViews, before: View): { readonly parts: LogPart[]; readonly object?: VisibleObject }[] {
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
  return [...row.targets.map(object), ...(row.player_targets ?? []).map(player), ...(row.stack_targets ?? []).map(onStack),
    ...(row.entity_targets ?? []).map((t) => (t.entity === 'player' ? player(t.player) : object(t.object)))]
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
  if (did?.hits) return entry;
  // The digest above counts the tokens.
  const words = typeof first === 'string' ? first.replace(/^Created \d+: $/, 'Created ') : null;
  if (player === by) return words === null ? entry : { ...entry, parts: [words, ...rest] };
  const whose: LogPart[] = you ? ['Your '] : [{ word: seatOwns(view, player), player }, ' '];
  const named = did?.cards?.length === 1 && aimed.some((t) => seen(t) && (t.controller === player || t.owner === player) && sameCard(t, did.cards![0]!));
  // The effect returned or exiled these, not the player they belong to.
  if (did?.what === 'returned') return named ? entry : { ...entry, parts: [first!, ...(you ? ['your '] : whose), ...rest] };
  if (did?.what === 'exiled' && words !== null) return { ...entry, parts: parts.map((p) => (typeof p === 'string' ? p.replace('from the library', `from ${you ? 'your' : seatOwns(view, player)} library`) : p)) };
  if (words !== null && did?.what !== 'countered') return { ...entry, parts: [`${you ? 'You' : seatWords(view, player)} ${lower(words)}`, ...rest] };
  return named ? entry : { ...entry, parts: [...whose, ...parts] };
}
const lower = (text: string) => `${text[0]?.toLowerCase() ?? ''}${text.slice(1)}`;

type Phrase = readonly LogPart[];
const phrases = (all: readonly Phrase[]): LogPart[] => all.slice(0, 2).flatMap((p, i) => [...(i ? [', '] : []), ...p]);
/** What several cards are, in one word. */
function noun(cards: readonly Card[], fallback: string): string {
  return ['creature', 'land', 'artifact', 'enchantment', 'planeswalker'].find((type) => cards.length && cards.every((c) => seen(c) && isType(c, type))) ?? fallback;
}
/** Damage by who took it ("4 to Seat 2", "2 damage each to 3 players"), creatures after players. */
function hitPhrases(hits: NonNullable<Did['hits']>, view: View, unit: ' damage' | ''): Phrase[] {
  const total = (some: typeof hits) => some.reduce((n, h) => n + h.n, 0), taken = new Map<number, number>();
  for (const { to, n } of hits) if (typeof to === 'number') taken.set(to, (taken.get(to) ?? 0) + n);
  const cards = hits.flatMap((h) => (typeof h.to === 'number' ? [] : [{ n: h.n, to: h.to }])), struck = [...new Map(cards.map((h) => [h.to.handle, h.to])).values()];
  const each = new Set(taken.values()).size === 1, same = struck.length === cards.length && new Set(cards.map((h) => h.n)).size === 1;
  const players: Phrase[] = taken.size > 2 || (unit && taken.size > 1)
    ? [[each ? `${[...taken.values()][0]}${unit} each to ${taken.size} players` : `${[...taken.values()].reduce((a, b) => a + b, 0)}${unit} to ${taken.size} players`]]
    : [...taken].map(([player, n]) => [`${n}${unit} to ${seatWords(view, player)}`]);
  if (!struck.length || (!unit && players.length)) return players;
  return [...players, struck.length === 1 ? [`${total(cards)}${unit} to `, cardPart(struck[0]!)]
    : [`${same ? cards[0]!.n : total(cards)}${unit}${same ? ' each' : ''} to ${plural(struck.length, noun(struck, 'permanent'))}`]];
}

const LEADS = new Set<Did['what']>(['died', 'graveyard', 'exiled', 'returned', 'library', 'battlefield', 'command', 'left', 'countered']);
const LAST = new Set<Did['what']>(['revealed', 'shuffled', 'voted']);
/** What a resolution came to: where cards went first, then the rest in rules order. */
function outcome(caused: readonly LogEntry[], by: number, view: View): LogPart[] {
  const groups = new Map<string, LogEntry[]>();
  for (const e of caused) {
    const key = !e.did ? e.key : e.did.what === 'life' ? `life ${e.did.n! > 0}` : e.did.what === 'counters' ? `counters ${e.did.words ? shape(e.did.words) : e.key}` : e.did.what;
    groups.set(key, [...groups.get(key) ?? [], e]);
  }
  const rank = ([first]: LogEntry[]) => (!first!.did ? 1 : LEADS.has(first!.did.what) ? 0 : LAST.has(first!.did.what) ? 2 : 1);
  const ordered = [...groups.values()].map((g, i) => [g, i] as const).sort(([a, i], [b, j]) => rank(a) - rank(b) || i - j).map(([g]) => g);
  // Life another player gained or lost beside a card's end, or lost to damage already said, can wait for the details.
  const leads = ordered.some((g) => !rank(g)), hurt = new Set(caused.flatMap((e) => e.did?.hits?.map((h) => h.to) ?? []));
  const out: Phrase[] = [];
  for (const group of ordered) {
    const did = group[0]!.did, kept = did?.what === 'life' ? group.filter((e) => !(leads && e.player !== by) && !(did.n! < 0 && hurt.has(e.player))) : group;
    if (kept.length) out.push(...(did?.what === 'damage' ? hitPhrases(kept.flatMap((e) => e.did!.hits!), view, ' damage') : [phrase(kept, by, view, !out.length)]));
  }
  return phrases(out);
}

/** One kind of outcome as a phrase: one card by name, several as a count. */
function phrase(group: readonly LogEntry[], by: number, view: View, first: boolean): Phrase {
  const { did, player, parts } = group[0]!, who = (p: number) => (p === by ? '' : `${seatWords(view, p)} `);
  const own = (): Phrase => (typeof parts[0] === 'string' ? [`${who(player)}${lower(parts[0])}`, ...parts.slice(1)] : parts);
  if (!did) return own();
  const cards = group.flatMap((e) => e.did!.cards ?? []), n = group.reduce((sum, e) => sum + (e.did!.n ?? e.did!.cards?.length ?? 0), 0);
  /** An act by its players: "Seat 2 drew 2 cards", "3 players drew 7 cards". */
  const acted = (words: (n: number) => Phrase, uneven: string): Phrase => {
    const each = new Map<number, number>();
    for (const e of group) each.set(e.player, (each.get(e.player) ?? 0) + Math.abs(e.did!.n ?? e.did!.cards?.length ?? 1));
    if (each.size === 1) return [who(player), ...words([...each.values()][0]!)];
    return [`${each.size} players `, ...(new Set(each.values()).size === 1 ? words([...each.values()][0]!) : [uneven])];
  };
  const some = (kind: string): LogPart => (cards.length === 1 && n === 1 ? cardPart(cards[0]!) : plural(n, kind));
  const card = (kind: string) => (count: number): LogPart => (count === 1 && cards.length === 1 ? cardPart(cards[0]!) : plural(count, kind));
  switch (did.what) {
    case 'exiled': return ['exiled ', some(noun(cards, 'card'))];
    case 'returned': return ['returned ', some(noun(cards, 'card')), ' to hand'];
    case 'library': return ['put ', some(noun(cards, 'card')), ' into the library'];
    case 'battlefield': return ['put ', some(noun(cards, 'permanent')), ' onto the battlefield'];
    case 'countered': return ['countered ', cards.length === 1 ? cardPart(cards[0]!) : group.length === 1 ? 'an ability' : plural(group.length, 'spell')];
    case 'copied': return cards.length === 1 ? own() : [plural(cards.length, noun(cards, 'permanent')), ' became copies'];
    case 'created': return [`${first ? 'created ' : ''}${plural(n, 'token')}`];
    case 'life': return acted((x) => [`${did.n! > 0 ? 'gained' : 'lost'} ${x} life`], did.n! > 0 ? 'gained life' : 'lost life');
    case 'drew': return acted((x) => [`drew ${x === 1 ? 'a card' : `${x} cards`}`], 'drew cards');
    case 'discarded': return acted((x) => ['discarded ', card('card')(x)], 'discarded cards');
    case 'milled': return acted((x) => ['put ', card('card')(x), ' into the graveyard'], 'put cards into the graveyard');
    case 'hand': return acted((x) => ['put ', x === 1 && !cards.length ? 'a card' : card('card')(x), ' into hand'], 'put cards into hand');
    case 'voted': return group.length === 1 ? own() : [`${group.length} players voted`];
    case 'revealed': return did.phrase ? [who(player), ...did.phrase] : own();
    default: return did.words ? [cards.length === 1 ? cardPart(cards[0]!) : plural(cards.length, did.what === 'died' ? 'creature' : noun(cards, 'permanent')), ...led(did.words, cards.length, did.what === 'counters').slice(0, 1)] : own();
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
