import type { Decision } from '@multiverse/game-server-sdk';
import { candidateOption, type DecisionContext, type Label } from './controls.ts';
import { admitsTablePick, candidateHandle, type TableDraft } from './table-choice.ts';

/** A pick whose every slot pairs a subject with candidates, such as a
 * combat declaration: one slot per creature, `subject` the creature and
 * `allowed` what it may attack or block (CR 508.1, 509.1). The table pairs
 * by clicking the subject, then a partner. Legality is core's: the table
 * follows only the supplied slot counts, repeat policy and joint rules. */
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
  const { shape } = request;
  if (shape.shape !== 'pick' || shape.slots.length === 0 || shape.slots.some((slot) => slot.subject == null)) return null;
  const end = (index: number): PairEnd => ({ index, handle: candidateHandle(request.candidates[index], context, index), label: candidateOption(request, labels, context, index).label });
  const roles = new Set(shape.slots.map((slot) => slot.role.role));
  const role = roles.size === 1 && roles.has('attack_with') ? 'attack' : roles.size === 1 && roles.has('block_with') ? 'block' : 'pair';
  return { role, slots: shape.slots.map((slot, i) => ({ slot: i, subject: end(slot.subject!), allowed: slot.allowed.map(end), min: slot.min, max: slot.max,
    requirement: context?.slots?.[i]?.requirement ?? null })) };
}

/** Pairs `slot`'s subject with candidate `index`, or undoes that pair when
 * it is already drafted. Null when the slot cannot take it. */
export function pairTablePick(request: Decision, draft: TableDraft, slot: number, index: number): TableDraft | null {
  if (request.shape.shape !== 'pick') return null;
  const all = request.shape.slots.map((_, i) => draft[i] ?? []);
  const at = all[slot];
  if (!at) return null;
  if (at.includes(index)) return all.map((picks, i) => i === slot ? picks.filter((pick) => pick !== index) : picks);
  if (!admitsTablePick(request, all, { slot, index })) return null;
  return all.map((picks, i) => i === slot ? [...picks, index] : picks);
}

/** Every drafted pair, subject first. */
export function draftedPairs(pairing: TablePairing, draft: TableDraft): { slot: PairSlot; partner: PairEnd; position: number }[] {
  return pairing.slots.flatMap((slot) => (draft[slot.slot] ?? []).flatMap((index, position) => {
    const partner = slot.allowed.find((end) => end.index === index);
    return partner ? [{ slot, partner, position }] : [];
  }));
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
    const cleared = next.map((picks, i) => i === slot.slot ? [] : picks);
    if (handle === null) {
      if (at.length) { next = cleared; changed = true; }
      continue;
    }
    if (at.some((i) => slot.allowed.find((e) => e.index === i)?.handle === handle)) continue;
    // A subject with room (a creature that may block several attackers)
    // adds the end; one without moves to it.
    const added = slot.allowed.find((e) => e.handle === handle && at.length < slot.max && admitsTablePick(request, next, { slot: slot.slot, index: e.index }));
    const end = added ?? slot.allowed.find((e) => e.handle === handle && admitsTablePick(request, cleared, { slot: slot.slot, index: e.index }));
    if (!end) continue;
    next = (added ? next : cleared).map((picks, i) => i === slot.slot ? [...(added ? at : []), end.index] : picks);
    changed = true;
  }
  return changed ? next : null;
}
