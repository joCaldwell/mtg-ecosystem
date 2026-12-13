import type { CheckDraft } from '../../session/controller.ts';
import { useDraftCheck } from './useDraftCheck.ts';
import { useState, type ReactNode } from 'react';
import { bindingKey, completeDecision, decisionSurface, emptyDraft, initialDraft, type DecisionBinding, type DecisionCompletion, type DecisionContext, type DecisionRequest, type LocalDraft, type Label, type Option } from '../../decisions/controls.ts';
import { LocalControls } from './LocalControls.tsx';
import styles from './decisions.module.css';

/** onComplete is explicit local human intent only. Future app composition must
 * preserve its original session context and pass through durable-send gates. */
export function DecisionPanel({ binding, request, labels, context, onComplete, live = false, checkDraft, media }: {
  readonly binding: DecisionBinding; readonly request: DecisionRequest;
  readonly labels: readonly Label[]; readonly onComplete: (completion: DecisionCompletion) => void;
  readonly live?: boolean;
  readonly checkDraft?: CheckDraft | undefined;
  readonly context?: DecisionContext | null;
  /** A small image of the card an option names; live forms show no handles. */
  readonly media?: ((option: Option) => ReactNode) | undefined;
}) {
  const surface = decisionSurface(request, labels, context);
  const identity = bindingKey(binding);
  const fingerprint = JSON.stringify([request.candidates, request.shape]);
  const start = surface.status === 'supported' ? initialDraft(surface.control) : emptyDraft;
  const [state, setState] = useState({ identity, fingerprint, draft: start, announcement: '' });
  // Adjust local state during rendering so stale selections cannot be confirmed
  // for one effect frame. Keep DOM identity: remote changes never call focus().
  if (identity !== state.identity || fingerprint !== state.fingerprint) {
    setState({ identity, fingerprint,
      draft: start,
      announcement: identity === state.identity ? `Decision options updated. Previous selections ${start === emptyDraft ? 'cleared' : 'reset'}.` : 'Decision changed. Previous draft discarded.' });
  }
  const draft: LocalDraft = identity === state.identity ? state.draft : start;
  const bound = binding.token === request.token && binding.seat === request.player;
  const answer = live && bound ? completeDecision(request, labels, draft, context) : null;
  const empty = answer?.answer === 'pick' && !!context?.empty && answer.picks.every(picks => !picks.length);
  const split = request.reason.reason === 'combat_damage' ? answer : null;
  const check = useDraftCheck(checkDraft, binding, split?.answer === 'distribute' ? split : null);
  const control = surface.status === 'supported' ? surface.control : null;
  const shape = request.shape;
  const gates = check.result?.gates_met.map((met, i) => {
    const bucket = shape.shape === 'combat_distribute' ? shape.lethal[i]?.damage_buckets[0] : undefined;
    const label = control?.kind === 'quantities' && bucket !== undefined ? control.fields[bucket]?.label : null;
    return label ? `${label} — ${met ? 'lethal assigned' : 'below lethal'}` : met ? 'Trample available' : 'Trample blocked';
  });
  const verdict = check.retry ? 'Could not check damage.' : [
    ...new Set(gates),
    check.result?.admissible === false && 'Assign lethal damage to every blocker before trampling over.',
  ].filter(Boolean).join(' · ');
  const feedback = verdict || check.pending ? <span role="status">
    {verdict || 'Checking damage…'} {check.retry && <button type="button" onClick={check.retry}>Retry check</button>}
  </span> : null;
  return <section className={`${styles.panel} ${live ? styles.livePanel : ''}`} aria-label="Local decision draft">
    <p className={styles.announcement} role="status">{state.announcement}</p>
    {!bound ? <><h2>Decision binding unavailable</h2><p>No draft can be completed for this seat or token.</p></>
      : surface.status === 'supported' ? <LocalControls blocked={check.blocked || (live && (!answer || empty))}
        feedback={feedback} showHandles={!live} media={media} sharedHeading={live} quiet={live} validationKey={`${identity}:${fingerprint}`} control={surface.control} draft={draft} onChange={next => setState({ ...state, draft: next })}
        confirmLabel={live ? context?.submit ?? '' : 'Confirm local draft'}
        readyText={live ? 'Ready to confirm. The table will check your choice.' : 'Draft shape complete. Core validation is still required.'}
        onComplete={() => { const response = completeDecision(request, labels, draft, context); if (response) onComplete({ binding: { ...binding }, response }); }} />
        : <><h2>{surface.title}</h2><p>{surface.reason}</p></>}
    {!live && <p className={styles.boundary}>Local draft only. No game action is sent.</p>}
  </section>;
}
