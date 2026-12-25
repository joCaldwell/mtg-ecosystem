import { useMemo, useState } from 'react';
import { CountPrompt, PlayManaChooser, PlayManaSplit, type PlayCard } from '@multiverse/game-ui';
import { completeDecision, draftValue, setDraftValue, type DecisionBinding, type DecisionCompletion, type DecisionContext, type DecisionRequest, type Label, type LocalDraft } from '../../decisions/controls.ts';
import type { TablePick } from '../../decisions/table-choice.ts';
import type { TablePairing } from '../../decisions/table-pairing.ts';
import type { CheckDraft } from '../../session/controller.ts';
import { useDraftCheck } from '../decisions/useDraftCheck.ts';
import { formStart, liveControl, manaSplit, splitAmounts } from './live-form.tsx';
import type { LivePayment } from './use-live-payment.ts';
import type { LivePiles } from './use-live-piles.ts';

export interface LiveFormInput {
  readonly asked: DecisionRequest | null;
  readonly labels: readonly Label[];
  readonly explanation: DecisionContext | null;
  readonly current: boolean;
  readonly identity: string;
  readonly pick: TablePick | null;
  readonly pairing: TablePairing | null;
  readonly attacking: TablePairing | null;
  readonly binding: DecisionBinding | null;
  readonly checkDraft: CheckDraft;
  readonly cardAt: (id: string) => PlayCard | undefined;
  /** The one board all these cards show on (sharedBoard). */
  readonly boardOf: (ids: readonly string[]) => string | null | undefined;
  readonly chipNames: ReadonlyMap<string, string>;
  readonly payment: LivePayment;
  readonly respond: (response: DecisionCompletion['response']) => boolean;
  readonly onSplitAttack: (ids: readonly string[], seat: string) => void;
  readonly piles: LivePiles;
}

/** Non-table form decisions, in-place card split steppers, and anchored table
 * overlays (`PlayManaSplit`, `PlayManaChooser`, and `CountPrompt` for a pile's attack or pick). */
