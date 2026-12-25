/** The seat reads and writes a browser may make of its match, as a path under
 * `/native/`. The site holds every game to this list before it asks a host,
 * and the host's bridge holds the site to it again. Reviewed route authority:
 * game-server/src/protocol.rs ROUTES. Payment advice and draft checks are
 * seat-bound POST reads; autopilot sets the seat's own host-side answers. */
export function nativeRequestAllowed(match: string, method: string, path: string): boolean {
  if (path === "/client-config.json") return method === "GET";
  if (/[%\\#]/.test(path)) return false;
  const prefix = `/v1/matches/${match}/`, [route, search, ...more] = path.split("?");
  if (!route.startsWith(prefix) || more.length) return false;
  const tail = route.slice(prefix.length);
  if (search !== undefined) {
    const keys = [...new URLSearchParams(search).keys()];
    if (method !== "GET" || tail !== "events" || new Set(keys).size !== keys.length || keys.some(key => !["after", "limit", "wait_ms"].includes(key))) return false;
  }
  return method === "GET" ? /^(resume|events|commands\/[a-f0-9]{32})$/.test(tail)
    : method === "POST" && /^(commands|commands\/[a-f0-9]{32}\/cancel|payment-advice|draft-check|card-names|autopilot)$/.test(tail);
}

/** A read of the seat's events that waits for the next one: a browser's poll. */
export const heldPoll = (path: string): boolean => /\/events\?(?:.*&)?wait_ms=[1-9]/.test(path);

/** Whether the host took a seat's concession. */
export function concedes({ path, body }: { path: string; body: string }, answer: { status: number; body: string }): boolean {
  if (!path.endsWith("/commands") || answer.status !== 200) return false;
  try { return JSON.parse(body).command?.kind === "concede" && JSON.parse(answer.body).status === "accepted"; } catch { return false; }
}
