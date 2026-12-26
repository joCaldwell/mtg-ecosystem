import type { Answer, Decision } from '@multiverse/game-server-sdk';
import { candidateObject, type DecisionContext } from './controls.ts';
import { tableAnswer, tableProgress, type TableDraft } from './table-choice.ts';

/** A stage row and each row's cards, as game-ui's CenterStage takes them. */
export interface LibraryRow {
  readonly id: string; readonly label: string; readonly short: string; readonly key: string;
  readonly ordered: boolean; readonly first?: string; readonly last?: string; readonly max?: number;
  /** A lone card's move into this row, as a bar action: "Put on bottom". */
  readonly put?: string;
  /** Every card's move into this row in one step. */
  readonly all?: string;
}
export type LibraryPlacement = Readonly<Record<string, readonly string[]>>;

/** A decision over library cards (or cards going onto the library). Arrange,
 * always on the centred stage: labelled rows, every card starting
 * where core's empty or given answer leaves it. Choose: under five looked-at,
 * found or piled cards, none chosen; searches and larger picks are table picks,
 * shown in the Gallery. A pile someone separated is chosen whole, whatever
 * its size. `draft` turns the panel's state into the decision's own
 * answer draft, so completeness and the answer are the shape's alone. */
export type LibraryLayout = ({
  readonly mode: 'arrange';
  readonly rows: readonly LibraryRow[];
  readonly start: LibraryPlacement;
  readonly draft: (placement: LibraryPlacement) => TableDraft;
  readonly progress: (placement: LibraryPlacement) => string | null;
  /** A partition's arrangement kept for core's follow-up order decisions. */
  readonly staged: (placement: LibraryPlacement) => StagedLibrary | null;
  readonly stage: LibraryStage;
  /** Two piles (CR 700.3): each row a labelled group, a click moving a
   * card to the other pile. */
  readonly piles?: true;
  /** Some of a hand go there, in the order they are picked: words for the button that sends them. */
  readonly picks?: { readonly submit: string;
    /** The hand is too large for the stage: it opens in the Gallery. */
    readonly large?: { readonly title: string; readonly detail: string | null } };
} | {
  readonly mode: 'choose';
  readonly ids: readonly string[];
  /** Those of `ids` the decision may not take: the rest of a revealed hand. */
  readonly off?: ReadonlySet<string>;
  readonly max: number;
  readonly draft: (chosen: readonly string[]) => TableDraft;
  readonly progress: (chosen: readonly string[]) => string | null;
  readonly stage: LibraryStage;
  /** Whole piles to choose from: `ids` are these rows', not cards'. */
  readonly piles?: { readonly rows: readonly LibraryRow[]; readonly placement: LibraryPlacement };
}) & { readonly label: string };

/** A decision shown on the centred stage: its title ("Scry 3"), or null
 * for core's own prompt. `of`: whose library, when another player's ("Seat 2's"), with
 * `heading` said after it in place of the prompt. */
export interface LibraryStage { readonly title: string | null; readonly of?: string; readonly heading?: string }
/** Inspected cards from this many on go to the Gallery, not the stage. */
const STAGE_PICKS = 5;
/** A hand of this many overlaps on the table, and in the stage's one row its cards are too small to read. */
const HAND_GALLERY = 12;
const CARDS: LibraryStage = { title: null };

/** The rows a partition left, each in the player's order: top first, and
 * the bottom group from its top down. */
export interface StagedLibrary { readonly top: readonly string[]; readonly bottom: readonly string[] }

const TOP: LibraryRow = { id: 'top', label: 'Top of library', short: 'Top', key: 't', ordered: true, first: 'Next draw', put: 'Keep on top' };
const BOTTOM: LibraryRow = { id: 'bottom', label: 'Bottom of library', short: 'Bottom', key: 'b', ordered: true, last: 'Deepest', put: 'Put on bottom' };
const GRAVEYARD: LibraryRow = { id: 'graveyard', label: 'Graveyard', short: 'Graveyard', key: 'g', ordered: false, put: 'Put in graveyard' };
const HAND: LibraryRow = { id: 'from', label: 'Hand', short: 'Hand', key: 'h', ordered: false };
/** The order row when its first card goes below the top; no later card claims a place. */
function deepRow(place: string): LibraryRow {
  const titled = `${place[0]!.toUpperCase()}${place.slice(1)}`;
  return { ...TOP, label: titled, short: 'Card', first: titled, put: `Keep ${place}` };
}

const pileRow = (n: number): LibraryRow => ({ id: `pile${n}`, label: `Pile ${n}`, short: `Pile ${n}`, key: `${n}`, ordered: false });
const PILE_1 = pileRow(1), PILE_2 = pileRow(2);

