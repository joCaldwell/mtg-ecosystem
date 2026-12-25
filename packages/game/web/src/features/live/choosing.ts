import { seatName } from '../../presentation/seat-names.ts';
import type { PlayBadge } from '@multiverse/game-ui';
import { seatHandle } from '../../decisions/table-choice.ts';
import { answerWords } from '../../presentation/live-faces.ts';
import type { View } from '../../presentation/live-printings.ts';

/* A choice under way as core shows it to every seat (`view.choosing`): who
 * the table waits on, the picks announced so far and the earlier answers to a
 * "you may" each player answers in turn. Nothing core leaves out is guessed. */

type Names = ReadonlyMap<string, string>;
const nameIn = (names: Names, player: number) => names.get(seatHandle(player)) ?? seatName(player);

/** The public decision another seat owes (CR 101.4, 608.2d), and what it is
 * doing: "declaring attackers" (CR 508.1), "paying" (core's public mark,
 * CR 601.2g-h), "choosing for Seat 3". */
export function othersChoice(view: View, names: Names): { readonly chooser: number; readonly doing: string } | null {
  const choosing = view.choosing;
  if (view.priority !== null || !choosing || choosing.chooser === view.viewer) return null;
  const { chooser, member } = choosing;
  // CR 508.1: the step opens with the declaration; any later choice in it
  // (an attack trigger's) comes once combat lists the attackers.
  if (view.turn.step === 'declare_attackers' && view.combat.length === 0) return { chooser, doing: 'declaring attackers' };
  if (choosing.paying) return { chooser, doing: 'paying' };
  const forWhom = member === chooser ? '' : member === view.viewer ? ' for you' : names.has(seatHandle(member)) ? ` for ${nameIn(names, member)}` : '';
  return { chooser, doing: `choosing${forWhom}` };
}

/** What the table waits on when no seat is the bar's to name. */
export function waitingTitle(view: View, names: Names): string {
  if (view.setup) return 'Waiting for opening hands';
  const chooser = view.choosing && view.choosing.chooser !== view.viewer && names.get(seatHandle(view.choosing.chooser));
  if (view.priority === null) return chooser ? `${chooser} is ${view.choosing!.paying ? 'paying' : 'choosing'}` : 'Waiting for the game';
  return view.priority === view.viewer ? 'Waiting for the table' : `${seatName(view.priority)} has priority`;
}

/** The answers given so far, in turn order, as a vote's ballots read:
 * "Seat 2 → yes · You → no", or what each named: "Seat 2 → bottom". A player
 * core lists no answer for is not named. */
export function answersSoFar(view: View, names: Names): string | null {
  const { answers = [], named = [] } = view.choosing ?? {};
  return [
    ...answers.map(([player, accepted]) => [player, accepted ? 'yes' : 'no'] as const),
    ...named.map(({ player, answer }) => [player, answerWords(answer, (seat) => nameIn(names, seat))] as const),
  ].map(([player, said]) => `${nameIn(names, player)} → ${said}`).join(' · ') || null;
}

/** Core's announced picks, named by the fate core gives them. A set `kept`
 * one pick at a time marks them for its keeper, even before the next draft
 * binds, so a card kept for one slot does not read as fresh for the next.
 * Every other view marks them in the colour of the player whose set it is,
 * and never guesses a fate core does not name. */
export function pickMarks(view: View, names: Names, tones: ReadonlyMap<number, number>, asked: boolean): readonly (readonly [string, PlayBadge])[] {
  const { picks = [], fate: named, chooser } = view.choosing ?? {};
  const keeping = named === 'kept' && chooser === view.viewer && asked;
  const fate = named === 'kept' ? 'Kept' : named === 'sacrificed' ? 'Sacrificed' : 'Chosen';
  return picks.map(([member, handle]) => {
    const label = `${fate} for ${member === view.viewer ? 'you' : nameIn(names, member)}`;
    return [handle, keeping ? { key: 'kept', short: fate, label, tone: 'neutral' } : { key: 'chosen', short: fate, label, seat: tones.get(member) ?? 0 }] as const;
  });
}
