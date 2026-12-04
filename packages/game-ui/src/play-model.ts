import type { ReactNode } from 'react';

/** Display models for the interactive play table. The host fills them from
 * whatever it is allowed to show; the table reads no card text for meaning and
 * decides nothing about legality. Ids are opaque handles. */

export type PlayIconName = 'poison' | 'energy' | 'experience' | 'rad' | 'monarch' | 'initiative' | 'tax' | 'plus' | 'minus' | 'close' | 'loyalty' | 'shield' | 'link' | 'day' | 'night' | 'eye' | 'attack' | 'chevron' | 'more' | 'token';

/** A counter, mark or player counter: a short label and an optional value. */
export interface PlayBadge {
  readonly key: string;
  /** Short text on the badge, such as "+1/+1" or "Oil". */
  readonly short: string;
  /** Full spoken name, such as "+1/+1 counters". */
  readonly label: string;
  readonly value?: number;
  readonly icon?: PlayIconName;
  readonly tone?: 'good' | 'bad' | 'loyalty' | 'neutral' | 'accent';
  /** The host accepts +/- changes to this badge. */
  readonly adjustable?: boolean;
}

export interface PlayFace {
  readonly name: string;
  /** A permitted image of this face. Absent or failed images show the text face. */
  readonly image?: string | null;
  readonly manaCost?: string | null;
  readonly typeLine?: string | null;
  readonly text?: string | null;
  /** Printed power/toughness or loyalty, as printed. */
  readonly stats?: string | null;
}

export interface PlayCard {
  readonly id: string;
  readonly face: PlayFace;
  readonly otherFace?: PlayFace | null;
  readonly tapped?: boolean;
  readonly token?: boolean;
  readonly counters?: readonly PlayBadge[];
  /** Badges that are not counters, such as commander tax or a bottom choice. */
  readonly marks?: readonly PlayBadge[];
  /** A host-set power/toughness shown over the card. */
  readonly manualStats?: string | null;
  /** Current power/toughness when counters or a set value change the printed one. */
  readonly liveStats?: string | null;
  /** Current state lines for the hover preview, such as "Attached to Forest". */
  readonly facts?: readonly string[];
  /** Equal keys in one lane group into a stack. Absent means never grouped. */
  readonly stackKey?: string | null;
  /** Cards tucked under this one on the battlefield. */
  readonly attachments?: readonly PlayCard[];
  /** Shown as a card back on the table; `face` is what every player sees. */
  readonly faceDown?: boolean;
  /** A face-down card's real face, when this viewer may see it. Only the
   * hover preview shows it. */
  readonly hiddenFace?: PlayFace | null;
  /** The seat this card attacks: the card shows `short` (such as "→ 2") in
   * the seat's colour, and pointing at the card lights the seat. */
  readonly attack?: PlayAttack | null;
}

export interface PlayAttack {
  /** The defending seat's id. */
  readonly seat: string;
  readonly short: string;
  readonly label: string;
  /** The seat's colour, 1–5, as PlaySeat.tone. */
  readonly tone: number;
}

/** How many cards of one stack attack one seat. */
export interface PlayAttackCount {
  readonly attack: PlayAttack;
  readonly count: number;
}

export interface PlayLane {
  readonly id: string;
  readonly label: string;
  readonly cards: readonly PlayCard[];
}

/** Library, graveyard, exile and similar piles at the edge of the area. */
export interface PlayPile {
  readonly id: string;
  readonly label: string;
  readonly count: number;
  /** Shown face up when present; otherwise the pile shows a card back. */
  readonly top?: PlayCard | null;
  /** The top card is revealed in place, as a library's can be: the pile
   * keeps its back and the card peeks out from it. */
  readonly revealed?: boolean;
  /** The handle a drag from the pile moves, if the host allows it. */
  readonly dragId?: string | null;
}

export interface PlayZone {
  readonly id: string;
  readonly label: string;
  readonly cards: readonly PlayCard[];
}

export interface PlayPlayer {
  /** The viewer's seat handle: drops on the viewer's strip arrive as
   * `{ zone: id }`, such as another player's creature attacking. */
  readonly id?: string;
  readonly name: string;
  readonly life: number;
  readonly counters: readonly PlayBadge[];
  readonly designations: readonly (PlayBadge & { readonly active: boolean })[];
  /** Command zone and similar small zones beside the player panel. */
  readonly zones: readonly PlayZone[];
  /** How many creatures attack the viewer now, and what combat damage would
   * do, as on a seat. */
  readonly attackers?: number;
  readonly incoming?: PlayIncoming | null;
  /** A key hint for showing the viewer's board, such as "0". */
  readonly hint?: string;
}

/** Another player at the table, shown in the band above the battlefield:
 * life, counters, designations, damage taken from each of the viewer's
 * commanders and the permanents they control. */
