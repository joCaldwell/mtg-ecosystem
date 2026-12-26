// The route table (contract §11). Path routes, so a shared deck has a real URL
// whose link preview the server fills in, and every link in the UI is built
// with href(): a path changes here and nowhere else. The server answers these
// paths with index.html and nothing else.

import { useEffect, useLayoutEffect, useState } from "react";

export type PageName = "home" | "decks" | "browse" | "playgroups" | "inbox" | "memories" | "activity" | "settings" | "moderation" | "design";
/** Play and server management share a single deck selection and host. */
/** `format` goes with a precon, which several formats can play. */
export interface PlaySelection { deckId?: number; precon?: number; format?: string; server?: string }
export type Route =
  | { page: Exclude<PageName, "inbox"> }
  | { page: "inbox"; entry?: string }
  | { page: "deck"; deckId: number; importing?: boolean }
  /** Every change waiting on the deck, kept or skipped and applied at once. */
  | { page: "review"; deckId: number }
  | { page: "playtest"; deckId: number }
  | ({ page: "play"; lobby?: string; recap?: string; noReplay?: boolean } & PlaySelection)
  | { page: "live-game"; gameId: string; replay?: string | number }
  | ({ page: "servers" } & PlaySelection)
  | ({ page: "server-connect" } & PlaySelection)
  | { page: "playgroup"; id: number }
  /** An invite link (contract §18.8): public, like a shared deck. */
  | { page: "join"; code: string; game?: true }
  /** `comments` opens the deck page on its Comments tab (an Inbox comment links there). */
  | { page: "shared"; slug: string; comments?: boolean }
  | { page: "user"; handle: string }
  | { page: "privacy" | "terms" | "login" | "signup" }
  | { page: "missing" };

/** A path segment, or null when its escapes are malformed ("%E0%A4%A"). */
function segment(raw: string): string | null {
  try { return decodeURIComponent(raw); } catch { return null; }
}

export function parseRoute(pathname: string, search = ""): Route {
  const path = pathname.replace(/\/+$/, "") || "/";
  if (path === "/") return { page: "home" };
  if (path === "/play" || path === "/servers" || path === "/servers/connect") {
    const params = new URLSearchParams(search), selected = params.get("deck") ?? params.get("precon"), server = params.get("server");
    const recap = path === "/play" ? params.get("recap") : null, replay = path === "/play" ? params.get("replay") : null;
    if (params.has("deck") && params.has("precon")) return { page: "missing" };
    if (selected !== null && (!/^[1-9]\d*$/.test(selected) || !Number.isSafeInteger(Number(selected)))) return { page: "missing" };
    if (server !== null && !/^(?:[a-f0-9]{32}|site)$/.test(server)) return { page: "missing" };
    if (recap !== null && !/^[a-f0-9]{32}$/.test(recap)) return { page: "missing" };
    if (replay !== null && (recap === null || replay !== "missing")) return { page: "missing" };
    const page = path === "/play" ? "play" : path === "/servers" ? "servers" : "server-connect";
    const selection = selected === null ? {} : params.has("precon") ? { precon: Number(selected), ...(params.has("format") ? { format: params.get("format")! } : {}) } : { deckId: Number(selected) };
    return { page, ...selection, ...(server === null ? {} : { server }), ...(recap === null ? {} : { recap }), ...(replay === "missing" ? { noReplay: true } : {}) };
  }
  const invite = path.match(/^\/play\/([0-9A-Za-z]{12})$/);
  if (invite) return { page: "join", game: true, code: invite[1] };
  const lobby = path.match(/^\/play\/lobbies\/([a-f0-9]{32})$/);
  if (lobby) return { page: "play", lobby: lobby[1] };
  const liveGame = path.match(/^\/play\/games\/([a-f0-9]{32})$/);
  if (liveGame) {
    const params = new URLSearchParams(search);
    const replayParam = params.get("replay"), cursor = params.get("replayCursor");
    if (cursor !== null) return replayParam === null && /^[1-9]\d{0,19}$/.test(cursor)
      ? { page: "live-game", gameId: liveGame[1], replay: cursor } : { page: "missing" };
    if (replayParam === null) return { page: "live-game", gameId: liveGame[1] };
    if (replayParam === "start") return { page: "live-game", gameId: liveGame[1], replay: "start" };
    if (/^(?:0|[1-9]\d{0,4})$/.test(replayParam) && Number(replayParam) <= 10_000) return { page: "live-game", gameId: liveGame[1], replay: Number(replayParam) };
    return { page: "missing" };
  }
  const playtest = path.match(/^\/deck\/(-?[1-9]\d*)\/playtest$/);
  if (playtest) return { page: "playtest", deckId: Number(playtest[1]) };
  const group = path.match(/^\/playgroups\/([1-9]\d{0,14})$/);
  if (group) return { page: "playgroup", id: Number(group[1]) };
  const join = path.match(/^\/join\/([0-9A-Za-z]{12})$/);
  if (join) return { page: "join", code: join[1] };
  const review = path.match(/^\/deck\/(\d+)\/review$/);
  if (review) return { page: "review", deckId: Number(review[1]) };
  const deck = path.match(/^\/deck\/(-?[1-9]\d*)$/);
  if (deck) return { page: "deck", deckId: Number(deck[1]), ...(new URLSearchParams(search).get("import") === "1" ? { importing: true } : {}) };
  if (path === "/inbox") {
    const entry = new URLSearchParams(search).get("entry");
    return { page: "inbox", ...(entry && /^(changes|edit|invite|mention|comment)-[1-9]\d*$/.test(entry) ? { entry } : {}) };
  }
  // Both public paths share decoding and malformed-escape handling.
  const shared = path.match(/^\/([du])\/([^/]+)$/);
  if (shared) {
    const value = segment(shared[2]);
    if (value != null) return shared[1] === "d"
      ? { page: "shared", slug: value, ...(new URLSearchParams(search).get("tab") === "comments" ? { comments: true } : {}) }
      : { page: "user", handle: value };
  }
  const page = path.match(/^\/(decks|browse|playgroups|inbox|memories|activity|settings|moderation|design|login|signup|privacy|terms)$/)?.[1];
  return { page: (page ?? "missing") as PageName | "login" | "signup" | "privacy" | "terms" | "missing" };
}

