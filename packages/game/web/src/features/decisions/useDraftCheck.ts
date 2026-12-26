import { allByName } from '../../presentation/seat-names.ts';
import { useEffect, useState } from 'react';
import { bindingKey, type DecisionBinding } from '../../decisions/controls.ts';
import type { CheckDraft, CombatDraft, DraftCheckResponse } from '../../session/controller.ts';

/** Keep the last verdict visible while editing. Only an exact match can enable Confirm.
 * A check answered with no verdict (a stale binding, a run no longer current)
 * settles so until the binding or draft changes; only a failed one offers a retry. */
export function useDraftCheck(check: CheckDraft | undefined, binding: DecisionBinding | null, draft: CombatDraft | null) {
  const [attempt, retry] = useState(0);
  const [read, setRead] = useState<{ decision: string; key: string; draft: CombatDraft; result: DraftCheckResponse | null; failed?: boolean } | null>(null);
  const decision = binding && bindingKey(binding);
  const key = decision && draft ? JSON.stringify([decision, draft, attempt]) : null;
  useEffect(() => {
    if (!check || !binding || !draft || !decision || !key) return;
    const abort = new AbortController();
    const finish = (result: DraftCheckResponse | null, failed = false) => {
      if (!abort.signal.aborted) setRead({ decision, key, draft, result: allByName(result), failed });
    };
    void check({ expected_revision: binding.revision, token: binding.token, draft }, abort.signal)
      .then(result => finish(result), () => finish(null, true));
    return () => abort.abort();
  }, [check, key]);

  const last = read?.decision === decision ? read : null;
  const exact = last?.key === key;
  const failed = exact && !!last?.failed;
  return {
    blocked: !!key && (!exact || !last?.result?.admissible),
    result: last?.result,
    /** The draft that result is about. */
    checked: last?.draft,
    pending: !!key && !exact,
    retry: failed ? () => retry(n => n + 1) : null,
  };
}
