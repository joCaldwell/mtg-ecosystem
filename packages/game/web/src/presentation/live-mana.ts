import type { PlayManaColor, PlayManaPool } from '@multiverse/game-ui';
import type { View } from './live-printings.ts';

type Player = View['players'][number];

/** A player's pool as core states it (CR 106.4): unrestricted mana by
 * colour, and each restricted bucket (CR 106.6) with what it may pay for. */
export function livePool(player: Player): PlayManaPool {
  const restricted = (player.restricted_mana ?? []).map((unit) => ({
    color: unit.color as PlayManaColor, amount: unit.amount, label: unit.label,
  }));
  return { mana: player.mana as Partial<Record<PlayManaColor, string>>, ...(restricted.length ? { restricted } : {}) };
}
