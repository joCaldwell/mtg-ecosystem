import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import { effectDuration, effectWords, isRegeneration, playerRules, type EffectNames, type VisibleEffect } from './live-effects.ts';
import { seatHandle, type View } from './live-printings.ts';
import { latest, type Resolving, type Under } from './log-causes.ts';
import { alike, both, isType, list, lower, plural, sameCard, seatOwns, seatWords, seen, shape, type Card, type Did, type LogEntry, type LogPart, type VisibleObject } from './log-lines.ts';
import { all, hitPhrases, led, outcome, phrases } from './live-log-digest.ts';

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
  /** Those logged since that it did not cause, such as cards turned by a night it made (CR 702.145c): they read after it. */
  readonly apart: readonly string[];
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
  /** What the stack's targets were when last seen. */
  readonly aimed: Aimed;
}
/** Each target of what is on the stack, by its announced handle, as the last view that showed it did: whose it was, then its name. */
export type Aimed = ReadonlyMap<string, readonly [whose: readonly LogPart[], name: LogPart]>;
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
  const kids = new Map<Under, Placed[]>(), rows: (Placed | Under)[] = [], paused: LogEntry[] = [], apart = new Map<Span, Placed[]>();
  for (const p of placed) {
    const key = p.flat || declares(p) ? null : p.at === undefined ? sole : causes[Math.ceil(p.at)] ?? null;
    const combat = key?.startsWith('d');
    if (key && key !== heading.get(p) && (combat || heads.has(key))) {
      if (combat && !kids.has(key)) rows.push(key);
      kids.set(key, [...kids.get(key) ?? [], p]);
      continue;
    }
    if (pausing && key === `r:${pausing.open.handle}`) paused.push(p.entry);
    // What came while it resolved but not from it waits for its line.
    const around = key || p.flat || p.at === undefined || heading.has(p) ? undefined : spans.find((s) => p.at! > s.from && (s.to === null || p.at! < s.to));
    if (around) apart.set(around, [...apart.get(around) ?? [], p]);
    if (around && heads.has(`r:${around.open.handle}`)) continue;
    rows.push(p);
  }
  const line = (p: Placed): LogEntry => {
    const key = heading.get(p), caused = key ? (kids.get(key) ?? []).map(line) : [], span = ending(p);
    if (span) return resolved(p.entry, [...entries.filter((e) => span.open.keys.includes(e.key)), ...caused].flatMap(flat), span, step);
    return caused.length ? paid(p.entry, caused, view) : p.entry;
  };
  const moved = new Set(spans.flatMap((s) => (s.to !== null && heads.has(`r:${s.open.handle}`) ? [...s.open.keys, ...s.open.apart] : [])));
  const added: LogEntry[] = [];
  let run: LogEntry[] = [];
  const flush = () => { added.push(...run.reduce(alike, [])); run = []; };
  for (const row of rows) {
    if (typeof row === 'string') { flush(); added.push(combatDamage(row, kids.get(row)!.map(line), step)); continue; }
    if (row.entry === paused[0]) flush();
    const span = ending(row);
    if (!span) { run.push(line(row)); continue; }
    flush();
    added.push(line(row), ...entries.filter((e) => span.open.apart.includes(e.key)));
    run.push(...(apart.get(span) ?? []).map(line));
  }
  flush();
  const shown = new Set(added.map((e) => e.key));
  return {
    entries: !added.length && !moved.size ? entries : [...(moved.size ? entries.filter((e) => !moved.has(e.key)) : entries), ...added],
    open: pausing && { ...pausing.open, keys: [...pausing.open.keys, ...paused.flatMap((e) => (shown.has(e.key) ? [e.key] : []))],
      apart: [...pausing.open.apart, ...(apart.get(pausing) ?? []).flatMap(({ entry }) => (shown.has(entry.key) ? [entry.key] : []))],
      silent: pausing.open.silent && quiet(events.slice(pausing.from + 1)), latest: latest(events, causes, pausing.open) },
  };
}
/** A line under another opens no further: what it caused reads after it. */
const flat = ({ details, digest, ...line }: LogEntry): LogEntry[] => (details ? [line, ...details] : [digest ? { ...line, digest } : line]);
/** True when core sent nothing that has a line: markers, and looks at cards this seat didn't see. */
const quiet = (events: readonly VisibleTableEvent[]) => events.every((e) => e.kind === 'batch' || e.kind === 'looked_at');

