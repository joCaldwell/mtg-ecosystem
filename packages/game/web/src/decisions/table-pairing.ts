import type { Decision } from '@multiverse/game-server-sdk';
import { candidateOption, declareSlots, type DecisionContext, type Label } from './controls.ts';
import { optionCostText } from './payment.ts';
import { admitsTablePick, candidateHandle, emptyTableDraft, type TableDraft } from './table-choice.ts';

/** A decision that pairs each subject with candidates: a pick whose every slot
 * has a subject, or a combat declaration, one row per creature with what it
 * may attack or block (CR 508.1, 509.1). The table pairs by clicking the
 * subject, then a partner. Legality is core's: the table follows only the
 * supplied maximums, repeat policy and joint rules. */
export interface TablePairing {
  readonly role: 'attack' | 'block' | 'pair';
  readonly slots: readonly PairSlot[];
}
export interface PairEnd {
  readonly index: number;
  readonly handle: string | null;
  readonly label: string;
}
export interface PairSlot {
  readonly slot: number;
  readonly subject: PairEnd;
  readonly allowed: readonly PairEnd[];
  readonly min: number;
  readonly max: number;
  /** CR 508.1d: core's words for the attack requirements on the subject. */
  readonly requirement: string | null;
}

export function tablePairing(request: Decision, labels: readonly Label[], context: DecisionContext | null | undefined): TablePairing | null {
  const shape = request.shape.shape === 'declare' ? declareSlots(request.shape) : request.shape;
  if (shape.shape !== 'pick' || shape.slots.length === 0 || shape.slots.some((slot) => slot.subject == null)) return null;
  const end = (index: number): PairEnd => ({ index, handle: candidateHandle(request.candidates[index], context, index), label: candidateOption(request, labels, context, index).label });
  const role = request.shape.shape === 'declare' ? request.shape.act : 'pair';
  return { role, slots: shape.slots.map((slot, i) => ({ slot: i, subject: end(slot.subject!), allowed: slot.allowed.map(end), min: slot.min, max: slot.max,
    requirement: context?.slots?.[i]?.requirement ?? null })) };
}

/** What declaring `slot`'s creature at candidate `index` costs, as symbols, where core prices it (CR 508.1h,
 * 509.1d): the price were it declared alone. */
export const pairCharge = (request: Decision, slot: number, index: number) => request.shape.shape === 'declare'
  ? request.shape.pairs.find((pair) => pair.row === slot && pair.candidate === index)?.charge : undefined;
export function pairPrice(request: Decision, slot: number, index: number): string | null {
  if (request.shape.shape !== 'declare') return null;
  const charge = pairCharge(request, slot, index);
  const price = charge ? request.shape.prices?.find((p) => p.row === slot && p.charge === charge) : undefined;
  return price ? optionCostText({ cost: price.mana, hybrid: price.hybrid ?? [] }) || null : null;
}

/** What the drafted pairs cost together: core's price of each, once for the pairs of one creature that share it
 * (CR 508.1h). Null with nothing to pay, or where core prices one of them not. */
export function draftedCost(request: Decision, pairing: TablePairing, draft: TableDraft): string | null {
  if (request.shape.shape !== 'declare') return null;
  const { prices = [] } = request.shape;
  const owed = new Map(draftedPairs(pairing, draft).flatMap(({ slot: { slot }, partner }) => {
    const charge = pairCharge(request, slot, partner.index);
    return charge ? [[`${slot}:${charge}`, prices.find((p) => p.row === slot && p.charge === charge)] as const] : [];
  }));
  const each = [...owed.values()].flatMap((price) => price ?? []);
  if (!each.length || each.length < owed.size) return null;
  return optionCostText({ hybrid: each.flatMap(({ hybrid }) => hybrid ?? []), cost: { generic: String(each.reduce((sum, { mana }) => sum + BigInt(mana.generic), 0n)),
    colored: each.flatMap(({ mana }) => mana.colored), parts: each.flatMap(({ mana }) => mana.parts ?? []) } }) || null;
}

