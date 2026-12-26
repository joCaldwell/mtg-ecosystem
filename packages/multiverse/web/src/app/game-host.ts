import type { GameBrowserHost, GameOpening, ReplayLink, StartingLaunch, StashedLaunch } from "@multiverse/game/browser-host";
import { lazy, useCallback, useSyncExternalStore, type ComponentType, type ReactNode } from "react";
import { api, ApiError, type GameLaunchResult, type GameView, type LaunchRequest } from "../api/client.ts";
import type { LobbyView } from "../api/lobbies.ts";
import { useLobbyRematch } from "./useLobbyRematch.ts";
import { useQuery } from "../api/useQuery.ts";
import { PHONE_QUERY } from "./breakpoints.ts";
import { href, navigate } from "./routes.ts";
import { cancelDeckImagePrefetch, pauseDeckImagePrefetch, prefetchDeckImages } from "./deck-image-cache.ts";
import { Button, ConfirmDialog, ErrorLine, ErrorPanel, Loading, Toolbar, useToast } from "../ui/index.ts";

export type { ReplayLink };

/** Ephemeral in-memory handoff for one launch/resume bundle (never URL,
 * history.state, Web Storage, or logs; docs/game-client.md). */
let pendingLaunch: { gameId: string; launch: StashedLaunch; timer: ReturnType<typeof setTimeout> } | null = null;
let sessionGen = 0;
export function clearPendingLaunches(): void {
  if (pendingLaunch) { clearTimeout(pendingLaunch.timer); pendingLaunch = null; }
}
export function clearSessionGameState(): void {
  sessionGen++;
  liveGameModule?.forgetRecording();
  clearPendingLaunches();
  cancelStartingLaunch();
}
function stashLaunch(gameId: string, launch: StashedLaunch): void {
  clearPendingLaunches();
  const timer = setTimeout(clearPendingLaunches, 60_000);
  pendingLaunch = { gameId, launch, timer };
}
function takeLaunch(gameId: string): StashedLaunch | undefined {
  if (!pendingLaunch || pendingLaunch.gameId !== gameId) return undefined;
  const { launch } = pendingLaunch;
  clearPendingLaunches();
  return launch;
}

// Both browsers acquire a fresh authenticated seat on the game page.
export function enterLobbyGame(lobby: LobbyView): void {
  if (!lobby.game_id) return;
  clearPendingLaunches();
  navigate({ page: "live-game", gameId: lobby.game_id }, { replace: true });
}

// Saved-games refresh signal when a background or conflicted launch resolves.
let savedGamesVersion = 0;
const savedGamesListeners = new Set<() => void>();
function bumpSavedGames(): void {
  savedGamesVersion++;
  for (const listener of savedGamesListeners) listener();
}
function subscribeSavedGames(listener: () => void): () => void {
  savedGamesListeners.add(listener);
  return () => { savedGamesListeners.delete(listener); };
}

// Ephemeral in-memory starting-launch state so clicking Start immediately shows
// the fixed-layout table shell while `POST /api/games` runs.
let startingLaunch: StartingLaunch | null = null;
let markStartingCancelled: (() => void) | null = null;
let startingSeq = 0;
const startingListeners = new Set<() => void>();
function setStartingLaunch(next: StartingLaunch | null): void {
  startingLaunch = next;
  for (const listener of startingListeners) listener();
}
function subscribeStartingLaunch(listener: () => void): () => void {
  startingListeners.add(listener);
  return () => { startingListeners.delete(listener); };
}
export function useStartingLaunch(): StartingLaunch | null {
  return useSyncExternalStore(subscribeStartingLaunch, () => startingLaunch, () => null);
}
export function cancelStartingLaunch(): void {
  markStartingCancelled?.();
  markStartingCancelled = null;
  if (startingLaunch) setStartingLaunch(null);
}
export function finishStartingLaunchOnConflict(): void {
  markStartingCancelled = null;
  setStartingLaunch(null);
  bumpSavedGames();
}

