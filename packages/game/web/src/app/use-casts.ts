import { useCallback, useEffect, useMemo, useState } from 'react';
import type { PlayCard, PlayCasts } from '@multiverse/game-ui';
import { castsAt, clearCasts, observeCasts, type CastFeed } from '../presentation/live-casts.ts';
import type { TrailStep } from '../session/read-state.ts';

/** What the bots cast, as of the step on screen: listed until
 * the viewer's first action past the draw step of their own turn (`clear`). */
export function useCasts(trail: readonly TrailStep[], scope: string | null, { step }: { readonly step: { readonly cursor: string } | undefined },
  stackAt: (step: TrailStep) => readonly PlayCard[] | null, textCards: boolean): { readonly casts: Pick<PlayCasts, 'groups'>; readonly clear: () => void } {
  const [kept, setFeed] = useState<CastFeed | null>(null);
  // While rendering, so a line joins the list on the paint that shows its step.
  let feed = kept;
  if (!feed || feed.scope !== scope || feed.last?.cursor !== trail.at(-1)?.cursor) setFeed(feed = observeCasts(kept, scope, trail));
  const at = step?.cursor ?? null;
  const casts = useMemo(() => castsAt(feed, at, stackAt), [feed, at, stackAt]);
  // Their pictures load while they wait their turn.
  useEffect(() => {
    if (!textCards) for (const { id, step } of feed.casts) {
      const face = stackAt(step)?.find((card) => card.id === id)?.face, src = face?.art ?? face?.image;
      if (src) Object.assign(new Image(), { referrerPolicy: 'no-referrer', fetchPriority: 'high', src });
    }
  }, [feed.casts, stackAt, textCards]);
  return { casts, clear: useCallback(() => setFeed((was) => was && clearCasts(was, at)), [at]) };
}
