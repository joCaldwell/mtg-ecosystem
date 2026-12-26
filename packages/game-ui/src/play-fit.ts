/** Card sizes for the measured table, built for crowded Commander boards.
 * The hand gets its height first. The battlefield's rows split the rest
 * evenly whatever they hold, so no row grows or shrinks as cards come and
 * go. Battlefield cards start at the largest size a row holds, never past a
 * base size for the table width (about 120px at 1440, 140px at 1920, 183px
 * at 2560, 274px at 3840); as
 * lanes fill they shrink smoothly toward FIT.min, then a lane that still
 * overflows overlaps its cards, keeping each card's left edge (an untapped
 * card's title) in view; a tapped card hides as large a share. The hand is never larger than the base battlefield card. Lengths are
 * CSS px at a 16px rem; they mirror PlayTable.module.css and PlayCard.module.css. */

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
  /** Stacks partly tapped: each is a tapped card wide, plus splitShift. */
  readonly split?: number;
  /** Slivers of merged cards in the lane, each FIT.sliver wide before its slot. */
  readonly covered?: number;
  /** Slots right after a wholly tapped one: past touching, each shifts RATIO times as far. */
  readonly afterTapped?: number;
  /** The joins right after an attacker, a tapped one's counted RATIO times: they overlap last. */
  readonly attackerJoins?: number;
}

/** A player's chip in the band above the battlefield, the viewer's among
 * them: FIT.seatStrip tall, FIT.seatPill wide once it left the game. */
export interface FitSeat {
  readonly out?: boolean;
}

export interface FitInput {
  readonly width: number;
  readonly height: number;
  /** The width the in-play hand is sized for: the board's without a side
   * drawer, so a drawer only fans the hand tighter and its row, and the
   * prompt's above it, keep their place. Absent, `width`. */
  readonly handWidth?: number;
  /** Battlefield rows of lanes, front first. */
  readonly rows: readonly (readonly FitLane[])[];
  readonly hand: number;
  /** The most rows any player's board has or is about to have
   * (PlayTableModel.rowsAhead), and the most attachments tucked
   * under one host on any of them: they bound how far the hand grows
   * (grownHand). Absent, as `rows`. */
  readonly table?: { readonly rows: number; readonly tucked: number };
  /** The front row is attackers or blockers come onto the player's board: it
   * takes no growth from the hand. */
  readonly attacked?: boolean;
  /** Choosing an opening hand: large cards in the middle, no battlefield. */
  readonly opening: boolean;
  /** Every player's chip, side by side above the battlefield. */
  readonly seats?: readonly FitSeat[];
  /** The prompt's row between the battlefield and the hand, as measured
   * (its clearance over the hand's fan included); 0 or absent, none. */
  readonly prompt?: number;
  /** Room a notice holds at the board's top, px; it comes out of the board's
   * rows only, never the hand. */
  readonly notice?: number;
  /** The rows setting (PlaySettings.rows): 3 keeps `rows` as they are; 2
   * joins every row after the first into one back row; `auto`, the default,
   * picks 2 when an even share of the board per row holds cards narrower
   * than FIT.readable. */
  readonly rowSetting?: 'auto' | 2 | 3;
}

export interface FitResult {
  readonly card: number;
  /** What the board's rows could still give at FIT.min, in px, below 0 when
   * they overflow: room a notice may take (PlayTable). */
  readonly spare: number;
  readonly hand: number;
  /** Distance from one hand card's start to the next; below the card width the hand overlaps. */
  readonly handStep: number;
  /** The hand is too long to overlap further and scrolls. */
  readonly handScroll: boolean;
  /** Per row and lane: the gap between card slots, negative when the lane overlaps. */
  readonly gaps: readonly (readonly number[])[];
  /** The gap after an attacker, which the next card covers only once the others overlap all they may. */
  readonly attackerGaps: readonly (readonly number[])[];
  /** Per row: it overlaps as far as it may and still wraps its lanes. */
  readonly wraps: readonly boolean[];
  /** Per seat: its width, an equal share of its row. */
  readonly seatWidths: readonly number[];
  /** The seats are compact cells (FIT.seatCell floors), no life steps;
   * see seatForm. */
  readonly seatCells: boolean;
  /** How many rows the battlefield shows: `rows` joined to this count with
   * `joinRows`, which `gaps` follows. */
  readonly rows: number;
}

