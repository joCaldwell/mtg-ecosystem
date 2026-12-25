import { voteLines } from '../../presentation/live-log-panel.ts';
import type { Vote } from '../../presentation/reveal-feed.ts';
import { seatName as tableName } from '../../presentation/seat-names.ts';
import { useMemo, useState } from 'react';
import type { PlayCard, PlayPile, PlayReveal, PlayTableModel } from '@multiverse/game-ui';
import type { DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { castCosts, costCuts, seatHandle, type TableDraft, type TablePick } from '../../decisions/table-choice.ts';
import type { TablePairing } from '../../decisions/table-pairing.ts';
import { coinPromptInterrupts, type QueuedCoin } from '../../presentation/coin-feed.ts';
import { seatForecasts, walkerForecast, type CombatForecast } from '../../presentation/combat-forecast.ts';
import { heldSeat } from '../../presentation/live-beats.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import { decisionImage, type PrintedSource, type View } from '../../presentation/live-printings.ts';
import { declareStep, mapCards, undeclared, withAway, withCosts, withCurrent, withCuts, withFights, withFront, withGivenUp, withMove, withPairs, withReasons, withSlotMarks, withTapped, withUncrossed, type Declaration, type Move } from './live-table-model.ts';
import type { LivePayment } from './use-live-payment.ts';
import type { Company } from './company.ts';
import type { SeatBubble } from './use-table-signals.ts';
import { useSeatNotes } from './WaitingBar.tsx';

export interface LiveTableViewInput {
  readonly visibleSeats: readonly string[] | undefined;
  /** The seat whose board shows in place of the viewer's, outside Panorama. */
  readonly focus: string | null;
  readonly own: string;
  readonly model: LiveTableModel;
  readonly ordered: PlayTableModel;
  readonly view: View;
  readonly cards: ReadonlyMap<string, PlayCard>;
  readonly cardAt: (id: string) => PlayCard | undefined;
  readonly aliases: ReadonlyMap<string, string>;
  readonly chipNames: ReadonlyMap<string, string>;
  readonly seatName: (player: number) => string;
  readonly tones: ReadonlyMap<number, number>;
  readonly request: DecisionRequest | null;
  readonly asked: DecisionRequest | null;
  readonly explanation: DecisionContext | null;
  readonly current: boolean;
  /** The last answer is on its way: what the table said for it still holds. */
  readonly inFlight: boolean;
  readonly pick: TablePick | null;
  readonly pairing: TablePairing | null;
  /** The open pick is among permanents on the battlefield. */
  readonly boardPick: boolean;
  readonly picks: TableDraft;
  /** The attackers the viewer last chose to exert. */
  readonly exerted: readonly string[];
  readonly move: Move | null;
  readonly payment: LivePayment;
  readonly company?: Company | undefined;
  readonly bubbles?: ReadonlyMap<string, SeatBubble> | undefined;
  readonly acting: number | null;
  readonly passing: boolean;
  readonly beat: { readonly stack: readonly PlayCard[] | null; readonly owed: Parameters<typeof heldSeat>[1]; readonly landing: ReadonlySet<string>; readonly skipRollThrough: number; readonly onRollLand: (id: number) => void };
  readonly ended: boolean;
  readonly forecast: readonly CombatForecast[] | undefined;
  /** The viewer picks attackers: any seat may come to have a forecast. */
  readonly attacking: boolean;
  readonly coin?: QueuedCoin | undefined;
  readonly coinSources?: ReadonlyMap<string, PrintedSource> | undefined;
  readonly onCoinDone?: ((id: number) => void) | undefined;
  readonly reveal?: (Omit<PlayReveal, 'seat' | 'player' | 'votes'> & { readonly player: number; readonly vote?: Vote }) | undefined;
  readonly onRevealDone?: ((id: number) => void) | undefined;
}

/** Builds the display table model (attackers row, drafted pairs/marks/taps,
 * beat-held seat stats and stack) plus coin/dice and reveal notices. */
export function useLiveTableView({
  visibleSeats, focus, own, model, ordered, view, cards, cardAt, aliases, chipNames, seatName, tones,
  request, asked, explanation, current, inFlight, pick, pairing, boardPick, picks, exerted, move, payment,
  company, bubbles, acting, passing, beat, ended, forecast, attacking, coin, coinSources, onCoinDone, reveal, onRevealDone,
}: LiveTableViewInput) {
  const bottoming = asked?.reason.reason === 'bottom_opening';
  // Pairs are drawn only while their decision is current.
  const costed = asked && (current || inFlight) ? asked : null;
  // The order the front row's blockers stand in, kept through the turn's combat; a replay may jump past its end.
  const places = useMemo(() => new Map<string, number>(), [view.turn.number]);
  const fronted = useMemo(() => withAway(withFront(costed ? withCuts(withCosts(ordered, castCosts(costed, explanation)), costCuts(costed, explanation)) : ordered, view, cards, visibleSeats, places),
    view, cards, new Set(visibleSeats ? [own, ...visibleSeats] : [focus ?? own])), [ordered, view, cards, costed, explanation, visibleSeats, focus, own, places]);
  // The card a choice is about, such as a land entering, rings as what the
  // viewer is answering; it is not a pick.
  const about = current ? explanation?.about ?? pick?.subject?.handle ?? null : null;
  // The cards one source has asked about in turn (Lethal Scheme's creatures
  // conniving), as "source|handles": they stay out of the pile of those still
  // to come, so an answered copy never rejoins them.
  const [answered, setAnswered] = useState('');
  const asker = explanation?.source?.object ?? '';
  const kept = (current ? asker && answered.startsWith(`${asker}|`) : request?.player === view.viewer) ? answered : '';
  const done = kept.slice(kept.indexOf('|') + 1).split(' ').filter(Boolean);
  const nextAnswered = current && asker && about && !done.includes(about) ? `${asker}|${[...done, about].join(' ')}` : kept;
  if (nextAnswered !== answered) setAnswered(nextAnswered);
  // Which copy is picked can matter only while permanents are chosen (a cost's
  // sacrifice included), not for priority, mana or the order of triggers.
  const choosing = current && boardPick && !pick?.ordered && !['priority', 'mana', 'mana_ability', 'mana_color'].includes(asked?.reason.reason ?? '');
  // Creatures or artifacts picked to tap for a cost show tapped, pending, as staged lands do.
  const costTaps = current && pick && asked?.reason.reason === 'chosen_object_cost' && asked.reason.action === 'tap'
    ? pick.options.flatMap((option) => option.handle && picks[option.slot]?.includes(option.index) ? [option.handle] : []) : [];

  // Exerting an attacker or paying to attack or block comes before the view
  // shows the declaration: its pairs stay drawn until then.
  const [declared, setDeclared] = useState<Declaration | null>(null);
  const declaring = current && pairing && pairing.role !== 'pair' && asked ? pairing : null;
  if (declaring ? declared?.asked !== asked || declared.picks !== picks || declared.pairing !== pairing : declared && !undeclared(declared, view))
    setDeclared(declaring ? { step: declareStep(view), pairing: declaring, asked: asked!, picks } : null);
  const pairs = current && pairing && asked ? { pairing, asked, picks } : declared;
  // Declaring again, or while core asks what to exert, no earlier answer shows.
  const exerting = declaring || current && asked?.reason.reason === 'optional_attack_costs' ? [] : exerted;

  const shown = useMemo(() => {
    const base: PlayTableModel = withUncrossed(pairs ? withPairs(fronted, pairs.pairing, pairs.asked, pairs.picks, exerting)
      : about ? withCurrent(fronted, about)
      : (() => {
        // Cards chosen for the bottom sit lower and dimmer, as in the playtester.
        const bottom = current && bottoming && pick ? new Set(picks.flat().flatMap((index) => pick.options.filter((o) => o.index === index).map((o) => o.handle))) : null;
        return bottom?.size ? { ...fronted, hand: { ...fronted.hand, cards: fronted.hand.cards.map((card) => bottom.has(card.id) ? { ...card, setAside: true } : card) } } : fronted;
      })());
    const marked = withSlotMarks(withReasons(withFights(base, view, !!current && pairing?.role === 'block'), choosing ? view : null, done.filter((id) => id !== about)), { view, chipNames, tones, request, current, pick, asked, explanation, picks, aliases });
    const pooled = payment.poolLeft && marked.player.pool ? { ...marked, player: { ...marked.player, pool: payment.poolLeft } } : marked;
    const paying = payment.lines.length ? { ...pooled, funds: payment.lines } : pooled;
    return withTapped(withMove(withGivenUp(paying, payment.givenUp), move), new Set([...payment.used, ...costTaps, ...payment.tapHeld, ...payment.givenUp.keys()]), payment.payment?.tapped ?? null);
  }, [current, fronted, pairing, declared, exerted, asked, picks, bottoming, pick, payment.tapKey, JSON.stringify([payment.poolLeft, payment.lines]), move, payment.payment, aliases, explanation, chipNames, view.choosing, tones, request, choosing, answered]);

  const notes = useSeatNotes(company, ended);
  // The table waits on another seat: its chip says so.
  const table = useMemo(() => {
    const waits = !shown.opponents ? (bubbles?.size ? { ...shown, player: { ...shown.player, bubble: bubbles.get(own) } } : shown)
      : { ...shown, player: bubbles?.size ? { ...shown.player, bubble: bubbles.get(own) } : shown.player,
        opponents: shown.opponents.map((seat) => ({ ...seat, acting: acting !== null && seat.id === seatHandle(acting), ...notes.get(seat.id), ...(bubbles?.has(seat.id) ? { bubble: bubbles.get(seat.id) } : {}) })) };
    // Life and hand size a beat has still to land read as they were until then.
    const held = beat.owed.size ? { ...waits, player: heldSeat(waits.player, beat.owed),
      ...(waits.opponents ? { opponents: waits.opponents.map((seat) => heldSeat(seat, beat.owed)) } : {}) } : waits;
    // A pile takes a card once it has landed there.
    const pile = (of: PlayPile): PlayPile => {
      const ids = of.ids?.filter((id) => !beat.landing.has(id));
      if (!ids || ids.length === of.ids!.length) return of;
      return { ...of, ids, count: of.count - of.ids!.length + ids.length, top: ids.length ? model.pileCards.get(of.id)?.find((card) => card.id === ids.at(-1)) ?? null : null };
    };
    const piled = beat.landing.size ? { ...held, piles: held.piles.map(pile),
      ...(held.opponents ? { opponents: held.opponents.map((seat) => seat.piles ? { ...seat, piles: seat.piles.map(pile) } : seat) } : {}) } : held;
    const said = seatForecasts(ended ? undefined : forecast, model.commanders);
    const seat = <T extends { readonly id?: string }>(of: T) => ({ ...of, forecast: said.get(of.id ?? own) ?? null });
    const told = said.size || attacking ? { ...piled, player: seat(piled.player), ...(piled.opponents ? { opponents: piled.opponents.map(seat) } : {}) } : piled;
    const walkers = ended ? [] : forecast?.filter((row) => row.permanent) ?? [];
    const foretold = walkers.length ? mapCards(told, (card) => walkerForecast(card, walkers)) : told;
    // An ended game's stack never resolves: the finished table shows none.
    const stackCards = ended ? [] : beat.stack;
    return stackCards && foretold.stack ? { ...foretold, stack: { ...foretold.stack, cards: stackCards } } : foretold;
  }, [shown, notes, bubbles, own, acting, beat.stack, beat.owed, beat.landing, model.pileCards, ended, forecast, attacking, model.commanders]);

  const flip = coin?.outcome;
  const flipSource = flip?.source;
  const flipCard = flipSource?.object && !flipSource.gone ? cardAt(flipSource.object) : undefined;
  const flipPrinted = flipSource?.oracle_id ? coinSources?.get(flipSource.oracle_id) : undefined;
  const flipSeat = flip ? seatHandle(flip.player) : '';
  const flipPlayer = flipSeat === own ? model.player.name : model.opponents?.find((seat) => seat.id === flipSeat)?.name;
  const rollNotice = coin && flip && onCoinDone ? {
    outcome: { id: flip.id, instant: flip.id <= beat.skipRollThrough, coins: flip.kind === 'coin' ? flip.coins : [],
      dice: flip.kind === 'dice' ? flip.dice.map((die) => ({ sides: die.sides, value: die.natural })) : undefined, seat: flipSeat, player: flipPlayer ?? tableName(flip.player),
      source: { card: flipCard?.id ?? null, name: flipCard?.face.name ?? flipPrinted?.name ?? null,
        image: decisionImage(flipCard, flipPrinted) } },
    early: coinPromptInterrupts(coin.prompt, current && request?.player === view.viewer ? request.token : null, passing),
    // A choice among permanents or a payment: the notice never stands in its way.
    clear: current && !passing && (!!pairing || boardPick || !!payment.payment || asked?.shape.shape === 'pay'),
    onLand: beat.onRollLand, onDone: onCoinDone,
  } : null;
  const revealNotice = reveal && onRevealDone ? { reveal: { ...reveal, seat: seatHandle(reveal.player), player: seatName(reveal.player), votes: reveal.vote && voteLines(reveal.vote, seatName) }, onDone: onRevealDone } : null;

  return { shown, table, rollNotice, revealNotice };
}
