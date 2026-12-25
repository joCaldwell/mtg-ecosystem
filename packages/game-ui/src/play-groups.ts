import { FIT, RATIO, type FitLane } from './play-fit.ts';
import type { PlayAdapter } from './play-adapter.ts';
import type { PlayAttackCount, PlayCard, PlayPile, PlayPlayer, PlaySeat, PlayTableModel } from './play-model.ts';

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
  /** It stands beside the rest of its stack, set apart from it. */
  readonly beside?: boolean;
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
 * offer for each card. `apart`: the card's tapped copies stand beside the
 * untapped as a stack of their own, not behind them. */
export type PlayStackSplit = ((card: PlayCard) => string) & { readonly apart?: (card: PlayCard) => boolean };

/** Splits stacks by the host's advertised offer for each card, so a chosen
 * copy (an attacker, a target) leaves its stack and the next copy stays
 * choosable on its own, and copies of different prices stand apart. Quiet and grouped offers (a land that only taps
 * for mana, a source paying a cost) split nothing: tapped and untapped copies still share a slot.
 * Copies one number picks from (`PlayAdapter.pile`) stay together, chosen or not, but for attackers of different seats. Undefined when the
 * host offers nothing. */
export function candidateSplit(adapter: Pick<PlayAdapter, 'candidate' | 'amount' | 'pile'>): PlayStackSplit | undefined {
  const offer = adapter.candidate?.bind(adapter);
  return offer && Object.assign((card: PlayCard) => {
    // A card holding its own amount stands alone.
    if (adapter.amount?.(card.id)) return card.id;
    const pile = adapter.pile?.(card.id);
    if (pile) return JSON.stringify([pile, card.attack?.label]);
    const candidate = offer(card.id);
    // Attackers of different seats come apart to be picked: which one matters.
    return candidate && (candidate.price || !candidate.quiet && !candidate.grouped) ? JSON.stringify([candidate, card.attack?.label]) : '';
  }, { apart: (card: PlayCard) => !!adapter.pile?.(card.id) });
}

/** A lane's cards with equal stack keys gathered, in order of each stack's
 * first card, those of one key set apart (`stackPart`, `split`) side by side. Tapping does not split a stack (see `tappedParts`) unless `split` sets it apart. */
export function groupCards(cards: readonly PlayCard[], split?: PlayStackSplit): PlayCardGroup[] {
  const stacks: Map<string, PlayCard[]>[] = [], byKey = new Map<string, Map<string, PlayCard[]>>();
  for (const card of cards) {
    if (!card.stackKey) { stacks.push(new Map([['', [card]]])); continue; }
    let parts = byKey.get(card.stackKey);
    if (!parts) { byKey.set(card.stackKey, parts = new Map()); stacks.push(parts); }
    const part = JSON.stringify([card.stackPart ?? null, split?.(card)]), group = parts.get(part);
    if (group) group.push(card); else parts.set(part, [card]);
  }
  return stacks.flatMap((parts) => [...parts.values()].flatMap((group) => split?.apart?.(group[0]!)
    ? [group.filter((card) => !card.tapped), group.filter((card) => card.tapped)].filter((part) => part.length) : [group])
    .map((group, i) => i ? { ...cardGroup(group), beside: true } : cardGroup(group)));
}

/** Each stack's cards in a row's `groups`, the parts of it set apart included: what moves as one within the row. */
export function rowStacks(groups: readonly PlayCardGroup[]): string[][] {
  return groups.reduce<string[][]>((stacks, { ids, beside }) => {
    if (beside) stacks.at(-1)!.push(...ids); else stacks.push([...ids]);
    return stacks;
  }, []);
}

/** What a drop of `ids` before the stack `before` (last when null) moves: a card of this row takes its
 * whole stack along. Null when that leaves the row as it is. */
