import { counterName } from './counter-name.ts';
import type { Observation, VisibleTableEvent } from '@multiverse/game-server-sdk';
import type { PlayLogCard, PlayLogCounts, PlayLogLine, PlayLogPart, PlayLogRun, PlayLogTurn } from '@multiverse/game-ui';
import { facePair, rollLine } from '@multiverse/game-ui/badges';
import type { PresentationArtifact } from '../../../generated/presentation.d.ts';
import { revealsIn } from './reveal-feed.ts';
import { fileLines, lit, missed, type OpenResolution, type Placed } from './live-log-details.ts';
import { causesOf, madeBy, type Resolving, type Under } from './log-causes.ts';
import { alike, amount, cardKey, cardPart, isType, list, lower, plural, sameCard, seatOwns, seatWords, shape, type Card, type Did, type LogEntry, type LogPart, type VisibleObject } from './log-lines.ts';
import { COLOR_WORDS, faceOf, namedApart, printedCards, printedFaces, textOnlyImages, seatHandle, seatTones, type CardImages, type TokenPrintings, type View } from './live-play.ts';

/* The live table's log, read from the committed views this page saw. The wire
 * carries no event log (PermittedView), so each line is the difference between
 * two consecutive permitted views: only what this seat may see, and only since
 * the page opened the table. A card that changes zones is a new object with a
 * new handle (CR 400.7), so a move pairs the card that left with the one that
 * arrived by Oracle identity and owner. Another player's hidden hand and
 * library are counts only: their draws are a number, never a card. */

type ZoneName = VisibleObject['zone']['zone'];

/** A committed view, the stream cursor it was published at and the table
 * events it carried; none when they are unknown (a resume read, or a reader
 * the host's recent entries left behind). */
export interface LogStep { readonly cursor: string; readonly observation: Observation; readonly events?: readonly VisibleTableEvent[] }

export interface LiveLog {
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
  /** Each turn's owner, as the views showed it. */
  readonly owners: Readonly<Record<number, number>>;
  readonly entries: readonly LogEntry[];
  /** The resolution core paused, for a choice. */
  readonly open: OpenResolution | null;
  /** This seat's open "you may", by its buttons' words. */
  readonly offer: Offer;
}
type Offer = { readonly [answer in 'accept' | 'decline']?: string | undefined };
const offerOf = ({ decision, decision_context: context }: Observation): Offer =>
  Object.fromEntries((decision?.candidates ?? []).flatMap((c, i) => (c.candidate === 'flag' ? [[c.flag, context?.candidates?.[i]?.text]] : [])));

/** The newest lines a long game keeps. */
const MAX_ENTRIES = 3000;

/** Adds every committed view after the log's cursor. A view at or before it
 * (a page already read) adds nothing; another match or seat starts a new log.
 * A view without events (a gap) can span any number of moves, so none is
 * read from it (`advance`). */
export function observeLog(log: LiveLog | null, scope: string, steps: readonly LogStep[]): LiveLog {
  let next: LiveLog = log?.scope === scope ? log : { scope, cursor: null, view: null, since: null, rolled: -1, casting: {}, called: new Map(), owners: {}, entries: [], open: null, offer: {} };
  for (const { cursor, observation, events } of steps) {
    if (next.cursor !== null && BigInt(cursor) <= BigInt(next.cursor)) continue;
    next = { ...advance(next, cursor, observation.view, events), offer: offerOf(observation) };
  }
  return next;
}

/** One view's lines, as drafts: a grouped line gains cards until it is built. */
interface Draft {
  readonly player: number;
  readonly turn: number;
  parts: LogPart[];
  extra: Omit<LogEntry, 'key' | 'turn' | 'player' | 'parts'>;
  /** `subject`: the cards lead and the verb follows ("A was exiled …"). */
  readonly group?: { readonly verb: string; readonly after: readonly LogPart[]; readonly objects: Card[]; rest: number; readonly drawn?: true; readonly subject?: true; readonly what?: Did['what'] | undefined };
  at: number | undefined;
  /** The stack object it reports leaving, or going on the stack. */
  departs?: string;
  pushes?: string | undefined;
  /** It spans several causes, so it nests under none. */
  flat?: boolean;
}
/** Parts with neighbouring text joined, so a line of few words has few parts. */
const joined = (parts: readonly LogPart[]): LogPart[] => parts.reduce((said: LogPart[], part) => {
  const last = said.at(-1);
  return typeof part === 'string' && typeof last === 'string' ? [...said.slice(0, -1), last + part] : [...said, part];
}, []);
class Lines {
  readonly drafts: Draft[] = [];
  readonly #groups = new Map<string, Draft>();
  /** The view's turn, and the turn of the view before it. One diff can span
   * cleanup and the next turn's untap, upkeep and draw; then a line belongs
   * to the earlier turn unless it is a draw, a land, a spell, combat or an
   * ability still on the stack, which pass `now`: no turn ends while the
   * stack holds anything (CR 500.2). */
  readonly now: number;
  readonly earlier: number;
  /** The index of core's event the next lines report, if one does. */
  at: number | undefined;
  /** What core says caused each event. */
  readonly causes: readonly (Under | null)[];
  /** Each event's stretch of one cause, resolution or keyword action: a group never spans two. */
  readonly #stretch: readonly number[];
  /** Moves from or to a hand or library: core may hide their order (CR 401.4, 402.3). */
  readonly #unordered: ReadonlySet<number>;
  readonly #apnap: (player: number) => number;
  readonly #apnapEarlier: (player: number) => number;
  /** Abilities by the name their own line gave them, this view's added. */
  readonly called: Map<string, LogPart>;
  constructor(now: number, earlier: number, view: View, events: readonly VisibleTableEvent[] = [], before: View | null = null, open: Resolving | null = null, called: LiveLog['called'] = new Map()) {
    this.now = now; this.earlier = earlier; this.called = new Map(called);
    // A line from the earlier turn orders from that turn's active player.
    this.#apnap = apnap(view);
    this.#apnapEarlier = before && earlier !== now ? apnap(before) : this.#apnap;
    const causes = this.causes = causesOf(events, open);
    const parts = (a: VisibleTableEvent) => a.kind === 'departed' || a.kind === 'resolving' || a.kind === 'keyword_action';
    let stretch = 0, cause: Under | null = null;
    this.#stretch = events.map((e, i) => {
      if (e.kind === 'batch') return stretch;
      if (causes[i] !== cause || (i > 0 && parts(events[i - 1]!))) stretch++;
      cause = causes[i]!;
      return stretch;
    });
    const hidden = ({ zone }: { readonly zone: ZoneName }) => zone === 'hand' || zone === 'library';
    this.#unordered = new Set(events.flatMap((e, i) => (e.kind === 'moved' && (hidden(e.from) || hidden(e.to)) ? [i] : [])));
  }
  add(player: number, parts: LogPart[], extra: Draft['extra'] = {}, turn = this.earlier): Draft {
    const draft = { player, turn, parts, extra, at: this.at };
    this.drafts.push(draft);
    return draft;
  }
  /** What the line at `at` nests under; one between two events goes with the later. */
  under(at: number | undefined): Under | null { return at === undefined ? null : this.causes[Math.ceil(at)] ?? null; }
  /** Its stretch of one cause. */
  part(at: number | undefined): number { return at === undefined ? -1 : this.#stretch[Math.ceil(at)] ?? -1; }
  /** What draws add up within: their cause, or where none is known their stretch. */
  whole(at: number): Under | number { return this.under(at) ?? this.part(at); }
  /** "Discarded A", then "Discarded 3: A, B, C" as more arrive in the same view;
   * with `subject`, "A was exiled", then "A, B were exiled". `rest`: cards
   * of the group this viewer can't name ("Put 3 …: A and 2 more"). */
  group(player: number, verb: string, object: Card, { after = [] as readonly LogPart[], drawn = false, subject = false, turn = this.earlier, rest = 0, what = undefined as Did['what'] | undefined, flat = false } = {}): void {
    const key = `${player}|${verb}|${after.map((p) => (typeof p === 'string' ? p : 'object' in p ? p.object.handle : JSON.stringify(p))).join('')}|${subject}|${turn}|${flat ? '' : this.part(this.at)}`;
    const found = this.#groups.get(key);
    // A group reads at its first card's event.
    if (found) { found.group!.objects.push(object); found.group!.rest += rest; if (this.at !== undefined && (found.at === undefined || this.at < found.at)) found.at = this.at; return; }
    const draft: Draft = { player, turn, parts: [], extra: {}, group: { verb, after, objects: [object], rest, ...(drawn ? { drawn: true as const } : {}), ...(subject ? { subject: true as const } : {}), what }, at: this.at, flat };
    this.#groups.set(key, draft);
    this.drafts.push(draft);
  }
  /** The lines at these events, taken out to be said as part of another: each one's words. */
  take(ats: ReadonlySet<number>): (readonly LogPart[])[] {
    const taken = this.drafts.filter((d) => d.at !== undefined && ats.has(d.at)).sort((a, b) => a.at! - b.at!);
    for (const draft of taken) this.drafts.splice(this.drafts.indexOf(draft), 1);
    return taken.map((d) => this.#said(d).parts);
  }
  #said({ group, parts, extra }: Draft): Pick<Draft, 'parts' | 'extra'> {
    if (!group) return { parts, extra };
    const n = group.objects.length + group.rest;
    const first = group.objects[0]!, alike = !group.rest && group.objects.every((o) => sameCard(o, first));
    return {
      parts: group.subject ? [...list(group.objects), n === 1 ? group.verb : group.verb.replace(/^ was /, ' were '), ...group.after]
        : n === 1 || alike ? [`${group.verb} `, ...list(group.objects), ...group.after]
        : [...joined([`${group.verb} ${n}`, ...group.after, ': ']), ...list(group.objects, group.rest)],
      extra: { ...(group.drawn ? { counts: { drawn: n } } : {}), ...(group.subject ? {} : { adds: true as const }),
        ...(group.what ? { did: { what: group.what, cards: group.objects, n, ...(group.subject ? { words: [group.verb, ...group.after] } : {}) } } : {}) },
    };
  }
  build(cursor: string): Placed[] {
    const entries = this.drafts.map((draft, i): LogEntry => {
      const { parts, extra } = this.#said(draft);
      // The opening's lines stay in it, even from the view after it ended.
      const opening = extra.mulligan || extra.kept !== undefined;
      return { key: `${cursor}.${i}`, turn: opening ? 0 : draft.turn, player: draft.player, parts, ...extra };
    });
    // Earlier turns first, then in core's event order; a line no event
    // reports keeps its place after the line found before it.
    let rank = -1;
    const sorted = entries.map((entry, i) => [entry, i, rank = this.drafts[i]!.at ?? rank] as const)
      .sort(([a, i, r], [b, j, q]) => a.turn - b.turn || r - q || i - j);
    // One cause's like lines read player by player: in APNAP order (CR 101.4)
    // for moves whose order core may hide, else in core's order of each
    // player's first, so a reward reads after what earned it.
    const within = (i: number) => this.under(this.drafts[i]!.at);
    const unordered = (i: number) => this.#unordered.has(this.drafts[i]!.at ?? -1);
    // A grouped line's count is no part of what it says.
    const says = ([entry, i]: readonly [LogEntry, number, number]) => { const { group } = this.drafts[i]!; return group ? shape([group.verb, ...group.after]) : shape(entry.parts); };
    for (let i = 0, j = 1; i < sorted.length; i = j, j = i + 1) {
      const [first, f] = sorted[i]!, end = within(f), hidden = unordered(f);
      while (end !== null && j < sorted.length && within(sorted[j]![1]) === end && unordered(sorted[j]![1]) === hidden && sorted[j]![0].turn === first.turn && says(sorted[j]!) === says(sorted[i]!)) j++;
      if (j - i < 2) continue;
      const run = sorted.slice(i, j), players = run.map(([e]) => e.player);
      const place = !hidden ? (player: number) => players.indexOf(player) : first.turn === this.now ? this.#apnap : this.#apnapEarlier;
      sorted.splice(i, j - i, ...run.sort(([a], [b]) => place(a.player) - place(b.player)));
    }
    return sorted.map(([entry, i]) => { const { at, departs, pushes, flat } = this.drafts[i]!; return { entry, at, departs, pushes, flat }; });
  }
}
/** A player's place in APNAP order from the view's active player (CR 101.4). */
const apnap = (view: View) => {
  const order = view.live_turn_order, start = Math.max(0, order.indexOf(view.active ?? -1));
  return (player: number) => (order.indexOf(player) - start + order.length) % order.length;
};
const turnOf = (view: View) => (view.setup ? 0 : view.turn.number);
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
    for (const vote of view.votes ?? []) {
      const prior = before.votes?.find((v) => v.id === vote.id)?.ballots?.length ?? 0;
      for (const { voter, choice } of vote.ballots?.slice(prior) ?? []) {
        const option = vote.options[choice];
        if (option === undefined) continue;
        const source = vote.source.oracle_id;
        lines.add(voter, [`Voted for ${option}`, ...(source ? [' on ', { oracle_id: source }] : [])], { did: { what: 'voted' } }, vote.turn);
      }
    }
  }
  const placed = lines.build(cursor), filed = sent && before ? fileLines(log.entries, log.open, placed, { cursor, before, view, events, causes: lines.causes, name: (row, at) => lines.called.get(row.handle ?? '') ?? rowName(row, at) })
    : { entries: placed.length ? [...log.entries, ...placed.map((p) => p.entry).reduce(alike, [])] : log.entries, open: missed(log.open, view) };
  const entries = filed.entries.length > MAX_ENTRIES ? filed.entries.slice(-MAX_ENTRIES) : filed.entries;
  const owners = view.setup || log.owners[view.turn.number] === view.turn_owner ? log.owners : { ...log.owners, [view.turn.number]: view.turn_owner };
  const called = new Map(view.stack.flatMap((row) => {
    const name = row.handle && !row.spell && row.cast_complete ? lines.called.get(row.handle) ?? rowName(row, view) : undefined;
    return name ? [[row.handle!, name] as const] : [];
  }));
  return { scope: log.scope, cursor, view, since, rolled, casting, called, owners, entries, open: filed.open, offer: {} };
}