export const RATIO = 1.396;
export const FIT = {
  min: 72,
  least: 56, // a battlefield card's smallest, only so that a row need not wrap or a row come onto the board fits
  readable: 100, // auto shows two rows when the host's rows, empty, would hold cards narrower than this
  card: 150, // a card wider than this, in hand or in play, only uses room the table has over
  overlapShown: .38, // the least of each overlapped battlefield card shown
  attackerShown: .85, // of an attacker, so its picture, size and target stay in view, before a mat's cards shrink for it
  besideShown: .6, // of the cards beside an opponent's attackers, so their names stay in view; past that the row shares evenly
  handMin: 64,
  pad: 12, // .layout padding and column gap
  inset: 16, // space under the hand
  shelf: 12, // the shelf above the hand, under the felt's rim
  rail: 150,
  fieldTop: 16, // room above the top row for counter buttons and attachments
  promptTall: 128, // a prompt of two rows, which the hand's growth past FIT.card leaves room for
  rowGap: 8, // between field rows, and between the field and the hand
  laneGap: 8,
  laneInline: 10, // lane inline padding and border
  laneBlock: 10,
  flatWords: 14, // over a row of tapped attackers, for the keywords along their tops
  emptyRow: 40, // an empty row's height: always there, so each lane stays a drop target
  slotGap: 8,
  tuck: 22, // an attachment's offset up and to the right of its host
  sliver: 10, // a covered card's edge left of its permanent (PlayCard.module.css .under)
  slivers: 3, // the most shown under one permanent; its badge counts them all
  stackEdge: 6, // a stack's offset edges above its top card
  handGap: 6,
  openingGap: 10,
  handCount: 40, // the hand's card count after its last card
  promptRoom: 88, // the opening choice under the hand, with its 16px gap
  seatStrip: 60, // a seat's life total, name and counters: every chip is this tall
  seatPill: 168, // a seat that left the game
  seatPillMin: 112, // its narrowest, its label cut short, before a live seat wraps
  seatFloor: 208, // a live seat's narrowest: its life steps and total, a name and its menu
  seatSteps: 320, // below this, a seat holding a choice drops its life steps for the choice and its count
  seatNamed: 272, // below this, a full seat drops its life steps so a 14-character name (about 100px) keeps its room
  seatSide: 190, // a compact cell this wide keeps total, name and menu side by side (a full chip's name room); narrower, they stack
  seatWords: 128, // a stacked cell this wide says "Hand 7"; narrower, a glyph and the number
  seatCell: 70, // a compact cell's narrowest: total over name over chips
  seatGap: 6, // between seats, and the band's inset at its sides: one unit
  seatTop: 4, // the field's top room under the band
  overlapLimit: .3, // the least of each hand card shown before the hand scrolls
  drawer: 308, // the side drawer with its gap (PlayTable.module.css .drawer)
  wide: 8, // hand cards shown whole, side by side; more overlap
  handOverlap: .35, // a longer hand overlaps each card by this share
  handShare: .215, // the in-play hand row's share of the table height
  openingShare: .6, // the opening hand's share of the free height
} as const;

/** The battlefield's largest card for this table: about 120px at 1440 and
 * 140px at 1920; past 2100, a fourteenth of its width. */
export function baseCard(width: number): number {
  return Math.round(Math.max(100, Math.min(FIT.card, 120 + (width - 1440) / 24), width / 14));
}

