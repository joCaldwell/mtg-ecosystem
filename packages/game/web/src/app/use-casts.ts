import { useCallback, useEffect, useMemo, useState } from 'react';
import type { PlayCard, PlayCasts } from '@multiverse/game-ui';
import type { BeatSpeed } from '../presentation/live-beats.ts';
import { castsAt, clearCasts, observeCasts, type CastFeed, type CastRow } from '../presentation/live-casts.ts';
import type { TrailStep } from '../session/read-state.ts';

/** What the bots cast, as of the step on screen: the row, then the list until
 * the viewer's first action past the draw step of their own turn (`clear`). */
export function useCasts(trail: readonly TrailStep[], scope: string | null, { step, row }: { readonly step: { readonly cursor: string } | undefined; readonly row: CastRow | null },
  stackAt: (step: TrailStep) => readonly PlayCard[] | null, speed: BeatSpeed, textCards: boolean): { readonly casts: PlayCasts; readonly clear: () => void } {
  const [kept, setFeed] = useState<CastFeed | null>(null);
  // While rendering, so a card joins the row on the paint that shows its step.
  let feed = kept;
  if (!feed || feed.scope !== scope || feed.last?.cursor !== trail.at(-1)?.cursor) setFeed(feed = observeCasts(kept, scope, trail));
  const at = step?.cursor ?? null, from = row?.from, to = row?.to;
  const casts = useMemo(() => ({ ...castsAt(feed, at, from !== undefined && to !== undefined ? { from, to } : null, stackAt),
    flight: at === null ? null : speed === 'slow' ? 440 : 250 }), [feed, at, from, to, stackAt, speed]);
  // Their pictures load while the row waits its turn.
  useEffect(() => {
    if (!textCards) for (const { id, step } of feed.casts) {
      const src = stackAt(step)?.find((card) => card.id === id)?.face.image;
      if (src) Object.assign(new Image(), { referrerPolicy: 'no-referrer', fetchPriority: 'high', src });
    }
  }, [feed.casts, stackAt, textCards]);
  return { casts, clear: useCallback(() => setFeed((was) => was && clearCasts(was, at, from)), [at, from]) };
}