/** While a vote is open its record is last, even on a fresh resume. */
export function voteProgress(view: View, names: ReadonlyMap<string, string>): string | null {
  const vote = view.votes?.at(-1);
  if (!vote?.ballots?.length) return null;
  return vote.ballots.flatMap(({ voter, choice }) => {
    const option = vote.options[choice];
    const name = names.get(seatHandle(voter)) ?? `Seat ${voter + 1}`;
    return option === undefined ? [] : [`${name} → ${option}`];
  }).join(' · ') || null;
}

/** Mulligans and keeps from the opening's public tally. CR 103.5: a hand of
 * seven; CR 103.5c: a Commander game's first mulligan is free, so a kept hand
 * bottoms one card fewer than its mulligans (core: setup.rs, Bottom). */
function opening(lines: Lines, before: View | null, view: View, events: readonly VisibleTableEvent[]): void {
  const was = new Map((before?.setup?.players ?? []).map((p) => [p.player, p]));
  // The opening ends once every player kept.
  const now = view.setup?.players ?? before?.setup?.players.map((p) => ({ ...p, kept: true })) ?? [];
  for (const p of now) {
    const prior = was.get(p.player);
    for (let m = prior?.mulligans_taken ?? 0; m < p.mulligans_taken; m++) lines.add(p.player, ['Mulliganed'], { mulligan: true });
    if (p.kept && !prior?.kept) {
      const kept = 7 - Math.max(0, p.mulligans_taken - 1);
      lines.add(p.player, [`Kept ${kept}`], { kept });
    }
  }
  // CR 103.6b: a card revealed from its owner's opening hand.
  revealed(lines, before, view, events);
  // CR 103.6a: a card begun on the battlefield from its owner's opening hand.
  const begun = new Set((before?.objects ?? []).filter((o) => o.zone.zone === 'battlefield').map((o) => o.handle));
  for (const object of view.objects) {
    if (object.zone.zone === 'battlefield' && !begun.has(object.handle)) lines.add(object.controller, ['Began with ', { object }, ' on the battlefield']);
  }
}

/** The zones a reveal names, as the table labels them. */
export const ZONE_NAMES: Record<ZoneName, string> = {
  battlefield: 'Battlefield', graveyard: 'Graveyard', exile: 'Exile', library: 'Library', hand: 'Hand', command: 'Command zone', stack: 'Stack',
};
/** "Revealed from hand: A, B · Source" under the revealer, or "Looked at
 * Seat 2's hand: …" under this seat, for each reveal or look core sent it. */
function revealed(lines: Lines, before: View | null, view: View, events: readonly VisibleTableEvent[]): void {
  // Each reads at its own event: a reveal precedes the trigger it explains.
  const at = events.flatMap((e, i) => (e.kind === 'revealed' ? [i] : []));
  for (const [k, { player, looked, from, cards, source }] of revealsIn(events, view, before).entries()) {
    lines.at = at[k];
    const what = looked ? `Looked at ${seatOwns(view, player)} ${from}: ` : `Revealed from ${ZONE_WORDS[from]}: `;
    lines.add(looked ? view.viewer : player, [what, ...cards.flatMap((oracle_id, i): LogPart[] => [...(i ? [', '] : []), { oracle_id }]), ...(source ? ['\u00a0· ', { object: source }] : [])], { did: { what: 'revealed',
      phrase: looked ? [`looked at ${seatOwns(view, player)} ${from}`] : ['revealed ', cards.length === 1 ? { oracle_id: cards[0]! } : plural(cards.length, 'card')] } });
  }
}

const sameZone = (a: VisibleObject, b: VisibleObject) => a.zone.zone === b.zone.zone && ('owner' in a.zone ? a.zone.owner : -1) === ('owner' in b.zone ? b.zone.owner : -1);
const ZONE_WORDS: Record<ZoneName, string> = {
  battlefield: 'the battlefield', graveyard: 'the graveyard', exile: 'exile', library: 'the library', hand: 'hand', command: 'the command zone', stack: 'the stack',
};
type Moved = Extract<VisibleTableEvent, { kind: 'moved' }>;
type Replaced = NonNullable<Moved['replaced']>;
const REASON_WORDS = { finality: 'finality counter', exile_on_leave: 'exile if it would leave', commander: 'commander' } as const;
/** CR 614.1a, 616.1: " instead of going to …" and what the host says sent
 * the card elsewhere; an effect's source only when the host named one this
 * viewer sees. */
function instead(replaced: Replaced | undefined, views: readonly View[]): LogPart[] {
  if (!replaced) return [];
  const by = replaced.by.flatMap((r): LogPart[] => {
    if (r.reason !== 'effect') return [REASON_WORDS[r.reason]];
    const object = r.source ? views.flatMap((v) => v.objects).find((o) => o.handle === r.source) : undefined;
    return object ? [{ object }] : [];
  });
  return [` instead of going to ${ZONE_WORDS[replaced.proposed.zone]}`, ...(by.length ? [' (', ...by.flatMap((part, i) => (i ? [', ', part] : [part])), ')'] : [])];
}
/** A card that left `from` and the one that arrived in its place, or either alone. */
interface Move {
  readonly from: VisibleObject | null;
  readonly to: VisibleObject | null;
  source: ZoneName | null;
  /** The source was read from another player's counts: it picks the verb, never shown as "from". */
  guessed?: true;
}

/** A card that left one zone and one that arrived in another, with no
 * handle in common, are the same card when both show the same Oracle
 * identity. A token is new each time it is made, so it pairs only by handle.
 * A face-down spell shows no identity; it resolves onto the battlefield face
 * down under its controller (CR 708.4). */
function pairs(from: VisibleObject, to: VisibleObject): boolean {
  if (sameZone(from, to) || from.token || to.token || from.owner !== to.owner) return false;
  if (from.oracle_id || to.oracle_id) return from.oracle_id === to.oracle_id;
  return !!from.face_down && !!to.face_down && from.zone.zone === 'stack' && to.zone.zone === 'battlefield' && from.controller === to.controller;
}

const FROM_LIBRARY = ' into hand from the library';
/** "Drew a card" or "Drew N cards": draws whose cards this viewer can't name. */
function drew(lines: Lines, player: number, n: number): void {
  if (n > 0) lines.add(player, [`Drew ${n === 1 ? 'a card' : `${n} cards`}`], { counts: { drawn: n }, hidden: n, did: { what: 'drew', n } }, lines.now);
}