/** A view whose events were lost: a resolution still on the stack was only partly seen. */
export const missed = (open: OpenResolution | null, view: View): OpenResolution | null =>
  open && view.stack.some((row) => row.handle === open.handle) ? { ...open, silent: false, latest: false } : null;

/** Each resolution these events show, the open one first: from its `resolving`, or
 * for one begun before the log saw it, from core's first result of it or answer in it. */
function resolutions(open: OpenResolution | null, { events, before, view }: LogStepViews): Span[] {
  const spans: Span[] = [];
  let from = -1, at = open;
  const begin = (handle: string, i: number, silent: boolean) => {
    from = i; at = { handle, row: [...before.stack, ...view.stack].find((r) => r.handle === handle) ?? null, before, keys: [], apart: [], silent, latest: false };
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
  // The dead read first, so a long fight never hides them behind "Show more".
  const fell = (e: LogEntry) => e.did?.what === 'died' || (e.did?.what === 'graveyard' && e.did.cards!.every((c) => seen(c) && isType(c, 'planeswalker')));
  const dead = lines.filter(fell), order = [...dead, ...lines.filter((e) => !fell(e))], hits = lines.flatMap((e) => e.did?.hits ?? []);
  const stopped = lines.filter((e) => e.did?.what === 'prevented'), held = stopped.reduce((n, e) => n + e.did!.n!, 0);
  const sources = [...new Map(stopped.map((e) => [JSON.stringify(e.did!.by!.map((p) => (typeof p === 'object' && 'object' in p ? p.object.handle : p))), e.did!.by!])).values()];
  const attackers = sources.every(([p]) => typeof p === 'object' && 'object' in p && before.combat.some((a) => a.attacker === p.object.handle));
  const all = stopped.length === lines.length;
  const parts: LogPart[] = !all ? ['Combat damage'] : [`Prevented ${held} combat damage`, ...(sources.length === 1 && sources[0]!.length ? [' from ', ...sources[0]!] : sources.length > 1 ? [` from ${plural(sources.length, attackers ? 'attacker' : 'creature')}`] : [])];
  return {
    key: `${cursor}.${round}`, turn: lines[0]!.turn, player, parts,
    ...(all ? {} : { digest: phrases([...(['died', 'graveyard'] as const).flatMap((what) => ends(dead.filter((e) => e.did!.what === what), what, view)), ...hitPhrases(hits, view, '', dead.length > 0), ...(held ? [[`${held} prevented`]] : [])]) }),
    details: order.map((e) => (e.did?.hits || e.did?.what === 'prevented' ? { ...e, parts: e.parts.map((p) => (typeof p === 'string' ? p.replace(/^( \d+) combat damage/, '$1').replace(/^(Prevented \d+) combat damage/, '$1') : p)) } : worded(e, player, view, []))),
  };
}

/** Who fell in a round of combat damage, by whose they were, up to three cards by name ("your Bears ×2, Seat 2's Elf died"), else how many. */
function ends(fallen: readonly LogEntry[], what: 'died' | 'graveyard', view: View): LogPart[][] {
  const cards = fallen.flatMap((e) => e.did!.cards!), sides = grouped(fallen, (e) => e.player), says = what === 'died' ? ' died' : ' went to the graveyard';
  if (!cards.length) return [];
  const kinds = sides.reduce((n, side) => n + grouped(side.flatMap((e) => e.did!.cards!), (c) => c.oracle_id ?? (seen(c) ? c.handle : null)).length, 0);
  return [kinds > 3 ? [`${what === 'died' ? cards.length : plural(cards.length, 'planeswalker')}${says}`]
    : [...sides.flatMap((side, i): LogPart[] => [...(i ? [', '] : []), ...whoseIs(view, side[0]!.player), ...list(side.flatMap((e) => e.did!.cards!))]), says]];
}

/** A stack object's "resolved" line over what it caused. */
function resolved(line: LogEntry, kids: readonly LogEntry[], { from, to, open }: Span, step: LogStepViews): LogEntry {
  const { events, view } = step, departed = events[to!] as Extract<VisibleTableEvent, { kind: 'departed' }>, { row, before } = open;
  const caused = kids.reduce(alike, []).reduce(gathered, []);
  // A permanent entering is the change (CR 608.3).
  if (!caused.length && departed.outcome.result === 'resolved' && departed.destination?.zone !== 'battlefield' && open.silent && quiet(events.slice(from + 1, to!))
    && unchanged(before, view, [departed.handle, row?.spell, departed.successor])) return { ...line, digest: ['no visible change'] };
  const fizzled = departed.outcome.result === 'fizzled', targets = row ? targeted(row, step, before, fizzled) : [];
  const told = (key: string, parts: LogPart[], cards: readonly Card[] = []): LogEntry => ({ key: `${line.key}.${key}`, turn: line.turn, player: line.player, parts, did: { what: 'targeted', cards } });
  const modes = (row?.chosen_mode_labels ?? []).map((label) => label.replace(/\.$/, ''));
  // Targets, modes and X as it went on the stack (CR 601.2b-c), each mode with its own targets (CR 700.2c); X alone already reads on its Cast line.
  const listed = (own: typeof targets): LogPart[] => own.flatMap((t, i) => [...(i ? [', '] : []), ...t.parts]), cardsOf = (own: typeof targets) => own.flatMap((t) => (t.object ? [t.object] : []));
  const aims = listed(targets), aimed = cardsOf(targets), loose = targets.filter((t) => !t.modes.length);
  const set = [...(loose.length ? [told('t', ['Targeted ', ...listed(loose)], cardsOf(loose))] : []), ...modes.map((label, i) => {
    const own = targets.filter((t) => t.modes.includes(i));
    return told(`m${i}`, [`Mode: ${label}`, ...(own.length ? [' → ', ...listed(own)] : [])], cardsOf(own));
  })];
  const made = row ? madeBy(before, step, row) : [], given = [...gained(made, line.player, view), ...rules(made, view)];
  const gave = given.map(({ parts, ...did }, i): LogEntry => ({ ...told(`g${i}`, parts), did: { what: 'gained', ...did } }));
  // One thing it gave, alone and named in full, reads on its own line and opens to nothing more.
  const said = gave.length === 1 && !caused.length && !gave[0]!.did!.brief;
  const details = [...set, ...(said ? [] : gave), ...(row?.x != null && (set.length || caused.length) ? [told('x', [`X = ${row.x}`])] : []), ...caused.map((e) => worded(e, line.player, view, aimed))];
  if (!details.length && !said) return line;
  // A card its own effect names is what dealt the damage: the line says so already.
  const own = line.parts[0], mine = (p: LogPart | undefined) => typeof p === 'object' && typeof own === 'object' && idOf(p) !== null && idOf(p) === idOf(own);
  const trimmed = details.map((e) => (e.did?.hits && mine(e.parts[0]) && e.parts[1] === ' dealt' ? { ...e, parts: ['Dealt', ...e.parts.slice(2)] } : e));
  const digest = outcome([...gave, ...caused], line.player, view);
  // CR 608.2b: with every target gone, that is why it did nothing.
  if (fizzled && !digest.length && targets.length && targets.every((t) => t.gone)) {
    const names = targets.flatMap((t) => (t.gone!.length ? [t.gone!] : []));
    return { ...line, details: trimmed, digest: [`its ${targets.length === 1 ? 'target' : 'targets'}`,
      ...(names.length === targets.length ? [', ', ...names.flatMap((name, i): LogPart[] => [...(i ? [i === names.length - 1 ? ' and ' : ', '] : []), ...name]), ','] : []), targets.length === 1 ? ' is gone' : ' are gone'] };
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
  // Its own line already says that it became day or night.
  const rest = trimmed.filter((e) => e.did?.what !== 'day_night' || !e.did.phrase!.every((p) => digest.includes(p)));
  return { ...line, ...(rest.length ? { details: rest } : {}), digest: digest.length ? digest : aims.length ? ['targeted ', ...aims] : [`chose ${modes.join(', ')}`] };
}
/** Items alike by `key`, in the order their first came. */
function grouped<T>(items: readonly T[], key: (item: T) => unknown): T[][] {
  const groups = new Map<string, T[]>();
  for (const item of items) { const k = JSON.stringify(key(item)), group = groups.get(k); if (group) group.push(item); else groups.set(k, [item]); }
  return [...groups.values()];
}
const sourceOf = (row: StackRow) => row.spell ?? (row.ability ?? row.triggered)?.source?.announced;
/** The effects this stack object made, as core lists them once it resolved. Of two from one source
 * that resolved in one step, each made its share of what they made alike; the rest is neither's for sure. */
function madeBy(before: View, { view, events }: LogStepViews, row: StackRow): VisibleEffect[] {
  const own = sourceOf(row), had = new Set((before.effects ?? []).map((e) => e.handle));
  const made = (view.effects ?? []).filter((e) => e.kind !== 'delayed_trigger' && e.origin.source?.announced === own && !had.has(e.handle));
  const twins = events.filter((e) => e.kind === 'departed' && e.outcome.result === 'resolved' && before.stack.some((r) => r.handle === e.handle && sourceOf(r) === own)).length;
  if (twins < 2) return made;
  return grouped(made, (e) => [e.text, e.cards, e.players, e.duration]).flatMap((same) => (same.length % twins ? [] : same.slice(0, same.length / twins)));
}
/** The names an effect's words need here. */
function effectNames(view: View): EffectNames {
  const players = view.players.flatMap((p) => p.status === 'left' ? [] : [p.player]), nothing = () => null;
  return { viewer: view.viewer, turn: view.turn.number, active: view.active, players, object: nothing, zone: nothing, oracle: nothing,
    player: (p) => (p === view.viewer ? 'You' : seatWords(view, p)), source: () => ({ name: '' }) };
}
/** One thing effects gave: as its own line, and as the digest's phrase, `brief` when that names no card. */
interface Given { readonly parts: LogPart[]; readonly phrase: LogPart[]; readonly cards?: readonly VisibleObject[]; readonly brief?: boolean }
/** Core's words for a change after the card's name, a gain as what happened ("Gains haste" → "gained haste"); null for words with no verb. */
function happened(text: string): string | null {
  const PAST: Record<string, string> = { gain: 'gained', lose: 'lost', become: 'became' };
  const said = lower(text).replace(/^([+\u2212-]\d)/, 'got $1').replace(/(^|, )(gain|lose|become)s? (?![^\u201c]*\u201d)/g, (_, at: string, verb: string) => `${at}${PAST[verb]} `);
  return said !== lower(text) || /^(is|are|has|have|isn’t|aren’t|can’t) /.test(said) ? said : null;
}
/** What these effects did to permanents, for how long: one phrase for all that the same cards got
 * ("creatures you control got +3/+3 and gained trample this turn"). A new controller is core's own event. */
function gained(made: readonly VisibleEffect[], by: number, view: View): Given[] {
  const changed = made.filter((e) => ((e.kind === 'continuous' && e.mark.icon !== 'link') || isRegeneration(e)) && e.cards?.length);
  // Core says which of these cards don't have a keyword it gives, as when they can't have it: those are left out.
  const got = changed.map((e) => ({ ...e, cards: e.cards!.filter((c) => !e.unmet_on?.some((u) => u.object === c)) })).filter((e) => e.cards.length && !(e.unmet && !e.unmet_on?.length));
  return grouped(got, (e) => [[...e.cards].sort(), e.duration]).flatMap((same): Given[] => {
    const cards = view.objects.filter((o) => same[0]!.cards.includes(o.handle)), only = cards.length === 1 ? cards[0]! : null;
    if (!cards.length) return [];
    const past = same.map((e) => isRegeneration(e) ? 'will regenerate' : happened(effectWords(e))), lasts = same[0]!.duration.duration === 'indefinite' ? '' : ` ${effectDuration(same[0]!, effectNames(view)).inline}`;
    const does = `${past.every((p) => p !== null) ? ` ${past.join(' and ')}` : `: ${same.map((e) => (cards.some((o) => o.names?.some((n) => e.text.startsWith(n))) ? effectWords(e) : lower(effectWords(e)))).join(', ')}`}${lasts}`;
    const names: LogPart[] = only ? [...(holder(only) === by ? [] : whoseIs(view, holder(only))), { object: only }] : list(cards);
    const parts = [...names, does];
    return [only ? { parts, phrase: parts, cards } : { parts, phrase: [all(cards, view), does], cards, brief: true }];
  });
}
/** What these effects give or forbid players, for how long ("You have hexproof this turn"). */
function rules(made: readonly VisibleEffect[], view: View): Given[] {
  const names = effectNames(view);
  return playerRules(made, names).map(({ players: whom, every, does, lasts }) => {
    const parts: LogPart[] = [...(every ? ['Players'] : whom.flatMap((p, i): LogPart[] => [...(i ? [i === whom.length - 1 ? ' and ' : ', '] : []), p === view.viewer ? names.player(p) : { word: names.player(p), player: p }])),
      ` ${does} ${lasts}`];
    return { parts, phrase: parts.map((p, i) => (!i && typeof p === 'string' ? lower(p) : p)) };
  });
}
const idOf = (p: LogPart) => (typeof p !== 'object' ? null : 'object' in p ? p.object.oracle_id ?? null : 'oracle_id' in p ? p.oracle_id : null);

/** Whose a card is: who controls it on the battlefield, else its owner. */
const holder = (o: VisibleObject) => (o.zone.zone === 'battlefield' ? o.controller : o.owner);
const whoseIs = (view: View, player: number): LogPart[] => (player === view.viewer ? ['your '] : [{ word: seatOwns(view, player), player }, ' ']);
/** What these rows' targets are in this view, or were when `last` seen. */
export function aimsOf(rows: readonly StackRow[], view: View, name: LogStepViews['name'], last: Aimed): Aimed {
  const aims = new Map<string, readonly [readonly LogPart[], LogPart]>();
  const keep = ({ announced }: StackRow['targets'][number], now: readonly [readonly LogPart[], LogPart] | undefined) => {
    const aim = now ?? last.get(announced);
    if (aim) aims.set(announced, aim);
  };
  for (const row of rows) {
    for (const t of [...row.targets, ...(row.entity_targets ?? []).flatMap((e) => (e.entity === 'player' ? [] : [e.object]))]) {
      const o = t.current ? view.objects.find((x) => x.handle === t.current) : undefined;
      keep(t, o && [whoseIs(view, holder(o)), { object: o }]);
    }
    for (const t of row.stack_targets ?? []) {
      const at = t.current ? view.stack.find((r) => r.handle === t.current) : undefined;
      keep(t, at && [whoseIs(view, at.controller), name(at, view) ?? 'ability']);
    }
  }
  return aims;
}

/** Each spell or ability whose targets another changed (CR 115.7): what it targets now. */
export function retargets(before: View, view: View, name: LogStepViews['name']): { readonly player: number; readonly parts: LogPart[] }[] {
  return view.stack.flatMap((row) => {
    const was = row.cast_complete && row.handle ? before.stack.find((r) => r.handle === row.handle && r.cast_complete) : undefined;
    if (!was) return [];
    const aims = aimsOf([row], view, name, new Map());
    const now = [...['targets', 'stack_targets'] as const].flatMap((list) => (row[list] ?? []).flatMap((t, i): LogPart[][] => {
      const [whose, what] = aims.get(t.announced) ?? [];
      return was[list]?.[i]?.announced !== t.announced && what ? [[...whose!, what]] : [];
    }));
    const players = (r: StackRow) => [...r.player_targets ?? [], ...(r.entity_targets ?? []).flatMap((t) => (t.entity === 'player' ? [t.player] : []))], old = players(was);
    for (const p of players(row)) if (!old.includes(p)) now.push([seatWords(view, p)]);
    for (const [i, t] of (row.entity_targets ?? []).entries()) {
      const prior = was.entity_targets?.[i], aim = t.entity === 'player' ? undefined : aims.get(t.object.announced);
      if (t.entity !== 'player' && aim && (prior?.entity === 'player' || prior?.object.announced !== t.object.announced)) now.push([...aim[0], aim[1]]);
    }
    return now.length ? [{ player: row.controller, parts: [name(row, view) ?? 'An ability', ' now targets ', ...now.flatMap((t, i) => [...(i ? [', '] : []), ...t])] }] : [];
  });
}

/** A stack row's targets in order with their shares of a divided amount
 * (CR 601.2d) and the chosen modes each is for, as the table words them
 * (live-stack `targetsOf`, `modesOf`). */
function targeted(row: StackRow, { name, aimed, view }: LogStepViews, before: View, fizzled: boolean): { readonly parts: LogPart[]; readonly object?: VisibleObject; readonly gone?: readonly LogPart[]; readonly modes: readonly number[] }[] {
  const seenAt = aimsOf([row], before, name, aimed), note = (t: StackRow['targets'][number]) => (t.legal === false ? [' (illegal)'] : []);
  // What it was, for one that left before this resolved, or as it did (CR 608.2b).
  const left = (t: StackRow['targets'][number], unseen: string) => {
    const [whose, what] = seenAt.get(t.announced) ?? [];
    return { parts: what ? [...whose!, what, ' (gone)'] : [unseen], gone: what ? [what] : [] };
  };
  const object = (t: StackRow['targets'][number]) => {
    const o = t.current ? before.objects.find((x) => x.handle === t.current) : undefined;
    if (!o || (fizzled && !view.objects.some((x) => x.handle === o.handle))) return left(t, 'a target that is gone');
    return { parts: [...whoseIs(before, holder(o)), { object: o }, ...note(t)], object: o };
  };
  const player = (p: number) => ({ parts: [seatWords(before, p)] });
  const onStack = (t: StackRow['targets'][number]) => {
    const target = t.current ? before.stack.find((r) => r.handle === t.current) : undefined;
    if (!target || (fizzled && !view.stack.some((r) => r.handle === target.handle))) return left(t, 'a stack target that is gone');
    return { parts: [...whoseIs(before, target.controller), name(target, before) ?? 'ability', ...note(t)] };
  };
  const lists = { targets: row.targets.map(object), player_targets: (row.player_targets ?? []).map(player), stack_targets: (row.stack_targets ?? []).map(onStack),
    entity_targets: (row.entity_targets ?? []).map((t) => (t.entity === 'player' ? player(t.player) : object(t.object))) };
  return (['targets', 'player_targets', 'stack_targets', 'entity_targets'] as const).flatMap((list) => lists[list].map((t: { readonly parts: LogPart[]; readonly object?: VisibleObject; readonly gone?: readonly LogPart[] }, index) => ({ ...t,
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
  if (did?.hits || did?.what === 'prevented' || did?.what === 'day_night') return entry;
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

/** What pointing at a line lights: its cards on the battlefield and the seats
 * its life or damage changed, an opened line's all together. */
export function lit(entry: LogEntry, here: ReadonlySet<string>): { readonly cards: readonly string[]; readonly seats: readonly string[] } {
  const all = [entry, ...entry.details ?? []];
  const cards = all.flatMap(({ did }) => [...did?.cards ?? [], ...(did?.hits ?? []).flatMap((h) => (typeof h.to === 'number' ? [] : [h.to]))].flatMap((c) => (seen(c) && here.has(c.handle) ? [c.handle] : [])));
  const seats = all.flatMap(({ did, player }) => [...(did?.what === 'life' ? [player] : []), ...(did?.hits ?? []).flatMap((h) => (typeof h.to === 'number' ? [h.to] : []))]);
  return { cards: [...new Set([...entry.lights ?? [], ...cards])], seats: [...new Set(seats.map(seatHandle))] };
}
