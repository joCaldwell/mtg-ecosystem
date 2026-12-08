// Every dialog here shows a failed request next to the control that caused
// it. The deck store's run() reports errors in the page banner behind the
// dialog, where they would go unseen, so the dialogs use this instead.

import { useCallback, useState } from "react";
import { errorWords, type Envelope } from "../../../api/client.ts";
import { useDeck } from "../DeckStore.tsx";
import { useSaveStatusReport } from "./saveStatus.ts";

export function useAttempt() {
  const { apply } = useDeck();
  const report = useSaveStatusReport();
  const [error, setError] = useState<string | null>(null);
  const [requests, setRequests] = useState(0);

  /** Run a request; resolves null (and sets `error`) when it fails. */
  const attempt = useCallback(async <T>(fn: () => Promise<T>): Promise<T | null> => {
    setError(null);
    setRequests(count => count + 1);
    try {
      return await fn();
    } catch (e: unknown) {
      setError(errorWords(e));
      return null;
    } finally {
      setRequests(count => count - 1);
    }
  }, []);

  /** Like attempt, and lands the returned deck state in the store. */
  const mutate = useCallback(
    async <T extends Envelope>(fn: () => Promise<T>): Promise<T | null> => {
      report("saving");
      let failed = false;
      const result = await attempt(async () => {
        try { return await fn(); } catch (e: unknown) { failed = true; throw e; }
      });
      if (result) apply(result);
      report(result ? "saved" : failed ? "failed" : "idle");
      return result;
    },
    [attempt, apply, report],
  );

  return { error, setError, busy: requests > 0, attempt, mutate };
}