/** What changed on the table between two views of the game. */
function table(lines: Lines, before: View, view: View, wasCasting: LiveLog['casting'], events: readonly VisibleTableEvent[], offer: Offer): LiveLog['casting'] {
  const casting = { ...wasCasting };
  const viewer = view.viewer;
  // Library objects are known cards in a hidden pile, not moves anyone saw.
  const tracked = (v: View) => new Map(v.objects.filter((o) => o.zone.zone !== 'library').map((o) => [o.handle, o]));
  const was = tracked(before), now = tracked(view);
  const spellEntry = (v: View, handle: string) => v.stack.find((entry) => entry.spell === handle);
  const gone = [...was.values()].filter((o) => { const n = now.get(o.handle); return !n || !sameZone(n, o); });
  const free = new Set(gone);
  // CR 723.3c: the copy starts in exile. Exclude it before pairing moves
  // so it can't take a matching card's departure or get a second line.
  const prepareCopies = new Set<string>();
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'prepare_copy_created') continue;
    prepareCopies.add(e.object);
    const permanent = now.get(e.source) ?? was.get(e.source) ?? ended(events, e.source, now);
    lines.at = i;
    lines.add(e.creator, ['Created a prepare copy of ', permanent ? { object: permanent } : 'a permanent'], {}, lines.now);
  }
  lines.at = undefined;
  const arrived = view.objects.filter((o) => {
    const prior = was.get(o.handle);
    return o.zone.zone !== 'library' && !prepareCopies.has(o.handle) && !(prior && sameZone(prior, o));
  });
  const source = new Map<VisibleObject, VisibleObject>();
  for (const o of arrived) { const prior = was.get(o.handle); if (prior && free.delete(prior)) source.set(o, prior); }
  // Core names which card went where; like cards pair by guess only without it.
  for (const e of events) {
    if (e.kind !== 'moved' || !e.successor || !e.previous) continue;
    const o = arrived.find((a) => a.handle === e.successor), prior = was.get(e.previous);
    if (o && prior && !source.has(o) && free.delete(prior)) source.set(o, prior);
  }
  // A card exiled and put back within this view: the move that exiled it reads too.
  const through = new Map<VisibleObject, { readonly at: number; readonly from: ZoneName }>();
  for (const o of arrived) {
    const back = events.find((e): e is Moved => e.kind === 'moved' && e.successor === o.handle && e.from.zone === 'exile');
    const at = back?.previous ? events.findIndex((e) => e.kind === 'moved' && e.to.zone === 'exile' && e.successor === back.previous) : -1, out = events[at];
    if (o.zone.zone !== 'battlefield' || out?.kind !== 'moved') continue;
    through.set(o, { at, from: out.from.zone });
    const prior = out.previous ? was.get(out.previous) : undefined;
    if (prior && !source.has(o) && free.delete(prior)) source.set(o, prior);
  }
  const copy = (o: VisibleObject, v: View) => o.zone.zone === 'stack' && !!spellEntry(v, o.handle)?.copy;
  // Without a shared handle, the arrival with the fewest possible sources
  // pairs first, so a land drop beside an identical land dying keeps both.
  // A copy of a spell names its original's card but is never that card: it
  // is made on the stack and ceases to exist there (CR 707.10, 707.10a).
  const options = new Map(arrived.filter((o) => !source.has(o) && !copy(o, view))
    .map((o) => [o, [...free].filter((g) => !copy(g, before) && pairs(g, o))] as const));
  for (const [o, list] of [...options].sort(([, a], [, b]) => a.length - b.length)) {
    const from = list.find((g) => free.has(g));
    if (from) { free.delete(from); source.set(o, from); }
  }
  // What left reads before what arrived: "left the battlefield", then "Put … onto".
  const moves: Move[] = [...free].map((g) => ({ from: g, to: null, source: g.zone.zone }));
  for (const o of arrived) { const from = source.get(o) ?? null; moves.push({ from, to: o, source: from?.zone.zone ?? null }); }

  const priorStack = new Map(before.stack.flatMap((entry) => entry.handle ? [[entry.handle, entry] as const] : []));
  const departed = departures(lines, priorStack, events, was, now, casting);
  // A removal core reports itself (a stack departure, a player leaving the
  // game, CR 800.4a) is never derived again from the views.
  const reported = new Set([...departed, ...events.flatMap((e) => (e.kind === 'player_left' ? e.objects : []))]);
  // A land played this turn: the active player's land count went up.
  const landDrop = (o: VisibleObject) => o.zone.zone === 'battlefield' && isType(o, 'land') && o.controller === view.active
    && view.turn.number === before.turn.number && view.turn.lands_played > before.turn.lands_played;
  /** Land plays the turn's count leaves for other zones (CR 305.2a): any land
   * that left hand, or arrived from nowhere this viewer saw, may be the play. */
  let elsewhere = (view.turn.number === before.turn.number ? view.turn.lands_played - before.turn.lands_played : 0)
    - moves.filter(({ from, to, source }) => to?.zone.zone !== 'stack' && (source === 'hand' ? isType(from!, 'land') : !from && !!to && landDrop(to))).length;
  // A move core names says which hidden zone the card left, face down
  // included (CR 400.1, 406.3); only the card stays hidden.
  for (const m of moves) {
    // A spell cast and gone within this view left its caster's hand: core moves it to the stack itself from anywhere public.
    if (m.to && departed.has(m.to.handle)) { m.source = 'hand'; m.guessed = true; continue; }
    const e = m.to && !m.from ? events.find((e): e is Moved => e.kind === 'moved' && e.successor === m.to!.handle) : undefined;
    if (e?.from.zone === 'hand' || e?.from.zone === 'library') m.source = e.from.zone;
  }
  const destination = new Map<VisibleObject, ZoneName>();
  /** A card that stopped showing in a hidden zone (another player's hand)
   * with nothing seen arriving: it may not have moved at all. */
  const unseen = new Set<VisibleObject>();
  for (const player of view.players) {
    const prior = before.players.find((p) => p.player === player.player);
    if (!prior) continue;
    const handGain = player.hand_count - prior.hand_count, libraryLoss = prior.library_count - player.library_count;
    // Core's drawn events are the only draws; any other card from the
    // library to hand may be a search, so it reads as neutral.
    const draws = events.flatMap((e, at) => (e.kind === 'drawn' && e.player === player.player ? [{ at, n: Number(e.count) }] : []));
    const drawing = draws.reduce((n, d) => n + d.n, 0), apart = new Set(draws.map((d) => lines.whole(d.at))).size > 1;
    lines.at = draws[0]?.at;
    const arrivals = moves.filter((m) => !m.from && m.to && m.to.owner === player.player && !m.to.token && !copy(m.to, view) && m.to.zone.zone !== 'library');
    const departures = moves.filter((m) => m.from && !m.to && m.from.owner === player.player && !m.from.token && !copy(m.from, before));
    if (player.player === viewer) {
      // Your hand is seen, so a card that arrives there from nowhere left your
      // library; one arriving elsewhere did while your library shrank.
      const toHand = arrivals.flatMap((m) => (m.to!.zone.zone === 'hand' && !departed.has(m.to!.handle) ? [m.to!] : []));
      // Drawn cards no longer in hand left it in this view (drawn, then discarded).
      const fromDraws = Math.max(drawing, toHand.length);
      let fromLibrary = 0, drawnGone = fromDraws - toHand.length;
      for (const m of arrivals) {
        if (m.source) { if (m.source === 'library') fromLibrary++; continue; }
        if (m.to!.zone.zone === 'hand' || m.to!.face_down) continue;
        if (fromLibrary < libraryLoss - fromDraws) { m.source = 'library'; fromLibrary++; } else if (drawnGone > 0) { m.source = 'hand'; drawnGone--; }
      }
      let intoLibrary = Math.max(0, fromLibrary + fromDraws - libraryLoss);
      for (const m of departures) if (intoLibrary > 0 && m.from!.zone.zone !== 'stack') { destination.set(m.from!, 'library'); intoLibrary--; }
      const drawnAt = lines.at;
      // Core names no move for a draw, so a card it names moving was put there.
      const put = new Map(toHand.map((o) => [o, eventAt(events, (e) => e.kind === 'moved' && e.successor === o.handle)]));
      toHand.sort((a, b) => Number(put.get(a) !== undefined) - Number(put.get(b) !== undefined)).forEach((o, i) => {
        // Core never says which of your cards came with which of several draws.
        if (i < drawing) { lines.group(viewer, 'Drew', o, { drawn: true, turn: lines.now, what: 'drew', flat: apart }); return; }
        lines.at = put.get(o) ?? drawnAt;
        lines.group(viewer, 'Put', o, { after: [FROM_LIBRARY], turn: lines.now, what: 'hand' });
      });
      lines.at = drawnAt;
      // Draws no longer in hand (drawn, then put back or cast) still count.
      drew(lines, viewer, drawing - Math.min(drawing, toHand.length));
      continue;
    }
    // Another player's hand and library are counts. A spell or a land drop
    // left their hand; other arrivals left it while it shrank, else the library.
    // A spell cast while their hand held steady and their library lost a card
    // no draw or named move explains was cast from the library (a permission
    // such as Future Sight's, CR 601.2a), never drawn first.
    let fromHand = 0, fromLibrary = 0;
    // A card shown to this viewer as it went there reads as its owner's line
    // does, by name alone (CR 701.20a): nothing links it to a card in that hand.
    const named = events.flatMap((e, at) => e.kind === 'moved' && e.oracle_id && e.from.zone === 'library' && e.to.zone === 'hand' && e.to.owner === player.player
      ? [{ at, oracle_id: e.oracle_id }] : []);
    let unexplained = handGain < 0 ? 0 : libraryLoss - drawing - arrivals.filter((m) => m.source === 'library').length - named.length;
    for (const m of arrivals) {
      if (m.source === 'hand') fromHand++;
      else if (m.source === 'library') fromLibrary++;
      else if (m.to!.zone.zone === 'stack' && unexplained-- > 0) { m.source = 'library'; m.guessed = true; fromLibrary++; }
      else if (m.to!.zone.zone === 'stack' || landDrop(m.to!)) { m.source = 'hand'; m.guessed = true; fromHand++; }
    }
    let handLeft = Math.max(0, -handGain) - fromHand;
    // Once draws account for the library's loss, the rest left the hand they were drawn into.
    for (const m of arrivals) {
      if (m.source || m.to!.zone.zone === 'hand') continue;
      m.guessed = true;
      if (handLeft > 0 || (drawing > 0 && fromLibrary >= libraryLoss - drawing)) { m.source = 'hand'; handLeft--; fromHand++; } else { m.source = 'library'; fromLibrary++; }
    }
    // A guess that a card left the library never cancels a draw the counts show.
    // Nor does a card core names going to that hand from anywhere else.
    const returns = events.filter((e) => e.kind === 'moved' ? e.from.zone !== 'library' && e.to.zone === 'hand' && e.to.owner === player.player
      : e.kind === 'departed' && e.destination?.zone === 'hand' && e.destination.owner === player.player).length;
    const toHand = Math.max(0, Math.min(libraryLoss, handGain + fromHand - returns));
    let intoHand = handGain + fromHand - toHand, intoLibrary = Math.max(0, fromLibrary + toHand - libraryLoss);
    for (const m of departures) {
      const zone = m.from!.zone.zone;
      if (zone === 'stack') continue;
      if (zone === 'hand') { unseen.add(m.from!); continue; }
      if (intoHand > 0) { destination.set(m.from!, 'hand'); intoHand--; }
      else if (intoLibrary > 0) { destination.set(m.from!, 'library'); intoLibrary--; }
    }
    const put = toHand - Math.min(drawing, toHand);
    for (const whole of new Set(draws.map((d) => lines.whole(d.at)))) {
      const some = draws.filter((d) => lines.whole(d.at) === whole);
      lines.at = some[0]!.at;
      drew(lines, player.player, some.reduce((n, d) => n + d.n, 0));
    }
    named.forEach(({ at, oracle_id }, i) => {
      lines.at = at;
      lines.group(player.player, 'Put', { oracle_id }, { after: [FROM_LIBRARY], turn: lines.now, rest: i ? 0 : Math.max(0, put - named.length), what: 'hand' });
    });
    if (put && !named.length) lines.add(player.player, [`Put ${put === 1 ? 'a card' : `${put} cards`}${FROM_LIBRARY}`], { did: { what: 'hand', n: put } }, lines.now);
  }
  lines.at = undefined;

  const replaced = events.filter((e): e is Moved => e.kind === 'moved' && !!e.replaced), shown = new Set(view.objects.map((o) => o.handle));
  const movedFrom = new Map(events.flatMap((e) => (e.kind === 'moved' ? [[e.previous, e] as const] : [])));
  // The move that made the arrival from where it left, or for a departure whose arrival this viewer can't see, the move it left by.
  const hop = ({ from, to }: Move) => replaced.find((e) => to
    ? e.successor === to.handle && (!from || e.from.zone === from.zone.zone)
    : e.previous === from!.handle && !(e.successor && shown.has(e.successor)))?.replaced ?? undefined;
  // Where this step's chain of host moves left an object this viewer no longer sees.
  const went = (handle: string) => {
    let last: Moved | undefined;
    for (let e = movedFrom.get(handle), hops = 0; e && hops < events.length; e = e.successor ? movedFrom.get(e.successor) : undefined, hops++) last = e;
    return last && !(last.successor && shown.has(last.successor)) ? last : undefined;
  };
  const tokens: VisibleObject[] = [];
  const milled = new Set(events.flatMap((e) => (e.kind === 'keyword_action' && e.action.keyword === 'mill' ? e.objects : [])));
  /** A line its card leads ("Bears died"). */
  const leads = (player: number, what: Did['what'], card: Card, ...said: LogPart[]) => lines.add(player, [cardPart(card), ...said], { did: { what, cards: [card], words: said } });
  // CR 701.21a: core marks the move that left the battlefield, found by its battlefield handle even for a token
  // that ceased to exist. A replaced move keeps its own words.
  const buried = (from: VisibleObject, o: VisibleObject, why: LogPart[], sacrificed = !!movedFrom.get(from.handle)?.sacrificed) => (sacrificed && !why.length ? lines.group(from.controller, 'Sacrificed', o, { what: 'sacrificed' })
    : isType(from, 'creature') && !why.length ? leads(from.controller, 'died', o, ' died') : leads(from.controller, 'graveyard', o, ' went to the graveyard', ...why));
  // A spell that resolved and whose permanent was gone again by this view: its own line is above, this is its end.
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'moved' || e.from.zone !== 'battlefield' || e.to.zone !== 'graveyard' || !events.some((d) => d.kind === 'departed' && d.successor && d.successor === e.previous)) continue;
    const object = ended(events, e.successor, now);
    lines.at = i;
    if (object) buried(object, object, instead(e.replaced ?? undefined, [view, before]), !!e.sacrificed);
  }
  for (const [o, exiled] of through) {
    const prior = source.get(o);
    lines.at = exiled.at;
    lines.group(prior?.zone.zone === 'battlefield' ? prior.controller : o.owner, ` was exiled${exiled.from === 'battlefield' ? '' : ` from ${ZONE_WORDS[exiled.from]}`}`, o, { subject: true, what: 'exiled' });
  }
  for (const m of moves) {
    const { from, to } = m, source = m.source;
    if (to && departed.has(to.handle)) continue;
    const pushed = to?.zone.zone === 'stack' ? spellEntry(view, to.handle)?.handle : undefined;
    // A cast from a hand or library has no moved event; one from a public zone has both.
    lines.at = eventAt(events, (e) => e.kind === 'moved' && !!to && e.successor === to.handle)
      ?? eventAt(events, (e) => e.kind === 'pushed' && !!pushed && e.handle === pushed)
      ?? eventAt(events, (e) => e.kind === 'moved' && !!from && e.previous === from.handle);
    const words = source && !m.guessed ? ` from ${ZONE_WORDS[source]}` : '';
    const why = instead(hop(m), [view, before]);
    // Every move to a hand reads one way, a token's (gone at once, CR 704.5d) too.
    const returned = (card: Card) => lines.group((to ?? from!).owner, 'Returned', card, { after: [` to hand${source !== 'battlefield' ? words : ''}`, ...why], what: 'returned' });
    if (from && source === 'stack' && from.handle in casting) { delete casting[from.handle]; continue; }
    if (from && reported.has(from.handle)) continue;
    if (!to) {
      // A token that left the battlefield ceases to exist where it went (CR 704.5d), so only the host's moves say where.
      const host = went(from!.handle), where = host?.to.zone ?? destination.get(from!);
      // CR 708.9: a face-down card is shown to every player as it leaves.
      const left: Card = from!.face_down && host?.oracle_id ? { oracle_id: host.oracle_id } : from!;
      // A token outside the battlefield ceases to exist (CR 704.5d, 111.7): no line.
      if ((source === 'stack' && copy(from!, before)) || unseen.has(from!) || (source !== 'battlefield' && from!.token)) continue;
      if (where === 'exile') lines.group(source === 'battlefield' ? from!.controller : from!.owner, ' was exiled', from!, { after: why, subject: true, what: 'exiled' });
      else if (where === 'graveyard' && source === 'battlefield') buried(from!, from!, why);
      else if (where === 'hand') returned(left);
      else if (where === 'library') leads(from!.owner, 'library', left, host?.position ? ` was put${END_WORDS[host.position]}` : ' was put into the library', ...why);
      else leads(source === 'battlefield' ? from!.controller : from!.owner, 'left', from!, ` left ${ZONE_WORDS[source!]}`, ...why);
      continue;
    }
    switch (to.zone.zone) {
      case 'stack': {
        const entry = spellEntry(view, to.handle);
        if (!entry) break;
        if (entry.copy) lines.add(entry.controller, ['Copied ', { object: to }]);
        else if (!entry.cast_complete) casting[to.handle] = source;
        else cast(lines, entry, to, source);
        break;
      }
      case 'battlefield':
        if (source === 'stack') lines.add(to.controller, ['Resolved ', { object: to }]);
        else if (to.token && !from) tokens.push(to);
        // CR 305.1: a land played from hand, or from another zone a permission names (CR 305.2a).
        else if (source && landDrop(to) && (source === 'hand' || elsewhere-- > 0)) {
          lines.add(to.controller, ['Played ', { object: to }, ...(source !== 'hand' && words ? [words] : [])], { counts: { lands: 1 }, played: to }, lines.now);
        }
        else {
          const exiled = through.has(to);
          // Cards one player gets from several players' graveyards read by whose each left.
          const whose: LogPart[] = !exiled && source === 'graveyard' && to.owner !== to.controller ? [' onto the battlefield from ', { word: seatOwns(view, to.owner), player: to.owner }, ' graveyard'] : [` onto the battlefield${exiled ? ' from exile' : words}`];
          lines.group(to.controller, 'Put', to, { after: [...whose, ...why], what: 'battlefield' });
        }
        break;
      case 'graveyard':
        if (source === 'battlefield') buried(from!, to, why);
        // Resolved, countered or with every target gone (CR 608.2b): the
        // view does not say which, so the line names only the move.
        else if (source === 'stack') lines.add(spellEntry(before, from!.handle)?.controller ?? to.owner, [{ object: to }, ' left the stack for the graveyard']);
        else if (source === 'hand') lines.group(to.owner, 'Discarded', to, { what: 'discarded' });
        // A mill's own line names its cards (`keyworded`).
        else if (source === 'library') { if (!milled.has(to.handle)) lines.group(to.owner, 'Put', to, { after: [' into the graveyard from the library'], what: 'binned' }); }
        else leads(to.owner, 'graveyard', to, ` went to the graveyard${words}`, ...why);
        break;
      case 'exile':
        if (source === 'library' && !why.length) lines.group(to.owner, 'Exiled', to, { after: [' from the library'], what: 'exiled' });
        else lines.group(to.owner, ` was exiled${source && source !== 'battlefield' ? words : ''}`, to, { after: why, subject: true, what: 'exiled' });
        break;
      case 'hand':
        // A card that arrives from nowhere in your hand was drawn (above).
        if (from) returned(to);
        break;
      case 'command':
        leads(to.owner, 'command', to, ' went to the command zone', ...why);
        break;
      case 'library': break;
    }
  }
  // CR 110.2: each change of controller at core's event for it, in the batch that
  // caused it; one back to its owner (a steal ending) reads as regained.
  for (const [i, e] of events.entries()) {
    const o = e.kind === 'control_changed' ? now.get(e.object) ?? was.get(e.object) : undefined;
    if (e.kind !== 'control_changed' || !o) continue;
    lines.at = i;
    lines.group(e.controller, e.controller === o.owner ? 'Regained control of' : 'Gained control of', o, { after: [` from ${seatWords(view, e.previous)}`], what: 'control' });
  }
  for (const token of tokens) {
    lines.at = eventAt(events, (e) => e.kind === 'token_created' && e.object === token.handle);
    lines.group(token.controller, 'Created', token, { what: 'created' });
  }

  // A spell whose casting finished in this view; one pushed in an earlier view comes before this one's events.
  for (const entry of view.stack) {
    if (!entry.spell || entry.copy || !entry.cast_complete || !(entry.spell in casting)) continue;
    const object = now.get(entry.spell);
    lines.at = eventAt(events, (e) => e.kind === 'pushed' && e.handle === entry.handle) ?? -1;
    if (object) cast(lines, entry, object, casting[entry.spell] ?? null);
    delete casting[entry.spell];
  }
  abilities(lines, priorStack, view, was, now, events);
  counted(lines, was, now, events);
  damaged(lines, view, was, now, events);
  phased(lines, was, now, events);
  copied(lines, was, now, events);
  chosen(lines, view, was, events);
  lines.at = undefined;
  revealed(lines, before, view, events);
  piled(lines, events);
  answered(lines, view, events, offer);
  combat(lines, before, view, was, now, events);
  placed(lines, events);
  keyworded(lines, before, view, was, now, events);
  tapped(lines, before, view, was, now, events);
  prevented(lines, view, was, now, events);
  kept(lines, was, now, events);
  players(lines, before, view, events);
  lines.at = undefined;
  return casting;
}

