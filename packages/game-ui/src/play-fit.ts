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
}

/** Another player's seat in the band above the battlefield. */
export interface FitSeat {
  /** Its permanents, in one lane. */
  readonly lane: FitLane;
  /** Expanded to show its lane; otherwise a FIT.seatStrip strip. */
  readonly open: boolean;
  /** Left the game: a FIT.seatPill pill. */
  readonly out?: boolean;
}

export interface FitInput {
  readonly width: number;
  readonly height: number;
  /** Battlefield rows of lanes, front first. */
  readonly rows: readonly (readonly FitLane[])[];
  readonly hand: number;
  /** Choosing an opening hand: large cards in the middle, no battlefield. */
  readonly opening: boolean;
  /** Other players' seats, side by side above the battlefield. */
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
}

export const RATIO = 1.396;
export const FIT = {
  min: 72,
  overlapShown: .38, // the least of each overlapped battlefield card shown
  handMin: 64,
  pad: 12, // .layout padding and column gap
  inset: 16, // space under the hand
  rail: 150,
  fieldTop: 16, // room above the top row for counter buttons and attachments
  rowGap: 8, // between field rows, and between the field and the hand
  laneGap: 8,
  laneInline: 10, // lane inline padding and border
  laneBlock: 10,
  slotGap: 8,
  tuck: 22, // an attachment's offset up and to the right of its host
  handGap: 6,
  openingGap: 10,
  handCount: 40, // the hand's card count after its last card
  promptRoom: 88, // the opening choice under the hand, with its 16px gap
  seatStrip: 56, // a seat's name, life and counters; a collapsed seat is only this
  seatMin: 44, // the smallest card in a seat's lane
  seatLone: 1.25, // a lone seat's cards, against several seats'
  seatHead: 272, // the narrowest live seat that shows its strip whole
  seatPill: 112, // a seat that left the game
  seatPillHeight: 28,
  seatAdd: 32, // the add slot at the end of a seat's lane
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

function fieldWidth(width: number): number {
  return width - FIT.pad * 2 - FIT.rail - FIT.pad;
}

function laneWidth(lane: FitLane, card: number): number {
  if (!lane.slots) return 0;
  const slots = (lane.slots - lane.tapped) * card + lane.tapped * card * RATIO;
  return FIT.laneInline + slots + FIT.slotGap * (lane.slots - 1) + lane.attached * FIT.tuck;
}

function handLayout(input: FitInput): { hand: number; step: number; scroll: boolean } {
  const n = Math.max(1, input.hand);
  const opening = input.opening;
  const shown = Math.min(n, opening ? 7 : FIT.wide);
  const gap = opening ? FIT.openingGap : FIT.handGap;
  const room = fieldWidth(input.width) - (opening ? 0 : FIT.handCount);
  const inPlay = handCard(input.width, input.height);
  // The opening seven fill about 60% of the free height in one row across
  // the board; on most screens the board's width binds first.
  const cap = opening ? (input.height - FIT.pad * 2 - FIT.promptRoom) * FIT.openingShare / RATIO : inPlay;
  const hand = Math.floor(Math.max(FIT.handMin, Math.min(cap, (room - gap * (shown - 1)) / shown)));
  if (n <= shown) return { hand, step: hand + gap, scroll: false };
  const step = Math.min(hand * (1 - FIT.handOverlap), (room - hand) / (n - 1));
  return step >= hand * FIT.overlapLimit ? { hand, step, scroll: false } : { hand, step: hand * FIT.overlapLimit, scroll: true };
}

function fits(rows: FitInput['rows'], width: number, height: number, card: number): boolean {
  let used = 0, count = 0;
  for (const row of rows) {
    const lanes = row.filter((lane) => lane.slots > 0);
    if (!lanes.length) continue;
    const across = lanes.reduce((sum, lane) => sum + laneWidth(lane, card), 0) + FIT.laneGap * (lanes.length - 1);
    if (across > width) return false;
    const tucked = Math.max(...lanes.map((lane) => lane.tucked));
    used += FIT.laneBlock + card * RATIO + tucked * peek(card) + (count ? FIT.rowGap : 0);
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
    const lanes = row.filter((lane) => lane.slots > 0);
    const across = lanes.reduce((sum, lane) => sum + laneWidth(lane, card), 0) + FIT.laneGap * Math.max(0, lanes.length - 1);
    const joins = lanes.reduce((sum, lane) => sum + lane.slots - 1, 0);
    if (across <= width || !joins) return row.map(() => FIT.slotGap);
    const gap = Math.max(FIT.slotGap - (across - width) / joins, -card * (1 - FIT.overlapShown));
    return row.map(() => Math.floor(gap));
  });
}

