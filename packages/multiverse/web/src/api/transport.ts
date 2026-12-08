let dispatch: typeof fetch = (input, init) => globalThis.fetch(input, init);

/** The lazy live-game route installs its scheduler into the shared transport. */
export function setGameRequestDispatch(send: typeof fetch) {
  dispatch = send;
}

// One HTTP boundary, shared by the small reader client and the editor.
// The server's errors also serve agents over MCP, so some name IDs, fields or
// enums. The page shows only plain words: those become a sentence per status.
const TECHNICAL = /\b[a-z]+_[a-z_]+\b|\b(?:IDs?|ids?)\b|not found|not configured|\b(?:memory|edit|proposal|token|slot|tag|game|server|item|card|deck) \d+\b|[<>]=|must be (?:an array|a boolean|true or false|')|\n|#\d+|revision \d+|idempotency|\bHTTP\b|\b(?:GET|POST|PUT|PATCH|DELETE) \//;
function statusWords(status: number): string {
  if (status === 401) return "You're signed out. Sign in again to continue.";
  if (status === 403) return "Your account can't do that here.";
  if (status === 404) return "This is no longer here. It may have been deleted.";
  if (status === 409) return "This changed since you opened it. Reload and try again.";
  if (status === 429) return "Too many requests at once. Wait a moment and try again.";
  if (status >= 500) return "Something went wrong on our side. Try again in a moment.";
  return "That didn't go through. Check what you entered and try again.";
}
function browserError(status: number, error: string): string {
  if (status === 409 && /^Deck revision changed: expected \d+, current \d+\. Read the deck again\.$/.test(error))
    return "The deck changed. Open the current deck and try again.";
  if (status === 409 && /^The deck is now at revision \d+; re-read it and assess that revision\. Nothing was recorded\.$/.test(error))
    return "The deck changed. Review the current deck and try the assessment again.";
  return TECHNICAL.test(error) ? statusWords(status) : error;
}
export class ApiError extends Error {
  status: number;
  error: string;
  constructor(status: number, error: string) { super(error); this.status = status; this.error = error; }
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
      credentials: "same-origin",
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
      if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent("api-error", { detail: { status: res.status, retryAfter: Number(res.headers.get("Retry-After") ?? 60), message } }));
      throw new ApiError(res.status, message ?? statusWords(res.status));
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
  return error instanceof ApiError ? error.message : "Something went wrong. Try again.";
}