/** Choosing one of the separated piles (CR 700.3): core's pile options each
 * list their cards, an empty pile none. Null when an option lists none at all
 * or a card the client cannot show. */
function pileChoice(request: Decision, shown: (handle: string) => boolean, context: DecisionContext | null | undefined): LibraryLayout | null {
  const slot = request.shape.shape === 'pick' && request.shape.slots.length === 1 ? request.shape.slots[0]! : null;
  const piles = request.candidates.map((_, i) => context?.candidates?.[i]?.objects);
  if (request.reason.reason !== 'choose_value' || slot?.max !== 1 || piles.length < 2 || slot.allowed.length !== piles.length
    || !piles.every((cards) => cards?.every(shown))) return null;
  const rows = piles.map((_, i) => pileRow(i + 1)), ids = rows.map((row) => row.id);
  return { mode: 'choose', label: 'Piles', stage: CARDS, ids, max: 1, piles: { rows, placement: Object.fromEntries(ids.map((id, i) => [id, piles[i]!])) },
    draft: (chosen) => [chosen.map((id) => ids.indexOf(id))], progress: () => null };
}

/** The library cards core shows the viewer: those in `h`'s library, or with
 * no `h` those of the one library it shows any of. */
export function libraryCards(view: { readonly objects: readonly { readonly handle: string; readonly owner: number; readonly zone: { readonly zone: string } }[] },
  shown: (handle: string) => boolean, h?: string): readonly string[] {
  const held = view.objects.filter((o) => o.zone.zone === 'library' && shown(o.handle));
  const owners = new Set(held.filter((o) => h === undefined || o.handle === h).map((o) => o.owner));
  return owners.size === 1 ? held.filter((o) => owners.has(o.owner)).map((o) => o.handle) : [];
}

/** A look with no card it may take: core still asks, and the cards are shown. */
export const emptyLook = (request: Decision): boolean => request.reason.reason === 'choose_inspected' && !request.candidates.length;

/** The library a search looks through: of those core shows any of, the one it shows the most of, as a
 * card on top may be seen too. */
export function searchedCards(view: Parameters<typeof libraryCards>[0], shown: (handle: string) => boolean): readonly string[] {
  const held = view.objects.filter((o) => o.zone.zone === 'library' && shown(o.handle)).map((o) => o.owner);
  const owners = [...new Set(held)].map((owner) => libraryCards({ objects: view.objects.filter((o) => o.owner === owner) }, shown));
  return owners.reduce((most, cards) => cards.length > most.length ? cards : most, []);
}

/** What a search with no card it may take shows: another player's library, which is not seen again. */
export function emptySearch(request: Decision, view: Parameters<typeof libraryCards>[0] & { readonly viewer: number }, shown: (handle: string) => boolean): readonly string[] {
  if (request.reason.reason !== 'search_library' || request.candidates.length) return [];
  return searchedCards({ objects: view.objects.filter((o) => o.owner !== view.viewer) }, shown);
}

/** The cards an offer to cast is over (core's `among`, CR 608.2g) that open
 * in the Gallery: those not on the table, as a hand's own cards are lit there.
 * A lone card core offers is the bar's own button, as cascade's is. */
export function castPool(request: Decision, context: Pick<DecisionContext, 'among'> | null, onTable: (handle: string) => boolean, shown: (handle: string) => boolean): readonly string[] {
  const pool = (context?.among ?? []).filter((id) => !onTable(id) && shown(id));
  return pool.length === 1 && request.candidates.some((c) => candidateObject(c) === pool[0]) ? [] : pool;
}

/** The panel layout for a library decision, or null when the decision is
 * not one or a candidate is not a card the client can show. `piled`: the
 * card sits in a library, graveyard, exile or another player's revealed hand;
 * `hand`: every card shown in that revealed hand, `looked`: every card core
 * shows in that library; each none for a card elsewhere. `placed` words
 * core's library depth; `whose` names another player whose library holds a card. */
