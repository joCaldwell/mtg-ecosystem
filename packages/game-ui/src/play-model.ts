import type { ReactNode } from 'react';
import type { PlayEffect } from './play-effect-model.ts';

/** Display models for the interactive play table. The host fills them from
 * whatever it is allowed to show; the table reads no card text for meaning and
 * decides nothing about legality. Ids are opaque handles. */

export type PlayIconName = 'poison' | 'energy' | 'experience' | 'rad' | 'monarch' | 'citys_blessing' | 'initiative' | 'tax' | 'plus' | 'minus' | 'close' | 'loyalty' | 'shield' | 'link' | 'day' | 'night' | 'eye' | 'attack' | 'target' | 'more' | 'token'
  | 'hand' | 'up' | 'down' | 'lock' | 'ban' | 'nolife' | 'bolt' | 'play' | 'shift' | 'search' | 'walker' | 'layers';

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
  /** All of it, by colour; absent is none. */
  readonly mana: Partial<Record<PlayManaColor, PlayAmount>>;
  /** What sets some of it apart, what matters now first: "1 from a snow source".
   * `whole` is all the host says of it. `restricted`: it is spendable only in some ways (CR 106.6). */
  readonly kinds?: readonly { readonly color: PlayManaColor; readonly text: string; readonly whole: string; readonly restricted?: boolean }[];
}

/** A counter, mark or player counter: a short label and an optional value. */
export interface PlayBadge {
  readonly key: string;
  /** Short text on the badge, such as "+1/+1" or "Oil". */
  readonly short: string;
  /** A card the mark names after `short` ("Blocks" Yuma): shown whole, or left to the title on a card too narrow for it. */
  readonly named?: string;
  /** Its words may take more than one line, so a long name shows whole. */
  readonly wraps?: boolean;
  /** Full spoken name, such as "+1/+1 counters". */
  readonly label: string;
  readonly value?: PlayAmount;
  readonly icon?: PlayIconName;
  readonly tone?: 'good' | 'bad' | 'loyalty' | 'neutral' | 'accent' | 'alert';
  /** Edge in this seat's colour (0 the viewer, 1–5 as PlaySeat.tone), over the tone. */
  readonly seat?: number;
  /** The host accepts +/- changes to this badge. */
  readonly adjustable?: boolean;
  /** Something the card no longer has, such as a lost keyword: struck through. */
  readonly struck?: boolean;
  /** Part of the decision being answered, such as a target's number, or a
   * block that stands: it comes before the counters, so it folds last. */
  readonly choice?: boolean;
  /** The effect it tells of (PlayEffect.id), whose own mark takes its place while effect marks show. */
  readonly effect?: string;
}

/** An ability a permanent can use only so often, as its host states it: one
 * for good, ready or used, or one for each turn. */
export interface PlayLimited {
  /** Its handle on this card: a candidate that can use it now names it (PlayCandidate.uses). */
  readonly id: string;
  /** What its line starts with, such as "Exhaust"; `text` is the rest. */
  readonly word?: string | undefined;
  readonly text: string;
  readonly used: boolean;
  /** Used for good, not only for this turn. */
  readonly once: boolean;
}

