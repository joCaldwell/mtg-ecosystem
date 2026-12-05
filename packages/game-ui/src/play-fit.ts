/** Card sizes for the measured table, built for crowded Commander boards.
 * The hand gets its height first. Battlefield cards start at a base size for
 * the table width (about 120px at 1440, 140px at 1920) and never grow past
 * it, so a small board leaves room; as lanes fill they shrink smoothly toward
 * FIT.min, then a lane that still overflows overlaps its cards, keeping each
 * card's left edge and title in view. The hand is never larger than the base
 * battlefield card. Lengths are CSS px at a 16px rem; they mirror
 * PlayTable.module.css and PlayCard.module.css. */

export interface FitLane {
  /** Card slots after grouping identical permanents. */
  readonly slots: number;
  readonly tapped: number;
  /** The most attachments tucked under one host. */
  readonly tucked: number;
  /** Every tucked attachment in the lane: each widens its host's slot. */
  readonly attached: number;
  /** Slots holding a stack of identical permanents: their edges raise the slot FIT.stackEdge. */
  readonly stacked?: number;
}

/** A player's chip in the band above the battlefield, the viewer's among them. */
export interface FitSeat {
  /** Its permanents, in one lane. */
  readonly lane: FitLane;
  /** Expanded to show its lane; otherwise a FIT.seatStrip strip. */
  readonly open: boolean;
  /** Left the game: a FIT.seatPill pill. */
  readonly out?: boolean;
  /** Its board is the one shown at full size: folded to its strip, it keeps
   * the width its lane would take, so no chip moves. */
  readonly shown?: boolean;
  /** The viewer's own chip: never a lane, and no seat for the lone seat's
   * larger cards. */
  readonly self?: boolean;
}

export interface FitInput {
  readonly width: number;
  readonly height: number;
  /** Battlefield rows of lanes, front first. */
  readonly rows: readonly (readonly FitLane[])[];
  readonly hand: number;
  /** Choosing an opening hand: large cards in the middle, no battlefield. */
  readonly opening: boolean;
  /** Every player's chip, side by side above the battlefield. */
  readonly seats?: readonly FitSeat[];
}

export interface FitResult {
  readonly card: number;
  readonly hand: number;
  /** Distance from one hand card's start to the next; below the card width the hand overlaps. */
  readonly handStep: number;
  /** The hand is too long to overlap further and scrolls. */
  readonly handScroll: boolean;
  /** Per row and lane: the gap between card slots, negative when the lane overlaps. */
  readonly gaps: readonly (readonly number[])[];
  /** Per seat: card width in its lane. */
  readonly seatCards: readonly number[];
  /** Per seat: its width, the lane's need or its share of an overflowing band. */
  readonly seatWidths: readonly number[];
  /** Per seat: the gap between its card slots, negative when it overlaps. */
  readonly seatGaps: readonly number[];
  /** A seat's floor is wider than the band: the band scrolls inside itself. */
  readonly seatScroll: boolean;
}

export const RATIO = 1.396;
export const FIT = {
  min: 72,
  overlapShown: .38, // the least of each overlapped battlefield card shown
  handMin: 64,
  pad: 12, // .layout padding and column gap
  inset: 16, // space under the hand
  shelf: 12, // the shelf above the hand, under the felt's rim
  rail: 150,
  fieldTop: 16, // room above the top row for counter buttons and attachments
  rowGap: 8, // between field rows, and between the field and the hand
  laneGap: 8,
  laneInline: 10, // lane inline padding and border
  laneBlock: 10,
  emptyRow: 40, // an empty row's height: always there, so each lane stays a drop target
  slotGap: 8,
  tuck: 22, // an attachment's offset up and to the right of its host
  stackEdge: 6, // a stack's offset edges above its top card
  handGap: 6,
  openingGap: 10,
  handCount: 40, // the hand's card count after its last card
  promptRoom: 88, // the opening choice under the hand, with its 16px gap
  seatStrip: 56, // a seat's name, life and counters; a collapsed seat is only this
  seatMin: 44, // the smallest card in a seat's lane
  seatLone: 1.25, // a lone seat's cards, against several seats'
  seatHead: 272, // the narrowest live seat that shows its strip whole
  seatPill: 168, // a seat that left the game
  seatPillMin: 104, // a pill's narrowest, its label cut short, before a live seat wraps
  seatPillHeight: 28,
  seatPillDrop: 14, // a pill beside live seats sits level with their header rows
  seatFloor: 152, // a live seat's narrowest: its life controls and menu
  seatShort: 860, // at this table height (900px of screen) or less, seat cards are a step smaller
  seatStep: .8,
  seatCaption: 16, // the name line under each seat card
  seatFoot: 5, // under an expanded seat's lane
  seatGap: 8, // between seats
  seatInline: 12, // a seat's inline padding and border
  seatTop: 4, // the field's top room under the band
  keep: .8, // the player's cards give the band height down to this share of the base card
  overlapLimit: .3, // the least of each hand card shown before the hand scrolls
  wide: 8, // hand cards shown whole, side by side; more overlap
  handOverlap: .35, // a longer hand overlaps each card by this share
  handShare: .215, // the in-play hand row's share of the table height
  openingShare: .6, // the opening hand's share of the free height
} as const;

