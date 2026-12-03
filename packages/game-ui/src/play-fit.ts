/** Card sizes for the measured table. The hand gets its height first; the
 * battlefield then takes the largest card, up to FIT.max, that lets every row
 * fit the board area that is left, shrinking toward FIT.min only when lanes
 * overflow. The board keeps the docked preview spot clear when that costs
 * little. Lengths are CSS px at a 16px rem; they mirror PlayTable.module.css
 * and PlayCard.module.css. */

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
}

export const RATIO = 1.396;
export const FIT = {
  min: 96,
  max: 230,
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
  openingGap: 12,
  promptRoom: 112, // the opening prompt under the hand
  overlapLimit: .3, // the least of each hand card shown before the hand scrolls
  wide: 7, // hand cards shown whole, side by side
  dock: 332, // the docked preview (20rem) and its gap
  dockCost: .9, // keep the dock clear unless that shrinks cards below this share
} as const;

/** The hand's card width cap for this table: about 150px at 1440 and 170px at 1920. */
export function baseCard(width: number): number {
  return Math.round(Math.max(120, Math.min(180, 150 + (width - 1440) / 24)));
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
  const shown = Math.min(n, FIT.wide);
  const opening = input.opening;
  const gap = opening ? FIT.openingGap : FIT.handGap;
  const room = fieldWidth(input.width);
  const cap = opening
    ? Math.min(input.width / 8.5, (input.height - FIT.pad * 2 - FIT.promptRoom) / RATIO)
    : Math.min(baseCard(input.width), input.height * .27 / RATIO);
  const hand = Math.floor(Math.max(FIT.handMin, Math.min(cap, (room - gap * (shown - 1)) / shown)));
  if (n <= FIT.wide) return { hand, step: hand + gap, scroll: false };
  const step = (room - hand) / (n - 1);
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

function largest(rows: FitInput['rows'], width: number, height: number): number {
  for (let size = FIT.max; size > FIT.min; size -= 2) if (fits(rows, width, height, size)) return size;
  return FIT.min;
}

export function fitCards(input: FitInput): FitResult {
  const hand = handLayout(input);
  const result = { hand: hand.hand, handStep: hand.step, handScroll: hand.scroll };
  if (input.opening) return { card: FIT.max, ...result };
  const height = input.height - FIT.pad - FIT.fieldTop - FIT.inset - FIT.rowGap - hand.hand * RATIO;
  const width = fieldWidth(input.width);
  const clear = largest(input.rows, width - FIT.dock, height), full = largest(input.rows, width, height);
  return { card: clear >= full * FIT.dockCost ? clear : full, ...result };
}
