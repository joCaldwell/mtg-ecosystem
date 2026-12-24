import { useRef, useState } from 'react';
import type { CardView } from '@multiverse/game-ui';
import { CardFace, GameSurface, TableAction, TableActionNote, TableActions } from '@multiverse/game-ui';
import { CardInspector as Inspector } from '@multiverse/game-ui';
import type { DecisionBinding, DecisionContext, DecisionCompletion, DecisionRequest, Label, LocalDraft, ObjectLabel } from '../../decisions/controls.ts';
import { formStart, liveControl, liveForm } from '../live/live-form.tsx';
import styles from './decisions.module.css';

const labLabels: readonly ObjectLabel[] = [{ handle: 'lab-a', name: 'Same label' }, { handle: 'lab-b', name: 'Same label' }, { handle: 'lab-c', name: null }];

/** A decision answered in the live bar's form, its answer kept locally. */
function GalleryDecision({ title, binding, request, labels, context, onComplete }: {
  readonly title: string; readonly binding: DecisionBinding; readonly request: DecisionRequest; readonly labels: readonly Label[];
  readonly context: DecisionContext | null; readonly onComplete: (completion: DecisionCompletion) => void;
}) {
  const [draft, setDraft] = useState<LocalDraft | null>(null);
  const control = liveControl(request, labels, context);
  const complete = (response: DecisionCompletion['response']) => onComplete({ binding: { ...binding }, response });
  const form = control && liveForm({ request, labels, context, control, draft: draft ?? formStart(control, request), onDraft: setDraft,
    onSend: complete, media: () => null, disabled: false });
  return <section className={styles.panel} aria-label={title}>
    <h3>{title}</h3>
    {!form ? <p>No form for this decision.</p> : <TableActions label={title}>
      {form.options}
      {form.progress && <TableActionNote>{form.progress}</TableActionNote>}
      {control.kind !== 'choice' && <TableAction tone="go" disabled={!form.answer} onClick={() => form.answer && complete(form.answer)}>Confirm</TableAction>}
    </TableActions>}
  </section>;
}

/** An isolated fixture surface: the captured opening and synthetic shapes,
 * each in the live bar's form. Nothing is sent. */
export function DecisionGallery({ request, context, labels, binding, source, cards }: {
  readonly request: DecisionRequest; readonly context: DecisionContext | null | undefined; readonly labels: readonly Label[];
  readonly binding: DecisionBinding; readonly source: string;
  readonly cards: readonly CardView[];
}) {
  const [inspected, setInspected] = useState<string | null>(null);
  const inspectionTrigger = useRef<HTMLButtonElement | null>(null);
  const capturedHand = useRef<HTMLDetailsElement>(null);
  const [receipt, setReceipt] = useState('No local draft confirmed.');
  const lab = { ...binding, match: 'structural-lab', token: 'lab' };
  const objects = labLabels.map(({ handle }) => ({ candidate: 'object' as const, object: handle }));
  const indices = objects.map((_, i) => i);
  const sample = labLabels.map(({ name }) => ({ text: name ?? 'Unidentified object' }));
  const base = { player: binding.seat, token: lab.token, candidates: [...objects, { candidate: 'player' as const, player: 1 }] };
  const complete = (value: DecisionCompletion) => setReceipt(JSON.stringify(value, null, 2));
  const decide = (title: string, sampled: Omit<DecisionRequest, 'player' | 'token' | 'candidates'>, prompt: string) =>
    <GalleryDecision key={title} title={title} binding={lab} labels={labLabels} context={{ name: title, prompt, candidates: [...sample, { text: 'Seat 2' }] }}
      request={{ ...base, ...sampled } as DecisionRequest} onComplete={complete} />;
  return <GameSurface className={styles.gallery}>
    <h1>Decision drafts</h1>
    <div className={styles.galleryLayout}><div>
    <section id="captured" className={styles.section} aria-labelledby="captured-title"><h2 id="captured-title">Captured foundation choice</h2>
      <details className={styles.source}><summary>Capture provenance</summary><p>{source}</p></details>
      <details ref={capturedHand} className={styles.hand}><summary>Captured hand · {labels.length} objects</summary><ul role="list">{cards.map(card => <li key={card.inspectionId}><CardFace card={card} selected={inspected === card.inspectionId} onInspect={(id, button) => { inspectionTrigger.current = button; setInspected(id); }} /><small>Handle {card.inspectionId}</small></li>)}</ul><a href="/fixtures/opening">Open the captured table</a></details>
      <GalleryDecision title="Opening hand" binding={binding} context={context ?? null} request={request} labels={labels} onComplete={complete} />
    </section>
    <section id="structural" className={styles.section} aria-labelledby="structural-title"><h2 id="structural-title">Synthetic shapes</h2>
      <div className={styles.labs}>
        {decide('Discard', { reason: { reason: 'discard' }, shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, min: 2, max: 2, repeat: false, allowed: indices }], rules: [] } }, 'Discard two')}
        {decide('Order', { reason: { reason: 'bottom_opening' }, shape: { shape: 'order', items: indices, min: 2, max: 2 } }, 'Choose bottom order')}
        {decide('Combat damage', { reason: { reason: 'combat_damage', source: 'lab-a', power: '5' }, shape: { shape: 'distribute', total: '5', default_amounts: ['2', '3'], buckets: [{ candidate: 1, min: '0', max: '5' }, { candidate: objects.length, min: '0', max: '5' }], gates: [{ bucket: 1, requires: [[0, '2']] }] } }, 'Assign combat damage')}
        {decide('Spend mana', { reason: { reason: 'spend_mana', source: null }, shape: { shape: 'pay', cost: { generic: '9007199254740993', colored: ['U'] }, pool: [{ key: 'U', color: 'U', amount: '1' }, { key: 'C', color: 'C', amount: '9007199254740993' }], step: { step: 'spend', forced: null } } }, 'Spend mana')}
      </div>
    </section>
    </div><div className={styles.gallerySide}><Inspector diagnostics card={cards.find(card => card.inspectionId === inspected) ?? null} onClose={() => {
      setInspected(null);
      // A player may collapse the hand while inspection remains open. Reveal
      // the exact originating button before returning keyboard focus to it.
      if (capturedHand.current) capturedHand.current.open = true;
      inspectionTrigger.current?.focus();
    }} /><section className={`${styles.section} ${styles.receiptPanel}`} aria-labelledby="receipt-title"><h2 id="receipt-title">Last local completion</h2><pre aria-live="polite" className={styles.receipt}>{receipt}</pre></section></div></div>
  </GameSurface>;
}