/** The battlefield's largest card for this table: about 120px at 1440 and 140px at 1920. */
export function baseCard(width: number): number {
  return Math.round(Math.max(100, Math.min(150, 120 + (width - 1440) / 24)));
}

/** The in-play hand's card width: the base battlefield card, with the hand
 * row held to FIT.handShare of the table's height (about 160px at 800px tall). */
export function handCard(width: number, height: number): number {
  return Math.floor(Math.min(baseCard(width), height * FIT.handShare / RATIO));
}

/** How far an attached card shows above its host: at least its title bar. */
export function peek(card: number): number {
  return Math.max(24, card * RATIO * .13);
}

/** A lane's tallest slot: the card, its tucked attachments' peek, and a stack's edges. */
function slotHeight(lane: FitLane, card: number): number {
  return card * RATIO + lane.tucked * peek(card) + (lane.stacked ? FIT.stackEdge : 0);
}

function fieldWidth(width: number): number {
  return width - FIT.pad * 2 - FIT.rail - FIT.pad;
}

/** The band spans the table, over the field and the rail. */
function bandWidth(width: number): number {
  return width - FIT.pad * 2;
}

/** A lane's width; an empty lane still renders, its padding and border. */
function laneWidth(lane: FitLane, card: number): number {
  if (!lane.slots) return FIT.laneInline;
  const slots = (lane.slots - lane.tapped) * card + lane.tapped * card * RATIO;
  return FIT.laneInline + slots + FIT.slotGap * (lane.slots - 1) + lane.attached * FIT.tuck;
}

function handLayout(input: FitInput, band = 0): { hand: number; step: number; scroll: boolean } {
  const n = Math.max(1, input.hand);
  const opening = input.opening;
  const shown = Math.min(n, opening ? 7 : FIT.wide);
  const gap = opening ? FIT.openingGap : FIT.handGap;
  const room = fieldWidth(input.width) - (opening ? 0 : FIT.handCount);
  const inPlay = handCard(input.width, input.height);
  // The opening seven fill about 60% of the free height under the band in
  // one row across the board; on most screens the board's width binds first.
  const cap = opening ? (input.height - FIT.pad * 2 - FIT.promptRoom - band) * FIT.openingShare / RATIO : inPlay;
  const hand = Math.floor(Math.max(FIT.handMin, Math.min(cap, (room - gap * (shown - 1)) / shown)));
  if (n <= shown) return { hand, step: hand + gap, scroll: false };
  const step = Math.min(hand * (1 - FIT.handOverlap), (room - hand) / (n - 1));
  return step >= hand * FIT.overlapLimit ? { hand, step, scroll: false } : { hand, step: hand * FIT.overlapLimit, scroll: true };
}

/** A row's width: every rendered lane, empty ones included, and the gaps between them. */
function across(row: readonly FitLane[], card: number): number {
  return row.reduce((sum, lane) => sum + laneWidth(lane, card), 0) + FIT.laneGap * Math.max(0, row.length - 1);
}

function fits(rows: FitInput['rows'], width: number, height: number, card: number): boolean {
  let used = 0, count = 0;
  for (const row of rows) {
    if (!row.length) continue;
    if (across(row, card) > width) return false;
    // Every lane renders, empty or not; an empty row keeps FIT.emptyRow
    // (PlayTable.module.css .row) whatever the card size.
    const full = row.filter((lane) => lane.slots > 0);
    used += (full.length ? FIT.laneBlock + Math.max(...full.map((lane) => slotHeight(lane, card))) : FIT.emptyRow) + (count ? FIT.rowGap : 0);
    count++;
  }
  return used <= height;
}

function largest(rows: FitInput['rows'], width: number, height: number, base: number): number {
  for (let size = base; size > FIT.min; size -= 1) if (fits(rows, width, height, size)) return size;
  return FIT.min;
}

