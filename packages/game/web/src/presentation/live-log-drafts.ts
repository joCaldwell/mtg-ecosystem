import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import { causesOf, type Resolving, type Under } from './log-causes.ts';
import { list, sameCard, shape, type Card, type Did, type LogEntry, type LogPart, type VisibleObject } from './log-lines.ts';
import type { Placed } from './live-log-details.ts';
import type { View } from './live-printings.ts';

export type ZoneName = VisibleObject['zone']['zone'];
export type Offer = { readonly [answer in 'accept' | 'decline']?: string | undefined };

/** The zones a reveal names, as the table labels them. */
export const ZONE_NAMES: Record<ZoneName, string> = {
  battlefield: 'Battlefield', graveyard: 'Graveyard', exile: 'Exile', library: 'Library', hand: 'Hand', command: 'Command zone', stack: 'Stack',
};

export const ZONE_WORDS: Record<ZoneName, string> = {
  battlefield: 'the battlefield', graveyard: 'the graveyard', exile: 'exile', library: 'the library', hand: 'hand', command: 'the command zone', stack: 'the stack',
};

export const END_WORDS = { top: ' on top of the library', bottom: ' on the bottom of the library' } as const;

/** One view's lines, as drafts: a grouped line gains cards until it is built. */
export interface Draft {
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

export class Lines {
  readonly drafts: Draft[] = [];
  readonly #groups = new Map<string, Draft>();
  /** The view's turn, and the turn of the view before it. One diff can span
   * cleanup and the next turn's untap, upkeep and draw; then a line belongs
   * to the earlier turn unless it is a draw, a land, a spell, combat or an
   * ability still on the stack, which pass `now`: no turn ends while the
   * stack holds anything (CR 500.2). What follows core's proof that the next
   * turn began passes `now` too (`nextTurnAt`). */
  readonly now: number;
  readonly earlier: number;
  readonly #began: number;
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
  constructor(now: number, earlier: number, view: View, events: readonly VisibleTableEvent[] = [], before: View | null = null, open: Resolving | null = null, called: ReadonlyMap<string, LogPart> = new Map()) {
    this.now = now; this.earlier = earlier; this.called = new Map(called);
    this.#began = before && now === earlier + 1 ? nextTurnAt(before, events) : Infinity;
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
  /** The turn a line at `at` falls in, where nothing else says. */
  #turn(): number { return this.at !== undefined && this.at >= this.#began ? this.now : this.earlier; }
  add(player: number, parts: LogPart[], extra: Draft['extra'] = {}, turn = this.#turn()): Draft {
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
  group(player: number, verb: string, object: Card, { after = [] as readonly LogPart[], drawn = false, subject = false, turn = this.#turn(), rest = 0, what = undefined as Did['what'] | undefined, flat = false } = {}): void {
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

/** The first event that can only be the next turn's: a phase-in (CR 502.1) or
 * its draw (CR 504.1), which `before`'s turn has behind it or gives another
 * player. Core marks no turn's start and sends nothing for the untap step, so
 * what precedes that event stays unplaced. */
function nextTurnAt(before: View, events: readonly VisibleTableEvent[]): number {
  let turnBased = false;
  for (const [i, e] of events.entries()) {
    if (e.kind === 'batch') turnBased = e.cause.kind === 'turn';
    else if (turnBased && (e.kind === 'phased_in' || (e.kind === 'drawn' && (e.player !== before.turn_owner || !['untap', 'upkeep'].includes(before.turn.step))))) return i;
  }
  return Infinity;
}

/** A player's place in APNAP order from the view's active player (CR 101.4). */
export const apnap = (view: View) => {
  const order = view.live_turn_order, start = Math.max(0, order.indexOf(view.active ?? -1));
  return (player: number) => (order.indexOf(player) - start + order.length) % order.length;
};

export const turnOf = (view: View) => (view.setup ? 0 : view.turn.number);

/** The index of the first of core's events that matches, if any. */
export const eventAt = (events: readonly VisibleTableEvent[], match: (e: VisibleTableEvent) => boolean) => {
  const i = events.findIndex(match);
  return i < 0 ? undefined : i;
};

/** The card an object had become by this view, through every move core made of it. */
export function ended(events: readonly VisibleTableEvent[], handle: string | null | undefined, now: ReadonlyMap<string, VisibleObject>): VisibleObject | undefined {
  for (const e of events) if (handle && !now.has(handle) && e.kind === 'moved' && e.previous === handle) handle = e.successor;
  return handle ? now.get(handle) : undefined;
}

/** The controller of the stack object whose resolution or cost event `at` is. */
export const causer = (lines: Lines, before: View, view: View, at: number) => {
  const under = lines.causes[at];
  return under?.startsWith('r:') || under?.startsWith('c:') ? [...before.stack, ...view.stack].find((s) => s.handle === under.slice(2))?.controller : undefined;
};

/** "Drew a card" or "Drew N cards": draws whose cards this viewer can't name. */
export function drew(lines: Lines, player: number, n: number): void {
  if (n > 0) lines.add(player, [`Drew ${n === 1 ? 'a card' : `${n} cards`}`], { counts: { drawn: n }, hidden: n, did: { what: 'drew', n } }, lines.now);
}