/** The in-play hand's card width before grownHand: the base battlefield card, with the hand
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

/** How far a partly tapped stack's tapped part sits past a tapped card's
 * place, so its edge behind the untapped part holds a badge 2.6em wide
 * (the badges' font is clamp(10px, card * .085, 12px)): at most about 11px,
 * at FIT.min; none from about 96px cards. Mirrors .split in PlayTable.module.css. */
export function splitShift(card: number): number {
  return Math.max(0, 2.6 * Math.min(12, Math.max(10, card * .085)) + 13 - card * (RATIO - 1));
}

/** A lane's width; an empty lane still renders, its padding and border. */
function laneWidth(lane: FitLane, card: number): number {
  if (!lane.slots) return FIT.laneInline;
  const slots = (lane.slots - lane.tapped) * card + lane.tapped * card * RATIO + (lane.split ?? 0) * splitShift(card);
  return FIT.laneInline + slots + FIT.slotGap * (lane.slots - 1) + lane.attached * FIT.tuck + (lane.covered ?? 0) * FIT.sliver;
}

function handLayout(input: FitInput, band = 0, most = Infinity): { hand: number; step: number; scroll: boolean } {
  const n = Math.max(1, input.hand);
  const opening = input.opening;
  const shown = Math.min(n, opening ? 7 : FIT.wide);
  const gap = opening ? FIT.openingGap : FIT.handGap;
  const room = fieldWidth(input.width) - (opening ? 0 : FIT.handCount);
  const sized = opening ? input.width : input.handWidth ?? input.width;
  const sizedRoom = fieldWidth(sized) - (opening ? 0 : FIT.handCount);
  // A long hand grows only while its cards overlap no more for it, a drawer open or not.
  const long = n > FIT.wide ? Math.max(FIT.card, (sizedRoom - FIT.drawer) / (1 + (1 - FIT.handOverlap) * (n - 1))) : Infinity;
  const inPlay = Math.min(most, long, handCard(sized, input.height));
  // The opening seven fill about 60% of the free height under the band in
  // one row across the board; on most screens the board's width binds first.
  const cap = opening ? (input.height - (band ? FIT.pad : FIT.pad * 2) - FIT.promptRoom - band) * FIT.openingShare / RATIO : inPlay;
  const hand = Math.floor(Math.max(FIT.handMin, Math.min(cap, (sizedRoom - gap * (shown - 1)) / shown)));
  const step = Math.min(n <= shown ? hand + gap : hand * (1 - FIT.handOverlap), n > 1 ? (room - hand) / (n - 1) : Infinity);
  return step >= hand * FIT.overlapLimit ? { hand, step, scroll: false } : { hand, step: hand * FIT.overlapLimit, scroll: true };
}

/** Each of `count` rows' even share of the board's height. */
function rowShare(height: number, count: number): number {
  return (height - FIT.rowGap * Math.max(0, count - 1)) / Math.max(1, count);
}

/** Rows past the first `count - 1` join the last one, their lanes side by side. */
export function joinRows<T>(rows: readonly (readonly T[])[], count: number): T[][] {
  if (rows.length <= count) return rows.map((row) => [...row]);
  return [...rows.slice(0, count - 1).map((row) => [...row]), rows.slice(count - 1).flat()];
}

/** A row's width: every rendered lane, empty ones included, and the gaps between them. */
function across(row: readonly FitLane[], card: number): number {
  return row.reduce((sum, lane) => sum + laneWidth(lane, card), 0) + FIT.laneGap * Math.max(0, row.length - 1);
}

function fits(rows: FitInput['rows'], width: number, height: number, card: number): boolean {
  return rows.every((row) => !row.length || across(row, card) <= width) && rowsHeight(rows, card) <= height;
}

/** The rows' height at this card size. The rows share the board evenly
 * (PlayTable.module.css .row), so each takes the tallest row's height; an
 * empty row needs FIT.emptyRow whatever the card size. */
