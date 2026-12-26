import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import { ended, eventAt, ZONE_WORDS, type Lines, type ZoneName } from './live-log-drafts.ts';
import { seatWords, type LogPart, type VisibleObject } from './log-lines.ts';
import { triggerTitle, namedApart, sourceOracle, type View } from './live-printings.ts';
import { lastSize, oncePerMove } from './live-stack.ts';

type Moved = Extract<VisibleTableEvent, { kind: 'moved' }>;
export type Pushed = Extract<VisibleTableEvent, { kind: 'pushed' }>;
export type Departed = Extract<VisibleTableEvent, { kind: 'departed' }>;
export type PreviousStack = ReadonlyMap<string, View['stack'][number]>;
export type StackIdentity = View['stack'][number] | Pushed;

const OUTCOME_WORDS: Record<Exclude<Departed['outcome']['result'], 'withdrawn'>, string> = { resolved: 'resolved', countered: 'countered', fizzled: 'fizzled', removed: 'left the stack' };

/** CR 113.7a: the source can be gone by the time its ability resolves. */
export function stackName(entry: StackIdentity | undefined, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>): LogPart | undefined {
  const row = entry?.ability ?? entry?.triggered;
  const title = triggerTitle(entry?.triggered);
  if (title) return title;
  const handle = entry?.spell ?? row?.source?.current ?? row?.source?.announced;
  const object = handle ? now.get(handle) ?? was.get(handle) : undefined;
  // A printed ability keeps the card it was activated from (CR 113.7a); a
  // face-down source the row names was revealed as it left (CR 708.9).
  const oracle = sourceOracle(row);
  const apart = object && (object.face_down || entry?.ability?.ability.ability === 'printed') && namedApart(object, oracle);
  if (object && !apart) return { object };
  if (oracle) return { oracle_id: oracle, ...(row?.text ? { shows: { says: row.text } } : {}) };
  if (row?.source_name) return row.source_name;
  const trigger = entry?.triggered?.ability;
  return trigger?.origin === 'emblem' ? trigger.label : undefined;
}

/** An emblem's trigger by its emblem, never by its text (CR 114): the emblem's own name, or the card that made it and "emblem" after it. */
function emblemOf(label: string, view: View): readonly [LogPart, string] {
  const emblem = view.emblems?.find((e) => e.abilities.includes(label));
  return emblem?.name ? [emblem.name, ''] : emblem?.creator ? [{ oracle_id: emblem.creator, shows: { says: label } }, ' emblem'] : ['Emblem', ''];
}

/** CR 707.5: what a permanent that enters as a copy copied. One an effect made a copy since has a line for that. */
export const copying = (to: VisibleObject | undefined, events: readonly VisibleTableEvent[]): LogPart[] => (to?.copied_oracle_id && to.oracle_id && !to.token && !to.face_down
  && !events.some((e) => e.kind === 'became_copy' && e.object === to.handle) ? [' as a copy of ', { oracle_id: to.copied_oracle_id, ...(to.names ? { shows: to.names } : {}) }] : []);

/** A row's name from the one view it was in. */
export const rowName = (row: StackIdentity, view: View) => { const objects = new Map(view.objects.map((o) => [o.handle, o])); return stackName(row, objects, objects); };

/** The players core names on a trigger's stack row, as that row words them, so triggers about different players read apart.
 * With `find`, the objects it names too, but its own source, which the line starts with. */
const reads = (entry: StackIdentity, view: View, find?: (handle: string) => VisibleObject | undefined): LogPart[] => oncePerMove(entry.event_reads, (handle) => !!find?.(handle)).flatMap((read): LogPart[] => {
  if (read.kind === 'player') return [`\u00a0· ${read.label}: ${seatWords(view, read.player)}`];
  const source = entry.triggered?.source;
  if (read.kind !== 'object' || read.object === source?.current || read.object === source?.announced) return [];
  const seen = find?.(read.object);
  // CR 608.2h: one no view named goes by what it was, a face-down one too (CR 708.9).
  const was = find && (!seen || seen.face_down) ? read.was : null;
  const oracle = was ? was.oracle_id : seen?.oracle_id;
  // The card its own source became as it died has another handle (CR 400.7), and is not the card it was a copy of.
  const itself = read.role === 'zone_change_successor' && oracle === (find?.(source?.announced ?? '')?.oracle_id || entry.triggered?.oracle_id);
  const object = was ? was.oracle_id ? { oracle_id: was.oracle_id, shows: [was.name] } : was.name : seen && { object: seen };
  return object && !itself ? [`\u00a0· ${read.label}: `, object, ...read.was && lastSize(read.was) ? [lastSize(read.was)] : []] : [];
});

