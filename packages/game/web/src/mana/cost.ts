import type { Observation } from '@multiverse/game-server-sdk';

// Costs and pools as symbols and sums, for decisions and presentation alike.
type View = Observation['view'];
type ManaCost = NonNullable<View['objects'][number]['characteristics']>['mana_cost'];
type ManaColor = View['players'][number]['mana'][number]['color'];
export type OwedMana = NonNullable<ManaCost['parts']>[number]['by'];
/** What one symbol of a cost asks for. */
export type SymbolPart = 'generic' | { readonly color: ManaColor } | { readonly only: OwedMana };

/** The symbol for mana only some mana pays: {S} (CR 107.4h) or the one color that may; none otherwise. */
const onlySymbol = ({ colors = [], from }: OwedMana): string | null =>
  from === 'snow' && !colors.length ? 'S' : !from && colors.length === 1 ? colors[0]! : null;
/** A part of a cost as its symbol's token; `amount` stands for mana no symbol names. */
export const partSymbol = (part: SymbolPart, amount: string): string =>
  part === 'generic' ? amount : 'color' in part ? part.color : onlySymbol(part.only) ?? amount;
/** One string per part, for keys and comparison. */
export const partKey = (part: SymbolPart): string =>
  part === 'generic' ? part : 'color' in part ? part.color : `only ${(part.only.colors ?? []).join('')} ${part.only.from ?? ''}`;
/** Up to how many equal symbols are drawn one by one: a paid X can be any size. */
const DRAWN = 20;
/** The symbols of a cost in order, each with what it asks for and its place among its likes: "{4}{S}{G}{U}". More
 * than `DRAWN` alike are one symbol, their number. */
export function costSymbols(cost: ManaCost): { part: SymbolPart; at: number; symbol: string }[] {
  const parts = (cost.parts ?? []).filter(({ amount }) => amount !== '0');
  const only = parts.flatMap(({ amount, by }) => onlySymbol(by) && BigInt(amount) <= DRAWN ? Array.from({ length: Number(amount) }, (_, at) => ({ part: { only: by }, at, symbol: onlySymbol(by)! }))
    : [{ part: { only: by }, at: 0, symbol: amount }]);
  return [...cost.generic !== '0' || !cost.colored.length && !only.length ? [{ part: 'generic' as const, at: 0, symbol: cost.generic }] : [], ...only,
    ...cost.colored.map((color, i) => ({ part: { color }, at: cost.colored.slice(0, i).filter((c) => c === color).length, symbol: color }))];
}
/** "{4}{G}{U}", core's exact generic amount included. */
export const costText = (cost: ManaCost): string => costSymbols(cost).map(({ symbol }) => `{${symbol}}`).join('');
/** How much mana a cost is (CR 202.3). */
export const costTotal = (cost: ManaCost): bigint =>
  (cost.parts ?? []).reduce((sum, { amount }) => sum + BigInt(amount), BigInt(cost.generic) + BigInt(cost.colored.length));

/** A player's pool as core states it (CR 106.4): mana without a rule by
 * colour, and mana with one (CR 106.6) with what it may pay for. */
export function manaPool(mana: View['players'][number]['mana']): { readonly mana: Partial<Record<ManaColor, string>>; readonly restricted?: readonly { readonly color: ManaColor; readonly amount: string; readonly label: string }[] } {
  const plain: Partial<Record<ManaColor, string>> = {};
  const restricted = new Map<string, { color: ManaColor; amount: string; label: string }>();
  for (const { color, amount, rule } of mana) {
    const add = (to?: string) => String(BigInt(to ?? 0) + BigInt(amount));
    if (!rule) plain[color] = add(plain[color]);
    else { const key = `${color}:${rule.key}`; restricted.set(key, { color, amount: add(restricted.get(key)?.amount), label: rule.label }); }
  }
  return { mana: plain, ...(restricted.size ? { restricted: [...restricted.values()] } : {}) };
}
