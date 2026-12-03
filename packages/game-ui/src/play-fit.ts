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

export interface FitInput {
  readonly width: number;
  readonly height: number;
  /** Battlefield rows of lanes, front first. */
  readonly rows: readonly (readonly FitLane[])[];
  readonly hand: number;
  /** Choosing an opening hand: large cards in the middle, no battlefield. */
  readonly opening: boolean;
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
}

export const RATIO = 1.396;
export const FIT = {
  min: 72,
  overlapShown: .38, // the least of each overlapped battlefield card shown
  handMin: 64,
  pad: 12, // .layout padding and column gap
  inset: 8, // space under the hand
  rail: 150,
  fieldTop: 16, // room above the top row for counter buttons and attachments
  rowGap: 8, // between field rows, and between the field and the hand
  laneGap: 8,
  laneInline: 10, // lane inline padding and border
  laneBlock: 10,
  slotGap: 8,
  tuck: 22, // an attachment's offset up and to the right of its host
  handGap: 6,
  openingGap: 16,
  handCount: 40, // the hand's card count after its last card
  promptRoom: 88, // the opening choice under the hand, with its 16px gap
  openingSpan: .85, // the opening hand's share of the board width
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
  // The opening seven fill most of the free height, capped by the board's
  // width, and are never smaller than the hand in play.
  const cap = opening
    ? Math.max(inPlay, Math.min((room * FIT.openingSpan - gap * (shown - 1)) / shown,
      (input.height - FIT.pad * 2 - FIT.promptRoom) * FIT.openingShare / RATIO))
    : inPlay;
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

export function fitCards(input: FitInput): FitResult {
  const hand = handLayout(input);
  const result = { hand: hand.hand, handStep: hand.step, handScroll: hand.scroll };
  if (input.opening) return { card: baseCard(input.width), gaps: input.rows.map((row) => row.map(() => FIT.slotGap)), ...result };
  const height = input.height - FIT.pad - FIT.fieldTop - FIT.inset - FIT.rowGap - hand.hand * RATIO;
  const width = fieldWidth(input.width), base = baseCard(input.width);
  const card = largest(input.rows, width, height, base);
  return { card, gaps: laneGaps(input.rows, width, card), ...result };
}
