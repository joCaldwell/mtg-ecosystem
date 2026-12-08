import { useEffect } from "react";
import { api } from "./client.ts";
import { useQuery } from "./useQuery.ts";

/** The owner's servers. Their status changes on other machines, so the query
 * refreshes while the page is visible. */
export function useGameServers(intervalMs = 5_000) {
  const query = useQuery(() => api.gameServers(), [], "data");
  const { reload } = query;
  useEffect(() => {
    const timer = setInterval(() => { if (document.visibilityState === "visible") reload(); }, intervalMs);
    return () => clearInterval(timer);
  }, [reload, intervalMs]);
  return query;
}