/** The seat cards' size before any seat overflows: about 68px at 1440 and
 * 90px at 1920, a quarter larger for a lone seat. */
export function seatTarget(width: number, live: number): number {
  return Math.max(FIT.seatMin, Math.round((68 + (width - 1440) / 21.8) * (live === 1 ? FIT.seatLone : 1)));
}

/** A live seat's natural width with this card: its strip, or its lane and add slot. */
function seatNeed(seat: FitSeat, card: number): number {
  if (!seat.open) return FIT.seatHead;
  const lane = seat.lane.slots ? laneWidth(seat.lane, card) + FIT.slotGap : FIT.laneInline;
  return Math.max(FIT.seatHead, FIT.seatInline + lane + FIT.seatAdd);
}

interface SeatLayout { cards: number[]; widths: number[]; gaps: number[]; band: number }

/** Seats take the width their content needs; when the band overflows, the
 * narrow ones keep theirs and the rest share what is left. A seat's cards
 * shrink from `target` only when its lane overflows its width, and overlap
 * below FIT.seatMin. */
function seatLayout(seats: readonly FitSeat[], width: number, target: number): SeatLayout {
  const live = seats.flatMap((seat, i) => seat.out ? [] : [i]);
  const pills = seats.length - live.length;
  let room = width - FIT.seatGap * Math.max(0, seats.length - 1) - pills * FIT.seatPill;
  const widths = seats.map((seat) => seat.out ? FIT.seatPill : seatNeed(seat, target));
  const total = live.reduce((sum, i) => sum + widths[i]!, 0);
  if (total > room) {
    // Water-fill: the narrowest seats keep their need; the rest share equally.
    const order = [...live].sort((a, b) => widths[a]! - widths[b]!);
    order.forEach((i, n) => {
      const share = room / (order.length - n);
      widths[i] = Math.min(widths[i]!, share);
      room -= widths[i]!;
    });
  }
  const cards: number[] = [], gaps: number[] = [];
  let band = 0;
  seats.forEach((seat, i) => {
    let card = target;
    while (card > FIT.seatMin && seatNeed(seat, card) > widths[i]!) card--;
    cards.push(card);
    const across = widths[i]! - FIT.seatInline - FIT.slotGap - FIT.seatAdd;
    gaps.push(seat.open && !seat.out ? laneGaps([[seat.lane]], across, card)[0]![0]! : FIT.slotGap);
    band = Math.max(band, seat.open && !seat.out
      ? FIT.seatStrip + FIT.laneBlock + card * RATIO + seat.lane.tucked * peek(card) + FIT.seatCaption + FIT.seatFoot
      : seat.out ? FIT.seatPillHeight : FIT.seatStrip);
  });
  return { cards, widths: widths.map((w) => Math.floor(w)), gaps, band: seats.length ? band + FIT.rowGap : 0 };
}

export function fitCards(input: FitInput): FitResult {
  const hand = handLayout(input), seats = input.seats ?? [];
  const result = { hand: hand.hand, handStep: hand.step, handScroll: hand.scroll };
  const width = fieldWidth(input.width), base = baseCard(input.width);
  const target = seatTarget(input.width, seats.filter((seat) => !seat.out).length);
  let layout = seatLayout(seats, width, target);
  const seatResult = () => ({ seatCards: layout.cards, seatWidths: layout.widths, seatGaps: layout.gaps });
  if (input.opening) return { card: base, gaps: input.rows.map((row) => row.map(() => FIT.slotGap)), ...seatResult(), ...result };
  const top = seats.length ? FIT.seatTop : FIT.fieldTop;
  const height = input.height - FIT.pad - top - FIT.inset - FIT.rowGap - hand.hand * RATIO;
  // The band gives way to a crowded board: the player's cards give up
  // height only down to FIT.keep of the base card (or what the smallest
  // seat cards would leave them).
  const mine = (band: number) => largest(input.rows, width, height - band, base);
  const keep = Math.min(mine(seatLayout(seats, width, FIT.seatMin).band), Math.max(FIT.min, Math.round(base * FIT.keep)));
  for (let size = target; size > FIT.seatMin && mine(layout.band) < keep; size--) layout = seatLayout(seats, width, size - 1);
  const card = mine(layout.band);
  return { card, gaps: laneGaps(input.rows, width, card), ...seatResult(), ...result };
}