function rowsHeight(rows: FitInput['rows'], card: number): number {
  let tallest = 0, count = 0;
  for (const row of rows) {
    if (!row.length) continue;
    const full = row.filter((lane) => lane.slots > 0);
    tallest = Math.max(tallest, full.length ? FIT.laneBlock + Math.max(...full.map((lane) => slotHeight(lane, card))) : FIT.emptyRow);
    count++;
  }
  return count * tallest + FIT.rowGap * Math.max(0, count - 1);
}

function largest(rows: FitInput['rows'], width: number, height: number, base: number): number {
  for (let size = base; size > FIT.min; size -= 1) if (fits(rows, width, height, size)) return size;
  return FIT.min;
}

/** A lane's joins weighted as PlayTable.module.css lays them out past
 * touching: a slot after a wholly tapped one shifts RATIO times as far. */
function overlapJoins(lane: FitLane): number {
  return Math.max(0, lane.slots - 1) + (RATIO - 1) * (lane.afterTapped ?? 0);
}

/** Slot gaps per lane: FIT.slotGap, or less where a row is still too wide
 * at this card size. Past touching, the gap after an untapped card; each
 * slot then hides the same share of the one before it, down to showing
 * FIT.overlapShown of each card, a tapped card's whole width counted.
 * Attackers are covered only once the other cards show no more than that, or
 * on an opponent's mat FIT.besideShown. A row still too wide wraps its lanes. */
function laneGaps(rows: FitInput['rows'], width: number, card: number, opponent = false): Pick<FitResult, 'gaps' | 'attackerGaps' | 'wraps'> {
  const most = -card * (1 - FIT.overlapShown);
  const each = rows.map((row) => {
    const need = across(row, card);
    const joins = row.reduce((sum, lane) => sum + Math.max(0, lane.slots - 1), 0);
    const even = (gap: number, wrap = false) => ({ gap, attacker: gap, wrap });
    if (need <= width) return even(FIT.slotGap);
    // A row of singletons in separate lanes can only fit by shrinking.
    if (!joins) return even(FIT.slotGap, opponent);
    const touching = need - FIT.slotGap * joins;
    if (touching <= width) return even(FIT.slotGap - (need - width) / joins);
    const attackers = row.reduce((sum, lane) => sum + (lane.attackerJoins ?? 0), 0);
    const others = row.reduce((sum, lane) => sum + overlapJoins(lane), 0) - attackers;
    const floor = opponent && attackers ? Math.max(most, -card * (1 - FIT.besideShown)) : most;
    let gap = others > 0 ? Math.max(floor, (width - touching) / others) : floor;
    let attacker = attackers > 0 ? Math.min(0, (width - touching - gap * others) / attackers) : gap;
    if (opponent && attacker < gap) gap = attacker = (width - touching) / (others + attackers);
    if (attacker >= most && touching + gap * others + attacker * attackers <= width + .5) return { gap, attacker, wrap: false };
    // Once scrolling is unavoidable, leave room for a count or compact power/toughness.
    return even(opponent ? Math.max(most, 26 - card) : most, true);
  });
  const gaps = (key: 'gap' | 'attacker') => rows.map((row, r) => row.map(() => Math.floor(each[r]![key])));
  return { gaps: gaps('gap'), attackerGaps: gaps('attacker'), wraps: each.map(({ wrap }) => wrap) };
}

/** What a row over or under a `fronted` one takes at this card size: attackers, all tapped, lie flat under their keywords. */
function ownHeight(row: readonly FitLane[], card: number): number {
  const full = row.filter((lane) => lane.slots > 0);
  return full.length ? FIT.laneBlock + Math.max(...full.map((lane) => lane.tapped === lane.slots && !lane.stacked && !lane.tucked ? card + FIT.flatWords : slotHeight(lane, card))) : FIT.emptyRow;
}

/** The viewer's mat with others' creatures come onto it in a row of their own. Each row takes the height it needs,
 * so an attachment in one costs the others nothing. Where the viewer's own cards would still be smaller than without
 * that row, theirs share one row if that shows them larger, side by side. */