type Pushed = Extract<VisibleTableEvent, { kind: 'pushed' }>;
type Departed = Extract<VisibleTableEvent, { kind: 'departed' }>;
type PreviousStack = ReadonlyMap<string, View['stack'][number]>;
type StackIdentity = View['stack'][number] | Pushed;
/** The index of the first of core's events that matches, if any. */
const eventAt = (events: readonly VisibleTableEvent[], match: (e: VisibleTableEvent) => boolean) => {
  const i = events.findIndex(match);
  return i < 0 ? undefined : i;
};
/** The card an object had become by this view, through every move core made of it. */
function ended(events: readonly VisibleTableEvent[], handle: string | null | undefined, now: ReadonlyMap<string, VisibleObject>): VisibleObject | undefined {
  for (const e of events) if (handle && !now.has(handle) && e.kind === 'moved' && e.previous === handle) handle = e.successor;
  return handle ? now.get(handle) : undefined;
}
const OUTCOME_WORDS: Record<Exclude<Departed['outcome']['result'], 'withdrawn'>, string> = { resolved: 'resolved', countered: 'countered', fizzled: 'fizzled', removed: 'left the stack' };

/** CR 113.7a: the source can be gone by the time its ability resolves. */
function stackName(entry: StackIdentity | undefined, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>): LogPart | undefined {
  const row = entry?.ability ?? entry?.triggered;
  const handle = entry?.spell ?? row?.source?.current ?? row?.source?.announced;
  const object = handle ? now.get(handle) ?? was.get(handle) : undefined;
  // A printed ability keeps the card it was activated from (CR 113.7a); a
  // face-down source the row names was revealed as it left (CR 708.9).
  const apart = object && (object.face_down || entry?.ability?.ability.ability === 'printed') && namedApart(object, row?.oracle_id);
  if (object && !apart) return { object };
  if (row?.oracle_id) return { oracle_id: row.oracle_id };
  if (row?.source_name) return row.source_name;
  const trigger = entry?.triggered?.ability;
  return trigger?.origin === 'emblem' || trigger?.origin === 'rule' ? trigger.label : undefined;
}

