import { useState } from 'react';
import { CenterStage, type LibraryRow, type PlayCard, type PlayStackOrder, type PlayStage } from '@multiverse/game-ui';
import type { TableDraft, TablePick } from '../../decisions/table-choice.ts';
import { artOf, decisionImage, type PrintedSource } from '../../presentation/live-play.ts';

/** The order's one row: the first card resolves first. */
const ORDER_ROW: LibraryRow = { id: 'order', label: 'Order', short: 'Resolves', key: 'o', ordered: true, first: 'Resolves first' };

/** A decision about the stack as the live table shows it. */
export interface StackDecision {
  /** The viewer's triggers in their shown order, for the stack list too. */
  readonly order: PlayStackOrder | null;
  /** That order as core's item indexes, the first to resolve first. */
  readonly shown: readonly number[] | null;
  /** The stage, open or set aside; null with no stack decision. */
  readonly stage: PlayStage | null;
  /** The bar's toggle between the stage and the table. */
  readonly view: { readonly id: string; readonly label: string; readonly onSelect: () => void } | null;
}

/** Decisions about the stack on the centred stage, as scry is, never by
 * opening the stack list, so the board stays still: the viewer's
 * simultaneous triggers to order (CR 603.3b), dragged or moved with ←/→,
 * and a pick whose every candidate is a stack object, such as a
 * counterspell's target, until a single pick is made. A pick that mixes
 * stack objects with cards on a board or players stays on the table. The
 * table, set aside by View table or Esc, keeps the draft. The answer is the
 * caller's: it maps the shown order, and a chosen card takes its options. */
export function useStackDecision({ identity, current, ordering, choosing, picks, stack, cardAt, printed, player, title, source, onTake }: {
  /** The decision's identity: a new one drops the order and shows the stage. */
  readonly identity: string;
  readonly current: boolean;
  /** Core's trigger order, its items in its listed order. */
  readonly ordering: TablePick | null;
  /** The current pick, other than priority's. */
  readonly choosing: TablePick | null;
  readonly picks: TableDraft;
  readonly stack: readonly PlayCard[];
  readonly cardAt: (id: string) => PlayCard | undefined;
  readonly printed: ReadonlyMap<string, PrintedSource>;
  /** The viewer's name, as a trigger's controller. */
  readonly player: string;
  readonly title: string;
  readonly source: string | null;
  /** Takes or gives back a chosen stack object's options, as a click on it does. */
  readonly onTake: (id: string) => void;
}): StackDecision {
  const [triggerOrder, setTriggerOrder] = useState<{ readonly identity: string; readonly order: readonly number[] } | null>(null);
  const [away, setAway] = useState<string | null>(null);
  const shown = ordering ? triggerOrder?.identity === identity ? triggerOrder.order : ordering.options.map((option) => option.index) : null;
  const orderCards = ordering && shown ? shown.flatMap((index) => ordering.options.filter((option) => option.index === index).map((option): PlayCard => {
    const from = option.object ? cardAt(option.object) : undefined, image = decisionImage(from, option.oracle ? printed.get(option.oracle) : undefined);
    const text = option.detail || option.label;
    return { id: `order:${option.index}`, face: { name: option.label, image, art: artOf(image), typeLine: 'Triggered ability', text },
      onStack: { ability: true, tone: 0, controller: player, source: option.object, lines: [text] } };
  })) : null;
  const order: PlayStackOrder | null = orderCards && {
    cards: orderCards,
    onChange: (ids) => setTriggerOrder({ identity, order: ids.map((id) => Number(id.slice('order:'.length))) }),
  };
  // Every candidate a stack object, open until a single pick is made.
  const offers = choosing ? choosing.options.filter((option) => option.index !== choosing.pass) : [];
  const onStack = new Map(stack.map((card) => [card.id, card]));
  const aimed = offers.length > 0 && offers.every((option) => option.handle && onStack.has(option.handle))
    && (!choosing!.single || picks.every((slot) => !slot?.length));
  const ids = aimed ? [...stack].reverse().filter((card) => offers.some((option) => option.handle === card.id)).map((card) => card.id) : [];
  const chosen = aimed ? ids.filter((id) => offers.some((option) => option.handle === id && picks[option.slot]?.includes(option.index))) : [];

  if (!order && !aimed) return { order, shown, stage: null, view: null };
  const hidden = away === identity;
  const onToggle = () => setAway(hidden ? null : identity);
  const content = order
    ? <CenterStage key={identity} title={title} source={source} stacked busy={!current} card={(id) => orderCards!.find((card) => card.id === id)!}
      rows={[ORDER_ROW]} placement={{ [ORDER_ROW.id]: order.cards.map((card) => card.id) }}
      onChange={(placement) => order.onChange(placement[ORDER_ROW.id] ?? [])} />
    : <CenterStage key={identity} title={title} source={source} stacked busy={!current} card={(id) => onStack.get(id)!}
      choose={{ ids, max: choosing!.single ? 1 : ids.length, chosen,
        onChoose: (next) => { const id = [...next, ...chosen].find((x) => next.includes(x) !== chosen.includes(x)); if (id) onTake(id); } }} />;
  return { order, shown, stage: { open: !hidden, onToggle, content },
    view: { id: 'view', label: hidden ? 'Show cards' : 'View table', onSelect: onToggle } };
}