/** Slot gaps per lane: FIT.slotGap, or less (overlapping) where a row is
 * still too wide at this card size, down to showing FIT.overlapShown of each card. */
function laneGaps(rows: FitInput['rows'], width: number, card: number): number[][] {
  return rows.map((row) => {
    const need = across(row, card);
    const joins = row.reduce((sum, lane) => sum + Math.max(0, lane.slots - 1), 0);
    if (need <= width || !joins) return row.map(() => FIT.slotGap);
    const gap = Math.max(FIT.slotGap - (need - width) / joins, -card * (1 - FIT.overlapShown));
    return row.map(() => Math.floor(gap));
  });
}

/** The seat cards' size before any seat overflows: about 68px at 1440 and
 * 90px at 1920, a quarter larger for a lone seat, and a step smaller on a
 * table FIT.seatShort tall or less (900px of screen), so the band leaves
 * the board its room. */
export function seatTarget(width: number, live: number, height = Infinity): number {
  const size = (68 + (width - 1440) / 21.8) * (live === 1 ? FIT.seatLone : 1) * (height <= FIT.seatShort ? FIT.seatStep : 1);
  return Math.max(FIT.seatMin, Math.round(size));
}

/** A live seat's natural width with this card: its strip, or its lane. */
function seatNeed(seat: FitSeat, card: number): number {
  if (!seat.open) return FIT.seatHead;
  const lane = seat.lane.slots ? laneWidth(seat.lane, card) + FIT.slotGap : FIT.laneInline;
  return Math.max(FIT.seatHead, FIT.seatInline + lane);
}

interface SeatFrame { rows: number[][]; widths: number[]; scroll: boolean }
interface SeatFill { cards: number[]; gaps: number[]; band: number }

/** Seats fill the band: each takes the width its content needs at `target`
 * and an equal share of what is left over, so extra width shows more cards
 * in a row rather than larger ones. When the band overflows, the narrow
 * seats keep their need and the rest share what is left, never below
 * FIT.seatFloor. Defeated pills narrow toward FIT.seatPillMin first, so a
 * live seat wraps onto another row only when the floors still do not fit;
 * unwrapped (`wrap` false), the row keeps its floors and scrolls. Which
 * board the field shows changes none of it, so no chip moves. */
function seatFrame(seats: readonly FitSeat[], width: number, target: number, wrap = true): SeatFrame {
  // Rows in seat order, as the band's flex wrap breaks them.
  const rows: number[][] = [];
  let used = 0;
  seats.forEach((seat, i) => {
    const row = rows.at(-1);
    if (row && (!wrap || used + FIT.seatGap + least(seat) <= width)) { row.push(i); used += FIT.seatGap + least(seat); }
    else { rows.push([i]); used = least(seat); }
  });
  const widths = seats.map((seat) => seat.out ? FIT.seatPill : seatNeed(seat, target));
  for (const row of rows) {
    const live = row.filter((i) => !seats[i]!.out), outs = row.length - live.length;
    const total = live.reduce((sum, i) => sum + widths[i]!, 0);
    let room = width - FIT.seatGap * (row.length - 1);
    // Pills narrow only as far as the live seats' floors need, to FIT.seatPillMin.
    const pill = outs ? Math.max(FIT.seatPillMin, Math.min(FIT.seatPill, (room - live.length * FIT.seatFloor) / outs)) : 0;
    for (const i of row) if (seats[i]!.out) widths[i] = pill;
    room -= outs * pill;
    if (total > room) {
      // Water-fill: the narrowest seats keep their need; the rest share
      // equally. The rows hold every seat's floor, so no share falls below it.
      const order = [...live].sort((a, b) => widths[a]! - widths[b]!);
      order.forEach((i, n) => {
        const share = room / (order.length - n);
        widths[i] = Math.min(widths[i]!, share);
        room -= widths[i]!;
      });
    } else if (live.length) {
      const spare = (room - total) / live.length;
      for (const i of live) widths[i]! += spare;
    }
  }
  // A row wider than the band keeps its floors and scrolls inside itself
  // (FitResult.seatScroll); the page never does.
  const floored = widths.map((w, i) => Math.floor(Math.max(w, least(seats[i]!))));
  const across = (row: number[]) => row.reduce((sum, i) => sum + floored[i]!, 0) + FIT.seatGap * (row.length - 1);
  return { rows, widths: floored, scroll: rows.some((row) => across(row) > width) };
}

function least(seat: FitSeat): number {
  return seat.out ? FIT.seatPillMin : FIT.seatFloor;
}

