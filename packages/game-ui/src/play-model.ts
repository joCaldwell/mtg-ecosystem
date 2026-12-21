import type { ReactNode } from 'react';
import type { FitLane } from './play-fit.ts';

/** Display models for the interactive play table. The host fills them from
 * whatever it is allowed to show; the table reads no card text for meaning and
 * decides nothing about legality. Ids are opaque handles. */

export type PlayIconName = 'poison' | 'energy' | 'experience' | 'rad' | 'monarch' | 'citys_blessing' | 'initiative' | 'tax' | 'plus' | 'minus' | 'close' | 'loyalty' | 'shield' | 'link' | 'day' | 'night' | 'eye' | 'attack' | 'target' | 'more' | 'token'
  | 'hand' | 'up' | 'down' | 'lock' | 'ban' | 'nolife' | 'bolt' | 'play' | 'shift' | 'search' | 'walker';

/** A count or total. A string is an exact value the host supplies, such as
 * an engine's arbitrary-precision decimal: shown as given, never stepped. */
export type PlayAmount = number | string;
/** A commander's short name: the text before its first comma ("Varchild"),
 * each partner's in turn ("Thrasios & Tymna the Teacher"). */
export function commanderShort(names: string): string {
  return names.split(' & ').map((name) => name.split(',')[0]!.trim()).join(' & ');
}

/** Zero or absent, as hidden badges are. */
export function amountIsZero(value: PlayAmount | undefined): boolean {
  return value === undefined || value === 0 || value === '0';
}

/** The five colours and colourless, in the pool's fixed order (CR 106.1b). */
export const PLAY_MANA = ['W', 'U', 'B', 'R', 'G', 'C'] as const;
export type PlayManaColor = (typeof PLAY_MANA)[number];
/** Each mana symbol's colour name. */
export const MANA_NAMES: Record<PlayManaColor, string> = { W: 'White', U: 'Blue', B: 'Black', R: 'Red', G: 'Green', C: 'Colorless' };
/** Spoken words for the symbols that are not colours (CR 107.4, 107.5, 107.14). */
const SYMBOL_WORDS: Record<string, string> = { T: 'tap', Q: 'untap', S: 'snow', E: 'energy', P: '2 life' };

/** Text with each `{…}` symbol in words, for an accessible name: "{3}{B}"
 * reads "3 generic, black", "{T}: Add {G}." "tap: Add green.", a hybrid
 * "{G/W}" "green or white", a Phyrexian "{B/P}" "black or 2 life". */
export function spokenMana(text: string): string {
  return text.replace(/(?:\{[^{}]+\})+/g, (run) => run.slice(1, -1).split('}{').map((symbol) => symbol.split('/').map((part) => {
    const color = MANA_NAMES[part.toUpperCase() as PlayManaColor];
    return color ? color.toLowerCase() : /^\d+$/.test(part) ? `${part} generic` : SYMBOL_WORDS[part.toUpperCase()] ?? part;
  }).join(' or ')).join(', '));
}

/** A player's unspent mana; pools are public (CR 106.4). */
export interface PlayManaPool {
  /** Mana spendable on anything, by colour; absent is none. */
  readonly mana: Partial<Record<PlayManaColor, PlayAmount>>;
  /** Mana spendable only in some ways (CR 106.6), each with the host's words for how. */
  readonly restricted?: readonly { readonly color: PlayManaColor; readonly amount: PlayAmount; readonly label: string }[];
}

/** A counter, mark or player counter: a short label and an optional value. */
export interface PlayBadge {
  readonly key: string;
  /** Short text on the badge, such as "+1/+1" or "Oil". */
  readonly short: string;
  /** A card the mark names after `short` ("Blocks" Yuma): shown whole, or left to the title on a card too narrow for it. */
  readonly named?: string;
  /** Full spoken name, such as "+1/+1 counters". */
  readonly label: string;
  readonly value?: PlayAmount;
  readonly icon?: PlayIconName;
  readonly tone?: 'good' | 'bad' | 'loyalty' | 'neutral' | 'accent';
  /** Edge in this seat's colour (0 the viewer, 1–5 as PlaySeat.tone), over the tone. */
  readonly seat?: number;
  /** The host accepts +/- changes to this badge. */
  readonly adjustable?: boolean;
  /** Something the card no longer has, such as a lost keyword: struck through. */
  readonly struck?: boolean;
  /** Part of the decision being answered, such as a target's number: it
   * comes before the counters, so it folds last. */
  readonly choice?: boolean;
}

