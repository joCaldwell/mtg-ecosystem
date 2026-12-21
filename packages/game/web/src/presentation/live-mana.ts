import type { PlayManaColor, PlayManaPool } from '@multiverse/game-ui';
import { nounPhrase, type EffectNames } from './live-effects.ts';
import type { View } from './live-printings.ts';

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

/** "Spend only to cast creature spells; that spell can't be countered".
 * A unit that may pay for anything (CR 106.6) states only its rider. */
function restriction(unit: Unit, names: EffectNames, owner: number): string {
  const permits = unit.restriction.permit;
  const unrestricted = permits.every(open) && ['spell', 'activation', 'resolution'].every((purchase) => permits.some((permit) => permit.purchase === purchase));
  const uses = permits.map((permit) => use(permit, names, owner));
  return [...(unrestricted ? [] : [`Spend only to ${uses.join(' or ')}`]), ...rider(unit.restriction.on_spend, names, owner)].join('; ');
}

function open(permit: Permit): boolean {
  switch (permit.purchase) {
    case 'spell': return permit.filter.length === 0;
    case 'activation': return permit.source.length === 0 && !permit.battlefield;
    case 'resolution': return true;
    default: return false;
  }
}

function rider(spent: Unit['restriction']['on_spend'], names: EffectNames, owner: number): string[] {
  switch (spent?.effect) {
    case 'cannot_be_countered': return ["that spell can't be countered"];
    case 'trigger': return ['spending it triggers an ability'];
    case 'entry_counters': return [`spent on ${nounPhrase(spent.spell, 'spells', names, owner) ?? 'certain spells'}, its permanent enters with additional counters`];
    default: return [];
  }
}

function use(permit: Permit, names: EffectNames, owner: number): string {
  switch (permit.purchase) {
    case 'spell': return `cast ${nounPhrase(permit.filter, 'spells', names, owner) ?? 'certain spells'}`;
    case 'activation': return `activate abilities of ${nounPhrase(permit.source, 'sources', names, owner) ?? 'certain sources'}`;
    case 'resolution': return 'pay costs while an effect resolves';
    case 'cost_contains_x': return 'pay costs that contain {X}';
  }
}
