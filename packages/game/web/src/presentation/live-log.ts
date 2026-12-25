import { sampleRound } from './rounds.ts';
import type { Observation, VisibleTableEvent } from '@multiverse/game-server-sdk';
import { aimsOf, fileLines, missed, retargets, type Aimed, type OpenResolution } from './live-log-details.ts';
import { Lines, turnOf, type Offer, type ZoneName } from './live-log-drafts.ts';
import { answered, attached, chosen, combat, copied, counted, damaged, marked, kept, keyworded, manaAdded, opening, phased, scheduled, piled, choices, handed, looked, placed, players, prevented, revealed, rolls, searched, stayed, tapped, topped, turned, uncountered } from './live-log-events.ts';
import { accountHidden, emitMoves, pairMoves } from './live-log-moves.ts';
import { abilities, departures, rowName } from './live-log-stack.ts';
import type { View } from './live-printings.ts';
import { alike, type LogEntry, type LogPart } from './log-lines.ts';

/* The live table's log, read from the committed views this page saw. The wire
 * carries no event log (PermittedView), so each line is the difference between
 * two consecutive permitted views: only what this seat may see, and only since
 * the page opened the table. A card that changes zones is a new object with a
 * new handle (CR 400.7), so a move pairs the card that left with the one that
 * arrived by Oracle identity and owner. Another player's hidden hand and
 * library are counts only: their draws are a number, never a card. */

/** A committed view, the stream cursor it was published at and the table
 * events it carried; none when they are unknown (a resume read, or a reader
 * the host's recent entries left behind). */
export interface LogStep { readonly cursor: string; readonly observation: Observation; readonly events?: readonly VisibleTableEvent[] }

export type ShownTurns = Readonly<Record<number, { readonly owner: number; readonly round: number }>>;

export interface LiveLog {
  readonly rounds?: ReturnType<typeof sampleRound>;
  /** The match and seat the log belongs to. */
  readonly scope: string;
  readonly cursor: string | null;
  readonly view: View | null;
  /** The turn the log starts in when the table opened after the opening. */
  readonly since: number | null;
  /** The newest coin or die result logged (ids are game-monotonic). */
  readonly rolled: number;
  /** Spells still being cast, by object handle: the zone each came from. */
  readonly casting: Readonly<Record<string, ZoneName | null>>;
  /** Abilities on the stack, by the name their own line gave them, or the first view that showed them. */
  readonly called: ReadonlyMap<string, LogPart>;
  /** What the stack's targets were when last seen: one can be gone before its spell resolves. */
  readonly aimed: Aimed;
  /** Each turn's owner and round, as core's events and the views showed them. */
  readonly turns: ShownTurns;
  readonly entries: readonly LogEntry[];
  /** Who an effect made win, and the printed card it came from where it has one (CR 104.2b), at core's event. */
  readonly won?: { readonly player: number; readonly oracle_id: string | null };
  /** The resolution core paused, for a choice. */
  readonly open: OpenResolution | null;
  /** This seat's open "you may", by its buttons' words. */
  readonly offer: Offer;
  /** What can still be taken back, until a player has priority: the cast or activation being announced (its `handle`),
   * from its first view, or a mana ability (null). Each step since has the log before it and core's events in it. */
  readonly begun: { readonly handle: string | null; readonly steps: readonly { readonly log: LiveLog; readonly events: readonly VisibleTableEvent[] }[] } | null;
}

const offerOf = ({ decision, decision_context: context, view }: Observation): Offer =>
  ({ ...Object.fromEntries((decision?.candidates ?? []).flatMap((c, i) => (c.candidate === 'flag' ? [[c.flag, context?.candidates?.[i]?.text]] : []))),
    ...(decision?.reason?.reason !== 'search_library' ? {} : !decision.candidates.length ? { search: 'empty' } : decision.shape.shape === 'pick' && decision.shape.slots.every((slot) => slot.min === 0)
      ? { search: 'open', outside: decision.candidates.flatMap((c) => (c.candidate === 'object' && view.objects.some((o) => o.handle === c.object && o.zone.zone !== 'library') ? [c.object] : [])) } : {}) });

/** Re-inserts `seat:` handover lines from `previous` into a rebuilt log: right after
 * the entry each stood after before (by key), falling back to its turn only if that entry is gone. */
export function restoreSeatEntries(rebuilt: LiveLog, previous: LiveLog | null): LiveLog {
  const prev = previous?.entries ?? [];
  if (!prev.some(e => e.key.startsWith('seat:'))) return rebuilt;
  const entries = [...rebuilt.entries];
  for (let i = 0; i < prev.length; i++) {
    const entry = prev[i]!;
    if (!entry.key.startsWith('seat:') || entries.some(r => r.key === entry.key)) continue;
    const anchor = prev[i - 1]?.key;
    const afterAnchor = anchor ? entries.findIndex(r => r.key === anchor) : -1;
    const at = afterAnchor >= 0 ? afterAnchor : entries.findLastIndex(r => r.turn <= entry.turn);
    entries.splice(at + 1, 0, entry);
  }
  return { ...rebuilt, entries };
}

