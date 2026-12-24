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

type HeldMana = View['players'][number]['mana'][number];
export type PoolMana = Pick<HeldMana, 'color' | 'amount' | 'until'> & { readonly rule?: HeldMana['rule'] | undefined; readonly marks?: HeldMana['marks'] | undefined };
/** What a source was, in a sentence and as a word beside its mana; and the wider mark each one says already. */
const SOURCES: Record<NonNullable<PoolMana['marks']>[number], { readonly from: string; readonly word: string; readonly within?: 'artifact' | 'land' }> = {
  snow: { from: 'a snow source', word: 'Snow' }, artifact: { from: 'an artifact', word: 'Artifact' }, creature: { from: 'a creature', word: 'Creature' },
  land: { from: 'a land', word: 'Land' }, basic: { from: 'a basic land', word: 'Basic land', within: 'land' }, treasure: { from: 'a Treasure', word: 'Treasure', within: 'artifact' },
  cave: { from: 'a Cave', word: 'Cave', within: 'land' }, desert: { from: 'a Desert', word: 'Desert', within: 'land' },
};
const sourcesOf = ({ marks = [] }: PoolMana) => marks.filter((mark) => !marks.some((other) => SOURCES[other].within === mark)).map((mark) => SOURCES[mark]);
/** Mana outside a payment, where core marks every source: only the uncommon ones set it apart. In a payment core
 * marks just what its cost asks for. */
export const unasked = <M extends PoolMana>(mana: M): M => mana.marks ? { ...mana, marks: mana.marks.filter((mark) => mark === 'snow' || mark === 'treasure' || mark === 'cave' || mark === 'desert') } : mana;
/** Core's rule starts with what the mana may pay, if it limits that; else it only tells what spending it does. */
const limits = (label: string) => /^(Spend only|Can't)/.test(label);
/** The first clause of a rule that limits its mana, to read after an amount: "only to cast Dragon creature spells". */
const limit = (label: string, whole = false) => { const rule = label.replace(/^Spend /, ''), said = whole ? rule : rule.split('; ')[0]!; return said[0]!.toLowerCase() + said.slice(1); };
/** What sets mana apart, beside it: "Snow", "only to cast Dragon creature spells". Undefined with nothing. */
export const manaWord = (mana: PoolMana): string | undefined =>
  [...sourcesOf(mana).map(({ word }) => word), ...mana.rule ? [limits(mana.rule.label) ? limit(mana.rule.label) : 'with an effect'] : []].join(' · ') || undefined;
/** The same to read after an amount: "only to cast creature spells, from a snow source". What spending it does is only in the `whole`. */
export function manaNote(mana: PoolMana, whole = false): string | undefined {
  const label = mana.rule?.label, use = label && limit(limits(label) ? label : `with an effect when spent; ${label}`, whole), from = sourcesOf(mana).map((source) => source.from).join(' and ');
  return [use, from && `from ${from}`,
    (mana.until === 'turn' || mana.until === 'combat') && `${mana.amount === '1' ? 'stays' : 'stay'} until end of ${mana.until}`].filter(Boolean).join(', ') || undefined;
}
/** A player's pool as core states it (CR 106.4): all of it by colour, and
 * what sets some of it apart, in the order given. */
export function manaPool(mana: readonly PoolMana[]): { readonly mana: Partial<Record<ManaColor, string>>; readonly kinds?: readonly { readonly color: ManaColor; readonly text: string; readonly whole: string; readonly restricted?: boolean }[] } {
  const all: Partial<Record<ManaColor, string>> = {}, kinds = new Map<string, PoolMana>();
  const add = (to: string | undefined, amount: string) => String(BigInt(to ?? 0) + BigInt(amount));
  for (const held of mana) {
    all[held.color] = add(all[held.color], held.amount);
    // Kinds no words tell apart are one line.
    const note = held.amount !== '0' && manaNote({ ...held, amount: '2' }, true), key = `${held.color} ${note}`;
    if (note) kinds.set(key, { ...held, amount: add(kinds.get(key)?.amount, held.amount) });
  }
  return { mana: all, ...(kinds.size ? { kinds: [...kinds.values()].map((held) => ({ color: held.color, text: `${held.amount} ${manaNote(held)}`, whole: `${held.amount} ${manaNote(held, true)}`, ...(held.rule ? { restricted: true } : {}) })) } : {}) };
}