/** What core says has a cost to declare (CR 508.1g, 509.1d), before it is declared: the players and planeswalkers
 * every creature pays to attack, else the creatures that pay, each with its price where all of them pay one. */
export function chargedNote(request: Decision, pairing: TablePairing): string | null {
  if (request.shape.shape !== 'declare') return null;
  const paid = new Set(request.shape.pairs.flatMap(({ row, candidate, charge }) => charge ? [`${row}:${candidate}`] : []));
  if (!paid.size) return null;
  const costs = (slot: PairSlot, end: PairEnd) => paid.has(`${slot.slot}:${end.index}`), able = pairing.slots.filter((slot) => slot.allowed.length);
  const ends = [...new Map(able.flatMap((slot) => slot.allowed.map((end) => [end.index, end] as const))).values()]
    .filter((end) => pairing.role === 'attack' && able.every((slot) => !slot.allowed.some(({ index }) => index === end.index) || costs(slot, end)));
  const rest = able.filter((slot) => slot.allowed.some((end) => costs(slot, end) && !ends.some(({ index }) => index === end.index)));
  const names = (of: readonly PairEnd[]) => new Intl.ListFormat('en').format([...new Set(of.map(({ label }) => label.split(' · ')[0]!))]);
  // One price for all of `of`, or none: "each" where several creatures pay it.
  const priced = (of: readonly (readonly [PairSlot, PairEnd])[]) => {
    const [price, ...more] = new Set(of.map(([slot, end]) => pairPrice(request, slot.slot, end.index)));
    return price && !more.length ? `${price}${new Set(of.map(([slot]) => slot.slot)).size > 1 ? ' each' : ''}` : null;
  };
  const doing = pairing.role === 'attack' ? 'Attacking' : 'Blocking';
  // Ends of one price read together.
  const alike = new Map<string | null, PairEnd[]>();
  for (const end of ends) {
    const price = priced(able.flatMap((slot) => slot.allowed.some(({ index }) => index === end.index) ? [[slot, end] as const] : []));
    alike.set(price, [...alike.get(price) ?? [], end]);
  }
  const price = priced(rest.flatMap((slot) => slot.allowed.filter((end) => costs(slot, end) && !ends.some(({ index }) => index === end.index)).map((end) => [slot, end] as const)));
  return [...[...alike].map(([cost, of]) => `${doing} ${names(of)} ${cost ? `costs ${cost}` : 'has a cost'}`),
    ...rest.length ? [`${doing} with ${names(rest.map(({ subject }) => subject))} ${price ? `${ends.length ? 'can cost' : 'costs'} ${price}` : `${ends.length ? 'can have' : 'has'} a cost`}`] : []].join('. ');
}

/** The draft with room for `slot`: when core allows one creature in all to
 * attack or block (CR 508.1c, 509.1b), the one declared gives way to it. */
function roomFor(request: Decision, draft: TableDraft, slot: number): TableDraft {
  const alone = request.shape.shape === 'declare' && request.shape.limits.some((limit) => limit.most === 1 && !limit.candidates);
  return alone ? draft.map((picks, i) => i === slot ? picks : []) : draft;
}

/** Pairs `slot`'s subject with candidate `index`, or undoes that pair when
 * it is already drafted. Null when the slot cannot take it. */
export function pairTablePick(request: Decision, draft: TableDraft, slot: number, index: number): TableDraft | null {
  const all = emptyTableDraft(request).map((_, i) => draft[i] ?? []);
  const at = all[slot];
  if (!at) return null;
  if (at.includes(index)) return all.map((picks, i) => i === slot ? picks.filter((pick) => pick !== index) : picks);
  const room = roomFor(request, all, slot);
  if (!admitsTablePick(request, room, { slot, index })) return null;
  return room.map((picks, i) => i === slot ? [...picks, index] : picks);
}

