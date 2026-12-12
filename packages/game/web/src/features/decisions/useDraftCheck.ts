import { useEffect, useState } from 'react';
import { bindingKey, type DecisionBinding } from '../../decisions/controls.ts';
import type { CheckDraft, CombatDraft, DraftCheckResponse } from '../../session/controller.ts';

/** Keep the last verdict visible while editing. Only an exact match can enable Confirm. */
export function useDraftCheck(check: CheckDraft | undefined, binding: DecisionBinding | null, draft: CombatDraft | null) {
  const [attempt, retry] = useState(0);
  const [read, setRead] = useState<{ decision: string; key: string; result: DraftCheckResponse | null } | null>(null);
  const decision = binding && bindingKey(binding);
  const key = decision && draft ? JSON.stringify([decision, draft, attempt]) : null;
  useEffect(() => {
    if (!check || !binding || !draft || !decision || !key) return;
    const abort = new AbortController();
    const finish = (result: DraftCheckResponse | null) => {
      if (!abort.signal.aborted) setRead({ decision, key, result });
    };
    void check({ expected_revision: binding.revision, token: binding.token, draft }, abort.signal)
      .then(result => { if (result) finish(result); }, () => finish(null));
    return () => abort.abort();
  }, [check, key]);

  const last = read?.decision === decision ? read : null;
  const exact = last?.key === key;
  const failed = exact && !last?.result;
  return {
    blocked: !!key && (!exact || !last?.result?.admissible),
    result: last?.result,
    pending: !!key && !exact,
    retry: failed ? () => retry(n => n + 1) : null,
  };
}
