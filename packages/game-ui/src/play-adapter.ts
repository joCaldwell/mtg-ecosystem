import type { PlayBadge, PlayCard, PlayLane, PlayManaColor, PlayPile, PlayPlace, PlayTableModel, PlayZone } from './play-model.ts';

export interface PlayMenuItem {
  readonly id: string;
  readonly label: string;
  /** A key hint such as "T" or "Shift+L". */
  readonly hint?: string;
  /** A value shown at the end of the row, such as a counter count. */
  readonly detail?: string;
  /** Its full text on hover, such as the ability's own rules text. */
  readonly title?: string;
  readonly disabled?: boolean;
  readonly tone?: 'cut';
  readonly separated?: boolean;
  /** Keep the menu open after choosing, for repeated adjustments. */
  readonly keepOpen?: boolean;
  readonly onSelect?: () => void;
  /** Opens the table's counter panel for the menu's cards instead of `onSelect`. */
  readonly opens?: 'counters';
  /** The cards that panel is for, when they are not the menu's own. */
  readonly ids?: readonly string[];
  readonly items?: readonly PlayMenuItem[];
  /** A one-line entry; Enter submits. `number` takes a whole number, 0 or
   * more; `clears` also submits an emptied field, as "". */
  readonly input?: { readonly number?: boolean; readonly clears?: boolean; readonly placeholder: string; readonly initial?: string; readonly submitLabel: string; readonly onSubmit: (value: string) => void };
}

export interface PlayMenuTarget {
  /** The card the menu was opened on (the top card of a stack). */
  readonly id: string;
  /** The cards the menu acts on: the selection or this card. */
  readonly ids: readonly string[];
  /** Every card in the stack the menu was opened on. */
  readonly group: readonly string[];
  readonly zone: string;
  /** The card's name where the table holds no copy of it, such as a Gallery card. */
  readonly name?: string;
}

export type PlayGesture = 'click' | 'double';

/** A card, seat or player the rules host offers for the current choice,
 * such as a legal target or a spell that may be cast. The table only shows
 * and forwards it; legality is the host's. */
export interface PlayCandidate {
  /** What choosing it does, such as "Cast" or "Target"; shown on hover and spoken. */
  readonly label: string;
  /** The word on a seat's chip, such as "Attack"; `label` stays its title. */
  readonly short?: string;
  /** On a player: a click anywhere on their card chooses it, such as a player
   * to attack; otherwise only the card's button does, and the card shows their board. */
  readonly surface?: boolean;
  /** Already chosen in the answer being built. */
  readonly picked?: boolean;
  /** How many of the host's choices this handle holds, such as two triggers
   * of one permanent; 1 when absent. */
  readonly count?: number;
  /** Offered but not advertised, such as a land that only taps for mana:
   * it does not glow and a board's chip does not count it; a click still
   * chooses it. */
  readonly quiet?: boolean;
  /** Each action choosing it can take, as the host words it; the hover
   * preview lists them, `quiet` ones last and dimmer. */
  readonly offers?: readonly { readonly label: string; readonly quiet?: boolean }[];
  /** Its `PlayCard.limited` abilities choosing it can use now, by id: that list
   * says so, `offers` leaves them out. */
  readonly uses?: readonly string[];
  /** Lit, but its stack does not split for it, such as a mana source while
   * a cost is paid: a click takes any offered copy. */
  readonly grouped?: boolean;
  /** The mana the host's suggestion would have it add, as symbols (a number
   * for generic it would pay by tapping): a dotted outline and each symbol, over its whole
   * stack. Only a suggestion, not a pick. */
  readonly suggest?: readonly string[];
  /** Used for a cost being paid: the symbols it adds (a number for generic it
   * pays by tapping), or null when none is known. A click on them chooses that
   * copy of a stack: it is taken back, or lit it moves to what is `asking`. */
  readonly pays?: readonly string[] | null;
  /** Its own cost is asked for before it can be used, `now` or once what it waits for is paid. */
  readonly asking?: 'now' | 'later';
  /** Offered, but not for the part of the cost chosen: it goes dark and a
   * click does nothing. `label` says why. */
  readonly dark?: boolean;
  /** Offered, but the player can't pay for it: it goes dark, and a click still chooses it. */
  readonly dear?: boolean;
  /** The whole price choosing it makes, as symbols ("{3}{B}"), shown above it. */
  readonly price?: string;
  readonly locked?: boolean;
}