function fitFronted(lanes: FitInput['rows'], width: number, height: number, own: number, count: number) {
  const tall = (rows: FitInput['rows'], card: number) => rows.reduce((sum, row) => sum + ownHeight(row, card), 0) + FIT.rowGap * (rows.length - 1) <= height;
  const apart = joinRows(lanes, count), joined = joinRows(lanes, 2), least = 32;
  let card = own, one = own;
  while (card > least && !tall(apart, card)) card--;
  while (card > FIT.min && apart.some((row) => across(row, card) > width)) card--;
  while (one > card && !(tall(joined, one) && joined.every((row) => across(row, one) <= width))) one--;
  const rows = one > card ? joined : apart;
  card = Math.max(card, one);
  let gaps = laneGaps(rows, width, card);
  while (card > least && gaps.wraps.some(Boolean)) gaps = laneGaps(rows, width, --card);
  return { card, rows: rows.length, ...gaps, heights: rows.map((row) => ownHeight(row, card)) };
}

/** Keep opponents at the height their rows allow until overlap runs out.
 * Their attackers keep FIT.attackerShown in view down to FIT.least cards, or
 * all of them as `text`, whose name is at a tapped card's far edge. The viewer
 * keeps full faces down to FIT.min, like the focused board; a `fronted` row
 * (PlayTableModel.fronted) goes through fitFronted. */
export function fitMat(lanes: FitInput['rows'], width: number, height: number, setting: FitInput['rowSetting'], opponent: boolean, text = false, fronted = false): Pick<FitResult, 'card' | 'rows' | 'gaps' | 'attackerGaps' | 'wraps'> & { readonly heights?: readonly number[] } {
  const count = setting === 3 ? 3 : 2;
  if (fronted) return fitFronted(lanes, width, height, fitMat(lanes.slice(1), width, height, setting, opponent, text).card, count + 1);
  const rows = joinRows(lanes, count);
  const limit = Math.floor((rowShare(height, rows.length) - FIT.laneBlock) / RATIO);
  const least = 32;
  let card = Math.max(least, limit);
  while (card > least && rowsHeight(rows, card) > height) card--;
  if (!opponent) while (card > FIT.min && rows.some(row => across(row, card) > width)) card--;
  let gaps = laneGaps(rows, width, card, opponent);
  const covered = () => rows.some((row, r) => row.some((lane, i) => lane.attackerJoins && gaps.attackerGaps[r]![i]! < (text ? 0 : -card * (1 - FIT.attackerShown))));
  while (card > least && (gaps.wraps.some(Boolean) || card > FIT.least && covered())) gaps = laneGaps(rows, width, --card, opponent);
  return { card, rows: rows.length, ...gaps };
}

interface SeatFrame { rows: number[][]; widths: number[]; cells: boolean }

/** Seats fill the band in rows, as its flex wrap breaks them: the live
 * seats of a row share it equally, never below FIT.seatFloor. Defeated
 * pills narrow toward FIT.seatPillMin first, so a live seat wraps onto
 * another row only when the floors still do not fit. As compact `cells`,
 * every seat's floor is FIT.seatCell and a row's seats share it equally.
 * Which board the field shows changes none of it, so no chip moves. */