/** Every drafted pair, subject first. */
export function draftedPairs(pairing: TablePairing, draft: TableDraft): { slot: PairSlot; partner: PairEnd; position: number }[] {
  return pairing.slots.flatMap((slot) => (draft[slot.slot] ?? []).flatMap((index, position) => {
    const partner = slot.allowed.find((end) => end.index === index);
    return partner ? [{ slot, partner, position }] : [];
  }));
}

/** The drafted pairs by what they stand on, to draft them again in a later question. */
export const pairHandles = (pairing: TablePairing, draft: TableDraft) =>
  draftedPairs(pairing, draft).map(({ slot, partner }) => ({ subject: slot.subject.handle, partner: partner.handle }));
/** Those pairs drafted anew, less any core no longer allows. */
export function redraft(request: Decision, pairing: TablePairing, pairs: ReturnType<typeof pairHandles>): TableDraft {
  return pairs.reduce<TableDraft>((draft, { subject, partner }) => {
    const slot = subject && partner ? pairing.slots.find((s) => s.subject.handle === subject) : undefined, end = slot?.allowed.find(({ handle }) => handle === partner);
    return slot && end && pairTablePick(request, draft, slot.slot, end.index) || draft;
  }, emptyTableDraft(request));
}

/** The slots whose subject sits on this handle and has something to pair with:
 * core also lists a creature that can block none of the attackers. */
export function subjectSlots(pairing: TablePairing, handle: string): PairSlot[] {
  return pairing.slots.filter((slot) => slot.subject.handle === handle && slot.allowed.length > 0);
}

/** A drag of subjects onto `handle`, as the playtester attacks by dropping
 * creatures on a seat: each dragged subject is paired with its partner on
 * that handle: one with room keeps what it was paired with too, otherwise
 * it moves there. A null handle (dropped back on the viewer's board) unpairs them.
 * Subjects core does not let pair there are skipped. Null when nothing
 * changes, so a drop target lights only when the drop would do something. */
export function dropTablePairs(request: Decision, pairing: TablePairing, draft: TableDraft, ids: readonly string[], handle: string | null): TableDraft | null {
  let next: TableDraft = pairing.slots.map((slot) => draft[slot.slot] ?? []);
  let changed = false;
  for (const id of ids) {
    const slot = subjectSlots(pairing, id)[0];
    const at = slot && next[slot.slot];
    if (!slot || !at) continue;
    // Only a creature moved by itself takes another's place.
    const room = ids.length === 1 ? roomFor(request, next, slot.slot) : next;
    const cleared = room.map((picks, i) => i === slot.slot ? [] : picks);
    if (handle === null) {
      if (at.length) { next = next.map((picks, i) => i === slot.slot ? [] : picks); changed = true; }
      continue;
    }
    if (at.some((i) => slot.allowed.find((e) => e.index === i)?.handle === handle)) continue;
    // A subject with room (a creature that may block several attackers)
    // adds the end; one without moves to it.
    const added = slot.allowed.find((e) => e.handle === handle && at.length < slot.max && admitsTablePick(request, room, { slot: slot.slot, index: e.index }));
    const end = added ?? slot.allowed.find((e) => e.handle === handle && admitsTablePick(request, cleared, { slot: slot.slot, index: e.index }));
    if (!end) continue;
    next = (added ? room : cleared).map((picks, i) => i === slot.slot ? [...(added ? at : []), end.index] : picks);
    changed = true;
  }
  return changed ? next : null;
}

/** Which of `ids` go when all are dropped on `handle`: no more than core's
 * limits let go together (CR 508.1c), or one in place of another where none has room. */
export function dropped(request: Decision, pairing: TablePairing, draft: TableDraft, ids: readonly string[], handle: string): string[] {
  const after = dropTablePairs(request, pairing, draft, ids, handle);
  if (after) return ids.filter((id) => subjectSlots(pairing, id).slice(0, 1).some(({ slot }) => String(after[slot]) !== String(draft[slot] ?? [])));
  return ids.filter((id) => dropTablePairs(request, pairing, draft, [id], handle)).slice(0, 1);
}
