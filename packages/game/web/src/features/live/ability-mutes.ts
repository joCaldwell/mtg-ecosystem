import type { PlayMenuItem } from '@multiverse/game-ui';
import { abilityId, toggleMute, type AbilityKey, type AbilityMute } from '../../decisions/priority-stops.ts';
import type { PassOffer } from './LiveBar.tsx';

/** A card menu's "Don't stop for this ability" toggles: one per ability the
 * host keyed among the card's offered activations (`keyed`, by candidate
 * index; an unkeyed one gets none). A mute lasts the rest of this game and
 * covers every copy of the card; the host alone passes by it. One ability
 * reads "this ability"; several name theirs. */
export function muteItems(offers: readonly { readonly index: number; readonly label: string }[],
  keyed: readonly { readonly candidate: number; readonly key: AbilityKey }[], mutes: readonly AbilityMute[],
  name: (key: AbilityKey) => string, onChange: (mutes: readonly AbilityMute[]) => void): PlayMenuItem[] {
  const abilities = [...new Map(offers.flatMap((offer) => {
    const key = keyed.find((k) => k.candidate === offer.index)?.key;
    return key ? [[abilityId(key), { key, label: offer.label }] as const] : [];
  })).entries()];
  return abilities.map(([id, { key, label }], i) => {
    const muted = mutes.some((m) => abilityId(m.key) === id);
    return { id: `mute:${id}`, label: `${muted ? 'Stop' : "Don't stop"} for ${abilities.length > 1 ? label : 'this ability'}`,
      ...(i === 0 ? { separated: true } : {}), onSelect: () => onChange(toggleMute(mutes, { key, name: name(key), label })) };
  });
}

/** The same for Pass's menu, at the stop itself: "Commander's Sphere: don't stop", an ability of several with its words. */
export function muteOffers(offers: readonly { readonly index: number; readonly label: string; readonly handle: string | null }[],
  keyed: readonly { readonly candidate: number; readonly key: AbilityKey }[], mutes: readonly AbilityMute[],
  name: (key: AbilityKey, handle: string | null) => string, media: (key: AbilityKey, handle: string | null) => PassOffer['media'], onChange: (mutes: readonly AbilityMute[]) => void): PassOffer[] {
  const abilities = [...new Map(offers.flatMap((offer) => {
    const key = keyed.find((k) => k.candidate === offer.index)?.key;
    return key && !mutes.some((m) => abilityId(m.key) === abilityId(key)) ? [[abilityId(key), { key, label: offer.label, handle: offer.handle, name: name(key, offer.handle) }] as const] : [];
  }))];
  return abilities.map(([id, { key, label, handle, name: card }]) => ({ id: `mute:${id}`, group: 'mute', media: media(key, handle),
    label: `${card}${abilities.filter(([, other]) => other.name === card).length > 1 ? `, ${label}` : ''}: don't stop`, onSelect: () => onChange(toggleMute(mutes, { key, name: card, label })) }));
}
