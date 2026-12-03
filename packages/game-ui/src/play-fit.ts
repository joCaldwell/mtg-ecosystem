/** Card sizes for the measured table. The hand gets its height first; the
 * battlefield then takes the largest card, up to a viewport-scaled base, that
 * lets every row fit what is left (shrink-to-fit on big boards).
 * Lengths are CSS px at a 16px rem; they mirror PlayTable.module.css and
 * PlayCard.module.css. */

export interface FitLane {
  /** Card slots after grouping identical permanents. */
  readonly slots: number;
  readonly tapped: number;
  /** The most attachments tucked under one host. */
  readonly tucked: number;
}

export interface FitInput {
  readonly width: number;
  readonly height: number;
  /** Battlefield rows of lanes, front first. */
  readonly rows: readonly (readonly FitLane[])[];
  readonly hand: number;
  /** Choosing an opening hand: large cards in the middle, no battlefield. */
  readonly opening: boolean;
  /** Width of the host's controls beside the hand, if any. */
  readonly controls: number;
}

export interface FitResult {
  readonly card: number;
  readonly hand: number;
  /** Distance from one hand card's start to the next; below the card width the hand overlaps. */
  readonly handStep: number;
  /** The hand is too long to overlap further and scrolls. */
  readonly handScroll: boolean;
}

export const RATIO = 1.396;
export const FIT = {
  min: 96,
  handMin: 64,
  pad: 12, // .layout padding and column gap
  inset: 8, // space under the hand
  rail: 150,
  rowGap: 8, // between field rows, and between the field and the hand
  laneGap: 8,
  laneInline: 14, // lane inline padding and border
  laneBlock: 14,
  slotGap: 6,
  handGap: 6,
  openingGap: 12,
  promptRoom: 112, // the opening prompt under the hand
  overlapLimit: .3, // the least of each hand card shown before the hand scrolls
  wide: 7, // hand cards shown whole, side by side
} as const;

/** The base card width for this table: about 150px at 1440 and 170px at 1920. */
export function baseCard(width: number): number {
  return Math.round(Math.max(120, Math.min(180, 150 + (width - 1440) / 24)));
}

/** How far an attached card shows above its host: at least its title strip. */
export function peek(card: number): number {
  return Math.max(24, card * RATIO * .12);
}

function fieldWidth(width: number): number {
  return width - FIT.pad * 2 - FIT.rail - FIT.pad;
}

function laneWidth(lane: FitLane, card: number): number {
  if (!lane.slots) return 0;
  const slots = (lane.slots - lane.tapped) * card + lane.tapped * card * RATIO;
  return FIT.laneInline + slots + FIT.slotGap * (lane.slots - 1);
}

function handLayout(input: FitInput): { hand: number; step: number; scroll: boolean } {
  const n = Math.max(1, input.hand);
  const shown = Math.min(n, FIT.wide);
  const opening = input.opening;
  const gap = opening ? FIT.openingGap : FIT.handGap;
  const room = opening ? fieldWidth(input.width) : fieldWidth(input.width) - (input.controls ? input.controls + FIT.pad : 0);
  const cap = opening
    ? Math.min(input.width / 8.5, (input.height - FIT.pad * 2 - FIT.promptRoom) / RATIO)
    : Math.min(baseCard(input.width), input.height * .3 / RATIO);
  const hand = Math.floor(Math.max(FIT.handMin, Math.min(cap, (room - gap * (shown - 1)) / shown)));
  if (n <= FIT.wide) return { hand, step: hand + gap, scroll: false };
  const step = (room - hand) / (n - 1);
  return step >= hand * FIT.overlapLimit ? { hand, step, scroll: false } : { hand, step: hand * FIT.overlapLimit, scroll: true };
}

function fits(input: FitInput, field: number, card: number): boolean {
  const width = fieldWidth(input.width);
  let height = 0, rows = 0;
  for (const row of input.rows) {
    const lanes = row.filter((lane) => lane.slots > 0);
    if (!lanes.length) continue;
    const used = lanes.reduce((sum, lane) => sum + laneWidth(lane, card), 0) + FIT.laneGap * (lanes.length - 1);
    if (used > width) return false;
    const tucked = Math.max(...lanes.map((lane) => lane.tucked));
    height += FIT.laneBlock + card * RATIO + tucked * peek(card) + (rows ? FIT.rowGap : 0);
    rows++;
  }
  return height <= field;
}

export function fitCards(input: FitInput): FitResult {
  const hand = handLayout(input);
  const base = baseCard(input.width);
  if (input.opening) return { card: base, hand: hand.hand, handStep: hand.step, handScroll: hand.scroll };
  const field = input.height - FIT.pad - FIT.inset - FIT.rowGap - hand.hand * RATIO;
  let card: number = FIT.min;
  for (let size = base; size > FIT.min; size -= 2) {
    if (fits(input, field, size)) { card = size; break; }
  }
  return { card, hand: hand.hand, handStep: hand.step, handScroll: hand.scroll };
}