/** A row's name from the one view it was in. */
const rowName = (row: StackIdentity, view: View) => { const objects = new Map(view.objects.map((o) => [o.handle, o])); return stackName(row, objects, objects); };

function abilityLine(lines: Lines, entry: StackIdentity, name: LogPart | undefined, turn = lines.earlier): void {
  const trigger = entry.triggered?.ability;
  if (entry.handle && name) lines.called.set(entry.handle, name);
  if (entry.copy || entry.ability) lines.add(entry.controller, [entry.copy ? 'Copied ' : 'Activated ', name ?? 'an ability', ...paidX(entry)], {}, turn).pushes = entry.handle ?? undefined;
  else if (trigger?.origin === 'emblem') lines.add(entry.controller, [`Emblem triggered — ${trigger.label}`], {}, turn);
  else if (trigger?.origin === 'rule') lines.add(entry.controller, [`Triggered — ${trigger.label}`], {}, turn);
  else if (trigger) lines.add(entry.controller, [name ?? 'An ability', ' triggered'], {}, turn);
}

/** CR 608.2a–b, 701.6a. A push and its departure can both fall between
 * views. A withdrawal never completed announcement (CR 734.1). Answers the
 * objects these lines account for: each spell, and the card a spell this
 * view never showed on the stack became. */
function departures(lines: Lines, prior: PreviousStack, events: readonly VisibleTableEvent[], was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, casting: LiveLog['casting']): Set<string> {
  const named = new Set<string>();
  const pushes = new Map<string, { entry: Pushed; at: number }>();
  // An ability keeps the name it went on the stack under, though its source turned over since.
  const nameOf = (entry: StackIdentity | undefined) => lines.called.get(entry?.handle ?? '') ?? (entry?.spell ? stackName(entry, was, now) : stackName(entry, now, was));
  for (const [i, e] of events.entries()) {
    if (e.kind === 'pushed') pushes.set(e.handle, { entry: e, at: i });
    if (e.kind !== 'departed' || e.outcome.result === 'withdrawn') continue;
    const previous = prior.get(e.handle);
    const push = pushes.get(e.handle);
    const entry = previous ?? push?.entry;
    if (!entry) continue;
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
      if (!entry.spell) abilityLine(lines, entry, name);
      else if (object && !entry.copy) cast(lines, entry, object, casting[entry.spell] ?? events.find((m): m is Moved => m.kind === 'moved' && m.successor === entry.spell)?.from.zone ?? null);
    }
    lines.at = i;
    const word = { word: OUTCOME_WORDS[e.outcome.result], player: entry.controller };
    const to = e.outcome.result === 'removed' && e.destination ? [` for ${ZONE_WORDS[e.destination.zone]}`] : [];
    const by = e.outcome.result === 'countered'
      ? [' by ', nameOf(prior.get(e.outcome.by) ?? pushes.get(e.outcome.by)?.entry) ?? 'An ability'] : [];
    const lights = [e.successor, ...(previous?.targets ?? []).map((t) => t.current)].flatMap((h) => (h && now.has(h) ? [h] : []));
    // A card's ability or copy reads as one, as its Resolve button names it, so it is not read as the card itself resolving.
    const kind = name && typeof name !== 'string' ? `${entry.ability ? ' ability' : entry.triggered ? ' trigger' : ''}${entry.copy ? ' copy' : ''}` : '';
    const what = e.outcome.result === 'countered' ? { did: { what: 'countered' as const, cards: name && typeof name !== 'string' && 'object' in name ? [name.object] : [] } } : {};
    lines.add(entry.controller, [name ?? 'An ability', `${kind} `, word, ...by, ...to], { ...(lights.length ? { lights } : {}), ...what }).departs = e.handle;
  }
  lines.at = undefined;
  return named;
}

function cast(lines: Lines, entry: StackIdentity, object: VisibleObject, source: ZoneName | null): void {
  const permission = 'permission_oracle_id' in entry ? entry.permission_oracle_id : null;
  const via = permission ? [' (', { oracle_id: permission }, ')'] : [];
  lines.add(entry.controller, ['Cast ', ...(object.copied_oracle_id ? ['a copy of '] : []), { object }, ...(source && source !== 'hand' ? [` from ${ZONE_WORDS[source]}`] : []), ...via, ...paidX(entry)], { counts: { spells: 1 }, played: object }, lines.now).pushes = entry.handle ?? undefined;
}
/** CR 107.3a: the X a spell or ability was put on the stack with, as its stack row shows it; only on the Cast or Activated line. */
const paidX = (entry: StackIdentity): LogPart[] => ('x' in entry && entry.x != null ? [`\u00a0· X = ${entry.x}`] : []);

/** Activated and triggered abilities once they are on the stack (CR 602.2, 603.3). */
function abilities(lines: Lines, prior: PreviousStack, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const entry of view.stack) {
    if (!entry.handle || entry.spell || !entry.cast_complete || prior.get(entry.handle)?.cast_complete) continue;
    lines.at = eventAt(events, (e) => e.kind === 'pushed' && e.handle === entry.handle) ?? -1;
    abilityLine(lines, entry, stackName(entry, was, now), lines.now);
  }
}

/** Counters put on or taken off a permanent, at core's event for them
 * (CR 122.1); a player's read in players. Like counters on copies of one
 * card in one resolution read as one line at the first ("Spike
 * Feeder ×2 got 2 +1/+1 counters each"). */
function counted(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  const said: { readonly key: string; readonly words: string; readonly objects: VisibleObject[]; readonly draft: Draft }[] = [];
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'counters_changed' || e.holder.entity !== 'object') continue;
    const object = now.get(e.holder.object) ?? was.get(e.holder.object), delta = amount(e.current) - amount(e.previous);
    if (!object || !delta) continue;
    const words = ` ${delta > 0 ? 'got' : 'lost'} ${plural(Math.abs(delta), `${counterName(e.counter)} counter`)}`;
    const key = JSON.stringify([object.controller, words, lines.part(i)]);
    const on = (objects: readonly VisibleObject[]) => ({ on: objects.map((o) => o.handle), did: { what: 'counters' as const, cards: objects, words: [words], counter: counterName(e.counter), n: delta * objects.length } });
    const like = said.find((s) => s.key === key && sameCard(s.objects[0]!, object) && !s.objects.some((o) => o.handle === object.handle));
    if (like) { like.objects.push(object); like.draft.parts = [...list(like.objects), `${like.words} each`]; like.draft.extra = on(like.objects); continue; }
    lines.at = i;
    said.push({ key, words, objects: [object], draft: lines.add(object.controller, [{ object }, words], on([object])) });
  }
}

/** Each hit of damage dealt (CR 120.4b), at its event: before the life it
 * costs. One source's like hits to copies of one card in one resolution
 * read as one line at the first ("dealt 2 damage each to Thopter Token ×6"). */