/** The seats' cards in their framed widths: each from `size`, shrinking only
 * where its lane overflows its width and overlapping below FIT.seatMin; and
 * the band's height, a shown seat folded to its strip. */
function seatFill(seats: readonly FitSeat[], frame: SeatFrame, size: number): SeatFill {
  const cards: number[] = [], gaps: number[] = [];
  // A defeated pill drops level with the live seats' header rows.
  const pill = FIT.seatPillHeight + (seats.some((seat) => !seat.out) ? FIT.seatPillDrop : 0);
  const heights = seats.map((seat, i) => {
    const width = frame.widths[i]!;
    let card = size;
    while (card > FIT.seatMin && seatNeed(seat, card) > width) card--;
    cards.push(card);
    const across = width - FIT.seatInline - FIT.slotGap;
    gaps.push(seat.open && !seat.out ? laneGaps([[seat.lane]], across, card)[0]![0]! : FIT.slotGap);
    return seat.open && !seat.out && !seat.shown
      ? FIT.seatStrip + FIT.laneBlock + slotHeight(seat.lane, card) + FIT.seatCaption + FIT.seatFoot
      : seat.out ? pill : FIT.seatStrip;
  });
  const band = frame.rows.reduce((sum, row) => sum + Math.max(...row.map((i) => heights[i]!)) + FIT.seatGap, 0);
  return { cards, gaps, band: seats.length ? band - FIT.seatGap + FIT.rowGap : 0 };
}

/** A board with a card in each of its rows: what the band's wrapping leaves
 * room for, whichever board the field shows. */
const NOMINAL: FitInput['rows'] = [0, 1, 2].map(() => [{ slots: 1, tapped: 0, tucked: 0, attached: 0, stacked: 0 }]);

export function fitCards(input: FitInput): FitResult {
  const seats = input.seats ?? [];
  const width = fieldWidth(input.width), seatRoom = bandWidth(input.width), base = baseCard(input.width);
  const target = seatTarget(input.width, seats.filter((seat) => !seat.out && !seat.self).length, input.height);
  const top = seats.length ? FIT.seatTop : FIT.fieldTop;
  // The hand lies on the shelf, FIT.shelf under the felt's rim.
  const room = input.height - FIT.pad - top - FIT.inset - FIT.shelf - FIT.rowGap;
  // Seats wrap while every wrapped row holds its floors and a board with a
  // card in each row still fits under the wrapped band at its smallest;
  // otherwise they keep one row that scrolls (the band's CSS stops wrapping
  // with FitResult.seatScroll). Neither the board shown nor the hand's
  // length decides it (the hand counts as FIT.wide cards), so showing
  // another board or drawing never rewraps the band.
  const open = seats.map((seat) => ({ ...seat, shown: false }));
  const wrapped = seatFrame(open, seatRoom, FIT.seatMin);
  const nominal = handLayout({ ...input, hand: FIT.wide, opening: false }).hand;
  const wrap = wrapped.rows.length < 2 || (!wrapped.scroll
    && fits(NOMINAL, width, room - nominal * RATIO - seatFill(open, wrapped, FIT.seatMin).band, FIT.min));
  const frame = seatFrame(seats, seatRoom, target, wrap);
  let fill = seatFill(seats, frame, target);
  const seatResult = () => ({ seatCards: fill.cards, seatWidths: frame.widths, seatGaps: fill.gaps, seatScroll: frame.scroll });
  // The opening hand sits under the band.
  const hand = handLayout(input, input.opening ? fill.band : 0);
  const result = { hand: hand.hand, handStep: hand.step, handScroll: hand.scroll };
  if (input.opening) return { card: base, gaps: input.rows.map((row) => row.map(() => FIT.slotGap)), ...seatResult(), ...result };
  const height = room - hand.hand * RATIO;
  // The band gives way to a crowded board: the player's cards give up
  // height only down to FIT.keep of the base card (or what the smallest
  // seat cards would leave them). Only the seats' cards shrink; their widths hold.
  const mine = (band: number) => largest(input.rows, width, height - band, base);
  const keep = Math.min(mine(seatFill(seats, frame, FIT.seatMin).band), Math.max(FIT.min, Math.round(base * FIT.keep)));
  let size = target;
  while (size > FIT.seatMin && mine(fill.band) < keep) fill = seatFill(seats, frame, --size);
  // A board that overflows even at FIT.min takes what the seats can still give.
  while (size > FIT.seatMin && !fits(input.rows, width, height - fill.band, FIT.min)) fill = seatFill(seats, frame, --size);
  const card = mine(fill.band);
  return { card, gaps: laneGaps(input.rows, width, card), ...seatResult(), ...result };
}
