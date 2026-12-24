import { MANA_NAMES, spokenMana } from '@multiverse/game-ui/badges';
import { partSymbol, type OwedMana, type SymbolPart } from '../mana/cost.ts';

/** What mana pays the part, in words: "generic", "black", "generic from a creature source". */
export function partWords(part: SymbolPart, amount = ''): string {
  const symbol = partSymbol(part, '');
  if (symbol) return spokenMana(`{${symbol}}`);
  const { colors = [], from } = part === 'generic' ? {} as OwedMana : (part as { only: OwedMana }).only;
  return [amount, colors.length ? colors.map((color) => MANA_NAMES[color].toLowerCase()).join(' or ') : 'generic', from && `from a ${from} source`].filter(Boolean).join(' ');
}
