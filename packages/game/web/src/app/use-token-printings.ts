import { useEffect, useMemo, useRef, useState } from 'react';
import { isOwnOriginRoute, type TokenPrinting, type TokenPrintings, type View } from '../presentation/live-play.ts';

/** The deck-builder's per-read cap (`TOKEN_PRINTINGS_LIMIT`). */
const PER_READ = 100;
const NONE: TokenPrintings = new Map();

/** The token printings of every creator the view's tokens name, read once
 * each from the host's same-origin route as tokens appear. A failed read
 * leaves those tokens bare; the table never waits for it. */
export function useTokenPrintings(route: string | undefined, view: View | undefined): TokenPrintings {
  const [printings, setPrintings] = useState<TokenPrintings>(NONE);
  const asked = useRef(new Set<string>());
  const creators = useMemo(() => [...new Set((view?.objects ?? []).flatMap((o) => o.token?.creator_oracle_id ? [o.token.creator_oracle_id] : []))]
    .sort().join(','), [view]);
  useEffect(() => {
    if (!route || !isOwnOriginRoute(route) || !creators) return;
    const missing = creators.split(',').filter((id) => !asked.current.has(id));
    for (const id of missing) asked.current.add(id);
    for (let at = 0; at < missing.length; at += PER_READ) {
      const ids = missing.slice(at, at + PER_READ);
      void fetch(`${route}?made_by=${ids.join(',')}`, { credentials: 'same-origin' })
        .then((res) => res.ok ? res.json() as Promise<{ creators: Record<string, TokenPrinting[]> }> : null)
        .then((body) => {
          if (!body) return;
          setPrintings((was) => {
            const next = new Map(was);
            for (const id of ids) next.set(id, body.creators[id] ?? []);
            return next;
          });
        }, () => undefined);
    }
  }, [route, creators]);
  return printings;
}