export function href(route: Route): string {
  switch (route.page) {
    case "home": return "/";
    case "decks": return "/decks";
    case "server-connect":
    case "servers":
    case "play": {
      if (route.page === "play" && route.lobby) return `/play/lobbies/${route.lobby}`;
      const params = new URLSearchParams();
      if (route.precon !== undefined) {
        params.set("precon", String(route.precon));
        if (route.format) params.set("format", route.format);
      }
      else if (route.deckId !== undefined) params.set("deck", String(route.deckId));
      if (route.server) params.set("server", route.server);
      if (route.page === "play" && route.recap) {
        params.set("recap", route.recap);
        if (route.noReplay) params.set("replay", "missing");
      }
      const query = params.toString();
      return `/${route.page === "server-connect" ? "servers/connect" : route.page}${query ? `?${query}` : ""}`;
    }
    case "deck": return `/deck/${route.deckId}${route.importing ? "?import=1" : ""}`;
    case "review": return `/deck/${route.deckId}/review`;
    case "inbox": return `/inbox${route.entry ? `?${new URLSearchParams({ entry: route.entry })}` : ""}`;
    case "live-game": {
      const path = `/play/games/${route.gameId}`;
      if (route.replay === undefined) return path;
      const key = typeof route.replay === "string" && route.replay !== "start" ? "replayCursor" : "replay";
      return `${path}?${key}=${route.replay}`;
    }
    case "playtest": return `/deck/${route.deckId}/playtest`;
    case "playgroup": return `/playgroups/${route.id}`;
    case "join": return `/${route.game ? "play" : "join"}/${route.code}`;
    case "shared": return `/d/${encodeURIComponent(route.slug)}${route.comments ? "?tab=comments" : ""}`;
    case "user": return `/u/${encodeURIComponent(route.handle)}`;
    case "missing": return "/";
    default: return `/${route.page}`;
  }
}

/** Pages anyone may read, signed in or not (§18.5, §18.6). Shared pages
 *  render without the signed-in app around them; Browse is in it when signed in. */
export function isPublicRoute(route: Route): boolean {
  return route.page === "shared" || route.page === "user" || route.page === "browse" || route.page === "join";
}

/** Where sign-in returns to: a same-origin path only (one leading "/", no
 *  scheme, no "//" or "/\\" host), else Home. Never an open redirect. */
export function safeNext(next: string | null | undefined): string {
  const local = /^\/(?![/\\])/;
  if (!next || !local.test(next) || /[\u0000-\u001f\\]/.test(next)) return "/";
  try {
    const url = new URL(next, "https://same.invalid");
    const path = `${url.pathname}${url.search}${url.hash}`;
    // Checked again after normalisation: "/.//evil" becomes "//evil".
    return url.origin === "https://same.invalid" && local.test(path) ? path : "/";
  } catch { return "/"; }
}

/** The sign-in pop-up is asked for by event, so any page can open it without
 *  loading it; SignedOut.tsx's host shows the open request's title. */
export const SIGN_IN = "app:sign-in";
export const signInRequest: { title: string | null } = { title: null };
/** Opens the sign-in pop-up over the current page; `title` says why. */
export function requestSignIn(title = "Sign in"): void {
  signInRequest.title = title;
  window.dispatchEvent(new Event(SIGN_IN));
}

