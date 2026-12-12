import type { PlayManaColor, PlayManaPool } from '@multiverse/game-ui';
import { nounPhrase, type EffectNames } from './live-effects.ts';
import type { View } from './live-play.ts';

type Player = View['players'][number];
type Unit = NonNullable<Player['restricted_mana']>[number];
type Permit = Unit['restriction']['permit'][number];

/** A player's pool as core states it (CR 106.4): unrestricted mana by
 * colour, and each restricted bucket (CR 106.6) with what it may pay for. */
export function livePool(player: Player, names: EffectNames): PlayManaPool {
  const restricted = (player.restricted_mana ?? []).map((unit) => ({
    color: unit.color as PlayManaColor, amount: unit.amount, label: restriction(unit, names, player.player),
  }));
  return { mana: player.mana as Partial<Record<PlayManaColor, string>>, ...(restricted.length ? { restricted } : {}) };
}

/** "Spend only to cast creature spells; that spell can't be countered". */
function restriction(unit: Unit, names: EffectNames, owner: number): string {
  const uses = unit.restriction.permit.map((permit) => use(permit, names, owner));
  const spent = unit.restriction.on_spend;
  return [`Spend only to ${uses.join(' or ')}`,
    ...(spent?.effect === 'cannot_be_countered' ? ["that spell can't be countered"] : spent?.effect === 'trigger' ? ['spending it triggers an ability'] : []),
  ].join('; ');
}

function use(permit: Permit, names: EffectNames, owner: number): string {
  switch (permit.purchase) {
    case 'spell': return `cast ${nounPhrase(permit.filter, 'spells', names, owner) ?? 'certain spells'}`;
    case 'activation': return `activate abilities of ${nounPhrase(permit.source, 'sources', names, owner) ?? 'certain sources'}`;
    case 'resolution': return 'pay costs while an effect resolves';
    // CR 107.3: any cost whose symbols include {X}.
    case 'cost_contains_x': return 'pay costs that contain {X}';
  }
}
