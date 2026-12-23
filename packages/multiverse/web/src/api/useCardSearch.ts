import { useEffect, useState } from "react";
import { api, errorWords, type CardData } from "./client.ts";
import { useLive } from "./live.tsx";

const CACHE_LIMIT = 40;
const searchCache = new Map<string, CardData[]>();
let cachedLive = -1;

export interface CardSearchOptions {
  deckId?: number;
  /** In a deck, only cards within its colour identity. */
  filterIdentity?: boolean;
  /** Tokens and emblems too, first. */
  tokens?: boolean;
  /** A shorter query does not search. */
  minLength?: number;
  debounceMs?: number;
  /** Anything else whose change makes earlier results stale, such as the deck's identity. */
  scope?: string;
}

export interface CardSearch {
  /** The results for the current query and options; null before they arrive. */
  results: CardData[] | null;
  error: string | null;
  loading: boolean;
}

/** Searches card names or Scryfall syntax as the query changes. Each change
 * supersedes the last: its timer is cleared and its request aborted, and an
 * answer counts only for the query and options that asked, so a slow answer
 * to "dra" never shows for "dragon" and Enter cannot pick a stale card. */
export function useCardSearch(query: string, {
  deckId, filterIdentity = true, tokens = false, minLength = 1, debounceMs = 150, scope = "",
}: CardSearchOptions = {}): CardSearch {
  const live = useLive("cards");
  if (live !== cachedLive) {
    searchCache.clear();
    cachedLive = live;
  }
  const q = query.trim();
  const searching = q.length >= minLength;
  const key = JSON.stringify([deckId ?? null, q, filterIdentity, tokens, scope, live]);
  const hit = searching ? searchCache.get(key) ?? null : null;
  const [response, setResponse] = useState<{ key: string; results: CardData[] | null; error: string | null } | null>(null);
  useEffect(() => {
    if (!searching || hit) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      api.search(q, deckId, filterIdentity, controller.signal, tokens).then(
        (results) => {
          if (controller.signal.aborted) return;
          searchCache.delete(key);
          searchCache.set(key, results);
          if (searchCache.size > CACHE_LIMIT) {
            const oldest = searchCache.keys().next().value;
            if (oldest !== undefined) searchCache.delete(oldest);
          }
          setResponse({ key, results, error: null });
        },
        (e: unknown) => {
          if (!controller.signal.aborted) setResponse({ key, results: null, error: errorWords(e) });
        },
      );
    }, debounceMs);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [key, searching, debounceMs, hit]); // eslint-disable-line react-hooks/exhaustive-deps -- the key holds the query and options
  if (hit) return { results: hit, error: null, loading: false };
  const current = searching && response?.key === key;
  return { results: current ? response.results : null, error: current ? response.error : null, loading: searching && !current };
}
