import { guestMode } from "./guest-mode.ts";
import { useEffect, useState } from "react";
import { api } from "./client.ts";

// One list per page load: it changes only when the site offers a new server release.
let cached: Promise<ReadonlySet<string> | null> | undefined;

/** The oracle ids live games play now; null while loading or when the site has no list. */
export function usePlayable(): ReadonlySet<string> | null {
  const [ids, setIds] = useState<ReadonlySet<string> | null>(null);
  useEffect(() => {
    if (guestMode) return;
    let current = true;
    cached ??= api.playableCards().then(list => new Set(list.oracle_ids), () => { cached = undefined; return null; });
    void cached.then(value => { if (current) setIds(value); });
    return () => { current = false; };
  }, []);
  return ids;
}
