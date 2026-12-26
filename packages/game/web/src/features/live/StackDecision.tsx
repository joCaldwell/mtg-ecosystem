import { useState } from 'react';
import { CenterStage, type LibraryRow, type PlayCard, type PlayFace, type PlayStackOrder, type PlayStage } from '@multiverse/game-ui';
import { triggerNames, unnumbered, type TableDraft, type TableOption, type TablePick } from '../../decisions/table-choice.ts';
import type { PilotNamed } from '../../decisions/payment.ts';
import { artOf, decisionImage, type PrintedSource } from '../../presentation/live-printings.ts';
import { withReminder } from '../../presentation/live-stack.ts';

/** The order's one row: the first card resolves first. */
const ORDER_ROW: LibraryRow = { id: 'order', label: 'Order', short: 'Resolves', key: 'o', ordered: true, first: 'Resolves first' };
/** The triggers with the same source that read the same, wherever core lists them. */
function alikeOf(options: readonly TableOption[]): readonly (readonly number[])[] {
  const alike = new Map<string, number[]>();
  for (const o of options) {
    const said = JSON.stringify([o.object, o.oracle, unnumbered(o), o.detail, o.about]);
    alike.set(said, [...alike.get(said) ?? [], o.index]);
  }
  return [...alike.values()];
}
/** The shown order with alike triggers that follow each other in it kept as
 * one entry, unless their pile was `split`; `parted` are the piles no longer together in it. */
function pilesOf(shown: readonly number[], options: readonly TableOption[], split: ReadonlySet<number>): { readonly entries: readonly (readonly number[])[]; readonly parted: readonly number[] } {
  const piles = new Map(alikeOf(options).filter((pile) => pile.length > 1 && !split.has(pile[0]!)).map((pile) => [pile[0]!, pile]));
  const entries: (readonly number[])[] = [], parted: number[] = [];
  for (let i = 0; i < shown.length; i += entries.at(-1)!.length) {
    const pile = piles.get(shown[i]!), whole = pile?.every((index, j) => shown[i + j] === index);
    if (pile && !whole) parted.push(pile[0]!);
    entries.push(whole ? pile! : [shown[i]!]);
  }
  return { entries, parted };
}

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

/** Ordering decisions on the centred stage, as scry is, never by opening
 * the stack list, so the board stays still: the viewer's simultaneous
 * triggers to order (CR 603.3b), dragged or moved with ←/→; a pick whose
 * every candidate is a stack object, such as a counterspell's target; and
 * which replacement effect applies first (CR 616.1), each its source card
 * with its replacement text. A pick stays there until a single pick is made;
 * one that mixes stack objects with cards on a board or players stays on the
 * table. The table, set aside by View table or Esc, keeps the draft. The
 * answer is the caller's: it maps the shown order, and a chosen card takes
 * its options. */