function damaged(lines: Lines, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  const object = (h: string) => now.get(h) ?? was.get(h);
  const hits: { readonly key: string; readonly by: LogPart[]; readonly objects: VisibleObject[]; readonly draft: Draft }[] = [];
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'damage_dealt') continue;
    const r = e.recipient, hit = r.entity === 'object' ? object(r.object) : undefined;
    const to: LogPart | undefined = r.entity === 'player' ? seatWords(view, r.player) : hit && { object: hit };
    if (!to) continue;
    const source = e.source ? object(e.source) : undefined;
    const by: LogPart[] = source ? [{ object: source }, ' dealt'] : e.oracle_id ? [{ oracle_id: e.oracle_id }, ' dealt'] : ['Dealt'];
    const key = JSON.stringify([e.controller, e.source ?? e.oracle_id ?? null, e.amount, e.combat, lines.part(i)]);
    const did = (to: readonly (number | VisibleObject)[]) => ({ did: { what: 'damage' as const, by, hits: to.map((to) => ({ n: amount(e.amount), to })) } });
    const like = hit && hits.find((h) => h.key === key && sameCard(h.objects[0]!, hit) && !h.objects.some((o) => o.handle === hit.handle));
    if (like) { like.objects.push(hit); like.draft.parts = [...like.by, ` ${amount(e.amount)} ${e.combat ? 'combat ' : ''}damage each to `, ...list(like.objects)]; like.draft.extra = { on: like.objects.map((o) => o.handle), ...did(like.objects) }; continue; }
    lines.at = i;
    const draft = lines.add(e.controller, [...by, ` ${amount(e.amount)} ${e.combat ? 'combat ' : ''}damage to `, to], { on: [r.entity === 'object' ? r.object : seatHandle(r.player)], ...did([hit ?? (r as { player: number }).player]) });
    if (hit) hits.push({ key, by, objects: [hit], draft });
  }
}

/** Each hit a prevention applied to (CR 615.1a), at its event, named as its
 * damage would be and under who it would have hit. Combat's fold into one
 * line (`combatDamage`). */
function prevented(lines: Lines, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'damage_prevented') continue;
    const r = e.recipient, hit = r.entity === 'object' ? now.get(r.object) ?? was.get(r.object) : undefined;
    const to: LogPart | undefined = r.entity === 'player' ? seatWords(view, r.player) : hit && { object: hit };
    if (!to) continue;
    const source = e.source ? now.get(e.source) ?? was.get(e.source) : undefined;
    const by: LogPart[] = source ? [{ object: source }] : e.oracle_id ? [{ oracle_id: e.oracle_id }] : [], n = amount(e.amount);
    lines.at = i;
    lines.add(hit?.controller ?? (r as { player: number }).player, [`Prevented ${n} ${e.combat ? 'combat ' : ''}damage`, ...(by.length ? [' from ', ...by] : []), ' to ', to],
      { on: [r.entity === 'object' ? r.object : seatHandle(r.player)], did: { what: 'prevented', n, by, cards: hit ? [hit] : [] } });
  }
}

const KEPT_WORDS = { regenerated: ' regenerated', shield_counter: ' wasn\'t destroyed (shield counter)', indestructible: ' wasn\'t destroyed (indestructible)', aura_destroyed: ' wasn\'t destroyed (its Aura was instead)' } as const;
/** Each permanent that stayed when it would have been destroyed (CR 701.8,
 * 614.8), at its event: "Troll regenerated", its regeneration's own tap in
 * the line (CR 701.19a); an Aura destroyed instead (CR 702.89a) says so in
 * place of its move. */
function kept(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'destruction_replaced') continue;
    const object = now.get(e.object) ?? was.get(e.object), by = e.by;
    // Only an Aura core moved to its graveyard was destroyed; one exiled instead keeps its own move line.
    const instead = by.kind === 'aura_destroyed' ? by.aura : undefined;
    const buried = instead ? events.findIndex((m) => m.kind === 'moved' && m.previous === instead && m.from.zone === 'battlefield' && m.to.zone === 'graveyard') : -1;
    const aura = instead && buried >= 0 ? was.get(instead) ?? now.get(instead) : undefined;
    lines.at = i;
    if (aura) {
      lines.take(new Set([buried]));
      lines.add(aura.controller, [{ object: aura }, ' was destroyed instead'], { did: { what: 'kept', cards: [aura], words: [' was destroyed instead'] } });
      continue;
    }
    if (!object) continue;
    if (by.kind === 'regenerated') {
      const tap = events.findIndex((t, j) => j > i && t.kind === 'tap_changed' && t.tapped && t.objects.length === 1 && t.objects[0] === e.object && lines.causes[j] === lines.causes[i]);
      if (tap >= 0) lines.take(new Set([tap]));
    }
    const words = [KEPT_WORDS[by.kind]];
    lines.add(object.controller, [{ object }, ...words], { did: { what: 'kept', cards: [object], words } });
  }
}

/** Each permanent core phased out or in (CR 702.26b-c), at its event. A
 * phase-in happens in its controller's untap step (CR 502.1), so it files
 * under the new turn. */
function phased(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'phased_out' && e.kind !== 'phased_in') continue;
    lines.at = i;
    for (const object of e.objects.flatMap((h) => now.get(h) ?? was.get(h) ?? [])) {
      const words = [e.kind === 'phased_out' ? ' phased out' : ' phased in'];
      lines.add(object.controller, [{ object }, ...words], { did: { what: 'phased', cards: [object], words } }, e.kind === 'phased_in' ? lines.now : lines.earlier);
    }
  }
}

/** Each permanent an effect made a copy (CR 707.2), at its event, by the
 * card it was before: its own when it already showed another's. */
function copied(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    const object = e.kind === 'became_copy' ? was.get(e.object) ?? now.get(e.object) : undefined;
    if (e.kind !== 'became_copy' || !object) continue;
    lines.at = i;
    const subject: Card = object.copied_oracle_id && object.oracle_id && !object.face_down ? { oracle_id: object.oracle_id } : object;
    lines.group(object.controller, ' became a copy of ', subject, { after: [e.copied_oracle_id ? { oracle_id: e.copied_oracle_id } : 'another permanent'], subject: true, what: 'copied' });
  }
}

/** Each keyword action core says was completed (CR 701), at its event, holding
 * the moves it made: "Milled 4 cards: …", "Bears explored, got 1 +1/+1 counter".
 * Surveil and manifest dread say no more than the moves this seat saw. */
function keyworded(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'keyword_action') continue;
    const { player, action } = e, cards = e.objects.flatMap((h) => now.get(h) ?? was.get(h) ?? []), [object] = cards;
    lines.at = i;
    if (action.keyword === 'mill') {
      // CR 701.17c: the count is core's; a card that moved on since has no name here, and one a replacement exiled has its own line.
      const { count } = action, named = cards.filter((c) => c.zone.zone === 'graveyard');
      lines.add(player, count === 1 && named[0] ? ['Milled ', { object: named[0] }] : [`Milled ${plural(count, 'card')}`, ...(named.length ? [': ', ...list(named, Math.max(0, count - cards.length))] : [])], { did: { what: 'milled', cards: named, n: count } });
      continue;
    }
    // A spell copy shows no payment of its own (CR 707.10). The original
    // can still name a departed participant by this seat's receipt handle.
    const departed = !object && e.objects.length && (action.keyword === 'connive' || action.keyword === 'explore')
      ? [...view.stack, ...before.stack].flatMap((entry) => entry.paid_costs?.objects ?? []).find((row) => row.handle === e.objects[0])?.name : null;
    const head: LogPart[] | null = action.keyword === 'surveil' ? ['Surveiled'] : action.keyword === 'manifest_dread' ? ['Manifested dread']
      // CR 701.22a: the count is public; the cards stay with their placement line.
      : action.keyword === 'scry' ? [`Scried ${action.looked}`]
      : action.keyword === 'tempt' ? (object ? ['Chose ', { object }, ` as ${player === view.viewer ? 'your' : 'their'} Ring-bearer`] : ['Got tempted by the Ring'])
      : action.keyword === 'explore' || action.keyword === 'connive' ? [object ? { object } : departed ?? 'A permanent', action.keyword === 'explore' ? ' explored' : ' connived']
      : null;
    if (!head) continue;
    const held = lines.take(madeBy(events, lines.causes, i)).flatMap(([first, ...rest]): LogPart[] => {
      const own = typeof first === 'object' && 'object' in first && first.object.handle === object?.handle, [lead, ...more] = own ? rest : [first!, ...rest];
      const brief = more.map((p) => (typeof p === 'string' ? p.replace(' from the library', '') : p));
      return typeof lead === 'string' ? [`, ${lower(lead.trimStart().replace(' from the library', ''))}`, ...brief] : [', ', lead!, ...brief];
    });
    lines.add(player, [...head, ...held], { did: { what: 'keyword', cards, phrase: !departed && typeof head[0] === 'string' ? [lower(head[0]), ...head.slice(1)] : head } });
  }
}

/** Cards separated into piles and the pile chosen (CR 700.3), at core's
 * events: each pile by name to a seat shown it, else by its size. */
function piled(lines: Lines, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    lines.at = i;
    if (e.kind === 'pile_chosen') lines.add(e.player, [`Chose Pile ${e.pile + 1}`], { did: { what: 'piles' } });
    if (e.kind !== 'piles_separated') continue;
    const said = `Separated ${plural(e.piles.reduce((n, p) => n + p.count, 0), 'card')} into piles of `;
    lines.add(e.player, e.piles.flatMap(({ count, cards }, k): LogPart[] => [`${k ? ' and ' : said}${count}`,
      ...(cards.length ? [' (', ...list(cards.map((oracle_id) => ({ oracle_id }))), ')'] : [])]), { did: { what: 'piles', phrase: [`${lower(said)}${e.piles.map((p) => p.count).join(' and ')}`] } });
  }
  lines.at = undefined;
}

/** Each answer to a "you may" at core's event for it (CR 608.2d): this seat's
 * by its button if no public words are given, others then as yes or no. An answer core does not
 * publish has no event, and no line says it is missing. */
function answered(lines: Lines, view: View, events: readonly VisibleTableEvent[], offer: Offer): void {
  let asked: Offer = offer;
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'optional_answered') continue;
    lines.at = i;
    const chose = e.answer ?? (e.player === view.viewer ? asked[e.accepted ? 'accept' : 'decline'] : undefined);
    lines.add(e.player, [chose ? `Chose “${chose}”` : e.accepted ? 'Said yes' : 'Declined'], { did: { what: e.accepted ? 'accepted' : 'declined', ...(chose ? { phrase: [`chose “${chose}”`] } : {}) } });
    if (e.player === view.viewer) asked = {};
  }
  lines.at = undefined;
}

