import { guestMode } from "./guest-mode.ts";

let dispatch: typeof fetch = (input, init) => globalThis.fetch(input, init);

/** The lazy live-game route installs its scheduler into the shared transport. */
export function setGameRequestDispatch(send: typeof fetch) {
  dispatch = send;
}

// One HTTP boundary, shared by the small reader client and the editor.
// The server's errors also serve agents over MCP, so some name IDs, fields or
// enums. The page shows only plain words: those become a sentence per status.
const TECHNICAL = /\b[a-z]+_[a-z_]+\b|\b(?:IDs?|ids?)\b|not found|not configured|\b(?:memory|edit|proposal|token|slot|tag|game|server|item|card|deck) \d+\b|[<>]=|must be (?:an array|a boolean|true or false|')|\n|#\d+|revision|idempotency|\bHTTP\b|\b(?:GET|POST|PUT|PATCH|DELETE) \//;
const STATUS_WORDS: Record<number, string> = {
  401: "You're signed out. Sign in again to continue.",
  403: "Your account can't do that here.",
  404: "This is no longer here. It may have been deleted.",
  409: "This changed since you opened it. Reload and try again.",
  429: "Too many requests at once. Wait a moment and try again.",
};
function statusWords(status: number): string {
  return STATUS_WORDS[status] ?? (status >= 500 ? "Something went wrong on our side. Try again in a moment." : "That didn't go through. Check what you entered and try again.");
}
function browserError(status: number, error: string): string {
  return TECHNICAL.test(error) ? statusWords(status) : error;
}
export class ApiError extends Error {
  status: number;
  error: string;
  /** Set once a caller puts the failure in words (`errorWords`); the session's
   * fallback toast then stays quiet, so the user sees exactly one error. */
  shown = false;
  constructor(status: number, error: string) { super(error); this.status = status; this.error = error; }
}
/** A failure of the shared service rules run in this browser (they carry the
 * server's status), or of its storage, as the API would report it. */
export function localError(error: unknown, storage: string): ApiError {
  if (error instanceof ApiError) return error;
  const status = (error as { status?: unknown } | null)?.status;
  return error instanceof Error && typeof status === "number" ? new ApiError(status, browserError(status, error.message)) : new ApiError(0, storage);
}

export async function request<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  // Only these synchronous commands persist receipts. Never retry credential
  // creation or authentication, whose once-shown secrets must not be stored.
  const command = !["GET", "HEAD"].includes(method) && /^\/api\/(?:decks(?:\/|$)|memories(?:\/|$)|profile(?:\/|$)|document-edits(?:\/|$)|demo$|public\/decks\/.+\/fork$)/.test(path);
  const key = command ? crypto.randomUUID() : undefined;
  const headers: Record<string, string> = {};
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (key) headers["Idempotency-Key"] = key;
  const send = async (): Promise<T> => {
    const res = await dispatch(path, {
      method,
      credentials: path === "/api/guest/deck" || (guestMode && path.startsWith("/api/search?")) ? "omit" : "same-origin",
      headers,
      body: body !== undefined ? JSON.stringify(body) : undefined,
      signal,
    }).catch((e: unknown) => {
      // A network failure reads as words; a cancelled request stays an abort.
      if (e instanceof DOMException && e.name === "AbortError") throw e;
      throw new ApiError(0, "Couldn't reach Multiverse. Check your connection and try again.");
    });
    const json = res.headers.get("content-type")?.split(";")[0].trim() === "application/json";
    if (!res.ok) {
      const data = json ? await res.json().catch(() => null) : null;
      const message = typeof data?.error === "string" ? browserError(res.status, data.error) : undefined;
      const error = new ApiError(res.status, message ?? statusWords(res.status));
      // After the caller's catch has run, so `shown` says whether it showed this failure.
      if (typeof window !== "undefined") setTimeout(() => window.dispatchEvent(new CustomEvent("api-error", { detail: { status: res.status, message, shown: error.shown } })));
      throw error;
    }
    if (!json) throw new ApiError(res.status, statusWords(500));
    const data = await res.json();
    // The receipt is the original outcome. Refresh a deck composite before
    // displaying it: another actor may have edited it since that outcome.
    if (data?.command?.replayed && data.state?.deck?.id)
      data.state = (await request<{ state: unknown }>("GET", `/api/decks/${data.state.deck.id}`, undefined, signal)).state;
    return data as T;
  };
  try { return await send(); }
  catch (error) {
    // A dropped response can follow a committed write. Retry the same command
    // once with its original identity; HTTP errors already have a clear result
    // (status 0 is the network failure above, not an HTTP answer).
    if (!key || signal?.aborted || (error instanceof ApiError && error.status !== 0) || (error instanceof Error && error.name === "AbortError")) throw error;
    return send();
  }
}


/** A caught failure in plain words for the page: an API error's message
 * (already plain, see `browserError`), otherwise a generic sentence. Code
 * errors never show their own text. */
export function errorWords(error: unknown): string {
  if (error instanceof ApiError) { error.shown = true; return error.message; }
  return "Something went wrong. Try again.";
}

async function gzipBytes(bytes: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer> | null> {
  if (typeof CompressionStream !== "function") return null;
  const stream = new Blob([bytes]).stream().pipeThrough(new CompressionStream("gzip"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

/** Upload a replay payload within both wire and expanded limits, trimming
 * oldest steps if needed. Quiet: failures degrade gracefully without toasts. */
export async function postGzipReplay<T>(
  path: string,
  pack: (startIndex?: number) => { readonly steps: readonly unknown[]; readonly pools: Record<string, readonly unknown[]> } | null,
  limits: { compressed: number; expanded: number; pool: number },
): Promise<{ status: number; data: T | null }> {
  const first = pack(0);
  if (!first || first.steps.length < 2) return { status: 0, data: null };
  const total = first.steps.length;
  const encoder = new TextEncoder();
  let start = 0;
  let body: Uint8Array<ArrayBuffer> | null = null;
  let compressed = false;
  for (let attempt = 0; attempt < 8; attempt++) {
    const candidate = attempt === 0 ? first : pack(start);
    if (!candidate || candidate.steps.length < 2) return { status: 0, data: null };
    const raw = encoder.encode(JSON.stringify(candidate));
    const largest = Math.max(...Object.values(candidate.pools).map(rows => rows.length));
    let ratio = Math.min(limits.expanded / raw.length, limits.pool / largest);
    if (ratio >= 1) {
      const gz = await gzipBytes(raw);
      const chosen = gz ?? raw;
      if (chosen.length <= limits.compressed) {
        body = chosen;
        compressed = gz !== null;
        break;
      }
      ratio = limits.compressed / chosen.length;
    }
    if (start >= total - 2) return { status: 413, data: null };
    const keep = Math.max(2, Math.floor((total - start) * ratio * .88));
    start = Math.min(total - 2, Math.max(start + 1, total - keep));
  }
  if (!body) return { status: 413, data: null };
  try {
    const res = await dispatch(path, {
      method: "POST",
      signal: AbortSignal.timeout(15_000),
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", ...(compressed ? { "Content-Encoding": "gzip" } : {}) },
      body,
    });
    const isJson = res.headers.get("content-type")?.split(";")[0].trim() === "application/json";
    const data = res.ok && isJson ? await res.json().catch(() => null) as T | null : null;
    return { status: res.status, data };
  } catch {
    return { status: 0, data: null };
  }
}