/** The host's meaning for each gesture. The table never decides what is allowed. */
export interface PlayAdapter {
  /** Whether the viewer may act for this seat. A seat it may not act for is
   * shown read-only: its board previews but offers no drag or edit, no menu at all,
   * and face-down cards show no hidden face. Absent, every seat is granted,
   * as in a playtest where one person plays the whole table. */
  canAct?(seat: string): boolean;
  /** A click or double-click. `primary` is true when it is the card's primary
   * action under the current setting. Return true when handled; an unhandled
   * single click selects the card. */
  activate(id: string, zone: string, gesture: PlayGesture, primary: boolean): boolean;
  menu(target: PlayMenuTarget): readonly PlayMenuItem[];
  canDrag(id: string, zone: string): boolean;
  /** Carries out a drop, or refuses it. The dropped card then lands where the
   * table shows it: at once, or once a returned promise settles, for an answer
   * the table can't show yet. A returned target opens that card menu at the drop
   * point instead, such as when a dropped card could mean several things. */
  move(ids: readonly string[], place: PlayPlace): PlayMenuTarget | Promise<unknown> | void;
  /** The player orders the battlefield's rows: a drag over one opens a gap
   * where the cards will lie. Absent, the host orders them and a row only lights. */
  readonly ordersRows?: boolean;
  /** Battlefield cards take drops (`PlayPlace.card`), such as a blocker
   * dropped on the attacker it blocks; `stack`, a dragged stack drops whole,
   * as attackers on a planeswalker. Off unless the host sets it. */
  readonly cardDrops?: boolean | 'stack';
  /** Whether a drop here would be carried out; targets highlight only then. */
  canDrop?(ids: readonly string[], place: PlayPlace): boolean;
  /** The cards a drop of these on the hand would put or reorder there: a
   * merged pile gives every card in it. Absent: the dragged cards. */
  intoHand?(ids: readonly string[]): readonly string[];
  /** The counter rows the panel offers for a card, with current values:
   * its counters first, then the common kinds. */
  counterKinds?(id: string): readonly PlayBadge[];
  /** Other known counter kinds, suggested by the panel's "Other counter" field. */
  readonly otherCounters?: readonly { readonly key: string; readonly label: string }[];
  /** Steps a counter on each card; removing skips cards without it. */
  adjustCounter?(ids: readonly string[], key: string, delta: number): void;
  /** Player edits. `seat` names another player's seat; absent is the viewer. */
  adjustPlayer?(key: string, delta: number, seat?: string): void;
  toggleDesignation?(key: string, seat?: string): void;
  setLife?(value: number, seat?: string): void;
  /** Steps unspent mana by colour, never below zero; the pool keeps it by hand. */
  adjustMana?(delta: Partial<Record<PlayManaColor, number>>, seat?: string): void;
  openPile?(id: string): void;
  /** A seat's menu, such as attacking it with every untapped creature. */
  seatMenu?(seat: string): readonly PlayMenuItem[];
  /** Puts a token under a seat's control, such as by opening the host's
   * token chooser under the seat's `[data-play-add]` button; every seat,
   * the viewer's too, offers it. */
  addToSeat?(seat: string): void;
  /** The seat whose token chooser is open: its button stays shown, expanded. */
  addingTo?: string | null;
  /** A pile's menu, such as library actions, opened by right-click or the menu key. */
  pileMenu?(id: string): readonly PlayMenuItem[];
  /** The host's own menu for an object on the stack, whoever controls it:
   * such a card shows a ⋯ button, and its right-click or menu key opens
   * this menu by the card instead of the card menu. */
  readonly stackMenu?: {
    has(id: string): boolean;
    open(id: string, anchor: HTMLElement): void;
  } | undefined;
  /** Whether a card, seat or the viewer's own handle is offered for the
   * host's current choice. A candidate is lit and its click goes to
   * `choose` before anything else, even on a card or seat the viewer may not
   * act for: choosing an opponent's creature as a target is the viewer's own act. */
  candidate?(id: string): PlayCandidate | null;
  /** The candidates are only what the viewer may do now, not a decision the
   * host asks for: a player's chip neither counts them nor lights for them. */
  readonly optional?: boolean;
  /** A question waits for the viewer's answer: a click on a player whose board
   * already shows keeps it there. Off at plain priority and while attacking. */
  readonly deciding?: boolean;
  /** `'menu'`: the card's choices open in its menu, at the card. `group` is
   * the stack clicked. */
  choose?(id: string, group?: readonly string[]): void | 'menu';
  /** What a card shares with the copies one number picks from, such as tokens
   * to sacrifice: they keep one stack, chosen or not, its tapped copies beside
   * it. Null for a card picked on its own. */
  pile?(id: string): string | null;
  /** An amount the viewer sets on this card for the host's current
   * decision, such as damage assigned to a blocker, or with its `group` how
   * many of that stack are chosen: a stepper on it. */
  amount?(id: string, group?: readonly string[]): PlayAmountStep | null;
  stepAmount?(id: string, delta: 1 | -1, group?: readonly string[]): void;
  /** Asks for a stack's number (`PlayAmountStep.pile`) to be typed. */
  typeAmount?(id: string, group: readonly string[]): void;
  /** What clicking a Room's locked door does now, in the host's words
   * ("Unlock Shattered Yard"), or null when it does nothing: the half is
   * then a button that calls `openDoor`. */
  door?(id: string, half: 0 | 1): string | null;
  openDoor?(id: string, half: 0 | 1): void;
}

