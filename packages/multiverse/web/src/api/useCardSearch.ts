import { useEffect, useState } from "react";
import { api, errorWords, type CardData, type SearchOptions } from "./client.ts";

export interface CardSearchOptions extends SearchOptions {
  /** A shorter query does not search. */
  minLength?: number;
  debounceMs?: number;
  /** Anything else whose change makes earlier results stale, such as the deck's identity. */
  scope?: string;
}

export interface CardSearch {
  /** The results for the current query and options; null before they arrive. */
  results: CardData[] | null;
  /** Every match, including those past the limit. */
  total: number;
  /** No card has the typed name; these are the closest. */
  closest: boolean;
  error: string | null;
  loading: boolean;
  /** While loading, the last search's results: to look at, never to pick from. */
  previous: CardData[] | null;
  /** Names the search that `results` or `previous` answers. A larger limit keeps it. */
  answers: string;
  /** A larger limit failed to load, so `results` is still the shorter list. */
  stalled: boolean;
  /** Asks again after `stalled`. */
  retry: () => void;
}

/** Searches card names or Scryfall syntax as the query changes. Each change
 * supersedes the last: its timer is cleared and its request aborted, and an
 * answer counts only for the query and options that asked, so a slow answer
 * to "dra" never shows for "dragon" and Enter cannot pick a stale card. A
 * larger `limit` extends the results in place. */
export function useCardSearch(query: string, {
  deckId, filterIdentity = true, tokens = false, sort = "match", limit = 30, minLength = 1, debounceMs = 150, scope = "",
}: CardSearchOptions = {}): CardSearch {
  const q = query.trim();
  const searching = q.length >= minLength;
  const key = JSON.stringify([deckId ?? null, q, filterIdentity, tokens, sort, scope]);
  const [response, setResponse] = useState<{ key: string; results: CardData[] | null; total: number; closest?: boolean; error: string | null; stalled?: boolean } | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!searching) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      api.search(q, { deckId, filterIdentity, tokens, sort, limit }, controller.signal).then(
        ({ cards, total, closest }) => { if (!controller.signal.aborted) setResponse({ key, results: cards, total, closest, error: null }); },
        (e: unknown) => {
          if (controller.signal.aborted) return;
          // A list that could not grow keeps what it shows.
          setResponse((held) => held?.key === key && held.results ? { ...held, stalled: true } : { key, results: null, total: 0, error: errorWords(e) });
        },
      );
    }, debounceMs);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [key, limit, attempt, searching, debounceMs]); // eslint-disable-line react-hooks/exhaustive-deps -- the key holds the query and options
  const current = searching && response?.key === key;
  return {
    results: current ? response.results : null, total: current ? response.total : 0, closest: current && !!response.closest, error: current ? response.error : null,
    loading: searching && !current, previous: searching && !current ? response?.results ?? null : null, answers: response?.key ?? "",
    stalled: current && !!response.stalled,
    retry: () => {
      setResponse((held) => held && { ...held, stalled: false });
      setAttempt((n) => n + 1);
    },
  };
}