export interface PlayFace {
  readonly name: string;
  /** A permitted image of this face. Absent or failed images show the text face. */
  readonly image?: string | null;
  /** A permitted crop of this face's art alone: the stack's top object shows
   * it as a banner. Absent, the stack shows the face as a card. */
  readonly art?: string | null;
  readonly manaCost?: string | null;
  readonly typeLine?: string | null;
  readonly text?: string | null;
  /** Printed power/toughness or loyalty, as printed. */
  readonly stats?: string | null;
  /** A colour indicator (CR 204): the colours an object has that its
   * printing does not show, such as an eternalized token's (CR 702.128a). */
  readonly colors?: readonly PlayManaColor[] | null;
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
  /** The facts that are rules text, whose costs draw as symbols. */
  readonly rules?: readonly string[];
  /** The one of `facts` that only corrects the image: the face's own type line says it, so a text preview leaves it out. */
  readonly imageFact?: string;
  /** Equal keys in one lane group into a stack. Absent means never grouped. */
  readonly stackKey?: string | null;
  /** Cards tucked under this one on the battlefield. */
  readonly attachments?: readonly PlayCard[];
  /** On its way out of the hand, such as a chosen bottom card: shown set
   * back, its marks still bright. */
  readonly setAside?: boolean;
  /** Tapped for a cost still being paid: it keeps its untapped place,
   * dimmed, and its stack's count reads what is left ("2/4"), so paying
   * moves nothing; the host shows it tapped once the payment ends. */
  readonly committed?: boolean;
  /** Shown as a card back on the table; `face` is what every player sees. */
  readonly faceDown?: boolean;
  /** Treated as though it does not exist (CR 702.26b): drawn as a ghost. */
  readonly phasedOut?: boolean;
  /** A face-down card's real face, when this viewer may see it. Only the
   * hover preview shows it. */
  readonly hiddenFace?: PlayFace | null;
  /** The seat that controls this card. Absent, it is the seat whose area the
   * card is in (the viewer's own areas: the viewer). Visibility and
   * permission follow it, never the host a card is attached to. */
  readonly seat?: string;
  /** The seat that owns this card, only when another seat controls it (such
   * as a stolen creature): a small dot in the owner's colour. The host also
   * names it among `facts` ("Owned by Seat 2"); the client never works it out. */
  readonly owner?: PlayOwner | null;
  /** The seat this card attacks: the card shows `short` (such as "→ 2", or
   * "→ Jace" for its planeswalker) in the seat's colour, and pointing at the card lights the seat. */
  readonly attack?: PlayAttack | null;
  /** The player this card is attached to, as an Aura enchants a player (CR
   * 303.4): shown and lit like `attack`, and listed among the effects. */
  readonly enchanting?: PlayEnchanting | null;
  /** What the viewer is responding to, such as a card in hand or on the
   * battlefield a choice names: an accent ring. */
  readonly current?: boolean;
  /** What a stack object shows in the stack section, from the rules host. */
  readonly onStack?: PlayStackInfo;
}

/** A stack object as the stack section shows it. Absent fields show nothing:
 * the client never works one out. */
export interface PlayStackInfo {
  /** An ability has no card (CR 113.7a, 405.1): it shows its source's art
   * with its own kind and text, and as a text face when there is no art. */
  readonly ability?: boolean;
  /** The controller's seat colour (0 the viewer, 1–5 as PlaySeat.tone) and
   * name: the colour is the section's edge, the name its spoken label. */
  readonly tone: number;
  readonly controller: string;
  /** What the stack section names it, when not the face's name: an
   * ability's source, its kind being the face's type line. */
  readonly name?: string;
  /** What it targets, in the host's order. */
  readonly targets?: readonly PlayStackTarget[];
  /** Modes, X and costs: beside the top object and in a row's sub-line. */
  readonly lines?: readonly string[];
  /** Not yet fully announced, in the host's words for its kind, such as
   * "Being cast" (CR 601.2): a dashed ghost with the words beside it. */
  readonly casting?: string | undefined;
  /** Its source on a board, where a new trigger slides in from. */
  readonly source?: string | null;
  /** Neighbouring rows with equal keys fold into one at 12+ objects, such
   * as copies of one spell or matching triggers with the same targets. */
  readonly run?: string | null;
  /** How the live host says it left the stack, held on it as a tag while it
   * goes: only the exceptions, never a plain resolution or a removal. */
  readonly outcome?: 'countered' | 'fizzled';
  /** What it is where it is named by its source, which may be a spell under it. */
  readonly kind?: 'trigger' | 'ability' | undefined;
  /** A copy (CR 707.10). */
  readonly copy?: boolean;
}