function abilityLine(lines: Lines, view: View, entry: StackIdentity, name: LogPart | undefined, find: (handle: string) => VisibleObject | undefined, turn?: number): void {
  const trigger = entry.triggered?.ability, about = reads(entry, view, trigger && !entry.copy ? find : undefined);
  const emblem = trigger?.origin === 'emblem' ? emblemOf(trigger.label, view) : null, called = emblem?.[0] ?? name;
  if (entry.handle && called) lines.called.set(entry.handle, called);
  if (entry.copy || entry.ability) lines.add(entry.controller, [entry.copy ? 'Copied ' : 'Activated ', called ?? 'an ability', ...(emblem?.[1] ? [emblem[1]] : []), ...paidX(entry), ...about], {}, turn).pushes = entry.handle ?? undefined;
  else if (trigger?.origin === 'emblem' && emblem) lines.add(entry.controller, [emblem[0], `${emblem[1]} triggered — ${trigger.label}`, ...about], {}, turn);
  else if (trigger?.origin === 'room' || trigger?.origin === 'rule') lines.add(entry.controller, [called ?? 'An ability', ` triggered — ${trigger.label}`, ...about], {}, turn);
  else if (trigger) lines.add(entry.controller, [name ?? 'An ability', ' triggered', ...about], {}, turn);
}

/** CR 608.2a–b, 701.6a. A push and its departure can both fall between
 * views. A withdrawal never completed announcement (CR 734.1). Answers the
 * objects these lines account for: each spell, and the card a spell this
 * view never showed on the stack became. */
export function departures(lines: Lines, view: View, prior: PreviousStack, events: readonly VisibleTableEvent[], was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, casting: Record<string, ZoneName | null>): Set<string> {
  const named = new Set<string>();
  const pushes = new Map<string, { entry: Pushed; at: number }>();
  // An ability keeps the name it went on the stack under, though its source turned over since.
  const nameOf = (entry: StackIdentity | undefined) => lines.called.get(entry?.handle ?? '') ?? (entry?.spell ? stackName(entry, was, now) : stackName(entry, now, was));
  for (const [i, e] of events.entries()) {
    if (e.kind === 'pushed') pushes.set(e.handle, { entry: e, at: i });
    if (e.kind !== 'departed') continue;
    const previous = prior.get(e.handle);
    const push = pushes.get(e.handle);
    const entry = previous ?? push?.entry;
    if (!entry) continue;
    if (e.outcome.result === 'withdrawn') {
      // CR 603.3c: a trigger that lists modes leaves the stack when none is chosen.
      lines.at = i;
      if (entry.triggered?.text?.includes('\n•')) lines.add(entry.controller, [nameOf(entry) ?? 'An ability', ' triggered: chose no mode']);
      continue;
    }
    // Only a concession interrupts paying (CR 104.3a, 704.3): what it cut short was never cast or activated (CR 601.2i, 800.4a).
    const quit = (player: number | undefined) => view.players.some((p) => p.player === player && p.lost === 'conceded');
    if (previous && !previous.cast_complete && e.outcome.result === 'removed' && (quit(entry.controller) || quit(was.get(entry.spell ?? '')?.owner))) { if (entry.spell) named.add(entry.spell); continue; }
    const became = entry.spell && !previous ? ended(events, e.successor, now) : undefined;
    const name = became ? { object: became } : nameOf(entry);
    // A copy made and gone between views was never seen.
    if (entry.spell && !name) continue;
    if (entry.spell) named.add(entry.spell);
    if (!previous?.cast_complete) {
      // An incomplete row in the previous view was already pushed there.
      lines.at = push?.at ?? -1;
      const object = became ?? (entry.spell ? was.get(entry.spell) : undefined);
      if (became) named.add(became.handle);
      if (!entry.spell) abilityLine(lines, view, entry, name, (h) => now.get(h) ?? was.get(h));
      else if (object && !entry.copy) cast(lines, entry, object, casting[entry.spell] ?? events.find((m): m is Moved => m.kind === 'moved' && m.successor === entry.spell)?.from.zone ?? null);
    }
    lines.at = i;
    const word = { word: OUTCOME_WORDS[e.outcome.result], player: entry.controller };
    // CR 702.34a: a card that leaves the stack for exile, not its graveyard, says so.
    const to = e.outcome.result === 'removed' && e.destination ? [` for ${ZONE_WORDS[e.destination.zone]}`]
      : entry.spell && !entry.copy && e.destination?.zone === 'exile' ? [', then exiled'] : entry.spell && e.successor ? copying(now.get(e.successor), events) : [];
    const by = e.outcome.result === 'countered'
      ? [' by ', nameOf(prior.get(e.outcome.by) ?? pushes.get(e.outcome.by)?.entry) ?? 'An ability'] : [];
    const lights = [e.successor, ...(previous?.targets ?? []).map((t) => (t.entity === 'object' ? t.object.current : null))].flatMap((h) => (h && now.has(h) ? [h] : []));
    // A card's ability or copy reads as one, as its Resolve button names it, so it is not read as the card itself resolving.
    const rule = entry.triggered?.ability, emblem = rule?.origin === 'emblem' ? emblemOf(rule.label, view) : null;
    const namedTrigger = emblem || rule?.origin === 'room' || rule?.origin === 'rule';
    const kind = namedTrigger ? `${emblem?.[1] ?? ''} trigger${entry.copy ? ' copy' : ''}` : name && typeof name !== 'string' ? `${entry.ability ? ' ability' : entry.triggered ? ' trigger' : ''}${entry.copy ? ' copy' : ''}` : '';
    const what = e.outcome.result === 'countered' ? { did: { what: 'countered' as const, cards: name && typeof name !== 'string' && 'object' in name ? [name.object] : [] } } : {};
    lines.add(entry.controller, [emblem?.[0] ?? name ?? 'An ability', `${kind} `, word, ...by, ...to, ...reads(entry, view)], { ...(lights.length ? { lights } : {}), ...what, resolved: entry.spell && e.outcome.result === 'resolved' ? e.handle : undefined }).departs = e.handle;
  }
  lines.at = undefined;
  return named;
}