/** One amount of a split, as its host bounds it now: the table only steps
 * it by one where `up` or `down` allows. */
export interface PlayAmountStep {
  readonly value: string;
  /** Spoken, such as "Damage to Grizzly Bears". */
  readonly label: string;
  readonly up: boolean;
  readonly down: boolean;
  /** How many of a stack are chosen, `said` with what is still needed. While
   * none is, `take` is how many a click on the stack takes, shown in the number's place. */
  readonly pile?: { readonly said: string; readonly take?: number };
}

export interface PlaySettings {
  readonly textCards: boolean;
  /** Which click performs a card's primary action. */
  readonly activation: 'click' | 'double';
  /** Ongoing effects show as marks on their cards and beside their players'
   * life. Off unless the host sets it. */
  readonly effectMarks?: boolean;
  /** How many battlefield rows the table shows: 3 as the host lays them out,
   * 2 with every row after the first side by side in the back, or `auto`
   * (the default): 2 when a third of the board would hold cards narrower
   * than FIT.readable. */
  readonly rows?: PlayRows;
  /** Card marks (PlayCard.marks, such as commander tax) show on table
   * cards unless the host sets this false; the preview always shows them. */
  readonly cardMarks?: boolean;
}

export type PlayRows = 'auto' | 2 | 3;

/** What a read-only seat offers: previews only. Clicks are handled as
 * nothing, so they neither act nor select; nothing drags, drops or edits. */
export function readOnlyAdapter(adapter: PlayAdapter): PlayAdapter {
  return {
    activate: () => true,
    menu: () => [],
    canDrag: () => false,
    canDrop: () => false,
    move: () => {},
    ...(adapter.openPile ? { openPile: adapter.openPile } : {}),
    ...candidates(adapter),
  };
}

/** The host's candidate and amount pairs, kept whole on every read-only or guarded view. */
function candidates(adapter: PlayAdapter): Pick<PlayAdapter, 'candidate' | 'choose' | 'pile' | 'amount' | 'stepAmount' | 'typeAmount'> {
  return {
    ...adapter.candidate && adapter.choose ? { candidate: adapter.candidate.bind(adapter), choose: adapter.choose.bind(adapter) } : {},
    ...adapter.amount && adapter.stepAmount ? { amount: adapter.amount.bind(adapter), stepAmount: adapter.stepAmount.bind(adapter) } : {},
    ...adapter.pile && adapter.typeAmount ? { pile: adapter.pile.bind(adapter), typeAmount: adapter.typeAmount.bind(adapter) } : {},
  };
}

/** The table as this viewer may see and use it. Each card is judged by its
 * own seat (`PlayCard.seat`, else its area's): one the viewer may not act
 * for keeps only its public face (CR 708.5), even attached to the viewer's
 * permanent, and previews only. `readOnly` names seats whose own edits (life,
 * counters, designations) the viewer may not make. */