export function libraryLayout(request: Decision, shown: (handle: string) => boolean, inHand: (handle: string) => boolean, piled: (handle: string) => boolean, context?: DecisionContext | null, hand: (handle: string) => readonly string[] = () => [], looked: (handle?: string) => readonly string[] = () => [], placed?: (depth: number) => string, whose?: (handle: string) => string | null): LibraryLayout | null {
  const choice = pileChoice(request, shown, context);
  if (choice) return choice;
  if (emptyLook(request) && request.shape.shape === 'pick') {
    const seen = looked(), slots = request.shape.slots, draft = (): TableDraft => slots.map(() => []);
    if (!seen.length || seen.length >= STAGE_PICKS) return null;
    return { mode: 'choose', label: 'Cards you looked at', stage: CARDS, ids: seen, off: new Set(seen), max: 0, draft, progress: () => null };
  }
  const handles = request.candidates.map((c) => c.candidate === 'object' && shown(c.object) ? c.object : null);
  if (!handles.length || handles.some((h) => h === null)) return null;
  const ids = handles as string[];
  const index = (id: string) => ids.indexOf(id);
  const { reason } = request.reason, shape = request.shape;
  // Another player's library is named: for theirs the best order is the worst.
  const of = whose?.(ids[0]!) ?? undefined, library = `${of ?? 'your'} library`;
  const titled = (title: string | null, heading?: string): LibraryStage => ({ title, ...(of && { of, ...(heading && { heading }) }) });
  const theirs = (row: LibraryRow): LibraryRow => (of ? { ...row, label: row.id === 'top' ? `Top of ${library}` : `Bottom of ${library}`, ...(row.first === TOP.first && { first: `${of} next draw` }) } : row);
  if (reason === 'library_partition' && shape.shape === 'pick' && shape.slots.length === 1) {
    // Core's empty answer leaves every looked-at card on top, in looked order.
    const slot = shape.slots[0]!;
    const dest = request.reason.destination === 'bottom' ? BOTTOM : GRAVEYARD;
    const allowed = slot.allowed.map((i) => ids[i]!);
    const rest = ids.filter((id) => !allowed.includes(id));
    // Scry (CR 701.22) and surveil (CR 701.25) show on the centred stage.
    const verb = dest === BOTTOM ? 'scry' : 'surveil';
    const stage = titled(`${verb[0]!.toUpperCase()}${verb.slice(1)} ${ids.length}`);
    return { mode: 'arrange', label: `Top ${ids.length} of ${library}`, stage, rows: [theirs(TOP), { ...dest, max: slot.max, ...(slot.max >= ids.length && !rest.length && { all: `All to the ${dest.id}` }) }], start: { top: [...rest, ...allowed], [dest.id]: [] },
      draft: (p) => [(p[dest.id] ?? []).map(index).sort((a, b) => a - b)],
      progress: (p) => `${p.top?.length ?? 0} top · ${p[dest.id]?.length ?? 0} ${dest.short.toLowerCase()}`,
      staged: (p) => ({ top: [...p.top ?? []], bottom: dest.id === 'bottom' ? [...p.bottom ?? []] : [] }) };
  }
  // Separating looked-at cards into two piles (CR 700.3): core asks for
  // any number of them, every one allowed, as the first pile; the rest are
  // the second.
  const split = shape.shape === 'pick' && shape.slots.length === 1 ? shape.slots[0]! : null;
  if (reason === 'separate_piles' && split && ids.length > 1 && split.min === 0 && split.max === ids.length && split.allowed.length === ids.length) {
    const draft = (p: LibraryPlacement): TableDraft => [(p.pile1 ?? []).map(index).sort((a, b) => a - b)];
    return { mode: 'arrange', label: 'Revealed cards', stage: CARDS, piles: true, rows: [PILE_1, PILE_2], start: { pile1: [], pile2: ids },
      draft, progress: () => null, staged: () => null };
  }
  if ((reason === 'order_library_top' || reason === 'order_library_bottom') && shape.shape === 'order') {
    const items = shape.items.map((i) => ids[i]!);
    // Core's `depth` comes only with a top order that starts below the top.
    const place = context?.depth ? placed?.(context.depth) : undefined;
    const row = reason !== 'order_library_top' ? theirs(BOTTOM) : place ? deepRow(place) : theirs(TOP);
    const stage = titled(null, reason === 'order_library_top' ? 'Set the order' : 'Set the bottom order');
    const draft = (p: LibraryPlacement): TableDraft => [(p[row.id] ?? []).map(index)];
    // Every card goes there: one row in core's order. Fewer (Brainstorm's
    // two of a hand): the rest wait in a row of their own.
    const label = `${place ? row.label : row.short} of ${library}`;
    if (shape.min === items.length) return { mode: 'arrange', label, stage, rows: [row], start: { [row.id]: items }, draft, progress: () => null, staged: () => null };
    const from: LibraryRow = items.every(inHand) ? HAND : { ...HAND, label: 'Cards', short: 'Back' };
    const onto = place ? `Put ${place}` : row.id === 'top' ? 'Put on top' : 'Put on bottom';
    const picks = { submit: onto, ...(from === HAND && items.length >= HAND_GALLERY && { large: { title: onto.replace('Put', shape.min === shape.max ? `Put ${shape.max}` : `Put up to ${shape.max}`),
      detail: shape.max < 2 ? null : row.first === TOP.first ? 'Click your next draw first' : 'Click the uppermost first' } }) };
    return { mode: 'arrange', label, stage, picks, rows: [{ ...row, max: shape.max }, from], start: { [row.id]: [], from: items }, draft,
      progress: (p) => tableProgress(request, draft(p)), staged: () => null };
  }
  // A few looked-at or found cards, or a few to pick among in piles (a mill's
  // results), show on the stage; more, and any search, are table picks in the Gallery.
  const inspected = reason === 'choose_inspected' || reason === 'separate_piles';
  const few = inspected || (reason !== 'search_library' && ids.every(piled));
  if (few && ids.length < STAGE_PICKS && shape.shape === 'pick' && shape.slots.length === 1) {
    const slot = shape.slots[0]!;
    const draft = (chosen: readonly string[]): TableDraft => [chosen.map(index)];
    const label = inspected ? 'Cards you looked at' : 'Cards to choose from';
    const allowed = slot.allowed.map((i) => ids[i]!);
    // A look shows all it took in; past the stage's count, in the Gallery.
    // The one of a few found cards shows with those alone, not the library searched.
    const all = looked(allowed[0]!), long = all.length >= STAGE_PICKS && allowed.every((id) => all.includes(id));
    if (long && reason !== 'resolve_object_choice') return null;
    const seen = long ? [] : all;
    const whole = seen.length > allowed.length ? seen : hand(allowed[0]!);
    const beside = allowed.every((id) => whole.includes(id)) ? { ids: whole, off: new Set(whole.filter((id) => !allowed.includes(id))) } : { ids: allowed };
    return { mode: 'choose', label, stage: titled(null), ...beside, max: slot.max, draft, progress: (chosen) => tableProgress(request, draft(chosen)) };
  }
  return null;
}