/** A permanent's choice as it entered (CR 614.12c): a color, a creature
 * type, a player or an anchor word, at the event that put it there. */
function chosen(lines: Lines, view: View, was: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const object of view.objects) {
    const choice = object.entry_selection;
    if (!choice || JSON.stringify(was.get(object.handle)?.entry_selection) === JSON.stringify(choice)) continue;
    const word = choice.chosen === 'color' ? COLOR_WORDS[choice.color] ?? choice.color : choice.chosen === 'creature_type' ? choice.kind
      : choice.chosen === 'anchor' ? choice.word : seatWords(view, choice.player);
    lines.at = eventAt(events, (e) => ((e.kind === 'moved' || e.kind === 'departed') && e.successor === object.handle) || (e.kind === 'token_created' && e.object === object.handle));
    lines.add(object.controller, [`Chose ${word} for `, { object }]);
  }
}

/** Each declaration at core's event for it (CR 508.1, 509.1); creatures put
 * onto the battlefield attacking log only their entry (CR 508.4). A step
 * with no events (a resume) reads attackers and blockers new to view.combat. */
function combat(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  const object = (h: string) => now.get(h) ?? was.get(h);
  const declare = (attacks: readonly { attacker: string; defender: number; planeswalker?: string | null }[], blocks: readonly { blocker: string; attacker: string }[]) => {
    const groups = new Map<string, { player: number; head: LogPart[]; objects: VisibleObject[] }>();
    const add = (key: string, player: number, head: LogPart[], o: VisibleObject) => {
      const group = groups.get(key) ?? { player, head, objects: [] };
      group.objects.push(o);
      groups.set(key, group);
    };
    for (const a of attacks) {
      const o = object(a.attacker), walker = a.planeswalker ? object(a.planeswalker) : undefined;
      if (o) add(`a|${o.controller}|${a.defender}|${a.planeswalker ?? ''}`, o.controller, ['Attacked ', walker ? { object: walker } : seatWords(view, a.defender)], o);
    }
    for (const b of blocks) {
      const o = object(b.blocker), attacker = object(b.attacker);
      if (o && attacker) add(`b|${b.attacker}|${o.controller}`, o.controller, ['Blocked ', { object: attacker }], o);
    }
    for (const { player, head, objects } of groups.values()) lines.add(player, [...head, ' with ', ...list(objects)], {}, lines.now);
  };
  if (!events.length) {
    const prior = new Map(before.combat.map((attack) => [attack.attacker, attack]));
    declare(view.combat.filter((a) => !prior.has(a.attacker)),
      view.combat.flatMap((a) => a.blockers.filter((h) => !prior.get(a.attacker)?.blockers.includes(h)).map((blocker) => ({ blocker, attacker: a.attacker }))));
    return;
  }
  for (const [i, e] of events.entries()) {
    lines.at = i;
    if (e.kind === 'attackers_declared') declare(e.attacks, []);
    if (e.kind === 'blockers_declared') declare([], e.blocks);
  }
  lines.at = undefined;
}

/** Life, counters, the monarch, the city's blessing, shuffles and leaving the game, by player. */
function players(lines: Lines, before: View, view: View, events: readonly VisibleTableEvent[]): void {
  shuffles(lines, before, view, events);
  for (const player of view.players) {
    const prior = before.players.find((p) => p.player === player.player);
    if (!prior) continue;
    const id = player.player;
    lines.at = undefined;
    // A line for each of core's life changes, at its event; a view no event
    // explains (a resume, a reload, a gap) says the net change once.
    const said = (change: number, total: string) => change && lines.add(id, [`${change > 0 ? 'Gained' : 'Lost'} ${Math.abs(change)} life (${total})`], { did: { what: 'life', n: change } });
    const changes = events.flatMap((e, i) => (e.kind === 'life_changed' && e.player === id ? [{ i, change: amount(e.current) - amount(e.previous), total: e.current }] : []));
    for (const { i, change, total } of changes) { lines.at = i; said(change, total); }
    lines.at = undefined;
    if (!changes.length) said(amount(player.life) - amount(prior.life), player.life);
    // Like life, each kind of counter a player got or lost (CR 122.1): one line
    // at core's first event for it, else the net change of the kinds a view states.
    const counts = new Map<string, { at?: number; delta: number; name: string }>();
    for (const [i, e] of events.entries()) {
      if (e.kind !== 'counters_changed' || e.holder.entity !== 'player' || e.holder.player !== id) continue;
      const delta = amount(e.current) - amount(e.previous), name = counterName(e.counter), key = `${name} ${delta > 0} ${lines.part(i)}`, prior = counts.get(key);
      counts.set(key, { at: prior?.at ?? i, name, delta: (prior?.delta ?? 0) + delta });
    }
    if (!counts.size) for (const name of ['poison', 'energy'] as const) counts.set(name, { name, delta: amount(player[`${name}_counters`]) - amount(prior[`${name}_counters`]) });
    for (const { at, delta, name } of counts.values()) {
      lines.at = at;
      if (delta) lines.add(id, [`${delta > 0 ? 'Got' : 'Lost'} ${plural(Math.abs(delta), `${name} counter`)}`], { on: [seatHandle(id)], did: { what: 'counters', n: delta, counter: name } });
    }
    lines.at = undefined;
    if (player.monarch && !prior.monarch) lines.add(id, ['Became the monarch']);
    // Core sends no event for it; a player keeps it for the rest of the game (CR 702.131a-b).
    if (player.citys_blessing && !prior.citys_blessing) lines.add(id, ["Got the city's blessing"]);
    const left = events.findIndex((e) => e.kind === 'player_left' && e.player === id), gone = events[left];
    const removed = gone?.kind === 'player_left' && gone.permanents ? `\u00a0· ${gone.permanents} permanent${gone.permanents === 1 ? '' : 's'} removed` : '';
    lines.at = left < 0 ? undefined : left;
    if (player.status === 'left' && prior.status !== 'left') lines.add(id, [`Left the game${removed}`]);
  }
}

const SHUFFLED = { did: { what: 'shuffled' as const } };
/** The controller of the stack object whose resolution or cost event `at` is. */
const causer = (lines: Lines, before: View, view: View, at: number) => {
  const under = lines.causes[at];
  return under?.startsWith('r:') || under?.startsWith('c:') ? [...before.stack, ...view.stack].find((s) => s.handle === under.slice(2))?.controller : undefined;
};
const END_WORDS = { top: ' on top of the library', bottom: ' on the bottom of the library' } as const;

/** Cards already in a library put on one end (CR 401.4), each named only when
 * core says this seat was shown it, the rest a count. */
function placed(lines: Lines, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'library_placed') continue;
    const cards = e.cards.map((oracle_id) => ({ oracle_id })), rest = e.count - cards.length;
    const what: LogPart[] = cards.length ? list(cards, rest) : [plural(e.count, 'card')];
    lines.at = i;
    lines.add(e.owner, ['Put ', ...what, END_WORDS[e.end]], { did: { what: 'keyword', cards, n: e.count, phrase: ['put ', ...what, END_WORDS[e.end]] } });
  }
}

/** Permanents an effect or a cost tapped or untapped (CR 701.26a-b), under the
 * controller of what caused it, else of the first permanent. */
function tapped(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'tap_changed') continue;
    const cards = e.objects.flatMap((h) => now.get(h) ?? was.get(h) ?? []);
    if (!cards.length) continue;
    const verb = e.tapped ? 'tapped ' : 'untapped ';
    lines.at = i;
    lines.add(causer(lines, before, view, i) ?? cards[0]!.controller, [`${verb[0]!.toUpperCase()}${verb.slice(1)}`, ...list(cards)], { did: { what: 'keyword', cards, phrase: [verb, ...list(cards)] } });
  }
}

/** "Shuffled the library" at core's shuffle (CR 701.24a), or one line when several
 * players shuffled for one cause ("Each player shuffled their library"), under
 * the controller of the object resolving, else the active player. */