/** The match whose next step Play is to ask for as it opens; the site keeps the match itself. */
let matchToContinue: string | null = null;
const matchListeners = new Set<() => void>();
export function continueMatch(id: string | null): void {
  matchToContinue = id;
  for (const listener of matchListeners) listener();
}
function subscribeMatch(listener: () => void): () => void {
  matchListeners.add(listener);
  return () => { matchListeners.delete(listener); };
}
export function useMatchToContinue(): string | null {
  return useSyncExternalStore(subscribeMatch, () => matchToContinue, () => null);
}

// Resolve the lazy LiveGamePage module before changing route so React commits
// the live table synchronously instead of triggering Suspense's 300 ms fallback
// throttle on a chunk that is already cached or prefetched.
export interface LiveGameModule {
  forgetRecording(): void;
  LiveGamePage: ComponentType<{ gameId: string; replay?: string | number }>;
  LiveGameStarting: ComponentType<{ launch: StartingLaunch }>;
}
let liveGameModule: LiveGameModule | null = null;
let liveGameLoader: (() => Promise<LiveGameModule>) | null = null;
let liveGamePreload: Promise<LiveGameModule | null> | null = null;
export function registerLiveGameLoader(loader: () => Promise<LiveGameModule>): void {
  liveGameLoader = loader;
}
export function loadedLiveGameModule(): LiveGameModule | null { return liveGameModule; }
export function markLiveGameModule(mod: LiveGameModule): void { liveGameModule = mod; }
/** Fetch and resolve the lazy live-game chunk ahead of navigation (e.g. while
 * the start screen is idle) so clicking Start never waits for chunk download or
 * evaluation, nor trips React Suspense's fallback throttle. */
export function preloadLiveGameModule(): Promise<LiveGameModule | null> {
  if (liveGameModule) return Promise.resolve(liveGameModule);
  if (!liveGameLoader) return Promise.resolve(null);
  if (!liveGamePreload) {
    liveGamePreload = liveGameLoader().then(
      mod => { liveGameModule = mod; return mod; },
      () => { liveGamePreload = null; return null; },
    );
  }
  return liveGamePreload;
}

/** Starts or resumes a game while deck pictures hold still, and drops them once it runs. */
async function withImagesPaused(start: () => Promise<GameLaunchResult>) {
  const release = pauseDeckImagePrefetch();
  try {
    const result = await start();
    if (result.admission.state === "supported" && result.admission.launch_ready && result.game?.state === "active") cancelDeckImagePrefetch();
    return result;
  } finally {
    release();
  }
}
/** The site closes an open match when something else starts, so a page that has
 * not heard of one, begun in another tab, asks first. A retry asks too: the
 * match it finds may be the one its lost answer began, to be continued on Play. */
async function unlessMatchOpen(): Promise<void> {
  if (!(await api.openMatch()).match?.next) return;
  bumpSavedGames();
  throw new ApiError(409, "You have a match open. Continue or end it on Play first.");
}
const launchGameWithPause = (request: LaunchRequest) => withImagesPaused(async () => { await unlessMatchOpen(); return api.launchGame(request); });
/** The next game of a match, or its first once its player chose who starts. */
export const nextMatchGame = (...next: Parameters<typeof api.nextMatchGame>) => withImagesPaused(() => api.nextMatchGame(...next));
/** Plays a game's lineup, or its whole match, again; the site knows its decks. */
export const playAgain = (gameId: string, requestId: string) => withImagesPaused(async () => { await unlessMatchOpen(); return api.playAgain(gameId, requestId); });

function beginLaunch(request: LaunchRequest, onCreated?: () => void): boolean {
  if (typeof matchMedia === "function" && matchMedia(PHONE_QUERY).matches) return false;
  markStartingCancelled?.();
  const id = ++startingSeq;
  const gen = sessionGen;
  let cancelled = false;
  markStartingCancelled = () => { cancelled = true; };
  void preloadLiveGameModule();
  const promise = launchGameWithPause(request);
  // If the user leaves the starting shell before launch completes, refresh
  // Saved games once the server settles so any created open game surfaces.
  void promise.then(
    result => {
      if (gen !== sessionGen || !(result.game || result.match)) return;
      onCreated?.();
      if (cancelled) bumpSavedGames();
    },
    () => {},
  );
  setStartingLaunch({ ...request, id, onCreated, promise });
  return true;
}

