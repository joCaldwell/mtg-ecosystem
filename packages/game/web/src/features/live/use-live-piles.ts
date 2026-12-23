import { useMemo } from 'react';
import type { DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { idlePicks, pileCount, pileOptions, tableProgress, type TablePick } from '../../decisions/table-choice.ts';
import type { View } from '../../presentation/live-printings.ts';
import type { DraftState, DraftStep } from './live-table-model.ts';

/** One stack's number in the pick being made. */
export interface LivePile {
  readonly held: number;
  readonly most: number;
  /** Whether the stack shows its number: not with none chosen and no room, nor where a click takes the one still needed. */
  readonly shown: boolean;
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
 * 13 of 15 tokens to sacrifice. Every step is one Esc; only the bar sends it. */
export function useLivePiles({ view, asked, pick, on, fate, state, draftStep }: {
  readonly view: View;
  readonly asked: DecisionRequest | null;
  readonly pick: TablePick | null;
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
  const at = (group: readonly string[] | undefined): LivePile | null => {
    if (!asked || !group || group.length < 2 || !group.every((id) => options.has(id))) return null;
    const { held, most, exact, needed, limit, to, click } = pileCount(asked, state.picks, group.map((id) => options.get(id)!.index));
    const set = (count: number) => { if (count !== held) draftStep({ picks: to(count), focus: null, armed: null }); };
    const progress = tableProgress(asked, state.picks);
    return { held, most, shown: held > 0 || most > (exact ? 1 : 0), start: held || (exact ? most : 1), take: exact && !held ? most : undefined, set, click: () => set(click),
      said: [`${held} chosen`, exact ? needed ? `${needed} more needed` : 'no more needed' : / of /.test(progress) ? progress : limit < options.size ? `up to ${limit}` : ''].filter(Boolean).join(', ') };
  };
  return { idle, options, at };
}

export type LivePiles = ReturnType<typeof useLivePiles>;