function shuffles(lines: Lines, before: View, view: View, events: readonly VisibleTableEvent[]): void {
  const groups = new Map<Under | number, { at: number; players: number[] }>();
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'shuffled') continue;
    const key = lines.causes[i] ?? i, group = groups.get(key) ?? { at: i, players: [] };
    groups.set(key, { ...group, players: [...group.players, e.player] });
  }
  for (const { at, players: shuffled } of groups.values()) {
    lines.at = at;
    if (shuffled.length === 1) { lines.add(shuffled[0]!, ['Shuffled the library'], SHUFFLED); continue; }
    const place = apnap(lines.earlier !== lines.now ? before : view), names = [...shuffled].sort((a, b) => place(a) - place(b)).map((p) => seatWords(view, p));
    const all = shuffled.length === view.players.filter((p) => p.status !== 'left').length;
    const who = `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;
    const said = all ? 'each player shuffled their library' : `${who} shuffled their libraries`;
    lines.add(causer(lines, before, view, at) ?? view.active ?? shuffled[0]!, [`${said[0]!.toUpperCase()}${said.slice(1)}`], { did: { ...SHUFFLED.did, phrase: [said] } });
  }
}

/** Coins and dice once each, by their game-monotonic ids (CR 705, 706). */
function rolls(lines: Lines, view: View, rolled: number): number {
  let high = rolled;
  for (const outcome of view.random_outcomes ?? []) {
    if (outcome.id <= rolled) continue;
    high = Math.max(high, outcome.id);
    const roll = outcome.kind === 'coin' ? { kind: 'coin' as const, coins: outcome.coins }
      : { kind: 'dice' as const, dice: outcome.dice.map((d) => ({ sides: d.sides, value: d.natural })) };
    if (roll.kind === 'coin' ? roll.coins.length : roll.dice.length) lines.add(outcome.player, [rollLine(roll)], {}, outcome.turn);
  }
  return high;
}

const ZERO: PlayLogCounts = { drawn: 0, lands: 0, spells: 0 };
const addCounts = (a: PlayLogCounts, b: Partial<PlayLogCounts> | undefined): PlayLogCounts => (b ? { drawn: a.drawn + (b.drawn ?? 0), lands: a.lands + (b.lands ?? 0), spells: a.spells + (b.spells ?? 0) } : a);
const lineText = (parts: readonly PlayLogPart[]): string => parts.map((part) => (typeof part === 'string' ? part : 'word' in part ? part.word : 'more' in part ? lineText(part.more) : part.name)).join('');

/** The log as the shared panel (PlayLog) shows it: turns, runs by player,
 * your seat unnamed and each other seat on its colour. */
export interface LiveLogPanel {
  readonly turns: readonly PlayLogTurn[];
  /** Other players' names in the lines, with their colours. */
  readonly seats: readonly (readonly [name: string, tone: number])[];
  readonly follow: string | null;
  readonly empty: string;
  readonly totals: { readonly label: string; readonly 'aria-label': string; readonly counts: PlayLogCounts };
  /** The current turn's round, as the log groups it; null before turn 1 or
   * with one player, where a round is a turn. */
  readonly round: number | null;
}
/** A card named by Oracle identity alone (a revealed card): it has no
 * object, so its zone is unknown and the image follows the private-zone rule,
 * as printedSources does. A several-faced card shows its first face, named by
 * all of them, and turns to the second in the preview. */
export function oracleCard(printed: ReturnType<typeof printedCards>, images: CardImages, oracle_id: string): PlayLogCard {
  const faces = printedFaces(printed, images, oracle_id);
  const pair = faces.length ? facePair(faces, 0) : { face: { name: 'Unidentified card' } };
  const face = faces.length > 1 ? { ...pair.face, name: faces.map((f) => f.name).join(' // ') } : pair.face;
  return { key: oracle_id, name: face.name, image: face.image ?? null, preview: () => ({ id: `log:${oracle_id}`, face, otherFace: pair.otherFace ?? null }) };
}

/** `winner`: the player core's published outcome names, whose line ends the log. */
export function liveLogPanel(log: LiveLog | null, view: View, metadata: PresentationArtifact | null, images: CardImages = textOnlyImages, tokens?: TokenPrintings, winner?: number): LiveLogPanel {
  const printed = printedCards(metadata, tokens);
  const tones = seatTones(view);
  const seat = (player: number) => (player === view.viewer ? 0 : tones.get(player) ?? 0);
  const card = (object: VisibleObject, first = new Map<string, string>()): PlayLogCard => {
    const face = faceOf(object, printed, images);
    // A token's size and types, as `first` logged it, tell it from its namesakes.
    const key = object.token && !object.face_down ? first.get(object.handle) ?? JSON.stringify([cardKey(object), face.stats, face.typeLine]) : cardKey(object);
    first.set(object.handle, key);
    return {
      key,
      name: face.name, image: face.image, preview: () => ({ id: `log:${object.handle}`, face }),
    };
  };
  const named = (oracle_id: string) => oracleCard(printed, images, oracle_id);
  const part = (p: LogPart, first?: Map<string, string>): PlayLogPart => (typeof p === 'string' ? p : 'object' in p ? card(p.object, first) : 'word' in p ? { word: p.word, seat: seat(p.player) }
    : 'more' in p ? ` and ${p.count + p.rest} more` : named(p.oracle_id));
  /** A line under another opens its long list in place. */
  const openPart = (p: LogPart, first: Map<string, string>): PlayLogPart[] => (typeof p === 'object' && 'more' in p
    ? [', ', { more: p.more.map((m) => part(m, first)), count: p.count }, ...(p.rest ? [` and ${p.rest} more`] : [])] : [part(p, first)]);
  const here = new Set(view.objects.flatMap((o) => (o.zone.zone === 'battlefield' ? [o.handle] : [])));
  const marks = (e: LogEntry) => ({ ...(e.adds ? { adds: e.adds } : {}), ...(e.on ? { on: [...e.on].sort() } : {}) });
  const line = (e: LogEntry, first: Map<string, string>): PlayLogLine => ({
    key: e.key, parts: e.parts.map((p) => part(p, first)), ...marks(e), ...(e.details ? { lights: lit(e, here) } : e.lights ? { lights: { cards: e.lights } } : {}),
    ...(e.digest ? { digest: lineText(e.digest.map((p) => part(p, first))) } : {}),
    ...(e.details ? { details: e.details.map((d) => ({ key: d.key, parts: d.parts.flatMap((p) => openPart(p, first)), lights: lit(d, here), ...marks(d) })) } : {}),
  });
  const entries = winner === undefined ? log?.entries ?? [] : [...log?.entries ?? [], { key: 'won', turn: turnOf(view), player: winner, parts: ['Won the game'] }];
  const groups: { turn: number; entries: LogEntry[] }[] = [];
  for (const entry of entries) {
    const last = groups.at(-1);
    if (last && last.turn === entry.turn) last.entries.push(entry);
    else groups.push({ turn: entry.turn, entries: [entry] });
  }
  let totals = ZERO;
  const owners = log?.owners ?? {};
  const owner = (turn: number) => owners[turn];
  const rows = groups.map(({ turn, entries: lines }): PlayLogTurn => {
    const every = lines.flatMap((e) => [e, ...e.details ?? []]);
    const counts = every.reduce((c, e) => addCounts(c, e.counts), ZERO);
    totals = addCounts(totals, counts);
    const yours = lines.filter((e) => e.player === view.viewer);
    const mulligans = yours.filter((e) => e.mulligan).length, kept = [...yours].reverse().find((e) => e.kept !== undefined)?.kept;
    const m = mulligans ? plural(mulligans, 'mulligan') : '';
    const summary = kept !== undefined ? (m ? `Kept ${kept}, ${m}` : `Kept ${kept}`) : m || lineText(lines.at(-1)!.parts.map((p) => part(p)));
    return {
      key: `${turn}-${lines[0]!.key}`,
      label: !turn ? 'Opening' : view.players.length < 2 || owner(turn) === undefined ? `Turn ${turn}` : owner(turn) === view.viewer ? 'You' : `Seat ${owner(turn)! + 1}`,
      ...(turn ? {} : { summary }),
      counts,
      played: every.flatMap((e) => (e.played ? [{ card: card(e.played), seat: seat(e.player) }] : [])),
      runs: () => {
        const runs: { player: number; seat: number; name: string; lines: PlayLogLine[]; hidden: number }[] = [], first = new Map<string, string>();
        for (const e of lines) {
          let run = runs.at(-1);
          // A player's lines read unnamed only as the first run of their own
          // turn, under its label; any later run is named.
          const own = !runs.length && (owner(turn) ?? view.viewer) === e.player;
          const name = own ? '' : e.player !== view.viewer ? `Seat ${e.player + 1}` : 'You';
          if (!run || run.player !== e.player) runs.push(run = { player: e.player, seat: seat(e.player), name, lines: [], hidden: 0 });
          // Consecutive unnamed draws read as one line ("Drew 3 cards").
          if (e.hidden && run.hidden) {
            const n = run.hidden + e.hidden, prev = run.lines.at(-1)!;
            run.lines[run.lines.length - 1] = { key: prev.key, parts: [`Drew ${n} cards`] };
            run.hidden = n;
            continue;
          }
          run.hidden = e.hidden ?? 0;
          run.lines.push(line(e, first));
        }
        return runs.map(({ seat: s, name, lines: l }): PlayLogRun => ({ seat: s, name, lines: l }));
      },
    };
  });
  const since = log?.since ?? null;
  return {
    turns: view.players.length < 2 ? rows : rounds(groups.map((g) => g.turn), rows, owners, view),
    round: currentRound(groups.map((g) => g.turn), owners, view),
    seats: view.players.filter((p) => p.player !== view.viewer).map((p) => [`Seat ${p.player + 1}`, tones.get(p.player) ?? 0] as const),
    follow: entries.at(-1)?.key ?? null,
    empty: since !== null ? `Since turn ${since}` : 'Nothing yet',
    totals: since !== null
      ? { label: `Since T${since}`, 'aria-label': `Game totals since turn ${since}`, counts: totals }
      : { label: 'Game', 'aria-label': 'Game totals', counts: totals },
  };
}

/** Turns as rounds (CR 101.4, 500.1); the opening stays its own row. Turn
 * numbers stay the engine's. */
function rounds(turns: readonly number[], rows: readonly PlayLogTurn[], owners: Readonly<Record<number, number>>, view: View): PlayLogTurn[] {
  const numbers = roundNumbers(turns, owners, view);
  const out: PlayLogTurn[] = [];
  let members: PlayLogTurn[] = [], round = 0;
  const close = () => {
    if (!members.length) return;
    const inner = members;
    out.push({
      key: `round-${inner[0]!.key}`, label: `Round ${round}`, counts: inner.reduce((c, t) => addCounts(c, t.counts), ZERO),
      played: inner.flatMap((t) => t.played), runs: () => [], turns: inner,
    });
    members = [];
  };
  turns.forEach((turn, i) => {
    const row = rows[i]!;
    if (!turn) { close(); out.push(row); return; }
    if (numbers[i] !== round) { close(); round = numbers[i]!; }
    members.push(row);
  });
  close();
  return out;
}

/** The round of the view's own turn, numbered as the log's rows are. */
function currentRound(turns: readonly number[], owners: Readonly<Record<number, number>>, view: View): number | null {
  if (view.setup || view.players.length < 2) return null;
  const now = view.turn.number, all = turns.filter((t) => t > 0 && t < now);
  return roundNumbers([...all, now], { ...owners, [now]: view.turn_owner }, view).at(-1) ?? null;
}

/** Each turn's round (0 for the opening): one pass around the table from the
 * first player in the seating order, which is player order and keeps players
 * who left (core's original_seating). An extra turn stays in its round; a pass
 * back to an earlier seat starts the next. A turn whose owner no view showed
 * is placed by its number. */
function roundNumbers(turns: readonly number[], owners: Readonly<Record<number, number>>, view: View): number[] {
  const order = view.players.map((p) => p.player).sort((a, b) => a - b), n = order.length;
  const start = order.indexOf(owners[1] ?? order[0]!);
  const place = (turn: number) => {
    const i = owners[turn] === undefined || start < 0 ? -1 : order.indexOf(owners[turn]!);
    return i < 0 ? null : (i - start + order.length) % order.length;
  };
  const byNumber = (turn: number) => Math.floor((turn - 1) / n) + 1;
  let round = 0, prev: number | null = null;
  return turns.map((turn) => {
    if (!turn) return 0;
    if (prev === null) round = byNumber(turn);
    else if (turn !== prev) {
      const a = place(prev), b = place(turn), gap = turn - prev;
      round = a !== null && b !== null && gap > 0 && gap < order.length ? round + ((gap === 1 ? b < a : b <= a) ? 1 : 0) : Math.max(round, byNumber(turn));
    }
    prev = turn;
    return round;
  });
}
