import type { View } from './live-printings.ts';
import { isType } from './log-lines.ts';

/** How many of the viewer's creatures have each creature type. One that is
 * every type says nothing about which matters, so it is not counted. */
export function ownCreatureTypes(view: Pick<View, 'objects' | 'viewer'>): ReadonlyMap<string, number> {
  const counts = new Map<string, number>();
  for (const object of view.objects) {
    if (object.zone.zone !== 'battlefield' || object.controller !== view.viewer || !isType(object, 'creature') || object.characteristics?.all_creature_types) continue;
    for (const type of new Set(object.characteristics?.subtypes ?? [])) counts.set(type, (counts.get(type) ?? 0) + 1);
  }
  return counts;
}