/** One target of a stack object: a card on a board, a player's seat, or
 * another stack object. A card off the shown board points at `seat`. */
export interface PlayStackTarget {
  readonly label: string;
  readonly card?: string | null;
  readonly seat?: string | null;
  readonly stack?: string | null;
  /** The rail pile holding the card (its id), when that pile shows: the
   * arrow ends on the pile while its viewer is closed. */
  readonly pile?: string | null;
  /** The host's current legality check. A present target can be illegal. */
  readonly legal?: boolean;
  /** Gone from where it was chosen: struck through, its arrow dashed. */
  readonly gone?: boolean;
  /** Its announced share of a divided amount, such as "2" of 3 damage. */
  readonly share?: string;
}

/** A card's owner, where it is not its controller. */
export interface PlayOwner {
  /** The owning seat's id. */
  readonly seat: string;
  /** The seat's colour (0 the viewer, 1–5 as PlaySeat.tone). */
  readonly tone: number;
}

export interface PlayAttack {
  /** The defending seat's id. */
  readonly seat: string;
  readonly short: string;
  readonly label: string;
  /** The seat's colour, 1–5, as PlaySeat.tone. */
  readonly tone: number;
  /** `short` names a planeswalker it attacks: too narrow for the name, the mark shows the planeswalker symbol. */
  readonly planeswalker?: boolean;
}

/** `kind` is the card's type as it is now (attachedKind); absent, it is
 * something else the host attached. */
export interface PlayEnchanting extends PlayAttack { readonly kind?: 'curse' | 'aura' }

/** What a card attached to a player is, from its current subtypes (a Curse is an Aura, CR 205.3h). */
export function attachedKind(subtypes: readonly string[]): Pick<PlayEnchanting, 'kind'> {
  return subtypes.includes('Curse') ? { kind: 'curse' } : subtypes.includes('Aura') ? { kind: 'aura' } : {};
}

/** An attacked planeswalker in an attack mark's few letters: its planeswalker
 * type ("Jace"); any other card has none, and the mark names the seat. */
export function attackedShort(typeLine: string | null | undefined): string | undefined {
  return /\bPlaneswalker\b.* — (\S+)/.exec(typeLine ?? '')?.[1];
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
  /** The seat the pile belongs to, when it is not the viewer's own. */
  readonly seat?: string;
  /** Every card in the pile by handle, when the host knows them: the pile
   * and its seat's chip count the host's candidates and light a lit one. */
  readonly ids?: readonly string[];
}

export interface PlayZone {
  /** Public command-zone markers, separate from cards and commander tax. */
  readonly emblems?: readonly { readonly id: string; readonly name: string; readonly text: string }[];
  readonly id: string;
  readonly label: string;
  readonly cards: readonly PlayCard[];
  /** The seat whose zone this is, when it is not the viewer's own: a hand
   * the viewer may not act for shows only card backs. */
  readonly seat?: string;
}

export interface PlayPlayer {
  /** The viewer's seat handle: drops on the viewer's chip arrive as
   * `{ zone: id }`, such as another player's creature attacking. */
  readonly id?: string;
  readonly name: string;
  /** The player's commander or commanders, after the name on their chip. */
  readonly commander?: string;
  readonly life: PlayAmount;
  readonly counters: readonly PlayBadge[];
  readonly keywords?: readonly PlayBadge[];
  /** Commander damage the viewer has taken, one badge per commander. */
  readonly damage?: readonly PlayBadge[];
  readonly designations: readonly (PlayBadge & { readonly active: boolean })[];
  /** The player's unspent mana, shown always on the shelf beside the hand. */
  readonly pool?: PlayManaPool;
  /** Command zone and similar small zones, in the rail above the piles. */
  readonly zones: readonly PlayZone[];
  /** How many attackers are marked against the viewer. */
  readonly attackers?: number;
  /** A key hint for showing the viewer's board, such as "0". */
  readonly hint?: string;
  /** This player takes the current turn. */
  readonly active?: boolean;
  /** The seat colour, 0–5, when the viewer plays another seat's side. */
  readonly tone?: number;
  /** Set once the viewer has left the game: their chip becomes a pill, as `PlaySeat.out`. */
  readonly out?: PlaySeat['out'];
}

/** Another player at the table, shown in the band above the battlefield:
 * life, counters, designations and damage taken from each of the viewer's
 * commanders. Its board shows at full size in place of the viewer's. */