export interface PlaySeat {
  /** The seat's handle: drops on the seat arrive as `{ zone: id }`. */
  readonly id: string;
  readonly name: string;
  readonly life: number;
  readonly counters: readonly PlayBadge[];
  /** Commander damage taken, one badge per commander. */
  readonly damage: readonly PlayBadge[];
  readonly designations: readonly (PlayBadge & { readonly active: boolean })[];
  /** Battlefield permanents this player controls; their zone is `battlefield`. */
  readonly cards: readonly PlayCard[];
  /** The same permanents in battlefield rows, as `PlayTableModel.battlefield`.
   * Present, the seat's board can be shown at full size in place of the
   * viewer's; its lane drops carry `seat`. */
  readonly battlefield?: readonly (readonly PlayLane[])[];
  /** A key hint for showing this seat's board, such as "1". */
  readonly hint?: string;
  /** How many creatures attack this player now. */
  readonly attackers?: number;
  /** The seat's colour, 1–5: its attackers carry it. */
  readonly tone?: number;
  /** What the declared attack would do on combat damage, shown on the life
   * line before it is dealt: the life left, the damage dealt and the
   * commander damage it adds; or why combat damage would be refused. */
  readonly incoming?: PlayIncoming | null;
  /** Set once the player has left the game: the seat shrinks to a pill
   * showing `short` (such as "Opp 3 · Defeated T9"); `label` is its spoken
   * name. The pill opens the seat's final totals. */
  readonly out?: { readonly label: string; readonly short: string } | null;
}

export type PlayIncoming =
  | { readonly life: number; readonly damage: number; readonly commander: readonly PlayBadge[] }
  | { readonly refused: string };

/** A seat the player opened or closed, and whether it was empty then. */
export interface SeatChoice { readonly open: boolean; readonly empty: boolean }
/** Whether a seat shows its lane: an empty seat starts collapsed and a seat
 * with permanents open; the player's choice holds until the seat gains its
 * first permanent or loses its last. */
export function seatOpen(empty: boolean, choice: SeatChoice | undefined): boolean {
  return choice && choice.empty === empty ? choice.open : !empty;
}
/** The choices still in force: a seat that gained its first permanent or
 * lost its last forgets the choice, so an old one never comes back. Returns
 * `choices` itself when nothing changed. */
export function liveSeatChoices(choices: ReadonlyMap<string, SeatChoice>, seats: readonly { readonly id: string; readonly cards: readonly unknown[] }[]): ReadonlyMap<string, SeatChoice> {
  const empty = new Map(seats.map((seat) => [seat.id, seat.cards.length === 0]));
  const stale = [...choices].filter(([id, choice]) => empty.get(id) !== choice.empty).map(([id]) => id);
  if (!stale.length) return choices;
  const next = new Map(choices);
  for (const id of stale) next.delete(id);
  return next;
}

export interface PlayTableModel {
  readonly player: PlayPlayer;
  /** Other players, in seat order, in a band above the battlefield. */
  readonly opponents?: readonly PlaySeat[];
  /** Battlefield rows, front (toward the middle) first; lanes in a row sit side by side. */
  readonly battlefield: readonly (readonly PlayLane[])[];
  readonly hand: PlayZone;
  readonly piles: readonly PlayPile[];
  readonly stack?: PlayZone | null;
  /** `full` shows every hand card whole, such as while choosing a mulligan;
   * otherwise each card shows through its type line and rises on hover. */
  readonly handReveal?: 'peek' | 'full';
}

/** Where a drop lands: a zone, optionally a lane, before a card or at the end. */
export interface PlayPlace {
  readonly zone: string;
  readonly lane?: string;
  readonly before?: string | null;
  /** The drop carries a whole stack dragged by one of its cards. */
  readonly stack?: boolean;
  /** The seat whose full-size board took the drop; absent is the viewer's. */
  readonly seat?: string;
}

export interface PlayMenuItem {
  readonly id: string;
  readonly label: string;
  /** A key hint such as "T" or "Shift+L". */
  readonly hint?: string;
  /** A value shown at the end of the row, such as a counter count. */
  readonly detail?: string;
  readonly disabled?: boolean;
  readonly tone?: 'cut';
  readonly separated?: boolean;
  /** Keep the menu open after choosing, for repeated adjustments. */
  readonly keepOpen?: boolean;
  readonly onSelect?: () => void;
  /** Opens the table's counter panel for the menu's cards instead of `onSelect`. */
  readonly opens?: 'counters';
  readonly items?: readonly PlayMenuItem[];
  /** A one-line text entry; Enter submits. */
  readonly input?: { readonly placeholder: string; readonly initial?: string; readonly submitLabel: string; readonly onSubmit: (value: string) => void };
}

export interface PlayMenuTarget {
  /** The card the menu was opened on (the top card of a stack). */
  readonly id: string;
  /** The cards the menu acts on: the selection or this card. */
  readonly ids: readonly string[];
  /** Every card in the stack the menu was opened on. */
  readonly group: readonly string[];
  readonly zone: string;
}