function seatFrame(seats: readonly FitSeat[], width: number, cells = false): SeatFrame {
  const least = (seat: FitSeat) => cells ? FIT.seatCell : seat.out ? FIT.seatPillMin : FIT.seatFloor;
  width -= 2 * FIT.seatGap; // the band's inset
  const rows: number[][] = [];
  let used = 0;
  seats.forEach((seat, i) => {
    const row = rows.at(-1);
    if (row && used + FIT.seatGap + least(seat) <= width) { row.push(i); used += FIT.seatGap + least(seat); }
    else { rows.push([i]); used = least(seat); }
  });
  const widths = seats.map(() => 0);
  for (const row of rows) {
    const live = row.filter((i) => cells || !seats[i]!.out), outs = row.length - live.length;
    const room = width - FIT.seatGap * (row.length - 1);
    // Pills narrow only as far as the live seats' floors need, to FIT.seatPillMin.
    const pill = outs ? Math.max(FIT.seatPillMin, Math.min(FIT.seatPill, (room - live.length * FIT.seatFloor) / outs)) : 0;
    const share = live.length ? (room - outs * pill) / live.length : 0;
    for (const i of row) widths[i] = cells || !seats[i]!.out ? share : pill;
  }
  // From the narrowest table (1024px) every floor fits the band.
  return { rows, widths: widths.map((w, i) => Math.floor(Math.max(w, least(seats[i]!)))), cells };
}

/** A seat's form in the band: compact cells side by side from FIT.seatSide,
 * stacked below it; full seats (undefined) otherwise. */
export function seatForm(cells: boolean | undefined, width: number | undefined): 'side' | 'stack' | undefined {
  if (!cells || width === undefined) return undefined;
  return width < FIT.seatSide ? 'stack' : 'side';
}

/** The band's height with the field's gap under it: a strip per row and the
 * gaps between them, from the table's very top. */
function bandHeight(seats: readonly FitSeat[], frame: SeatFrame): number {
  if (!seats.length) return 0;
  return frame.rows.length * (FIT.seatStrip + FIT.seatGap) - FIT.seatGap + FIT.rowGap;
}

/** The widest hand card for `height` px of rows and hand: past FIT.card it
 * takes only what `rows` rows of FIT.card cards, `tucked` attachments under
 * one in each, leave over, so a larger hand never shrinks a crowded board. */
function grownHand(height: number, rows: number, tucked: number): number {
  const row = FIT.laneBlock + slotHeight({ slots: 1, tapped: 0, tucked, attached: tucked, stacked: 1 }, FIT.card);
  return Math.max(FIT.card, Math.floor((height - rows * row - FIT.rowGap * Math.max(0, rows - 1)) / RATIO));
}

/** A board with a card in each of its rows: what the band's wrapping leaves
 * room for, whichever board the field shows. */
const NOMINAL: FitInput['rows'] = [0, 1, 2].map(() => [{ slots: 1, tapped: 0, tucked: 0, attached: 0, stacked: 0 }]);