function useErrorToast(durationMs?: number) {
  const { toast } = useToast();
  return useCallback((message: ReactNode, action?: { label: string; onAction(): void }) => {
    toast(message, { tone: "error", ...(action ? { action } : {}), ...(durationMs === undefined ? {} : { duration: durationMs }) });
  }, [toast, durationMs]);
}

export function navigateReplay(gameId: string, round?: number): void {
  cancelDeckImagePrefetch();
  clearPendingLaunches();
  markStartingCancelled = null;
  const go = () => navigate({ page: "live-game", gameId, replay: round ?? "start" });
  if (!liveGameModule && liveGameLoader) {
    void preloadLiveGameModule().finally(go);
    return;
  }
  go();
}

const keepBoardModule = () => import("../features/playtest/KeepBoard.tsx");
export const gameBrowserHost: GameBrowserHost = {
  api: {
    ...api,
    launchGame: launchGameWithPause,
    resumeGame: id => withImagesPaused(() => api.resumeGame(id)),
  },
  ApiError,
  // Deck-builder serves exact Scryfall card art from this origin.
  cardImages: "/api/card-images",
  warmDeck: prefetchDeckImages,
  // Signed-in token art by creator (deck-builder `deck/tokens.ts`).
  tokenPrintings: "/api/token-printings",
  beginLaunch,
  navigateGame: (gameId: string, opening?: GameOpening, game?: GameView, hand?: readonly string[]) => {
    cancelDeckImagePrefetch();
    if (!game?.shared && (opening || game)) stashLaunch(gameId, { ...(opening ? { opening } : {}), ...(game ? { game } : {}), hand });
    else clearPendingLaunches();
    markStartingCancelled = null;
    // Leave `startingLaunch` intact until the route commit leaves `/play`
    // (SignedIn clears it in its route effect), so useSyncExternalStore never
    // commits an intermediate `/play` render that remounts PlayPage.
    const go = () => navigate({ page: "live-game", gameId });
    if (!liveGameModule && liveGameLoader) {
      void preloadLiveGameModule().finally(go);
      return;
    }
    go();
  },
  navigateMatch: match => {
    continueMatch(match.id);
    finishStartingLaunchOnConflict();
    navigate({ page: "play" });
  },
  takeLaunch,
  useBackToPlay(lobbyId, finishedGame, beforeRematch) {
    const rematch = useLobbyRematch(lobbyId, finishedGame, "table", beforeRematch);
    // A finished game retains its lobby ID even after the host closes the lobby.
    const lobby = finishedGame && !rematch ? undefined : lobbyId;
    const route = { page: "play" as const, lobby };
    return { rematch, label: lobby ? "Back to lobby" : "Back to Play",
      href: href(route) + (lobby ? "#back" : ""), go: () => navigate(route, lobby ? { hash: "back" } : {}) };
  },
  navigateRecap: (gameId, opts) => navigate({ page: "play", recap: gameId, ...(opts?.noReplay ? { noReplay: true } : {}) }, opts?.replace ? { replace: true } : {}),
  navigatePlaytest: deckId => navigate({ page: "playtest", deckId }),
  navigateReplay: (gameId, cursor, opts) => navigate({ page: "live-game", gameId, replay: cursor }, opts),
  keepBoard: { notNow: async (gameId, fault) => (await keepBoardModule()).notNow(gameId, fault), kept: async (gameId, deckId) => (await keepBoardModule()).kept(gameId, deckId), Dialog: lazy(keepBoardModule) },
  useSavedGames: () => {
    const version = useSyncExternalStore(subscribeSavedGames, () => savedGamesVersion, () => 0);
    return useQuery(() => api.listGames(), [version]);
  },
  ui: { Button, ErrorLine, ErrorPanel, useErrorToast, Loading, Toolbar, ConfirmDialog },
};
