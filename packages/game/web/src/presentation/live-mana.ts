import type { PlayManaColor, PlayManaPool } from '@multiverse/game-ui';
import type { View } from './live-printings.ts';

type Player = View['players'][number];

/** A player's pool as core states it (CR 106.4): mana without a rule by
 * colour, and mana with one (CR 106.6) with what it may pay for. */
export function livePool({ mana }: Pick<Player, 'mana'>): PlayManaPool {
  const plain: Partial<Record<PlayManaColor, string>> = {};
  const restricted = new Map<string, { color: PlayManaColor; amount: string; label: string }>();
  for (const { color, amount, rule } of mana) {
    const add = (to?: string) => String(BigInt(to ?? 0) + BigInt(amount));
    if (!rule) plain[color] = add(plain[color]);
    else { const key = `${color}:${rule.key}`; restricted.set(key, { color, amount: add(restricted.get(key)?.amount), label: rule.label }); }
  }
  return { mana: plain, ...(restricted.size ? { restricted: [...restricted.values()] } : {}) };
}