export function fitCards(input: FitInput): FitResult {
  const seats = input.seats ?? [];
  const width = fieldWidth(input.width), seatRoom = bandWidth(input.width), base = baseCard(input.width);
  const top = seats.length ? FIT.seatTop : FIT.fieldTop;
  // The hand lies on the shelf, FIT.shelf under the felt's rim.
  const room = input.height - (seats.length ? 0 : FIT.pad) - top - FIT.inset - FIT.shelf - FIT.rowGap
    - (input.prompt ? input.prompt + FIT.rowGap : 0);
  // Full seats while every row holds its floors, a board with a card in
  // each row still fits under the band at its smallest, and they need no
  // more rows than compact cells; otherwise cells, which wrap only when a
  // row cannot hold them, so every total shows. Neither the board shown nor the
  // hand's length decides it (the hand counts as FIT.wide cards), so
  // showing another board or drawing never rewraps the band.
  // Nor does a prompt that comes and goes: its row counts as free.
  const nominal = handLayout({ ...input, hand: FIT.wide, opening: false }, 0, FIT.card).hand;
  const unprompted = room + (input.prompt ? input.prompt + FIT.rowGap : 0);
  const holds = (frame: SeatFrame) => frame.rows.length < 2
    || fits(NOMINAL, width, unprompted - nominal * RATIO - bandHeight(seats, frame), FIT.min);
  const wrapped = seatFrame(seats, seatRoom), cells = seatFrame(seats, seatRoom, true);
  const frame = holds(wrapped) && wrapped.rows.length <= cells.rows.length ? wrapped : cells;
  const band = bandHeight(seats, frame);
  const seatResult = { seatWidths: frame.widths, seatCells: frame.cells };
  // Auto shows two rows when three empty ones would hold cards narrower
  // than FIT.readable. Only the table's size decides it, never the cards
  // in play or in hand (the hand counts as FIT.wide cards, as for the band)
  // or a prompt that comes and goes, so rows never rearrange in play. Nor do
  // attackers or blockers come onto the board: their row stands above its own.
  const setting = input.rowSetting ?? 'auto';
  const free = unprompted - nominal * RATIO - band;
  const front = input.attacked ? 1 : 0;
  const plain = Math.floor((rowShare(free, input.rows.length - front) - FIT.laneBlock) / RATIO);
  const two = setting === 2 || (setting === 'auto' && plain < FIT.readable);
  const rows = joinRows(input.rows, two ? 2 + front : input.rows.length);
  // The shown board and a prompt that comes and goes never resize the hand:
  // every board's rows and a tall prompt bound it.
  const table = input.table ?? { rows: input.rows.length, tucked: Math.max(0, ...input.rows.flat().map((lane) => lane.tucked)) };
  const most = grownHand(unprompted - FIT.promptTall - FIT.rowGap - band, setting === 2 ? Math.min(2, table.rows) : table.rows, table.tucked);
  // The opening hand sits under the band.
  let hand = input.opening ? handLayout(input, band) : handLayout(input, 0, most);
  if (input.opening) return { card: base, spare: 0, gaps: rows.map((row) => row.map(() => FIT.slotGap)), attackerGaps: rows.map((row) => row.map(() => FIT.slotGap)), wraps: rows.map(() => false), ...seatResult, rows: rows.length, hand: hand.hand, handStep: hand.step, handScroll: hand.scroll };
  // The prompt's row comes out of the board first; once the board's rows
  // at FIT.min are still too tall, out of the hand, by at most the prompt's
  // own height and never under FIT.handMin (a board that overflows without
  // a prompt keeps overflowing; the prompt does not take the hand with it).
  const notice = input.notice ?? 0;
  const board = (h: number) => room - h * RATIO - band - notice;
  // With a row come onto the board, its cards shrink to FIT.least before the hand does.
  const least = front ? Math.max(rowsHeight(rows.slice(1), FIT.min), rowsHeight(rows, FIT.least)) : rowsHeight(rows, FIT.min);
  if (input.prompt && least > board(hand.hand) + notice) {
    const floor = Math.max(FIT.handMin, hand.hand - Math.ceil((input.prompt + FIT.rowGap) / RATIO));
    let held = hand.hand;
    while (held > floor && least > board(held) + notice) held -= 1;
    hand = handLayout(input, 0, held);
  }
  // Whatever else takes room (a reveal, a taller prompt), the hand's growth
  // past FIT.card goes before the board's own cards drop under FIT.card.
  while (hand.hand > FIT.card && largest(rows.slice(front), width, board(hand.hand), base) < FIT.card) hand = handLayout(input, 0, hand.hand - 1);
  const result = { hand: hand.hand, handStep: hand.step, handScroll: hand.scroll };
  let card = largest(rows, width, board(hand.hand), base);
  // A row come onto a small board takes its height from every card, down to FIT.least.
  while (front && card > FIT.least && rowsHeight(rows, card) > board(hand.hand)) card -= 1;
  let gaps = laneGaps(rows, width, card);
  // A row overlapped all it may that still wraps pushes the rows under it
  // off the board: its cards shrink below FIT.min first, down to FIT.least.
  for (let size = card - 1; gaps.wraps.some(Boolean) && size >= FIT.least; size -= 1) {
    const smaller = laneGaps(rows, width, size);
    if (!smaller.wraps.some(Boolean)) { card = size; gaps = smaller; }
  }
  return { card, spare: board(hand.hand) - least, ...gaps, ...seatResult, rows: rows.length, ...result };
}