export function useStackDecision({ identity, current, ordering, choosing, replacing, outcomes, picks, stack, cardAt, printed, passedSource, aboutOf, effectOracle, player, title, source, rests, onTake }: {
  /** The decision's identity: a new one drops the order and shows the stage. */
  readonly identity: string;
  readonly current: boolean;
  /** Core's trigger order, its items in its listed order. */
  readonly ordering: TablePick | null;
  /** The current pick, other than priority's. */
  readonly choosing: TablePick | null;
  /** That pick chooses which replacement effect applies first. */
  readonly replacing: boolean;
  /** Core's labels say what each effect does instead ("Destroy Hyena Umbra
   * instead"), so they stand under the cards, not the printed lines. */
  readonly outcomes: boolean;
  readonly picks: TableDraft;
  readonly stack: readonly PlayCard[];
  readonly cardAt: (id: string) => PlayCard | undefined;
  readonly printed: ReadonlyMap<string, PrintedSource>;
  /** The face of a trigger's source that has left, or of an emblem. */
  readonly passedSource?: ((named: PilotNamed) => PlayFace | null) | undefined;
  /** "About: Hill Giant", for the objects a created trigger is about. */
  readonly aboutOf: (handles: readonly string[]) => string;
  /** The card an ongoing effect came from. */
  readonly effectOracle: (effect: string) => string | undefined;
  /** The viewer's name, as a trigger's controller. */
  readonly player: string;
  readonly title: string;
  readonly source: string | null;
  /** New targets for what has them already: keeping them is an answer. */
  readonly rests: boolean;
  /** Takes or gives back a chosen card's options, as a click on it does. */
  readonly onTake: (options: readonly TableOption[]) => void;
}): StackDecision {
  const [triggerOrder, setTriggerOrder] = useState<{ readonly identity: string; readonly order: readonly number[] } | null>(null);
  const [split, setSplit] = useState<{ readonly identity: string; readonly piles: ReadonlySet<number> } | null>(null);
  const [away, setAway] = useState<string | null>(null);
  const shown = ordering ? triggerOrder?.identity === identity ? triggerOrder.order : alikeOf(ordering.options).flat() : null;
  // Rooms and rules already have titles. An emblem's bare line needs its maker (CR 114.4).
  const names = triggerNames(ordering?.options ?? [], (option, text) => passedSource?.(option.object ? { oracle_id: option.oracle } : { emblem: text })?.name);
  const linesOf = (option: TableOption, name: string) => [withReminder(option.detail || name, option.oracle ? printed.get(option.oracle)?.text : null), ...(option.about ? [aboutOf(option.about)] : [])];
  const orderCards = ordering && shown ? shown.flatMap((index) => ordering.options.filter((option) => option.index === index).map((option): PlayCard => {
    const from = option.object ? cardAt(option.object) : undefined, card = option.oracle ? printed.get(option.oracle) : undefined, image = decisionImage(from, card);
    const lines = linesOf(option, option.label), text = lines.join(' · ');
    return { id: `order:${option.index}`, face: { name: names.get(option.index)!.name, image, art: artOf(image), typeLine: 'Triggered ability', text },
      onStack: { ability: true, tone: 0, controller: player, lines } };
  })) : null;
  // On the stage alike triggers are one pile, moved together.
  const apart = split?.identity === identity ? split.piles : new Set<number>();
  const order: PlayStackOrder | null = orderCards && {
    cards: orderCards,
    // A pile the stack's list takes apart stays apart: no card on the stage joins another as it moves.
    onChange: (ids) => {
      const next = ids.map((id) => Number(id.slice('order:'.length))), { parted } = pilesOf(next, ordering!.options, apart);
      setTriggerOrder({ identity, order: next });
      if (parted.length) setSplit({ identity, piles: new Set([...apart, ...parted]) });
    },
  };
  const piles = new Map(ordering && shown ? pilesOf(shown, ordering.options, apart).entries.map((pile) => [`order:${pile[0]}`, pile]) : []);
  const stageCard = (id: string): PlayCard => {
    const card = orderCards!.find((c) => c.id === id)!, pile = piles.get(id);
    if (!pile || pile.length < 2) return card;
    // No one trigger's number stands for the pile.
    const option = ordering!.options.find((o) => o.index === pile[0])!, lines = linesOf(option, unnumbered(option));
    return { ...card, face: { ...card.face, name: names.get(pile[0]!)!.alike, text: lines.join(' · ') }, onStack: { ...card.onStack!, lines } };
  };
  // Every candidate a stack object, or a replacement's source on the table;
  // open until a single pick is made.
  const offers = choosing ? choosing.options.filter((option) => option.index !== choosing.pass) : [];
  const open = offers.length > 0 && (!choosing!.single || picks.every((slot) => !slot?.length));
  const onStack = new Map(stack.map((card) => [card.id, card]));
  // A hit's effect may come from a spell that is gone: its printed card stands for it.
  const sourceCard = (option: TableOption): Pick<PlayCard, 'face'> | undefined => {
    const on = option.hit ? option.hit.source : option.handle, gone = option.hit && printed.get(effectOracle(option.hit.effect) ?? '');
    return (on ? cardAt(on) : undefined) ?? (gone && { face: { name: gone.name, image: decisionImage(undefined, gone) } });
  };
  // The card asked about stands for its own effect (rebound), which names no source.
  const shownBy = (option: TableOption) => sourceCard(option) ?? (choosing?.subject?.handle && offers.some(sourceCard) ? cardAt(choosing.subject.handle) : undefined);
  const effects = open && replacing && offers.every(shownBy)
    ? offers.map((option) => { const card = shownBy(option)!;
      // A hit says what it comes to first ("Colossal Dreadmaw · 6 → 0 to you"); the card above names the effect.
      const lead = option.hit && [card.face.name, option.hit.line].find((name) => name && option.label.startsWith(`${name} · `));
      // A bare keyword ("Dredge 3") goes on with core's words for what it does.
      const does = /[a-z\d]$/i.test(option.detail) && option.label.startsWith(`${card.face.name}: `) ? `: ${option.label.slice(card.face.name.length + 2)}` : '';
      const lines = option.hit ? [[lead ? option.label.slice(lead.length + 3) : option.label, option.detail].filter(Boolean).join('. ')] : [!outcomes && option.detail ? option.detail + does : option.label];
      return { options: [option], card: { ...card, id: `effect:${option.index}`,
        onStack: { ability: true, tone: 0, controller: player, lines } } satisfies PlayCard }; })
    : null;
  // For one target, triggers and copies that read alike, with the very same
  // targets, are one card with their number, which takes the topmost.
  const alikeKey = ({ onStack: info }: PlayCard) => info?.run ? JSON.stringify([info.run, info.targets?.map((t) => [t.card, t.seat, t.stack])]) : '';
  const alike = new Map<string, string[]>();
  for (const card of [...stack].reverse()) if (choosing?.single && card.onStack?.run && offers.some((option) => option.handle === card.id))
    alike.set(alikeKey(card), [...alike.get(alikeKey(card)) ?? [], card.id]);
  const kin = (card: PlayCard) => alike.get(alikeKey(card)) ?? [card.id];
  const aimed = !effects && open && offers.every((option) => option.handle && onStack.has(option.handle))
    ? [...stack].reverse().filter((card) => kin(card)[0] === card.id).flatMap((card) => {
      // One card per candidate: a stack object offered twice shows each, by its label.
      const mine = offers.filter((option) => option.handle === card.id), indexes = [...new Set(mine.map((option) => option.index))];
      return indexes.map((index) => ({ options: mine.filter((option) => option.index === index), card: indexes.length === 1 ? card
        : { ...card, id: `${card.id}:${index}`, onStack: { ...card.onStack!, lines: [mine.find((option) => option.index === index)!.label] } } }));
    })
    : null;
  const choices = new Map((effects ?? aimed ?? []).map((choice) => [choice.card.id, choice]));
  const ids = [...choices.keys()];
  const chosen = ids.filter((id) => choices.get(id)!.options.some((option) => picks[option.slot]?.includes(option.index)));

  if (!order && !choices.size) return { order, shown, stage: null, view: null };
  const hidden = away === identity;
  const onToggle = () => setAway(hidden ? null : identity);
  const content = order
    ? <CenterStage key={identity} title={title} source={source} stacked busy={!current} card={stageCard}
      rows={[ORDER_ROW]} placement={{ [ORDER_ROW.id]: [...piles.keys()] }}
      copies={(id) => piles.get(id)?.length ?? 1} onSplit={(id) => setSplit({ identity, piles: new Set([...apart, piles.get(id)![0]!]) })}
      onChange={(placement) => setTriggerOrder({ identity, order: (placement[ORDER_ROW.id] ?? []).flatMap((id) => piles.get(id) ?? []) })} />
    : <CenterStage key={identity} title={title} source={source} stacked owners={!!aimed} busy={!current} card={(id) => choices.get(id)!.card}
      copies={(id) => aimed ? kin(choices.get(id)!.card).length : 1}
      choose={{ ids, rests, max: choosing!.single ? 1 : ids.length, chosen,
        onChoose: (next) => { const id = [...next, ...chosen].find((x) => next.includes(x) !== chosen.includes(x)); if (id) onTake(choices.get(id)!.options); } }} />;
  return { order, shown, stage: { open: !hidden, onToggle, content },
    view: { id: 'view', label: hidden ? 'Show cards' : 'View table', onSelect: onToggle } };
}
