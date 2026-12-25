import type { View } from './live-printings.ts';
import type { LogStep } from './live-log.ts';
import { lossWords } from './log-lines.ts';

type Hit = Extract<NonNullable<LogStep['events']>[number], { kind: 'damage_dealt' }>;
/** A card in the line, by the name it had. */
export interface OutCard { readonly name: string; readonly handle: string | null }
export interface OutWords { readonly n?: number; readonly text: string; /** "Seat 2 took you out: 6 damage from [Bear] ×2", when every hit has a name. */ readonly took?: readonly (string | OutCard)[] }
/** The kinds of card a line names before it counts the rest. */
const NAMED = 3;

/** What put a player out, for a line after their name: the damage of the step that did it and who or what dealt it
 * ("combat damage from Seat 3", `n` of it), else core's reason as the log words it ("at 0 life"). */
export function outWords(step: LogStep | undefined, view: View, player: number, name: (player: number) => string, cardName: (oracle: string) => string | undefined, sourceName = (e: Hit) => e.oracle_id ? cardName(e.oracle_id) : undefined): OutWords | null {
  const row = view.players.find((p) => p.player === player);
  if (!row) return null;
  const dealt = row.lost !== 'life' ? [] : (step?.events ?? []).flatMap((e) => e.kind === 'damage_dealt' && e.recipient.entity === 'player' && e.recipient.player === player ? [e] : []);
  if (dealt.length) {
    const combat = dealt.every((e) => e.combat);
    const by = [...new Set(dealt.map((e) => (!combat && e.oracle_id && cardName(e.oracle_id)) || name(e.controller)))];
    const n = dealt.reduce((n, e) => n + Number(e.amount), 0), took = tookOut(dealt, n, player, name, sourceName);
    return { n, text: `${combat ? 'combat ' : ''}damage from ${by.length < 2 ? by[0] : `${by.slice(0, -1).join(', ')} and ${by.at(-1)}`}`, ...(took && { took }) };
  }
  const [said, from] = lossWords(view, row), text = said.replace(/^Lost (?:to )?/, '');
  return { text: `${text[0]!.toLowerCase()}${text.slice(1)}${from ? `${from.lead}${cardName(from.oracle_id) ?? 'a card'}` : ''}` };
}

/** One other player's hits by the cards that dealt them, the most damage first; null when core leaves one unnamed. */
function tookOut(dealt: readonly Hit[], total: number, player: number, name: (player: number) => string, sourceName: (e: Hit) => string | undefined): (string | OutCard)[] | null {
  const who = dealt[0]!.controller, kinds = new Map<string, { n: number; handle: string | null; sources: Set<unknown> }>();
  if (who === player || dealt.some((e) => e.controller !== who)) return null;
  for (const e of dealt) {
    const card = sourceName(e);
    if (!card) return null;
    const kind = kinds.get(card) ?? { n: 0, handle: e.source ?? null, sources: new Set() };
    kinds.set(card, kind);
    kind.n += Number(e.amount);
    kind.sources.add(e.source ?? e);
  }
  const all = [...kinds].sort(([, a], [, b]) => b.n - a.n), rest = all.slice(NAMED).reduce((n, [, kind]) => n + kind.sources.size, 0);
  const items = [...all.slice(0, NAMED).map(([card, { n, handle, sources }]) =>
    [{ name: card, handle }, `${sources.size > 1 ? ` ×${sources.size}` : ''}${all.length > 1 ? ` (${n})` : ''}`]), ...(rest ? [[`${rest} more`]] : [])];
  return [`${name(who)} took ${name(player)} out: ${total} damage from `, ...items.flatMap((item, i) => [...(i ? [i === items.length - 1 ? ' and ' : ', '] : []), ...item])];
}