const CHANGE = "app:navigate";
/** The app's own title, which a shared page restores when it is left. */
export const APP_TITLE = "Multiverse";

// Phones and shared pages scroll the window, and going back refetches before
// the list exists, so the browser cannot restore the position itself. Each
// history entry has a key; its position is recorded when it is left — by a
// link, or by Back/Forward, when popstate fires while the window still shows
// the page being left — and kept both in memory and in the entry's state
// (for after a reload). useScrollRestore puts it back once the data renders.
let pendingScroll: number | null = null;
const positions = new Map<string, number>();
let currentKey = "";
const newKey = () => Math.random().toString(36).slice(2, 10);
function rememberScroll(): void {
  if (currentKey) positions.set(currentKey, window.scrollY);
  try { history.replaceState({ ...(history.state ?? {}), key: currentKey, scrollY: window.scrollY }, ""); }
  catch { /* a browser's rate limit on replaceState: the in-memory position stands */ }
}

function go(to: string, replace = false): void {
  rememberScroll();
  pendingScroll = null;
  if (to !== location.pathname + location.search + location.hash) {
    if (!replace) currentKey = newKey();
    history[replace ? "replaceState" : "pushState"]({ key: currentKey }, "", to);
  }
  window.dispatchEvent(new Event(CHANGE));
  window.scrollTo?.(0, 0);
}

/** `hash` names a section of the page, such as Settings' "connections". */
export function navigate(route: Route, opts: { replace?: boolean; hash?: string } = {}): void {
  go(`${href(route)}${opts.hash ? `#${opts.hash}` : ""}`, opts.replace);
}

/** Call with true once the screen's data is on the page (review S13). */
export function useScrollRestore(ready: boolean): void {
  // A layout effect: the rows are in the DOM and nothing has painted at the
  // top yet. (No requestAnimationFrame: it never fires in a background tab.)
  useLayoutEffect(() => {
    if (!ready || pendingScroll == null) return;
    const y = pendingScroll;
    pendingScroll = null;
    window.scrollTo(0, y);
  }, [ready]);
}

// Same-origin links navigate in place. A modified click, a new tab, a
// download or a link to another origin is left to the browser.
function onLinkClick(e: MouseEvent): void {
  if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
  const a = (e.target as Element | null)?.closest?.("a[href]") as HTMLAnchorElement | null;
  if (!a || (a.target && a.target !== "_self") || a.hasAttribute("download")) return;
  const url = new URL(a.href, location.href);
  // Only the app's own pages; the API, MCP, metadata and built files belong to the server.
  if (url.origin !== location.origin || /^\/(api|mcp|\.well-known|assets)(\/|$)/.test(url.pathname)) return;
  // Same-origin documents and downloads outside the route table retain their
  // native behavior too (including server redirects and 404 responses).
  if (a.relList.contains("external") || parseRoute(url.pathname, url.search).page === "missing") return;
  // Settings hashes select panels. Other same-page anchors scroll natively.
  if (url.pathname === location.pathname && url.search === location.search && url.hash && url.pathname !== href({ page: "settings" })) return;
  e.preventDefault();
  go(url.pathname + url.search + url.hash);
}

export function useRoute(): Route {
  const [route, setRoute] = useState<Route>(() => parseRoute(location.pathname, location.search));
  useEffect(() => {
    if ("scrollRestoration" in history) history.scrollRestoration = "manual";
    currentKey = typeof history.state?.key === "string" ? history.state.key : newKey();
    try { history.replaceState({ ...(history.state ?? {}), key: currentKey }, ""); } catch { /* keep going without */ }
    // Also kept in the entry's state while scrolling (for a reload), at most
    // every 400 ms: Safari refuses more than 100 replaceState calls in 30 s.
    let savedAt = 0;
    const onScroll = () => {
      const now = Date.now();
      if (now - savedAt >= 400) { savedAt = now; rememberScroll(); }
    };
    window.addEventListener("scroll", onScroll, { passive: true });
    const back = () => {
      // The window still shows the page being left: record it under its own key.
      positions.set(currentKey, window.scrollY);
      currentKey = typeof history.state?.key === "string" ? history.state.key : newKey();
      pendingScroll = positions.get(currentKey) ?? (typeof history.state?.scrollY === "number" ? history.state.scrollY : 0);
      update();
    };
    const update = () => setRoute(parseRoute(location.pathname, location.search));

    window.addEventListener("popstate", back);
    window.addEventListener(CHANGE, update);
    document.addEventListener("click", onLinkClick);
    return () => {
      window.removeEventListener("popstate", back);
      window.removeEventListener("scroll", onScroll);
      window.removeEventListener(CHANGE, update);
      document.removeEventListener("click", onLinkClick);
    };
  }, []);
  return route;
}
