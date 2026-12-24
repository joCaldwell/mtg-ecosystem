import { useCallback, useMemo } from 'react';
import type { DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { idlePicks, pileCount, pileOptions, tableProgress, type TablePick } from '../../decisions/table-choice.ts';
import { dropTablePairs, type PairSlot, type TablePairing } from '../../decisions/table-pairing.ts';
import type { View } from '../../presentation/live-printings.ts';
import type { DraftState, DraftStep } from './live-table-model.ts';

/** One stack's number in the pick or attack being made. */
export interface LivePile {
  readonly held: number;
  /** The most it can hold now. */
  readonly most: number;
  /** Its number stands on the stack. */
  readonly shown: boolean;
  /** What it is chosen for, such as "Attack". */
  readonly verb: string;
  /** The number the picker opens with. */
  readonly start: number;
  /** What a click on the stack takes, while none is chosen and the question wants an exact number. */
  readonly take: number | undefined;
  /** The number chosen and what is still needed, spoken. */
  readonly said: string;
  readonly click: () => void;
  readonly set: (count: number) => void;
}

/** A number on each stack of a pick of several permanents from one set, such as
 * 13 of 15 tokens to sacrifice, and on a stack chosen to attack: that many go to
 * the player clicked next, or at once where there is only one, the rest of the stack keeping a number of its own. Every step is one Esc; only the bar sends it. */
export function useLivePiles({ view, asked, pick, attacking, stackOf, on, fate, state, draftStep }: {
  readonly view: View;
  readonly asked: DecisionRequest | null;
  readonly pick: TablePick | null;
  readonly attacking: TablePairing | null;
  /** The stack a card belongs to before anything is chosen. */
  readonly stackOf: (id: string) => string | null;
  /** The table takes the pick by clicks now. */
  readonly on: boolean;
  readonly fate: DecisionContext['fate'];
  readonly state: DraftState;
  readonly draftStep: (next: Partial<DraftStep>) => void;
}) {
  const idle = useMemo(() => {
    const tapped = new Set(view.objects.flatMap((o) => o.tapped ? [o.handle] : []));
    return pick ? idlePicks(pick, fate, (handle) => tapped.has(handle)) : null;
  }, [view, pick, fate]);
  const options = useMemo(() => {
    const all = on && asked && pick ? pileOptions(asked, pick) : new Map<string, never>();
    return new Map(view.objects.flatMap(({ handle, zone }) => zone.zone === 'battlefield' && all.has(handle) && !idle?.has(handle) ? [[handle, all.get(handle)!] as const] : []));
  }, [view, asked, pick, on, idle]);
  // Creatures that can attack the same players, whose copies one number picks from.
  const attackers = useMemo(() => new Map((attacking?.slots ?? []).flatMap((slot) => slot.subject.handle && slot.allowed.length
    ? [[slot.subject.handle, { slot, key: JSON.stringify([slot.allowed.map((end) => end.index), slot.requirement]) }] as const] : [])), [attacking]);
  const sent = (slot: PairSlot) => (state.picks[slot.slot]?.length ?? 0) > 0;
  const parted = useMemo(() => new Set([...attackers].flatMap(([id, { slot }]) => sent(slot) ? [stackOf(id)] : [])), [attackers, state.picks]);
  const attack = (group: readonly string[]): LivePile | null => {
    const first = attackers.get(group[0]!);
    if (!asked || !attacking || !first || !group.every((id) => attackers.has(id))) return null;
    // Core's limits (CR 508.1c) bound how many can go to any one player.
    const bounded = asked.shape.shape === 'declare' && (asked.shape.limits.length > 0 || asked.shape.ends.some((end) => end.most != null));
    const room = (handle: string) => { const next = dropTablePairs(asked, attacking, state.picks, group, handle); return next ? group.filter((id) => next[attackers.get(id)!.slot.slot]?.length).length : 0; };
    const most = !bounded || sent(first.slot) ? group.length : Math.max(1, ...first.slot.allowed.map((end) => end.handle ? room(end.handle) : 1));
    // With one player or planeswalker to attack, a click sends the stack as it does a single creature, and the number is how many go.
    const only = first.slot.allowed.length === 1 ? first.slot.allowed[0]!.handle : null;
    if (only) {
      const mine = sent(first.slot), like = [...attackers].flatMap(([id, { slot, key }]) => key === first.key && !group.includes(id) && sent(slot) !== mine && stackOf(id) !== null && stackOf(id) === stackOf(group[0]!) ? [id] : []);
      const [stay, go] = mine ? [like, group] : [group, like], all = [...stay, ...go], none = dropTablePairs(asked, attacking, state.picks, all, null) ?? state.picks;
      const to = (count: number) => count ? dropTablePairs(asked, attacking, none, all.slice(-count), only) : none;
      const top = !bounded ? all.length : Math.max(1, all.filter((id) => to(all.length)?.[attackers.get(id)!.slot.slot]?.length).length);
      const set = (count: number) => { const picks = to(count); if (picks && count !== go.length) draftStep({ picks, armed: null, focus: null }); };
      return { held: go.length, most: top, shown: mine, verb: 'Attack', start: go.length || top, take: undefined, set, click: () => set(mine ? 0 : top), said: `${go.length} of ${all.length} attacking` };
    }
    const held = state.pack?.filter((id) => group.includes(id)).length ?? 0;
    const set = (count: number) => { if (count !== held) { const pack = group.slice(group.length - count); draftStep(count ? { armed: attackers.get(pack[0]!)!.slot.slot, pack, focus: null } : { armed: null }); } };
    return { held, most, shown: held > 0 || (!sent(first.slot) && parted.has(stackOf(group[0]!))), verb: 'Attack', start: held || most, take: undefined, set,
      click: () => set(held ? 0 : most), said: held ? `${held} chosen, now choose who they attack` : 'none chosen' };
  };
  const at = (group: readonly string[] | undefined): LivePile | null => {
    if (attacking) return group && group.length > 1 ? attack(group) : null;
    if (!asked || !group || group.length < 2 || !group.every((id) => options.has(id))) return null;
    const { held, most, exact, needed, limit, to, click } = pileCount(asked, state.picks, group.map((id) => options.get(id)!.index));
    const set = (count: number) => { if (count !== held) draftStep({ picks: to(count), focus: null, armed: null }); };
    const progress = tableProgress(asked, state.picks);
    return { held, most, shown: most > 0, verb: pick!.options.find((o) => o.handle === group[0])!.verb, start: held || (exact ? most : 1), take: exact && !held ? most : undefined, set, click: () => set(click),
      said: [`${held} chosen`, exact ? needed ? `${needed} more needed` : 'no more needed' : / of /.test(progress) ? progress : limit < options.size ? `up to ${limit}` : ''].filter(Boolean).join(', ') };
  };
  /** What a card shares with the copies one number picks from. */
  const key = useCallback((id: string) => options.get(id)?.key ?? attackers.get(id)?.key ?? null, [options, attackers]);
  return { idle, key, at };
}

export type LivePiles = ReturnType<typeof useLivePiles>;
