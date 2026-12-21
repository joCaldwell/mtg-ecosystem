import { useRef } from 'react';
import type { DecisionCompletion, DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { MANA_REASONS } from '../../decisions/payment.ts';

/** What the viewer's payment pays for, in core's words for the action they
 * chose at priority ("Cast Lightning Bolt", "Unlock Shattered Yard"): core
 * names a payment after its source ("Face-down spell") or, with none,
 * "Payment", never the action. Kept through that action's decisions, mana sub-decisions included; priority
 * returning, or any other decision once a payment has shown, forgets it.
 * `key` names the asked decision. */
export function usePayingFor(asked: DecisionRequest | null, key: string) {
  const chosen = useRef<{ text: string; paid: boolean } | null>(null);
  const seen = useRef(key);
  const paying = asked?.shape.shape === 'pay';
  const reason = asked?.reason.reason ?? '';
  const manaStep = MANA_REASONS.has(reason) || reason === 'mana_cost_choices';
  if (seen.current !== key) {
    seen.current = key;
    if (asked?.reason.reason === 'priority' || (asked && !paying && !manaStep && chosen.current?.paid)) chosen.current = null;
    else if (paying && chosen.current) chosen.current = { ...chosen.current, paid: true };
  }
  return {
    name: paying ? chosen.current?.text ?? null : null,
    /** Called with each answer sent: a priority action other than a pass is remembered. */
    remember(response: DecisionCompletion['response'], context: DecisionContext | null) {
      if (asked?.reason.reason !== 'priority' || response.answer !== 'pick') return;
      const index = response.picks.flat()[0];
      const c = index === undefined ? undefined : asked.candidates[index];
      const text = index === undefined ? null : context?.candidates?.[index]?.text;
      chosen.current = c?.candidate === 'action' && c.action.action !== 'pass' && text ? { text, paid: false } : null;
    },
  };
}