/** The newest lines a long game keeps. */
const MAX_ENTRIES = 3000;

/** Adds every committed view after the log's cursor. A view at or before it
 * (a page already read) adds nothing; another match or seat starts a new log.
 * A view without events (a gap) can span any number of moves, so none is
 * read from it (`advance`). */
export function observeLog(log: LiveLog | null, scope: string, steps: readonly LogStep[]): LiveLog {
  let next: LiveLog = log?.scope === scope ? log : { scope, cursor: null, view: null, since: null, rolled: -1, casting: {}, called: new Map(), aimed: new Map(), turns: {}, entries: [], open: null, offer: {}, begun: null };
  for (const { cursor, observation, events } of steps) {
    if (next.cursor !== null && BigInt(cursor) <= BigInt(next.cursor)) continue;
    const { view } = observation, prior: LiveLog = { ...next, begun: null }, held = (events && next.begun) || null;
    // CR 734.1: a cancelled one reads as one step from where it began, so
    // what it sacrificed and got back is no line, and what it keeps is one.
    // So does a mana ability's (CR 605.3a), which core sends no event for: a card
    // stands again under a handle it had left, where a real return gets a new one.
    const stands = (handle: string | null | undefined, at: View | null) => !!handle && !!at?.objects.some((o) => o.handle === handle);
    const from = !held ? -1 : events!.some((e) => e.kind === 'departed' && e.handle === held.handle && e.outcome.result === 'withdrawn') ? 0
      : held.steps.findIndex((step) => step.events.some((e) => e.kind === 'moved' && stands(e.previous, view) && !stands(e.previous, prior.view)));
    const step = from < 0 ? { log: prior, events: events ?? [] }
      : { log: held!.steps[from]!.log, events: [...held!.steps.slice(from).flatMap((s) => s.events), ...events!].filter((e) => e.kind !== 'moved' || !stands(e.previous, view)) };
    const steps = [...(held?.steps.slice(0, from < 0 ? undefined : from) ?? []), step];
    const announcing = view.stack.find((row) => row.handle && !row.cast_complete)?.handle;
    const read = { ...advance(step.log, cursor, view, events && step.events), offer: offerOf(observation) };
    next = { ...read, begun: announcing ? { handle: announcing, steps: held?.handle === announcing ? steps : [{ log: read, events: [] }] }
      : events && view.priority == null ? { handle: null, steps: held && held.handle === null ? steps : [step] } : null };
  }
  return next;
}

const castingIn = (view: View): LiveLog['casting'] =>
  Object.fromEntries(view.stack.flatMap((entry) => entry.spell && !entry.cast_complete ? [[entry.spell, null]] : []));
const newestRoll = (view: View) => Math.max(-1, ...(view.random_outcomes ?? []).map((outcome) => outcome.id));

/** What a gap's two views show moving or changing sides: objects outside the library and the stack. */
const whereabouts = (v: View) => JSON.stringify([v.objects.flatMap((o) => (o.zone.zone === 'library' ? [] : [[o.handle, o.zone, o.controller]])), v.stack.map((s) => s.handle)]);