export function stackMove(stacks: readonly (readonly string[])[], ids: readonly string[], before: string | null): readonly string[] | null {
  const held = stacks.filter((stack) => stack.some((id) => ids.includes(id))), rest = stacks.filter((stack) => !held.includes(stack));
  const at = before === null ? rest.length : rest.findIndex((stack) => stack[0] === before);
  const next = [...rest.slice(0, at), ...held, ...rest.slice(at)];
  return held.length && ids.every((id) => held.some((stack) => stack.includes(id))) && next.every((stack, i) => stack === stacks[i])
    ? null : [...new Set([...held.flat(), ...ids])];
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
 * player's chip shows, unless the model keeps them all (`openingSeats`). */
export function bandSeats(model: PlayTableModel, shown: string | undefined, opening = false): BandSeat[] {
  const opponents = model.opponents ?? [];
  const viewer = model.viewer !== undefined && opponents.some((seat) => seat.id === model.viewer) ? model.viewer : undefined;
  const own = viewer === undefined;
  const cards = model.battlefield.flatMap((row) => row.flatMap((lane) => lane.cards));
  const player: BandSeat = { seat: { ...playerSeat(model.player, cards), piles: model.piles }, self: own, player: true, shown: shown === undefined,
    handle: own ? undefined : model.player.id };
  if (opening && !model.openingSeats) return [player];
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
    return n + (candidate && !candidate.quiet && !candidate.dark && !candidate.picked ? Math.max(1, candidate.count ?? 1) : 0);
  }, 0), 0);
}

/** How many choices the host still offers among these piles' cards, quiet, dark and chosen ones aside. */
export function pileCandidates(piles: readonly PlayPile[] | undefined, adapter: Pick<PlayAdapter, 'candidate'>): number {
  const offer = adapter.candidate?.bind(adapter);
  if (!offer || !piles) return 0;
  return piles.reduce((sum, pile) => sum + (pile.ids ?? []).filter((id) => { const c = offer(id); return c && !c.quiet && !c.dark && !c.picked; }).length, 0);
}

/** A lane's cards as the fit counts them. `attackers`: its attackers keep in
 * view; not on the viewer's own board, where picking one must move no card. */
export function fitLane(cards: readonly PlayCard[], split?: PlayStackSplit, attackers = false): FitLane {
  const groups = groupCards(cards, split);
  return {
    slots: groups.length,
    // A stack with any card tapped is as wide as a tapped card.
    tapped: groups.filter(({ cards }) => cards.some((card) => card.tapped)).length,
    tucked: Math.max(0, ...groups.map(({ card }) => attachmentTree(card).length)),
    attached: groups.reduce((sum, { card }) => sum + attachmentTree(card).length, 0),
    stacked: groups.filter(({ ids }) => ids.length > 1).length,
    split: groups.filter((group) => tappedParts(group)).length,
    covered: groups.reduce((sum, { card }) => sum + Math.min(FIT.slivers, card.covered?.length ?? 0), 0),
    afterTapped: groups.filter((_, i) => i > 0 && groups[i - 1]!.card.tapped && !tappedParts(groups[i - 1]!)).length,
    attackerJoins: !attackers ? 0 : groups.slice(0, -1).reduce((sum, group) => sum + (!group.card.attack || tappedParts(group) ? 0 : group.card.tapped ? RATIO : 1), 0),
  };
}

function withoutBoard({ battlefield: _, ...seat }: PlaySeat): PlaySeat { return seat; }

/** A player as a band chip: their totals and their permanents. */
function playerSeat(player: PlayPlayer, cards: readonly PlayCard[]): PlaySeat {
  return {
    id: player.id ?? 'player', name: player.name, life: player.life, counters: player.counters, damage: player.damage ?? [],
    keywords: player.keywords ?? [], designations: player.designations, cards, attackers: player.attackers ?? 0,
    ...(player.hint ? { hint: player.hint } : {}), ...(player.tone !== undefined ? { tone: player.tone } : {}),
    ...(player.active ? { active: true } : {}), ...(player.commander ? { commander: player.commander } : {}), ...(player.low !== undefined ? { low: player.low } : {}),
    ...(player.skips ? { skips: player.skips } : {}), ...(player.out ? { out: player.out } : {}), ...(player.forecast !== undefined ? { forecast: player.forecast } : {}),
    ...(player.bubble ? { bubble: player.bubble } : {}),
  };
}
