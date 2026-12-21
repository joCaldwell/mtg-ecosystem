import { useMemo, useState } from 'react';
import type { PlayAdapter, PlayCard, PlayReveal, PlayTableModel } from '@multiverse/game-ui';
import type { DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { seatHandle, type TableDraft, type TablePick } from '../../decisions/table-choice.ts';
import type { TablePairing } from '../../decisions/table-pairing.ts';
import { coinPromptInterrupts, type QueuedCoin } from '../../presentation/coin-feed.ts';
import { heldSeat } from '../../presentation/live-beats.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import { decisionImage, type PrintedSource, type View } from '../../presentation/live-printings.ts';
import { withAttackers, withCurrent, withMove, withPairs, withSlotMarks, withTapped, type Move } from './live-table-model.ts';
import type { LivePayment } from './use-live-payment.ts';

export interface LiveTableViewInput {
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
  readonly pick: TablePick | null;
  readonly pairing: TablePairing | null;
  /** The open pick is among permanents on the battlefield. */
  readonly boardPick: boolean;
  readonly picks: TableDraft;
  readonly adapter: PlayAdapter;
  readonly move: Move | null;
  readonly payment: LivePayment;
  readonly acting: number | null;
  readonly passing: boolean;
  readonly beat: { readonly stack: readonly PlayCard[] | null; readonly owed: Parameters<typeof heldSeat>[1] };
  readonly ended: boolean;
  readonly coin?: QueuedCoin | undefined;
  readonly coinSources?: ReadonlyMap<string, PrintedSource> | undefined;
  readonly onCoinDone?: ((id: number) => void) | undefined;
  readonly reveal?: (Omit<PlayReveal, 'seat' | 'player'> & { readonly player: number }) | undefined;
  readonly onRevealDone?: ((id: number) => void) | undefined;
}

/** Builds the display table model (attackers row, drafted pairs/marks/taps,
 * beat-held seat stats and stack) plus coin/dice and reveal notices. */
export function useLiveTableView({
  own, model, ordered, view, cards, cardAt, aliases, chipNames, seatName, tones,
  request, asked, explanation, current, pick, pairing, boardPick, picks, adapter, move, payment,
  acting, passing, beat, ended, coin, coinSources, onCoinDone, reveal, onRevealDone,
}: LiveTableViewInput) {
  const bottoming = asked?.reason.reason === 'bottom_opening';
  // Pairs are drawn only while their decision is current.
  const fronted = useMemo(() => withAttackers(ordered, view, cards), [ordered, view, cards]);
  // The card a choice is about, such as a land entering, rings as what the
  // viewer is answering; it is not a pick.
  const about = current ? explanation?.about ?? pick?.subject?.handle ?? null : null;
  // Copies a pick numbered apart (Lethal Scheme's next creature to connive)
  // stay apart through the viewer's later choices from the same source, so
  // no pile regroups and reflows between the steps. Held as "source|handles".
  const [apart, setApart] = useState('');
  const asker = explanation?.source?.object ?? '';
  const split = current && !about ? pick?.options.flatMap(({ ordinal, handle }) => {
    const offer = ordinal && handle ? adapter.candidate?.(handle) : null;
    return offer && !offer.quiet && !offer.grouped ? [handle!] : [];
  }).join(' ') ?? '' : null;
  const numbered = split == null ? null : split && asker ? `${asker}|${split}` : '';
  const stays = current ? !!asker && apart.startsWith(`${asker}|`) : request?.player === view.viewer;
  const nextApart = numbered ?? (stays ? apart : '');
  if (nextApart !== apart) setApart(nextApart);
  // Creatures or artifacts picked to tap for a cost show tapped, pending, as staged lands do.
  const costTaps = current && pick && asked?.reason.reason === 'chosen_object_cost' && asked.reason.action === 'tap'
    ? pick.options.flatMap((option) => option.handle && picks[option.slot]?.includes(option.index) ? [option.handle] : []) : [];

  const shown = useMemo(() => {
    const base: PlayTableModel = current && pairing && asked ? withPairs(fronted, pairing, asked, picks)
      : about ? withCurrent(fronted, about, nextApart.slice(nextApart.indexOf('|') + 1))
      : (() => {
        // Cards chosen for the bottom sit lower and dimmer, as in the playtester.
        const bottom = current && bottoming && pick ? new Set(picks.flat().flatMap((index) => pick.options.filter((o) => o.index === index).map((o) => o.handle))) : null;
        return bottom?.size ? { ...fronted, hand: { ...fronted.hand, cards: fronted.hand.cards.map((card) => bottom.has(card.id) ? { ...card, setAside: true } : card) } } : fronted;
      })();
    const marked = withSlotMarks(base, { view, chipNames, tones, request, current, pick, asked, explanation, picks, aliases });
    return withTapped(withMove(marked, move), new Set([...payment.staged.map(p => p.plan.source), ...costTaps, ...payment.tapReserved.keys()]), payment.payment?.tapped ?? null);
  }, [current, fronted, pairing, asked, picks, bottoming, pick, payment.tapKey, move, payment.payment, aliases, explanation, chipNames, view.choosing, tones, request, apart]);

  // The table waits on another seat: its chip says so.
  const table = useMemo(() => {
    const waits = !shown.opponents ? shown
      : { ...shown, opponents: shown.opponents.map((seat) => ({ ...seat, acting: acting !== null && seat.id === seatHandle(acting) })) };
    // Life and hand size a beat has still to land read as they were until then.
    const held = beat.owed.size ? { ...waits, player: heldSeat(waits.player, beat.owed),
      ...(waits.opponents ? { opponents: waits.opponents.map((seat) => heldSeat(seat, beat.owed)) } : {}) } : waits;
    // An ended game's stack never resolves: the finished table shows none.
    const stackCards = ended ? [] : beat.stack;
    return stackCards && held.stack ? { ...held, stack: { ...held.stack, cards: stackCards } } : held;
  }, [shown, acting, beat.stack, beat.owed, ended]);

  const flip = coin?.outcome;
  const flipSource = flip?.source;
  const flipCard = flipSource?.object && !flipSource.gone ? cardAt(flipSource.object) : undefined;
  const flipPrinted = flipSource?.oracle_id ? coinSources?.get(flipSource.oracle_id) : undefined;
  const flipSeat = flip ? seatHandle(flip.player) : '';
  const flipPlayer = flipSeat === own ? model.player.name : model.opponents?.find((seat) => seat.id === flipSeat)?.name;
  const rollNotice = coin && flip && onCoinDone ? {
    outcome: { id: flip.id, coins: flip.kind === 'coin' ? flip.coins : [],
      dice: flip.kind === 'dice' ? flip.dice.map((die) => ({ sides: die.sides, value: die.natural })) : undefined, seat: flipSeat, player: flipPlayer ?? `Seat ${flip.player + 1}`,
      source: { card: flipCard?.id ?? null, name: flipCard?.face.name ?? flipPrinted?.name ?? null,
        image: decisionImage(flipCard, flipPrinted) } },
    early: coinPromptInterrupts(coin.prompt, current && request?.player === view.viewer ? request.token : null, passing),
    // A choice among permanents or a payment: the notice never stands in its way.
    clear: current && !passing && (!!pairing || boardPick || !!payment.payment || asked?.shape.shape === 'pay'),
    onDone: onCoinDone,
  } : null;
  const revealNotice = reveal && onRevealDone ? { reveal: { ...reveal, seat: seatHandle(reveal.player), player: seatName(reveal.player) }, onDone: onRevealDone } : null;

  return { shown, table, rollNotice, revealNotice };
}