export interface PlaySeat {
  /** The seat's handle: drops on the seat arrive as `{ zone: id }`. */
  readonly id: string;
  readonly name: string;
  /** The player's commander or commanders, after the name on their chip. */
  readonly commander?: string;
  readonly life: PlayAmount;
  readonly counters: readonly PlayBadge[];
  readonly keywords?: readonly PlayBadge[];
  /** Commander damage taken, one badge per commander. */
  readonly damage: readonly PlayBadge[];
  readonly designations: readonly (PlayBadge & { readonly active: boolean })[];
  /** Battlefield permanents this player controls; their zone is `battlefield`.
   * While its board is not shown, the host's candidates among them are
   * counted on its chip. */
  readonly cards: readonly PlayCard[];
  /** The same permanents in battlefield rows, as `PlayTableModel.battlefield`.
   * Present, the seat's board can be shown at full size in place of the
   * viewer's; its lane drops carry `seat`. */
  readonly battlefield?: readonly (readonly PlayLane[])[];
  /** Its command zone and similar small zones, by its own ids: they take the
   * viewer's place in the rail while this seat's board is shown. */
  readonly zones?: readonly PlayZone[];
  /** Its library, graveyard and exile, by its own ids: they take the
   * viewer's place in the rail while this seat's board is shown. */
  readonly piles?: readonly PlayPile[];
  /** A key hint for showing this seat's board, such as "1". */
  readonly hint?: string;
  /** How many creatures attack this player now. */
  readonly attackers?: number;
  /** The seat's colour, 0–5 (0 is the player the viewer plays first): its attackers carry it. */
  readonly tone?: number;
  /** Set once the player has left the game: the seat shrinks to a pill
   * showing `short` (such as "Opp 3, out"); `label` is its spoken
   * name. The pill opens the seat's final totals. */
  readonly out?: { readonly label: string; readonly short: string } | null;
  /** This player takes the current turn. */
  readonly active?: boolean;
  /** The table waits on this player now, such as for a priority answer:
   * the chip carries an Acting tag in its colour at the end of its
   * counters' line, which moves nothing else on the chip. */
  readonly acting?: boolean;
  /** The player's unspent mana: the chip shows it while there is any. */
  readonly pool?: PlayManaPool;
  /** Cards in this player's hand the viewer sees, such as one revealed
   * while its ability is on the stack: marked on the chip's hand count. */
  readonly revealed?: readonly PlayCard[];
}

export interface PlayTableModel {
  readonly player: PlayPlayer;
  /** Other players, in seat order, in a band above the battlefield after the
   * player's own chip. */
  readonly opponents?: readonly PlaySeat[];
  /** The band's order by handle (`player.id` and each opponent's id), when it
   * is not the player then `opponents`: such as while the player plays
   * another seat's side, so that no chip moves. Unlisted chips go last. */
  readonly seatOrder?: readonly string[];
  /** The viewer's own seat, one of `opponents`, while the table shows
   * another seat's side as `player`: that seat keeps the viewer's chip and
   * `player` takes a seat chip, so switching sides moves no chip. */
  readonly viewer?: string;
  /** Battlefield rows, front (toward the middle) first; lanes in a row sit side by side. */
  readonly battlefield: readonly (readonly PlayLane[])[];
  readonly hand: PlayZone;
  readonly piles: readonly PlayPile[];
  readonly stack?: PlayZone | null;
  /** Seats that passed in succession, in priority order. */
  readonly passed?: readonly string[];
  /** `full` shows every hand card whole, such as while choosing a mulligan;
   * otherwise each card shows through its type line and rises on hover. */
  readonly handReveal?: 'peek' | 'full';
  /** Ongoing effects the rules host reports, in its order. */
  readonly effects?: readonly PlayEffect[];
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
  /** The battlefield card the drop landed on (PlayAdapter.cardDrops). */
  readonly card?: string;
  /** The drop lands in the zone's own order (the Gallery): its cards reorder. */
  readonly ordered?: boolean;
}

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
  /** Lit, but its stack does not split for it, such as a mana source while
   * a cost is paid: a click takes any offered copy. */
  readonly grouped?: boolean;
  /** The host's suggestion would use it for this mana, or tap it for this
   * symbol ("1" for generic): a dotted outline and a pip per symbol, counted
   * over its stack. Only a suggestion, not a pick. */
  readonly suggest?: readonly string[];
  /** Staged output. A click on its pip releases that copy in a group. */
  readonly output?: readonly PlayManaColor[];
  readonly locked?: boolean;
}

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
  /** Carries out a drop. A returned target opens that card menu at the drop
   * point instead, such as when a dropped card could mean several things. */
  move(ids: readonly string[], place: PlayPlace): PlayMenuTarget | void;
  /** Battlefield cards take drops (`PlayPlace.card`), such as a blocker
   * dropped on the attacker it blocks. Off unless the host sets it. */
  readonly cardDrops?: boolean;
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
  /** `'menu'`: the card's choices open in its menu, at the card. */
  choose?(id: string): void | 'menu';
  /** An amount the viewer sets on this card for the host's current
   * decision, such as damage assigned to a blocker: a stepper on it. */
  amount?(id: string): PlayAmountStep | null;
  stepAmount?(id: string, delta: 1 | -1): void;
}