export function cast(lines: Lines, entry: StackIdentity, object: VisibleObject, source: ZoneName | null): void {
  const permission = 'permission_oracle_id' in entry ? entry.permission_oracle_id : null;
  const via = permission ? [' (', { oracle_id: permission }, ')'] : [];
  lines.add(entry.controller, ['Cast ', ...(object.copied_oracle_id ? ['a copy of '] : []), { object }, ...(source && source !== 'hand' ? [` from ${ZONE_WORDS[source]}`] : []), ...via, ...paidX(entry), ...chosenCosts(lines, entry)], { cast: entry.handle ?? object.handle }, lines.latest()).pushes = entry.handle ?? undefined;
}

/** CR 107.3a: the X a spell or ability was put on the stack with, as its stack row shows it; only on the Cast or Activated line. */
const paidX = (entry: StackIdentity): LogPart[] => ('x' in entry && entry.x != null ? [`\u00a0· X = ${entry.x}`] : []);

/** CR 601.2b: what a spell was cast for, such as kicker or overload, once each with how often, and whom a gift was promised
 * (CR 702.174a). What a cost took reads under the line, so one with no mana goes by its name, and with no name has only that. */
function chosenCosts(lines: Lines, entry: StackIdentity): LogPart[] {
  return ('declared' in entry ? entry.declared ?? [] : []).flatMap(({ label, times, mana, player }): LogPart[] => {
    if (player != null) return ['\u00a0· promised ', lines.seat(player), ` ${label.replace(/^Gift /, '')}`];
    const [name, took] = label.includes('{') ? [label, ''] : label.split(' — ');
    return mana || label.includes('{') || took ? [`\u00a0· ${name}${times > 1 ? ` ×${times}` : ''}`] : [];
  });
}

/** Activated and triggered abilities once they are on the stack (CR 602.2, 603.3). */
export function abilities(lines: Lines, prior: PreviousStack, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const entry of view.stack) {
    if (!entry.handle || entry.spell || !entry.cast_complete || prior.get(entry.handle)?.cast_complete) continue;
    lines.at = eventAt(events, (e) => e.kind === 'pushed' && e.handle === entry.handle) ?? -1;
    abilityLine(lines, view, entry, stackName(entry, was, now), (h) => now.get(h) ?? was.get(h), lines.latest());
  }
}