function advance(log: LiveLog, cursor: string, view: View, sent: readonly VisibleTableEvent[] | undefined): LiveLog {
  const before = log.view, events = sent ?? [];
  const lines = new Lines(turnOf(view), before && !before.setup ? before.turn.number : turnOf(view), view, events, before, log.open, log.called);
  let { since, rolled, casting } = log;
  if (!before) {
    // The opening is cumulative, so a view in it replays it whole; a view
    // after it starts the log at its turn.
    since = view.setup ? null : view.turn.number;
    rolled = newestRoll(view);
    casting = castingIn(view);
    if (view.setup) opening(lines, null, view, []);
  } else {
    if (before.setup || view.setup) opening(lines, before, view, events);
    // Hands are reshuffled and redrawn during the opening: only its result counts.
    if (!before.setup && !view.setup && sent) casting = table(lines, before, view, casting, events, log.offer);
    else if (!before.setup && !view.setup) {
      // A gap: core's events never arrived, so two views alone could pair
      // any cards as moves. Name none; say once that plays are missing, and
      // keep what counts and ids show (life, shuffles, rolls, votes).
      casting = castingIn(view);
      if (whereabouts(before) !== whereabouts(view)) lines.add(before.active ?? view.active ?? view.viewer, ['Some plays aren\'t listed']);
      players(lines, before, view, events);
    }
    rolled = rolls(lines, view, rolled);
    // CR 701.38a: a vote grows by one public ballot per voter. A resume
    // can add several ballots, even across votes with the same options.
    // They read before what they decided, when its object is known by its card.
    const rows = [...before.stack, ...view.stack], held = [log.open?.handle, ...events.map((e) => (e.kind === 'resolving' ? e.handle : null))];
    for (const vote of view.votes ?? []) {
      const prior = before.votes?.find((v) => v.id === vote.id)?.ballots?.length ?? 0;
      for (const { voter, choice } of vote.ballots?.slice(prior) ?? []) {
        const option = vote.options[choice];
        if (option === undefined) continue;
        const source = vote.source.oracle_id;
        const of = new Set(source ? held.filter((h) => { const row = rows.find((r) => h && r.handle === h), name = row && rowName(row, before.stack.includes(row) ? before : view);
          return name && typeof name !== 'string' && ('object' in name ? name.object.oracle_id : 'oracle_id' in name && name.oracle_id) === source; }) : []);
        const first = of.size === 1 ? lines.causes.indexOf(`r:${[...of][0]!}`) : -1;
        lines.at = first < 0 ? undefined : first - .5;
        lines.add(voter, [`Voted for ${option}`, ...(source ? [' on ', { oracle_id: source }] : [])], { did: { what: 'voted', phrase: [option] } }, vote.turn);
      }
      lines.at = undefined;
    }
  }
  const name = (row: View['stack'][number], at: View) => lines.called.get(row.handle ?? '') ?? rowName(row, at);
  const placed = lines.build(cursor), filed = sent && before ? fileLines(log.entries, log.open, placed, { cursor, before, view, events, causes: lines.causes, name, aimed: log.aimed })
    : { entries: placed.length ? [...log.entries, ...placed.map((p) => p.entry).reduce(alike, [])] : log.entries, open: missed(log.open, view) };
  const win = events.flatMap((e) => (e.kind === 'game_won' ? [{ player: e.player, oracle_id: e.oracle_id ?? null }] : [])).at(-1) ?? log.won;
  const entries = filed.entries.length > MAX_ENTRIES ? filed.entries.slice(-MAX_ENTRIES) : filed.entries;
  const began = Object.fromEntries(events.flatMap((e) => (e.kind === 'turn_began' ? [[e.number, { owner: e.player, round: e.round }]] : [])));
  const turns = view.setup ? log.turns : { ...log.turns, ...began, [view.turn.number]: { owner: view.turn_owner, round: view.turn.round } };
  const called = new Map(view.stack.flatMap((row) => {
    const name = row.handle && !row.spell && row.cast_complete ? lines.called.get(row.handle) ?? rowName(row, view) : undefined;
    return name ? [[row.handle!, name] as const] : [];
  }));
  return { rounds: sampleRound(log, cursor, view, sent, placed), ...(win ? { won: win } : {}), scope: log.scope, cursor, view, since, rolled, casting, called, aimed: aimsOf(view.stack, view, name, log.aimed), turns, entries, open: filed.open, offer: {}, begun: null };
}

/** What changed on the table between two views of the game. */
function table(lines: Lines, before: View, view: View, wasCasting: LiveLog['casting'], events: readonly VisibleTableEvent[], offer: Offer): LiveLog['casting'] {
  const casting = { ...wasCasting };
  const { was, now, moves, through, source, spellEntry, copy } = pairMoves(lines, before, view, events);
  const priorStack = new Map(before.stack.flatMap((entry) => entry.handle ? [[entry.handle, entry] as const] : []));
  const departed = departures(lines, view, priorStack, events, was, now, casting);
  const { destination, unseen, landDrop, elsewhere } = accountHidden(lines, before, view, moves, departed, copy, events, was);
  emitMoves(lines, before, view, was, now, moves, through, source, departed, destination, unseen, casting, events, spellEntry, copy, landDrop, elsewhere);
  abilities(lines, priorStack, view, was, now, events);
  counted(lines, was, now, events);
  damaged(lines, view, was, now, events);
  phased(lines, was, now, events);
  scheduled(lines, was, now, events);
  copied(lines, was, now, events);
  turned(lines, was, now, events);
  marked(lines, was, now, events);
  chosen(lines, view, was, events);
  lines.at = undefined;
  revealed(lines, before, view, events);
  looked(lines, view, events);
  piled(lines, events);
  choices(lines, view, events);
  answered(lines, view, events, offer);
  combat(lines, before, view, was, now, events);
  handed(lines, view, was, events);
  placed(lines, view, events);
  keyworded(lines, before, view, was, now, events);
  tapped(lines, before, view, was, now, events);
  stayed(lines, was, now, events);
  prevented(lines, view, was, now, events);
  kept(lines, was, now, events);
  manaAdded(lines, view, was, now, events);
  players(lines, before, view, events);
  topped(lines, view, events);
  searched(lines, view, events, offer);
  for (const { player, parts } of retargets(before, view, (row, at) => lines.called.get(row.handle ?? '') ?? rowName(row, at))) lines.add(player, parts);
  attached(lines, before, view, was, now, events);
  uncountered(lines, before, view, events, (row, at) => lines.called.get(row.handle ?? '') ?? rowName(row, at));
  lines.at = undefined;
  return casting;
}