/** A click on a hand's card in the Gallery: it goes after those picked, or back to the hand, and the
 * later ones move up. Null when no more may go. */
export function pickFromHand(rows: readonly LibraryRow[], placement: LibraryPlacement, id: string): LibraryPlacement | null {
  const to = rows[0]!, from = rows[1]!, picked = placement[to.id] ?? [], rest = placement[from.id] ?? [];
  if (picked.includes(id)) return { [to.id]: picked.filter((x) => x !== id), [from.id]: [...rest, id] };
  return rest.includes(id) && picked.length < (to.max ?? Infinity) ? { [to.id]: [...picked, id], [from.id]: rest.filter((x) => x !== id) } : null;
}

/** What each picked card is there: "Next draw", "Top 2". */
export const pickedPlaces = (row: LibraryRow, placement: LibraryPlacement): ReadonlyMap<string, string> =>
  new Map((placement[row.id] ?? []).map((id, i) => [id, i === 0 && row.first ? row.first : `${row.short} ${i + 1}`]));

/** Core's follow-up order of a partition's top or bottom group, answered
 * from the staged arrangement only when its cards are exactly that group. */
export function stagedOrder(request: Decision, staged: StagedLibrary | null): Answer | null {
  const { reason } = request.reason, shape = request.shape;
  if (!staged || shape.shape !== 'order' || (reason !== 'order_library_top' && reason !== 'order_library_bottom')) return null;
  const group = reason === 'order_library_top' ? staged.top : staged.bottom;
  const items = shape.items.map((i) => request.candidates[i]);
  const handles = items.map((c) => c?.candidate === 'object' ? c.object : null);
  if (shape.min !== items.length || group.length !== handles.length || !handles.every((h) => h !== null && group.includes(h))) return null;
  return tableAnswer(request, [group.map((h) => request.candidates.findIndex((c) => c.candidate === 'object' && c.object === h))]);
}

/** Found cards that are the same card, of which one enters and the other goes to hand: nothing to choose, so the first enters. `cardOf` knows library cards only. */
export function evenSplit(request: Decision, cardOf: (handle: string) => string | null | undefined): Answer | null {
  const slot = request.reason.reason === 'resolve_object_choice' && request.shape.shape === 'pick' && request.shape.slots.length === 1 ? request.shape.slots[0]! : null;
  const cards = slot?.min === 1 && slot.max === 1 ? slot.allowed.map((i) => cardOf(candidateObject(request.candidates[i]) ?? '')) : [];
  return cards.length > 1 && cards[0] && cards.every((card) => card === cards[0]) ? tableAnswer(request, [[slot!.allowed[0]!]]) : null;
}
