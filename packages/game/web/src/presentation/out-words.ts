import type { View } from './live-printings.ts';
import type { TrailStep } from '../session/read-state.ts';
import { lossWords } from './log-lines.ts';

/** What put a player out, for a line after their name: the damage of the step that did it and who or what dealt it
 * ("combat damage from Seat 3", `n` of it), else core's reason as the log words it ("at 0 life"). */
export function outWords(step: TrailStep | undefined, view: View, player: number, name: (player: number) => string, cardName: (oracle: string) => string | undefined): { readonly n?: number; readonly text: string } | null {
  const row = view.players.find((p) => p.player === player);
  if (!row) return null;
  const dealt = row.lost !== 'life' ? [] : (step?.events ?? []).flatMap((e) => e.kind === 'damage_dealt' && e.recipient.entity === 'player' && e.recipient.player === player ? [e] : []);
  if (dealt.length) {
    const combat = dealt.every((e) => e.combat);
    const by = [...new Set(dealt.map((e) => (!combat && e.oracle_id && cardName(e.oracle_id)) || name(e.controller)))];
    return { n: dealt.reduce((n, e) => n + Number(e.amount), 0), text: `${combat ? 'combat ' : ''}damage from ${by.length < 2 ? by[0] : `${by.slice(0, -1).join(', ')} and ${by.at(-1)}`}` };
  }
  const [said, from] = lossWords(view, row), text = said.replace(/^Lost (?:to )?/, '');
  return { text: `${text[0]!.toLowerCase()}${text.slice(1)}${from ? `${from.lead}${cardName(from.oracle_id) ?? 'a card'}` : ''}` };
}