/** One amount of a split, as its host bounds it now: the table only steps
 * it by one where `up` or `down` allows. */
export interface PlayAmountStep {
  readonly value: string;
  /** Spoken, such as "Damage to Grizzly Bears". */
  readonly label: string;
  readonly up: boolean;
  readonly down: boolean;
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

/** When an ongoing effect ends, for grouping: this turn, this combat, at a
 * player's next turn, once a condition stops holding, or not on its own. */
export type PlayEffectEnds = 'turn' | 'combat' | 'until' | 'while' | 'ongoing';

/** The display order of effect groups. */
export const PLAY_EFFECT_ENDS: readonly PlayEffectEnds[] = ['turn', 'combat', 'until', 'while', 'ongoing'];

/** One ongoing effect, as plain display data the host renders from its
 * rules source. */
export interface PlayEffect {
  readonly id: string;
  /** What it does, tersely: `+3/+3`, `Can't attack or block`. */
  readonly text: string;
  /** Its controller's name when another player's: their "you" in `text`. */
  readonly by?: string | null;
  /** Its source; `id` is the source's card on the table, when it is there. */
  readonly source: { readonly name: string; readonly image?: string | null; readonly id?: string | null };
  /** What it applies to, after the source's name: `Baneslayer Angel`, `everyone`. */
  readonly affects?: string | null;
  readonly ends: PlayEffectEnds;
  /** Its group heading: `This turn`, `Until Seat 2's next turn`. */
  readonly endsLabel: string;
  /** The same, inline: `this turn`. */
  readonly duration: string;
  /** Applies nothing yet. */
  readonly pending?: boolean;
  /** What it gives that a card does not have now: `no hexproof now`. */
  readonly unmet?: string;
  /** That line for each card it misses, by card id. */
  readonly unmetOn?: Readonly<Record<string, string>>;
  /** The cards and seats it applies to. */
  readonly cards?: readonly string[];
  readonly seats?: readonly string[];
  /** It applies to the whole table rather than to cards or players. */
  readonly table?: boolean;
  /** How the effect shows as a mark: a glyph and whether it helps or hinders. */
  readonly mark?: PlayEffectMark;
}

export interface PlayEffectMark {
  readonly icon: PlayIconName;
  readonly tone: 'good' | 'bad' | 'accent' | 'neutral';
}

/** One mark per glyph and tone, in first-seen order, holding its effects. */
export function markGroups(effects: readonly PlayEffect[]): { readonly key: string; readonly mark: PlayEffectMark; readonly effects: readonly PlayEffect[] }[] {
  const groups = new Map<string, { key: string; mark: PlayEffectMark; effects: PlayEffect[] }>();
  for (const effect of effects) {
    const mark = effect.mark ?? { icon: 'more', tone: 'neutral' };
    const key = `${mark.icon}:${mark.tone}`;
    const group = groups.get(key) ?? { key, mark, effects: [] };
    group.effects.push(effect);
    groups.set(key, group);
  }
  return [...groups.values()];
}

/** Effects by when they end, in display order: groups follow
 * `PLAY_EFFECT_ENDS`, then each heading's first appearance. */
export function groupEffects(effects: readonly PlayEffect[]): { readonly label: string; readonly effects: readonly PlayEffect[] }[] {
  const groups = new Map<string, { ends: PlayEffectEnds; label: string; effects: PlayEffect[] }>();
  for (const effect of effects) {
    const key = `${effect.ends}\u0000${effect.endsLabel}`;
    const group = groups.get(key) ?? { ends: effect.ends, label: effect.endsLabel, effects: [] };
    group.effects.push(effect);
    groups.set(key, group);
  }
  return [...groups.values()].sort((a, b) => PLAY_EFFECT_ENDS.indexOf(a.ends) - PLAY_EFFECT_ENDS.indexOf(b.ends))
    .map(({ label, effects }) => ({ label, effects }));
}

/** The board that shows an effect: the first battlefield holding a card it
 * applies to (or its source), else the first seat whose piles or command
 * zone hold one (the table lights the pile), else the first player it
 * applies to. Null is the viewer's own board; undefined, no board. */
export function effectBoard(model: PlayTableModel, effect: PlayEffect): string | null | undefined {
  const ids = [...(effect.cards ?? []), ...(effect.source.id ? [effect.source.id] : [])];
  const board = (seat: string) => seat === ownSeat(model) ? null : seat;
  const boards = boardSeats(model);
  for (const id of ids) {
    const seat = boards.get(id);
    if (seat !== undefined) return board(seat);
  }
  for (const seat of [{ id: ownSeat(model), piles: model.piles, zones: model.player.zones }, ...(model.opponents ?? []).filter((s) => s.battlefield && !s.out)]) {
    const held = closedIds(seat);
    if (ids.some((id) => held.includes(id))) return board(seat.id);
  }
  const seats = model.opponents ?? [];
  for (const id of effect.seats ?? []) {
    if (id === ownSeat(model)) return null;
    const seat = seats.find((s) => s.id === id);
    if (seat?.battlefield && !seat.out) return seat.id;
  }
  return undefined;
}

/** The objects a seat holds off its battlefield: its piles' and command zone's. */
export function closedIds(seat: { readonly piles?: readonly PlayPile[] | undefined; readonly zones?: readonly PlayZone[] | undefined }): (string | undefined)[] {
  return [...(seat.piles ?? []).flatMap((pile) => [pile.top?.id, ...pile.ids ?? []]), ...(seat.zones ?? []).flatMap((zone) => zone.cards.map((card) => card.id))];
}

/** The player's own chip id in the band. */
function ownSeat(model: PlayTableModel): string {
  return model.player.id ?? 'player';
}

/** Each battlefield card's board, by card id: the player's own chip id or a seat's. */
export function boardSeats(model: PlayTableModel): Map<string, string> {
  const boards = new Map<string, string>();
  const add = (seat: string) => (card: PlayCard) => { boards.set(card.id, seat); card.attachments?.forEach(add(seat)); };
  for (const row of model.battlefield) for (const lane of row) lane.cards.forEach(add(ownSeat(model)));
  for (const seat of model.opponents ?? []) {
    for (const row of seat.battlefield ?? []) for (const lane of row) lane.cards.forEach(add(seat.id));
  }
  return boards;
}

/** A card attached to the player `seat`, and the name of whose it is. */
export interface PlayAttached { readonly card: PlayCard; readonly seat: string; readonly by: string }

/** Every card on the battlefield attached to a player, in table order. */
export function playerAttachments(model: PlayTableModel): PlayAttached[] {
  const names = new Map([[ownSeat(model), model.player.name], ...(model.opponents ?? []).map((seat) => [seat.id, seat.name] as const)]);
  const found: PlayAttached[] = [];
  const add = (area: string) => (card: PlayCard) => {
    if (card.enchanting) found.push({ card, seat: card.enchanting.seat, by: names.get(card.seat ?? area) ?? '' });
    card.attachments?.forEach(add(area));
  };
  for (const row of model.battlefield) for (const lane of row) lane.cards.forEach(add(ownSeat(model)));
  for (const seat of model.opponents ?? []) for (const row of seat.battlefield ?? []) for (const lane of row) lane.cards.forEach(add(seat.id));
  return found;
}

/** What a seat's mark says of the cards attached to it: "Curse", "3 Curses",
 * "2 Auras" once one is not a Curse, "2 attached" once one is neither. */
export function attachedWords(cards: readonly PlayAttached[]): string {
  const kinds = cards.map(({ card }) => card.enchanting?.kind);
  const word = kinds.every((kind) => kind === 'curse') ? 'Curse' : kinds.every(Boolean) ? 'Aura' : null;
  return !word ? `${cards.length} attached` : cards.length === 1 ? word : `${cards.length} ${word}s`;
}

export interface PlayDrawer {
  readonly open: boolean;
  readonly title: string;
  readonly onClose: () => void;
  readonly content: ReactNode;
  /** The content fills the drawer and scrolls itself, so its sticky headings
   * belong to its own scroll container. */
  readonly fill?: boolean;
  /** The host's own controls name, switch and close the drawer: no head or
   * close button and no outline; its surface lifts it off the table. */
  readonly bare?: boolean;
  /** The drawer's element id, for the control that opens it. */
  readonly id?: string;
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
    ...candidates(adapter),
  };
}
/** The host's candidate and amount pairs, kept whole on every read-only or guarded view. */
function candidates(adapter: PlayAdapter): Pick<PlayAdapter, 'candidate' | 'choose' | 'amount' | 'stepAmount'> {
  return {
    ...adapter.candidate && adapter.choose ? { candidate: adapter.candidate.bind(adapter), choose: adapter.choose.bind(adapter) } : {},
    ...adapter.amount && adapter.stepAmount ? { amount: adapter.amount.bind(adapter), stepAmount: adapter.stepAmount.bind(adapter) } : {},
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
    const { hiddenFace: _, ...open } = card;
    return { ...(may(seat) ? card : open), ...(seat !== undefined ? { seat } : {}), ...(attachments ? { attachments } : {}) };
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
 * the last card not committed to a payment is on top. A stack whose cards attack different seats
 * counts each seat's attackers. */
export interface PlayCardGroup {
  /** The card shown on top: the group's last. */
  readonly card: PlayCard;
  readonly cards: readonly PlayCard[];
  readonly ids: string[];
  readonly attacks: PlayAttackCount[];
  /** How many of its cards are committed to a cost being paid. */
  readonly spent: number;
}

function cardGroup(cards: readonly PlayCard[]): PlayCardGroup {
  const attacks = new Map<string, PlayAttackCount>();
  for (const { attack } of cards) if (attack) {
    const known = attacks.get(attack.seat);
    attacks.set(attack.seat, { attack, count: (known?.count ?? 0) + 1 });
  }
  // A committed card stays in its place, under any copy still free.
  const free = cards.filter((card) => !card.committed);
  return { card: (free.length ? free : cards).at(-1)!, cards, ids: cards.map((card) => card.id),
    attacks: [...attacks.values()].sort((a, b) => a.attack.tone - b.attack.tone), spent: cards.length - free.length };
}

/** What else must match for equal stack keys to group, such as the host's
 * offer for each card. */
export type PlayStackSplit = (card: PlayCard) => string;

/** Splits stacks by the host's advertised offer for each card, so a chosen
 * copy (an attacker, a target) leaves its stack and the next copy stays
 * choosable on its own. Quiet and grouped offers (a land that only taps
 * for mana, a source paying a cost) split nothing: tapped and untapped copies still share a slot. Undefined when the
 * host offers nothing. */
export function candidateSplit(adapter: Pick<PlayAdapter, 'candidate' | 'amount'>): PlayStackSplit | undefined {
  const offer = adapter.candidate?.bind(adapter);
  return offer && ((card) => {
    // A card holding its own amount stands alone.
    if (adapter.amount?.(card.id)) return card.id;
    const candidate = offer(card.id);
    return candidate && !candidate.quiet && !candidate.grouped ? JSON.stringify(candidate) : '';
  });
}

/** A lane's cards with equal stack keys gathered, in order of each stack's
 * first card. Tapping does not split a stack (see `tappedParts`). */
export function groupCards(cards: readonly PlayCard[], split?: PlayStackSplit): PlayCardGroup[] {
  const groups: PlayCard[][] = [], byKey = new Map<string, PlayCard[]>();
  for (const card of cards) {
    const key = card.stackKey && split ? JSON.stringify([card.stackKey, split(card)]) : card.stackKey;
    const existing = key ? byKey.get(key) : undefined;
    if (existing) { existing.push(card); continue; }
    const group = [card];
    if (key) byKey.set(key, group);
    groups.push(group);
  }
  return groups.map(cardGroup);
}

/** A stack holding both tapped and untapped cards as its two parts, the
 * untapped first; each part taps, counts and drags as a stack of its own.
 * Null when every card in it is alike. */
export function tappedParts(group: PlayCardGroup): readonly [PlayCardGroup, PlayCardGroup] | null {
  const up = group.cards.filter((card) => !card.tapped), down = group.cards.filter((card) => card.tapped);
  return up.length && down.length ? [cardGroup(up), cardGroup(down)] : null;
}

/** A chip in the band above the battlefield. */
export interface BandSeat {
  /** Its totals, and the permanents on its board. */
  readonly seat: PlaySeat;
  /** The viewer's own chip: counters step in place. */
  readonly self: boolean;
  /** The chip of `model.player`, the side whose board the field shows by default. */
  readonly player: boolean;
  /** Its board is the one the field shows. */
  readonly shown: boolean;
  /** The seat handle its edits name; undefined edits the viewer's own side. */
  readonly handle: string | undefined;
}

/** Every player's chip, in an order that never changes: the viewer's first
 * (or where `seatOrder` puts it). `shown` is the seat whose board the field
 * shows in place of the player's. While the opening hand is chosen only the
 * player's chip shows. */
export function bandSeats(model: PlayTableModel, shown: string | undefined, opening = false): BandSeat[] {
  const opponents = model.opponents ?? [];
  const viewer = model.viewer !== undefined && opponents.some((seat) => seat.id === model.viewer) ? model.viewer : undefined;
  const own = viewer === undefined;
  const cards = model.battlefield.flatMap((row) => row.flatMap((lane) => lane.cards));
  const player: BandSeat = { seat: { ...playerSeat(model.player, cards), piles: model.piles }, self: own, player: true, shown: shown === undefined,
    handle: own ? undefined : model.player.id };
  if (opening) return [player];
  const others = opponents.map((seat): BandSeat => seat.id === viewer
    // The viewer's chip returns to the side's board, so it counts none of its own.
    ? { seat: { ...withoutBoard(seat), cards: [], piles: [] }, self: true, player: false, shown: seat.id === shown, handle: seat.id }
    : { seat, self: false, player: false, shown: seat.id === shown, handle: seat.id });
  const all = own ? [player, ...others] : [...others, player], order = model.seatOrder;
  if (!order) return all;
  const rank = ({ seat }: BandSeat) => { const i = order.indexOf(seat.id); return i < 0 ? order.length : i; };
  return all.sort((a, b) => rank(a) - rank(b));
}

/** How many choices the host offers among these cards, attachments
 * included (a card holding several counts each), quiet and chosen ones
 * aside: a chip whose board is not shown counts its own. */
export function candidateCount(cards: readonly PlayCard[], adapter: Pick<PlayAdapter, 'candidate'>): number {
  const offer = adapter.candidate?.bind(adapter);
  if (!offer) return 0;
  return cards.reduce((sum, card) => sum + [card, ...attachmentTree(card)].reduce((n, { id }) => {
    const candidate = offer(id);
    return n + (candidate && !candidate.quiet && !candidate.picked ? Math.max(1, candidate.count ?? 1) : 0);
  }, 0), 0);
}

/** How many choices the host still offers among these piles' cards, quiet and chosen ones aside. */
export function pileCandidates(piles: readonly PlayPile[] | undefined, adapter: Pick<PlayAdapter, 'candidate'>): number {
  const offer = adapter.candidate?.bind(adapter);
  if (!offer || !piles) return 0;
  return piles.reduce((sum, pile) => sum + (pile.ids ?? []).filter((id) => { const c = offer(id); return c && !c.quiet && !c.picked; }).length, 0);
}

/** A lane's cards as the fit counts them. */
export function fitLane(cards: readonly PlayCard[], split?: PlayStackSplit): FitLane {
  const groups = groupCards(cards, split);
  return {
    slots: groups.length,
    // A stack with any card tapped is as wide as a tapped card.
    tapped: groups.filter(({ cards }) => cards.some((card) => card.tapped)).length,
    tucked: Math.max(0, ...groups.map(({ card }) => attachmentTree(card).length)),
    attached: groups.reduce((sum, { card }) => sum + attachmentTree(card).length, 0),
    stacked: groups.filter(({ ids }) => ids.length > 1).length,
    split: groups.filter((group) => tappedParts(group)).length,
    afterTapped: groups.filter((_, i) => i > 0 && groups[i - 1]!.card.tapped && !tappedParts(groups[i - 1]!)).length,
  };
}

function withoutBoard({ battlefield: _, ...seat }: PlaySeat): PlaySeat { return seat; }

/** A player as a band chip: their totals and their permanents. */
function playerSeat(player: PlayPlayer, cards: readonly PlayCard[]): PlaySeat {
  return {
    id: player.id ?? 'player', name: player.name, life: player.life, counters: player.counters, damage: player.damage ?? [],
    keywords: player.keywords ?? [], designations: player.designations, cards, attackers: player.attackers ?? 0,
    ...(player.hint ? { hint: player.hint } : {}), ...(player.tone !== undefined ? { tone: player.tone } : {}),
    ...(player.active ? { active: true } : {}), ...(player.commander ? { commander: player.commander } : {}),
    ...(player.out ? { out: player.out } : {}),
  };
}
