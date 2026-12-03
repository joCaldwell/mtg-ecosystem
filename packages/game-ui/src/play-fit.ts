/** Card sizes that fill the table: the largest battlefield card that lets
 * every row, the hand and the piles fit the measured layout box (Forge-style
 * shrink-to-fit on big boards, growth up to a cap on small ones).
 * Lengths are CSS px at a 16px rem; they mirror PlayTable.module.css,
 * PlayCard.module.css and PlayerPanel.module.css. */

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
  /** The share of each hand card's height shown at rest. */
  readonly handShow: number;
  /** Whether each pile currently has cards. */
  readonly piles: readonly boolean[];
}

export interface FitResult {
  readonly card: number;
  readonly hand: number;
}

const RATIO = 1.396;
export const FIT = {
  min: 72,
  max: 232,
  handMin: 56,
  pad: 12, // .layout padding and column gap
  seat: 168, // PlayerPanel width
  pileShare: .78,
  pilePad: 4,
  pileLabel: 15,
  pileEmpty: 51, // slim outline and label
  pileGap: 8,
  fieldPad: 12, // .field padding-block
  rowGap: 8,
  laneGap: 8,
  laneInline: 22, // lane inline padding and border
  laneBlock: 14, // lane block padding and border
  slotGap: 6,
  peek: 22,
  handPad: 10,
  handInline: 32,
  overlap: .12,
} as const;

function fieldWidth(width: number, card: number): number {
  return width - FIT.pad * 2 - FIT.seat - FIT.pad - (card * FIT.pileShare + FIT.pilePad) - FIT.pad;
}

function laneWidth(lane: FitLane, card: number): number {
  if (!lane.slots) return 0;
  const slots = (lane.slots - lane.tapped) * card + lane.tapped * card * RATIO;
  return FIT.laneInline + slots + FIT.slotGap * (lane.slots - 1);
}

/** The hand card width for a given battlefield card: never larger, and
 * small enough that the overlapped hand fits its column. */
export function handWidth(input: FitInput, card: number): number {
  if (!input.hand) return card;
  const room = (fieldWidth(input.width, card) - FIT.handInline) / (input.hand * (1 - FIT.overlap) + FIT.overlap);
  return Math.max(FIT.handMin, Math.min(card, room));
}

function fits(input: FitInput, card: number): boolean {
  const field = fieldWidth(input.width, card);
  if (field <= 0) return false;
  let height = FIT.pad + FIT.fieldPad, rows = 0;
  for (const row of input.rows) {
    const lanes = row.filter((lane) => lane.slots > 0);
    if (!lanes.length) continue;
    const width = lanes.reduce((sum, lane) => sum + laneWidth(lane, card), 0) + FIT.laneGap * (lanes.length - 1);
    if (width > field) return false;
    const tucked = Math.max(...lanes.map((lane) => lane.tucked));
    height += FIT.laneBlock + card * RATIO + tucked * FIT.peek + (rows ? FIT.rowGap : 0);
    rows++;
  }
  height += FIT.handPad + input.handShow * RATIO * handWidth(input, card);
  if (height > input.height) return false;
  const pile = FIT.pilePad + card * FIT.pileShare * RATIO + FIT.pileLabel;
  const piles = input.piles.reduce((sum, full) => sum + (full ? pile : FIT.pileEmpty), 0)
    + FIT.pileGap * Math.max(0, input.piles.length - 1) + FIT.pad * 2;
  return piles <= input.height;
}

export function fitCards(input: FitInput): FitResult {
  let card: number = FIT.min;
  for (let size = FIT.max; size > FIT.min; size -= 2) {
    if (fits(input, size)) { card = size; break; }
  }
  return { card, hand: Math.floor(handWidth(input, card)) };
}