export interface PlayFace {
  readonly name: string;
  /** A permitted image of this face. Absent or failed images show the text face. */
  readonly image?: string | null;
  /** The ordinary printing of this face, while selected art is unavailable. */
  readonly fallbackImage?: string | null;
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

/** A direct, public relation. The far card can be buried in another
 * player's pile, outside the cards mounted on the table. */
export interface PlayLink {
  readonly id: string;
  readonly kind: 'Exiled' | 'Exiled by' | 'Paired with' | 'Encoded on' | 'Encoded';
  readonly owner?: string;
  readonly face: Pick<PlayFace, 'name' | 'image' | 'fallbackImage'>;
  readonly faceDown: boolean;
  readonly player?: { readonly id: string; readonly name: string; readonly tone: number };
  readonly place: string;
  /** The ability's printed duration groups the rows and is spoken on the
   * source. Only the other end needs the consequence in the preview. */
  readonly duration?: string;
  readonly consequence?: string;
}

/** One row in Effects per pair or shared host, pile and duration. */
export interface PlayLinkGroup {
  readonly host: PlayLink;
  readonly others: PlayLink[];
}

/** Keep one heading and consequence for each pile and duration. */
export function linkGroups(links: readonly PlayLink[]) {
  const groups = new Map<string, PlayLink[]>();
  for (const link of links) {
    const key = JSON.stringify([link.kind, link.player?.id, link.place, link.duration, link.consequence]);
    const group = groups.get(key);
    if (group) group.push(link);
    else groups.set(key, [link]);
  }
  return [...groups.values()];
}

/** The preview is visual only. Speak each group on its card or pile instead. */
export function linkLabel(card: PlayCard) {
  return card.links && linkGroups(card.links).map((group) => {
    const { kind, player, place, consequence, duration } = group[0]!;
    const names = group.map(({ face }) => face.name).join(', ');
    return [`${kind} ${names}${duration ? ` ${duration}` : ''}`, player?.name, place, group[0]!.owner, consequence?.replace(/\.$/, '')].filter(Boolean).join(', ');
  }).join('. ');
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
  /** Its marks say what is used, its preview lists each. */
  readonly limited?: readonly PlayLimited[];
  /** An activated ability of it can't be used now: a small mark says so, a fact why. */
  readonly off?: boolean;
  /** A host-set power/toughness shown over the card. */
  readonly manualStats?: string | null;
  /** Current power/toughness when counters or a set value change the printed one. */
  readonly liveStats?: string | null;
  /** Current state lines for the hover preview, such as "Attached to Forest". */
  readonly facts?: readonly string[];
  readonly links?: readonly PlayLink[];
  /** The facts that are rules text, whose costs draw as symbols. */
  readonly rules?: readonly string[];
  /** The one of `facts` that only corrects the image: the face's own type line says it, so a text preview leaves it out. */
  readonly imageFact?: string;
  /** Equal keys in one lane group into a stack. Absent means never grouped. */
  readonly stackKey?: string | null;
  /** What sets it apart from cards of the same `stackKey`, such as whom it attacks
   * or its blockers: a stack of its own, right beside theirs. */
  readonly stackPart?: string | null;
  /** Cards tucked under this one on the battlefield. */
  readonly attachments?: readonly PlayCard[];
  /** The other cards of a merged permanent (CR 731), the one right under
   * this face first. They are no permanents of their own. */
  readonly covered?: readonly PlayCovered[];
  /** On its way out of the hand, such as a chosen bottom card: shown set
   * back, its marks still bright. */
  readonly setAside?: boolean;
  /** Tapped for a cost still being paid: it keeps its untapped place,
   * dimmed, and its stack's count reads what is left ("2/4"), so paying
   * moves nothing; the host shows it tapped once the payment ends. */
  readonly committed?: boolean;
  /** Shown as a card back on the table; `face` is what every player sees. */
  readonly faceDown?: boolean;
  /** When a back is shown, this card belongs to the viewer's deck. */
  readonly sleeved?: boolean;
  /** Treated as though it does not exist (CR 702.26b): drawn as a ghost. */
  readonly phasedOut?: boolean;
  /** The keywords that decide the fight this card is in, most telling first. */
  readonly fights?: readonly string[];
  /** A face-down card's real face, when this viewer may see it: the back
   * carries its name, the hover preview shows it whole. */
  readonly hiddenFace?: PlayFace | null;
  /** The seat that controls this card. Absent, it is the seat whose area the
   * card is in (the viewer's own areas: the viewer). Visibility and
   * permission follow it, never the host a card is attached to. */
  readonly seat?: string;
  /** The seat that owns this card, only when another seat controls it (such
   * as a stolen creature): a small dot in the owner's colour. The host also
   * names it among `facts` ("Owned by Seat 2"); the client never works it out. */
  readonly owner?: PlayOwner | null;
  /** Whose creature this is where several seats' stand in one front row: its
   * edge takes the seat's colour, as an attacker's takes that of the seat it attacks. */
  readonly side?: PlayOwner;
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
  /** A Room's two doors, left then right (CR 709.5), when either is locked:
   * the locked half of the art dims under a lock. The host says which are
   * locked; the client never works it out. */
  readonly doors?: readonly [PlayDoor, PlayDoor];
}

/** A card merged under another: `face`, `faceDown` and `hiddenFace` as on a PlayCard. */
export interface PlayCovered {
  readonly face: PlayFace;
  readonly faceDown?: boolean;
  /** When a back is shown, this card belongs to the viewer's deck. */
  readonly sleeved?: boolean;
  readonly hiddenFace?: PlayFace | null;
  /** What the host says of it, such as "Commander". */
  readonly tag?: string;
  /** The rules text it gives the permanent, a line each. */
  readonly rules?: readonly string[];
}

/** One door of a Room as its host reports it. */
export interface PlayDoor {
  readonly name: string;
  readonly locked: boolean;
  /** Its printed unlock cost, such as "{4}{R}", shown beside a locked door. */
  readonly cost?: string;
}

/** A stack object as the stack section shows it. Absent fields show nothing:
 * the client never works one out. */
export interface PlayStackInfo {
  /** An ability has no card (CR 113.7a, 405.1): it shows its source's art
   * with its own kind and text, and as a text face when there is no art. */
  readonly ability?: boolean;
  /** The controller's seat colour (0 the viewer, 1–5 as PlaySeat.tone) and
   * name for the controller label. */
  readonly tone: number;
  readonly controller: string;
  /** What the stack section names it, when not the face's name: an
   * ability's source, its kind being the face's type line. */
  readonly name?: string;
  /** What it targets, in the host's order. */
  readonly targets?: readonly PlayStackTarget[];
  /** What a trigger does, in a few words; its row says it in place of "Trigger". */
  readonly does?: string;
  /** Its chosen modes that have targets, each with its own (CR 700.2c), or
   * the sentences of its text that do, as positions in `targets`; when given,
   * every target belongs to one. */
  readonly modes?: readonly { readonly text: string; readonly targets: readonly number[] }[];
  /** Other modes, X and costs: beside the top object and in a row's sub-line.
   * A copy's first line is "Copy". */
  readonly lines?: readonly string[];
  /** Positions in `lines` of X and the extra costs paid, in the order to say
   * them: a short line says them first, and a stack row never cuts them. */
  readonly paid?: readonly number[];
  /** The `lines` a trigger's event gave it, but those of its own source: a question it asks says them too. */
  readonly saw?: readonly string[];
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
  /** The seat's number, where `short` has a person's name: a stack attacking several shows it where the names don't fit. */
  readonly number?: string;
  /** How many players its controller can attack: a stack attacking them all says "All". */
  readonly rivals?: number;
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
  /** Use the viewer’s sleeve for the hidden top of their library. */
  readonly sleeved?: boolean;
  /** Shown face up when present; otherwise the pile shows a card back. */
  readonly top?: PlayCard | null;
  /** Right-click and the menu key open the top card's own menu, as on any
   * card; a press still opens the pile. */
  readonly topMenu?: boolean;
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
  /** The player's commander or commanders, or their deck's name where the
   * format has none, after the name on their chip. */
  readonly commander?: string;
  readonly life: PlayAmount;
  /** At or below this total the player's life reads as low: a quarter of what they started with. */
  readonly low?: number;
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
  /** What the viewer is still to skip, as `PlaySeat.skips`. */
  readonly skips?: readonly string[];
  /** What combat damage will do to the viewer, as `PlaySeat.forecast`. */
  readonly forecast?: PlayForecast;
  /** The seat colour, 0–5, when the viewer plays another seat's side. */
  readonly tone?: number;
  /** Set once the viewer has left the game: their chip becomes a pill, as `PlaySeat.out`. */
  readonly out?: PlaySeat['out'];
  /** Transient phrase or nudge shown below this seat's chip; takes no clicks. */
  readonly bubble?: { readonly id: string; readonly text: string } | undefined;
}

/** What combat damage will do to a player, in the host's words. */
export interface PlayForecast {
  /** Quieter, before the total: "→" for the life to come, or "Poison". */
  readonly lead?: string;
  /** The total to come, or "Lethal". */
  readonly total: string;
  readonly lethal?: boolean;
  /** The line below, such as "6 if unblocked". */
  readonly note: string;
  /** All of it as a sentence, for a screen reader. */
  readonly label: string;
}

/** Another player at the table, shown in the band above the battlefield:
 * life, counters, designations and damage taken from each of the viewer's
 * commanders. Its board shows at full size in place of the viewer's. */
export interface PlaySeat {
  /** The seat's handle: drops on the seat arrive as `{ zone: id }`. */
  readonly id: string;
  readonly name: string;
  /** The player's commander or commanders, or their deck's name where the
   * format has none, after the name on their chip. */
  readonly commander?: string;
  readonly life: PlayAmount;
  /** At or below this total the player's life reads as low: a quarter of what they started with. */
  readonly low?: number;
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
  /** What combat damage will do to this player, at the end of the chip. */
  readonly forecast?: PlayForecast;
  /** The seat's colour, 0–5 (0 is the player the viewer plays first): its attackers carry it. */
  readonly tone?: number;
  /** Set once the player has left the game: the seat shrinks to a pill
   * showing `short` (such as "Opp 3, out"); `label` is its spoken
   * name. The pill opens the seat's final totals. */
  readonly out?: { readonly label: string; readonly short: string } | null;
  /** This player takes the current turn. */
  readonly active?: boolean;
  /** What this player is still to skip, each in the host's words, such as
   * "Skips next turn": a tag each, after their poison and crowns. */
  readonly skips?: readonly string[];
  /** The table waits on this player now, such as for a priority answer:
   * the chip carries an Acting tag in its colour at the end of its
   * counters' line, which moves nothing else on the chip. */
  readonly acting?: boolean;
  /** Who plays or doesn't play this seat, after its hand count: a tag in the
   * host's words. `away` dims the seat and its board: nobody plays it now. */
  readonly note?: { readonly label: string; readonly view: ReactNode; readonly away?: boolean };
  /** The player's unspent mana: the chip shows it while there is any. */
  readonly pool?: PlayManaPool;
  /** Cards in this player's hand the viewer sees, such as one revealed
   * while its ability is on the stack: marked on the chip's hand count. */
  readonly revealed?: readonly PlayCard[];
  /** Transient phrase or nudge shown below this seat's chip; takes no clicks. */
  readonly bubble?: { readonly id: string; readonly text: string } | undefined;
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
  /** Rows a grown hand leaves room for though `battlefield` may show fewer,
   * because an attackers' row can come in front any moment: the hand keeps
   * its size when it does. */
  readonly rowsAhead?: number;
  /** The front row is other players' creatures come to fight on this board:
   * it takes nothing from the hand. */
  readonly fronted?: boolean;
  readonly hand: PlayZone;
  readonly piles: readonly PlayPile[];
  readonly stack?: PlayZone | null;
  /** Seats that passed in succession, in priority order. */
  readonly passed?: readonly string[];
  /** `full` shows every hand card whole, such as while choosing a mulligan;
   * otherwise each card shows through its type line and rises on hover. */
  readonly handReveal?: 'peek' | 'full';
  /** Every player's chip stays while `handReveal` is full, as where one player
   * plays every seat, and a card dropped around the hand goes to the
   * battlefield; otherwise only the viewer's own chip does. */
  readonly openingSeats?: boolean;
  /** Ongoing effects the rules host reports, in its order. */
  readonly effects?: readonly PlayEffect[];
  readonly linkedCards?: readonly PlayLinkGroup[];
  /** Who blocks whom, chosen or declared, until damage is dealt: a line for
   * each pair whose two cards are on screen. */
  readonly blocks?: readonly PlayBlock[];
  /** Whose mana pays another source's own cost: a thin line for each pair. */
  readonly funds?: readonly PlayFunding[];
}

/** A mana source and the source whose cost its mana pays, by card id. */
export interface PlayFunding {
  readonly from: string;
  readonly to: string;
}

/** One blocker and one attacker it blocks, by card id. */
export interface PlayBlock {
  readonly blocker: string;
  readonly attacker: string;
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
  /** The pointer is on that card's left or right edge, not its middle: a host
   * may leave the drop to the lane, which places the cards beside it. */
  readonly edge?: boolean;
  /** The drop lands in the zone's own order (the Gallery): its cards reorder. */
  readonly ordered?: boolean;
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