export type PlayGesture = 'click' | 'double';

/** The host's meaning for each gesture. The table never decides what is allowed. */
export interface PlayAdapter {
  /** Whether the viewer may act for this seat. A seat it may not act for is
   * shown read-only: its board previews but offers no drag, menu or edit,
   * and face-down cards show no hidden face. Absent, every seat is granted,
   * as in a playtest where one person plays the whole table. */
  canAct?(seat: string): boolean;
  /** A click or double-click. `primary` is true when it is the card's primary
   * action under the current setting. Return true when handled; an unhandled
   * single click selects the card. */
  activate(id: string, zone: string, gesture: PlayGesture, primary: boolean): boolean;
  menu(target: PlayMenuTarget): readonly PlayMenuItem[];
  canDrag(id: string, zone: string): boolean;
  move(ids: readonly string[], place: PlayPlace): void;
  /** Whether a drop here would be carried out; targets highlight only then. */
  canDrop?(ids: readonly string[], place: PlayPlace): boolean;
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
  openPile?(id: string): void;
  /** A seat's menu, such as attacking it with every untapped creature. */
  seatMenu?(seat: string): readonly PlayMenuItem[];
  /** Puts a card or token under a seat's control, such as by opening the
   * host's token chooser for it. */
  addToSeat?(seat: string): void;
  /** A pile's menu, such as library actions, opened by right-click or the menu key. */
  pileMenu?(id: string): readonly PlayMenuItem[];
}

export interface PlaySettings {
  readonly textCards: boolean;
  /** Which click performs a card's primary action. */
  readonly activation: 'click' | 'double';
}

export interface PlayDrawer {
  readonly open: boolean;
  readonly title: string;
  readonly onClose: () => void;
  readonly content: ReactNode;
  /** The content fills the drawer and scrolls itself, so its sticky headings
   * belong to its own scroll container. */
  readonly fill?: boolean;
}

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
  };
}
/** A card as every player sees it: a face-down card keeps only its public
 * face, with or without what is attached to it (CR 708.5). */
export function publicCard(card: PlayCard): PlayCard {
  const { hiddenFace: _, ...rest } = card;
  return { ...rest, ...(card.attachments ? { attachments: card.attachments.map(publicCard) } : {}) };
}
export function publicSeat(seat: PlaySeat): PlaySeat {
  return { ...seat, cards: seat.cards.map(publicCard),
    ...(seat.battlefield ? { battlefield: seat.battlefield.map((row) => row.map((lane) => ({ ...lane, cards: lane.cards.map(publicCard) }))) } : {}) };
}

/** How the table shows a seat: as the host gave it when the viewer may act
 * for it, otherwise its public view with a read-only adapter. */
export function seatAccess(adapter: PlayAdapter, seat: PlaySeat): { seat: PlaySeat; adapter: PlayAdapter; readOnly: boolean } {
  if (!adapter.canAct || adapter.canAct(seat.id)) return { seat, adapter, readOnly: false };
  return { seat: publicSeat(seat), adapter: readOnlyAdapter(adapter), readOnly: true };
}

/** Every card attached to this one, directly or through a chain, host-first. */
export function attachmentTree(card: PlayCard): PlayCard[] {
  return (card.attachments ?? []).flatMap((attached) => [attached, ...attachmentTree(attached)]);
}

/** Slot handles are encoded so a handle with spaces survives the attribute. */
export function encodeHandles(ids: readonly string[]): string {
  return ids.map(encodeURIComponent).join(' ');
}
export function decodeHandles(value: string | undefined): string[] {
  return (value ?? '').split(' ').filter(Boolean).map(decodeURIComponent);
}

/** Equal stack keys in a lane share one slot at the first card's position;
 * the last card is on top. A stack whose cards attack different seats
 * counts each seat's attackers. */
export function groupCards(cards: readonly PlayCard[]): { card: PlayCard; ids: string[]; attacks: PlayAttackCount[] }[] {
  const groups: PlayCard[][] = [], byKey = new Map<string, PlayCard[]>();
  for (const card of cards) {
    const existing = card.stackKey ? byKey.get(card.stackKey) : undefined;
    if (existing) { existing.push(card); continue; }
    const group = [card];
    if (card.stackKey) byKey.set(card.stackKey, group);
    groups.push(group);
  }
  return groups.map((group) => {
    const attacks = new Map<string, PlayAttackCount>();
    for (const { attack } of group) if (attack) {
      const known = attacks.get(attack.seat);
      attacks.set(attack.seat, { attack, count: (known?.count ?? 0) + 1 });
    }
    return { card: group[group.length - 1]!, ids: group.map((card) => card.id),
      attacks: [...attacks.values()].sort((a, b) => a.attack.tone - b.attack.tone) };
  });
}
