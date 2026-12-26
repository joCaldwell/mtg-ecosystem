import type { View } from '../../presentation/live-printings.ts';
import { othersChoice } from './choosing.ts';

/** Another person of a shared game who is not out of it, in the site's words (`GameSeatView`). */
export interface TablePerson {
  readonly seat: number; readonly online: boolean;
  /** How long their open decision has waited, and how long their browser has been gone. */
  readonly waited_ms?: number | undefined; readonly away_ms?: number | undefined;
  readonly can_pass?: boolean | undefined;
  /** Who plays their seat instead of them: the table, which only passes, or a bot. */
  readonly played_by?: 'passive' | 'bot' | undefined;
  readonly changes?: number | undefined;
  /** They can't come back. */
  readonly gone?: boolean | undefined;
}
/** Fixed phrases in games with friends; mirrors `shared/together.ts`. */
export const TABLE_PHRASES = [
  ['hello', 'Hello!'],
  ['nice', 'Nice play!'],
  ['thinking', 'Thinking...'],
  ['oops', 'Oops'],
  ['gg', 'Good game'],
] as const;
export type TablePhrase = typeof TABLE_PHRASES[number][0];
export type TableSignal = TablePhrase | 'nudge';
/** Transient phrase or nudge from another seat, carried on status reads. */
export interface TableSignalEvent { readonly id: string; readonly seat: number; readonly say: TableSignal }

/** The other people of a shared game, as the site told at `at` (this page's clock). */
export interface Company {
  readonly people: readonly TablePerson[]; readonly at: number;
  /** Has the table pass for them until they are back; false when nothing came of it. */
  readonly pass?: ((seat: number) => Promise<boolean>) | undefined;
  /** Nudges everyone visibly awaited for 30s or more; false when refused or over limit. */
  readonly nudge?: (() => Promise<boolean>) | undefined;
  /** Sends one of the five fixed phrases to the other people at the table. */
  readonly say?: ((phrase: TablePhrase) => Promise<boolean>) | undefined;
  /** When phrases close after an ended game (epoch ms); absent while live/paused. */
  readonly sayUntil?: number | undefined;
  /** Transient phrases and nudges for this viewer from the latest status read. */
  readonly signals?: readonly TableSignalEvent[] | undefined;
  /** Signal IDs already handled for this game on this page, preserved across table remounts. */
  readonly seen?: Set<string> | undefined;
  /** Who had played the viewer's seat until this page took it back, once for each time. */
  readonly back?: { readonly from: 'passive' | 'bot'; readonly id: string } | undefined;
}

/** The people the table waits for, never a bot: whoever the view says owes a decision. */
export function waitedFor(view: View, company: Company): readonly TablePerson[] {
  const chooser = view.setup ? view.choosing?.chooser : view.priority ?? othersChoice(view, new Map())?.chooser;
  return chooser === view.viewer ? [] : company.people.filter((person) => person.seat === chooser && !person.played_by && !person.gone);
}

/** What a person's clock counts: a mulligan or any new event is a new decision. */
export function waitKey(view: View, seat: number, cursor: string): string {
  const setup = view.setup?.players.find((p) => p.player === seat);
  return setup ? `${setup.kept ? 'ready' : `hand:${setup.mulligans_taken}`}` : cursor;
}

/** A site's fact this late after a decision opened here is about that decision,
 * not the one before: the site reads the game every five seconds, the page the site. */
const SETTLED_MS = 10_000;
export interface Clock { readonly key: string; readonly seen: number; readonly start: number; readonly opening: boolean }
/** When a person's open decision began on this page's clock. A page opened in
 * the middle of it takes the site's word at once, though that may still be
 * about the decision before, and again once settled; others only once settled. */
export function waitClock(clock: Clock | undefined, key: string, person: TablePerson, at: number, now: number, opening: boolean): Clock {
  const kept = clock?.key === key ? clock : { key, seen: now, start: now, opening }, settled = at > kept.seen + SETTLED_MS;
  if (person.waited_ms === undefined || !(kept.opening || settled)) return kept;
  const told = at - person.waited_ms;
  if (kept.opening && settled) return { ...kept, start: told, opening: false };
  return told < kept.start ? { ...kept, start: told } : kept;
}

export interface Opened { readonly cursor: string; readonly stands: boolean }
/** The event this page found the game at: where it opened, or where the game last
 * stood still. A paused game names nobody, so its clocks are gone when it goes on. */
export function openedAt(was: Opened | undefined, cursor: string, company: Company | undefined): Opened {
  const stands = company?.people.length === 0;
  return { cursor: was && (was.stands || !stands) ? was.cursor : cursor, stands };
}

/** 0:42, 12:05, 1:02:03. */
export function clockText(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000)), two = (n: number) => String(n).padStart(2, '0');
  return s < 3600 ? `${Math.floor(s / 60)}:${two(s % 60)}` : `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}

/** What the log is still to say of who plays the people's seats. Told from what holds
 * now and what the log has, so a page opened late says it once too. `known` has each
 * seat's changes as this page last read them: a whole absence may lie between two reads. */
export function seatLines(has: (key: string) => boolean, company: Company, viewer: number, known: ReadonlyMap<number, number>): { readonly key: string; readonly player: number; readonly parts: readonly string[] }[] {
  const key = (seat: number, changes: number) => `seat:${seat}:${changes}`;
  const lines = company.people.flatMap(({ seat, played_by, gone, changes = 0 }) =>
    played_by === 'passive' ? [{ key: key(seat, changes), player: seat, parts: ['Is away: the table passes for them'] }]
      : played_by === 'bot' ? [{ key: key(seat, changes), player: seat, parts: [gone ? 'Left the game: a bot plays on' : 'Was away too long: a bot plays on'] }]
      : changes && has(key(seat, changes - 1)) ? [{ key: key(seat, changes), player: seat, parts: ['Is back'] }]
      : changes > (known.get(seat) ?? changes) ? [{ key: key(seat, changes), player: seat, parts: ['Was away for a moment and is back'] }] : []);
  if (company.back) lines.push({ key: `seat:${company.back.id}`, player: viewer, parts: [company.back.from === 'bot' ? 'Came back: a bot had played for you' : 'Came back: the table had passed for you'] });
  return lines.filter((line) => !has(line.key));
}

/** Whether the viewer used a card of their opening hand: put onto the
 * battlefield, or revealed for its first upkeep (CR 103.6). Core then asks
 * for the next one, and with none left nothing is left to confirm. */
export function usedOpeningHand(view: View): boolean {
  return view.objects.some((o) => o.zone.zone === 'battlefield' && o.controller === view.viewer)
    || !!view.effects?.some((e) => e.kind === 'delayed_trigger' && e.origin.controller === view.viewer);
}