export function viewerModel(adapter: PlayAdapter, model: PlayTableModel): {
  model: PlayTableModel; actable: (id: string) => boolean; readOnly: (seat: string) => boolean;
} {
  const canAct = adapter.canAct?.bind(adapter);
  if (!canAct) return { model, actable: () => true, readOnly: () => false };
  const may = (seat: string | undefined) => seat === undefined || canAct(seat);
  const seats = new Map<string, string | undefined>();
  const see = (area: string | undefined) => (card: PlayCard): PlayCard => {
    const seat = card.seat ?? area;
    seats.set(card.id, seat);
    const attachments = card.attachments?.map(see(area));
    const { hiddenFace: _, covered, ...open } = card;
    const closed = covered?.map((under) => under.faceDown ? { face: under.face, faceDown: true } : under);
    return { ...(may(seat) ? card : { ...open, ...(closed ? { covered: closed } : {}) }), ...(seat !== undefined ? { seat } : {}), ...(attachments ? { attachments } : {}) };
  };
  const zone = (z: PlayZone, area?: string): PlayZone => ({ ...z, cards: z.cards.map(see(area)) });
  // A hand card of a player the viewer may not act for is a back: never its
  // face or id, and nothing acts on it.
  const hand = (z: PlayZone): PlayZone => ({ ...z, cards: z.cards.map((card, i) => {
    const seat = card.seat ?? z.seat;
    if (may(seat)) return see(z.seat)(card);
    const id = `${z.id}:${i}`;
    seats.set(id, seat);
    return { id, face: { name: '' }, faceDown: true, ...(seat !== undefined ? { seat } : {}) };
  }) });
  // A pile's drag handle is its seat's to use.
  const pile = (p: PlayPile): PlayPile => {
    if (p.dragId) seats.set(p.dragId, p.seat);
    return { ...p, ...(p.top ? { top: see(p.seat)(p.top) } : {}), ...(p.dragId && !may(p.seat) ? { dragId: null } : {}) };
  };
  const rows = (lanes: readonly (readonly PlayLane[])[], area?: string) =>
    lanes.map((row) => row.map((lane) => ({ ...lane, cards: lane.cards.map(see(area)) })));
  const seen: PlayTableModel = {
    ...model,
    player: { ...model.player, zones: model.player.zones.map((z) => zone(z)) },
    battlefield: rows(model.battlefield),
    hand: hand(model.hand),
    piles: model.piles.map(pile),
    ...(model.stack ? { stack: zone(model.stack) } : {}),
    ...(model.opponents ? { opponents: model.opponents.map((seat) => ({
      ...seat, cards: seat.cards.map(see(seat.id)), ...(seat.battlefield ? { battlefield: rows(seat.battlefield, seat.id) } : {}),
      ...(seat.zones ? { zones: seat.zones.map((z) => zone(z, seat.id)) } : {}),
    })) } : {}),
  };
  return { model: seen, actable: (id) => may(seats.get(id)), readOnly: (seat) => !canAct(seat) };
}

/** The adapter as this viewer may use it, whatever a gesture claims: a card
 * the viewer may not act on opens no menu and neither drags nor drops; a
 * drop lands only on a board the viewer may act for; a move or counter step
 * carries only the cards the viewer may act on; and only the viewer's own
 * seats take edits. Seats are dropped on to attack them, so a seat's own
 * handle stays a target, and the host's candidates stay choosable. */
export function guardAdapter(adapter: PlayAdapter, actable: (id: string) => boolean): PlayAdapter {
  const canAct = adapter.canAct?.bind(adapter);
  if (!canAct) return adapter;
  const may = (seat: string | undefined) => seat === undefined || canAct(seat);
  const own = (ids: readonly string[]) => ids.filter(actable);
  const { adjustCounter, adjustPlayer, toggleDesignation, setLife, adjustMana } = adapter;
  return {
    ...adapter,
    activate: (id, zone, gesture, primary) => actable(id) ? adapter.activate(id, zone, gesture, primary) : true,
    menu: (target) => actable(target.id) && target.ids.every(actable) ? adapter.menu(target) : [],
    canDrag: (id, zone) => actable(id) && adapter.canDrag(id, zone),
    canDrop: (ids, place) => ids.length > 0 && ids.every(actable) && may(place.seat) && (adapter.canDrop?.(ids, place) ?? true),
    move: (ids, place) => {
      const mine = own(ids);
      return mine.length && may(place.seat) ? adapter.move(mine, place) : undefined;
    },
    ...(adjustCounter ? { adjustCounter: (ids: readonly string[], key: string, delta: number) => {
      const mine = own(ids);
      if (mine.length) adjustCounter(mine, key, delta);
    } } : {}),
    ...(adjustPlayer ? { adjustPlayer: (key: string, delta: number, seat?: string) => { if (may(seat)) adjustPlayer(key, delta, seat); } } : {}),
    ...(toggleDesignation ? { toggleDesignation: (key: string, seat?: string) => { if (may(seat)) toggleDesignation(key, seat); } } : {}),
    ...(setLife ? { setLife: (value: number, seat?: string) => { if (may(seat)) setLife(value, seat); } } : {}),
    ...(adjustMana ? { adjustMana: (delta: Partial<Record<PlayManaColor, number>>, seat?: string) => { if (may(seat)) adjustMana(delta, seat); } } : {}),
  };
}

/** The selection without cards the viewer may no longer act on, such as a
 * permanent whose control changed; the same set when nothing left it. */
export function liveSelection(selected: ReadonlySet<string>, actable: (id: string) => boolean): ReadonlySet<string> {
  for (const id of selected) if (!actable(id)) return new Set([...selected].filter(actable));
  return selected;
}
