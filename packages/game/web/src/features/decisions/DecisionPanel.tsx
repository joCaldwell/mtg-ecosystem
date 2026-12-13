import { useState } from 'react';
import { bindingKey, completeDecision, decisionSurface, emptyDraft, initialDraft, type DecisionBinding, type DecisionCompletion, type DecisionContext, type DecisionRequest, type LocalDraft, type Label } from '../../decisions/controls.ts';
import { LocalControls } from './LocalControls.tsx';
import styles from './decisions.module.css';

/** onComplete is explicit local human intent only: the decision gallery's
 * reference form. The live table answers in its bar (live-form.tsx). */
export function DecisionPanel({ binding, request, labels, context, onComplete }: {
  readonly binding: DecisionBinding; readonly request: DecisionRequest;
  readonly labels: readonly Label[]; readonly onComplete: (completion: DecisionCompletion) => void;
  readonly context?: DecisionContext | null;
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
  return <section className={styles.panel} aria-label="Local decision draft">
    <p className={styles.announcement} role="status">{state.announcement}</p>
    {!bound ? <><h2>Decision binding unavailable</h2><p>No draft can be completed for this seat or token.</p></>
      : surface.status === 'supported' ? <LocalControls validationKey={`${identity}:${fingerprint}`} control={surface.control} draft={draft} onChange={next => setState({ ...state, draft: next })}
        onComplete={() => { const response = completeDecision(request, labels, draft, context); if (response) onComplete({ binding: { ...binding }, response }); }} />
        : <><h2>{surface.title}</h2><p>{surface.reason}</p></>}
    <p className={styles.boundary}>Local draft only. No game action is sent.</p>
  </section>;
}
