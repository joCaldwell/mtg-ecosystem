import { useEffect, useMemo, useRef, useState } from 'react';
import { sameOriginRead } from '../session/effects/browser.ts';
import type { TrailStep } from '../session/read-state.ts';
import { isOwnOriginRoute, steppedAbilities, type TokenNamed, type TokenPrinting, type TokenPrintings } from '../presentation/live-printings.ts';

/** The deck-builder's per-read cap (`TOKEN_PRINTINGS_LIMIT`). */
const PER_READ = 100;
const NONE: TokenPrintings = new Map();

/** The token printings of every creator the committed views and the host's passes name, read once
 * each from the host's same-origin route, through the host's request budget,
 * as tokens appear. A failed read leaves those tokens bare until the next new
 * creator asks again; the table never waits for it. */
export function useTokenPrintings(route: string | undefined, trail: readonly TrailStep[], passed: readonly TokenNamed[],
  requestFetch?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>): TokenPrintings {
  const [printings, setPrintings] = useState<TokenPrintings>(NONE);
  const asked = useRef(new Set<string>());
  // The log and stack can still show a token that left before the page's last
  // view, or before its first: an ability names its creator too.
  const creators = useMemo(() => {
    const ids = new Set<string>();
    const named = trail.flatMap((step) => [...step.observation.view.objects.map((object) => object.token), ...steppedAbilities(step)]);
    for (const token of [...named, ...passed]) if (token?.creator_oracle_id) ids.add(token.creator_oracle_id);
    return [...ids].sort().join(',');
  }, [trail, passed]);
  useEffect(() => {
    if (!route || !isOwnOriginRoute(route) || !creators) return;
    const missing = creators.split(',').filter((id) => !asked.current.has(id));
    for (const id of missing) asked.current.add(id);
    for (let at = 0; at < missing.length; at += PER_READ) {
      const ids = missing.slice(at, at + PER_READ);
      const retry = () => { for (const id of ids) asked.current.delete(id); };
      void sameOriginRead(`${route}?made_by=${ids.join(',')}`, requestFetch)
        .then((res) => res.ok ? res.json() as Promise<{ creators: Record<string, TokenPrinting[]> }> : null)
        .then((body) => {
          if (!body) return retry();
          setPrintings((was) => {
            const next = new Map(was);
            for (const id of ids) next.set(id, body.creators[id] ?? []);
            return next;
          });
        }, retry);
    }
  }, [route, creators, requestFetch]);
  return printings;
}
