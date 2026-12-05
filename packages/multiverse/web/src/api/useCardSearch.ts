import { useEffect, useState } from "react";
import { api, type CardData } from "./client.ts";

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
  const q = query.trim();
  const searching = q.length >= minLength;
  const key = JSON.stringify([deckId ?? null, q, filterIdentity, tokens, scope]);
  const [response, setResponse] = useState<{ key: string; results: CardData[] | null; error: string | null } | null>(null);
  useEffect(() => {
    if (!searching) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      api.search(q, deckId, filterIdentity, controller.signal, tokens).then(
        (results) => { if (!controller.signal.aborted) setResponse({ key, results, error: null }); },
        (e: unknown) => {
          if (!controller.signal.aborted) setResponse({ key, results: null, error: e instanceof Error ? e.message : String(e) });
        },
      );
    }, debounceMs);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [key, searching, debounceMs]); // eslint-disable-line react-hooks/exhaustive-deps -- the key holds the query and options
  const current = searching && response?.key === key;
  return { results: current ? response.results : null, error: current ? response.error : null, loading: searching && !current };
}