export function useLiveForm({
  asked, labels, explanation, current, identity, pick, pairing, attacking, binding,
  checkDraft, cardAt, boardOf, chipNames, payment, respond, onSplitAttack, piles,
}: LiveFormInput) {
  // A decision the table cannot answer by clicking: the bar's form, from
  // core's defaults. Combat damage waits on the host's check of the split.
  const control = useMemo(() => asked && !pick && !pairing && !(asked.shape.shape === 'pay' && asked.shape.step.step === 'produce')
    ? liveControl(asked, labels, explanation) : null, [asked, pick, pairing, labels, explanation]);
  const [formAt, setFormAt] = useState<{ identity: string; draft: LocalDraft } | null>(null);
  const opened = useMemo(() => control && asked && formStart(control, asked), [control, asked]);
  const formDraft = control ? formAt?.identity === identity ? formAt.draft : opened : null;
  const setFormDraft = (draft: LocalDraft) => setFormAt({ identity, draft });
  // A combination of colours split on its source, in the mana chooser's place.
  const combo = formDraft ? manaSplit(asked) : null;
  const splitAt = combo?.source ? combo : null;
  const damage = current && control && formDraft && asked?.reason.reason === 'combat_damage' ? completeDecision(asked, labels, formDraft, explanation) : null;
  const damageCheck = useDraftCheck(checkDraft, binding, damage?.answer === 'distribute' ? damage : null);

  // A split whose amounts each name their own card or player (combat damage,
  // divided damage or counters) steps each card's amount on that card; the
  // bar keeps the players' amounts, the prompt, what is left and Confirm.
  const splitOn = (() => {
    const shape = asked?.shape;
    if (!asked || control?.kind !== 'quantities' || !formDraft || !shape) return null;
    const recipients = shape.shape === 'distribute' ? shape.buckets.map((bucket) => bucket.candidate)
      : shape.shape === 'combat_distribute' ? shape.groups.flatMap((group) => group.recipients) : null;
    if (!recipients) return null;
    const at = new Map<string, number>(), inPlace = new Set<string>();
    for (const [i, index] of recipients.entries()) {
      const c = asked.candidates[index];
      if (c?.candidate === 'player') continue;
      const handle = c?.candidate === 'object' && cardAt(c.object) ? c.object : null;
      if (!handle || at.has(handle)) return null;
      at.set(handle, i);
      inPlace.add(control.fields[i]!.id);
    }
    return at.size ? { at, inPlace, control, amounts: splitAmounts(asked, control, formDraft) } : null;
  })();
  const splitStep = (id: string) => {
    const i = splitOn?.at.get(id);
    if (!splitOn || i === undefined) return null;
    const field = splitOn.control.fields[i]!, step = splitOn.amounts.steps[i]!, value = splitOn.amounts.value(field.id);
    return { field, step, value, up: current && step.up && (step.max === null || value < BigInt(step.max)), down: current && value > BigInt(step.min) };
  };
  const stepSplit = (id: string, delta: 1 | -1) => {
    const at = splitStep(id);
    if (at && (delta > 0 ? at.up : at.down)) setFormAt({ identity, draft: at.step.to(String(at.value + BigInt(delta))) });
  };
  // When every card amount lives on one board, that board shows once per
  // decision; the viewer may look elsewhere after. Mixed boards keep the chips.
  const splitBoard = splitOn && current ? boardOf([...splitOn.at.keys()]) : undefined;

  // How many of a stack: attack the seat `at` it was dropped on, or are picked where it lies.
  const [splitting, setSplitting] = useState<{ ids: readonly string[]; at: string; pick?: true; identity: string } | null>(null);
  const pile = splitting?.pick && splitting.identity === identity ? piles.at(splitting.ids) : null;
  // Focus returns to the card whose number asked.
  const closeSplit = () => {
    if (splitting?.pick) document.querySelector<HTMLElement>(`[data-play-card][data-play-id="${CSS.escape(splitting.at)}"]`)?.focus({ preventScroll: true });
    setSplitting(null);
  };

  // One overlay at a time: mana split, source chooser, or a stack's count.
  const splitCounts = splitAt && formDraft ? splitAt.colors.map((_, i) => Number(draftValue(formDraft, String(i)) || '0')) : [];
  const splitAnswer = splitAt && formDraft && asked ? completeDecision(asked, labels, formDraft, explanation) : null;
  const overlay = splitAt && formDraft && current ? {
    overlay: <PlayManaSplit title={explanation?.prompt || `Add ${splitAt.total} mana`} total={Number(splitAt.total)} colors={splitAt.colors}
      counts={splitCounts} max={splitAt.max.map(Number)} disabled={!payment.ready}
      onCount={(i, n) => setFormAt({ identity, draft: setDraftValue(formDraft, String(i), String(n)) })}
      onConfirm={() => { if (splitAnswer) respond(splitAnswer); }} />,
    overlayPlacement: 'card' as const, overlayAnchor: splitAt.source, onOverlayDismiss: () => { if (asked?.cancel) payment.cancel(); },
  } : payment.choices.length && payment.ready ? {
    overlay: <PlayManaChooser choices={payment.choices} amount={payment.manaAmount} label={payment.orderAt ? explanation?.prompt : undefined} />,
    overlayPlacement: 'card' as const, overlayAnchor: payment.chooser ?? payment.follow ?? payment.orderAt,
    // A cost order has nothing to take back: only the bar's Cancel gives up the action.
    onOverlayDismiss: payment.orderAt ? undefined : () => { if (payment.follow && asked?.cancel) payment.cancel(); else if (payment.follow) payment.stage(payment.manual); else if (payment.edited?.picks) payment.openChooser(null); else payment.resetEdit(); },
  } : splitting && current && (splitting.pick ? pile : attacking) && splitting.identity === identity ? {
    overlay: <CountPrompt title={pile ? `Choose ${cardAt(splitting.at)?.face.name ?? 'cards'}` : `Attack ${chipNames.get(splitting.at) ?? cardAt(splitting.at)?.face.name ?? 'that seat'}`}
      verb={pile ? 'Choose' : 'Attack'} max={pile?.most ?? splitting.ids.length} onClose={closeSplit}
      {...pile && { min: 0, start: pile.start, all: pile.most === splitting.ids.length }}
      onSubmit={(n) => { if (pile) pile.set(n); else onSplitAttack(splitting.ids.slice(-n), splitting.at); closeSplit(); }} />,
    overlayAnchor: splitting.at, overlayPlacement: chipNames.has(splitting.at) ? 'popover' as const : 'card' as const, onOverlayDismiss: () => setSplitting(null),
  } : {};

  return {
    control, formDraft, setFormDraft, touched: formAt?.identity === identity, splitAt, damageCheck, splitOn, splitStep, stepSplit, splitBoard, setSplitting, overlay,
  };
}

export type LiveFormState = ReturnType<typeof useLiveForm>;
