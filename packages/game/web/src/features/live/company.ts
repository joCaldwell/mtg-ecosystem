import type { View } from '../../presentation/live-printings.ts';
import { othersChoice } from './choosing.ts';

/** Another person still in a shared game: their seat, whether their browser
 * is at the table, and how long the site says their open decision has waited. */
export interface TablePerson { readonly seat: number; readonly online: boolean; readonly waited_ms?: number | undefined }
/** The other people of a shared game, as the site told at `at` (this page's clock). */
export interface Company { readonly people: readonly TablePerson[]; readonly at: number }

/** The people the table waits for, never a bot. While opening hands are used
 * the view names nobody, so there the site's own facts say who has yet to answer. */
export function waitedFor(view: View, company: Company): readonly TablePerson[] {
  const { people } = company;
  const seat = (player: number | null | undefined) => people.filter((person) => person.seat === player);
  if (view.setup) {
    const mine = view.setup.players.find((p) => p.player === view.viewer);
    if (mine && !mine.kept) return [];
    const open = view.setup.players.filter((p) => !p.kept);
    return open.length ? people.filter((person) => open.some((p) => p.player === person.seat))
      : view.choosing?.chooser === view.viewer ? [] : people.filter((person) => person.waited_ms !== undefined);
  }
  if (view.priority !== null) return view.priority === view.viewer ? [] : seat(view.priority);
  return seat(othersChoice(view, new Map())?.chooser);
}

/** What a person's clock counts: a mulligan or any new event is a new decision. */
export function waitKey(view: View, seat: number, cursor: string): string {
  const setup = view.setup?.players.find((p) => p.player === seat);
  return setup ? `${setup.kept ? 'ready' : `hand:${setup.mulligans_taken}`}` : cursor;
}

/** A site's fact this late after a decision opened here is about that decision,
 * not the one before: the site reads the game every five seconds, the page the site. */
const SETTLED_MS = 10_000;
export interface Clock { readonly key: string; readonly start: number; readonly opening: boolean }
/** When a person's open decision began on this page's clock. A page opened
 * in the middle of it takes the site's word at once, others only once settled. */
export function waitClock(clock: Clock | undefined, key: string, person: TablePerson, at: number, now: number, opening: boolean): Clock {
  const kept = clock?.key === key ? clock : { key, start: now, opening };
  if (person.waited_ms === undefined || !(kept.opening || at > kept.start + SETTLED_MS)) return kept;
  const told = at - person.waited_ms;
  return told < kept.start ? { ...kept, start: told } : kept;
}

/** 0:42, 12:05, 1:02:03. */
export function clockText(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000)), two = (n: number) => String(n).padStart(2, '0');
  return s < 3600 ? `${Math.floor(s / 60)}:${two(s % 60)}` : `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}

/** Whether the viewer used a card of their opening hand: put onto the
 * battlefield, or revealed for its first upkeep (CR 103.6). Core then asks
 * for the next one, and with none left nothing is left to confirm. */
export function usedOpeningHand(view: View): boolean {
  return view.objects.some((o) => o.zone.zone === 'battlefield' && o.controller === view.viewer)
    || !!view.effects?.some((e) => e.kind === 'delayed_trigger' && e.origin.controller === view.viewer);
}
