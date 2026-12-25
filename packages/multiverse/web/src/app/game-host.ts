import type { GameBrowserHost, GameOpening, ReplayLink, StartingLaunch, StashedLaunch } from "@multiverse/game/browser-host";
import { lazy, useCallback, useSyncExternalStore, type ComponentType, type ReactNode } from "react";
import { api, ApiError, type GameLaunchResult, type GameView, type SeatChoice } from "../api/client.ts";
import type { LobbyView } from "../api/lobbies.ts";
import { useQuery } from "../api/useQuery.ts";
import { PHONE_QUERY } from "./breakpoints.ts";
import { href, navigate } from "./routes.ts";
import { cancelDeckImagePrefetch, pauseDeckImagePrefetch, prefetchDeckImages } from "./deck-image-cache.ts";
import { Button, ButtonLink, ConfirmDialog, ErrorLine, ErrorPanel, Loading, Toolbar, useToast } from "../ui/index.ts";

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

// Never pass a shared opening between routes. Both browsers acquire a fresh
// authenticated seat on the game page. Only the way back to Play survives.
export function enterLobbyGame(lobby: LobbyView, account?: number): void {
  const gameId = lobby.game_id;
  if (!gameId) return;
  clearPendingLaunches();
  try {
    sessionStorage.setItem(`play.return.${account}`, JSON.stringify({ lobby: lobby.id, gameId }));
  } catch { /* Back to Play still works without storage. */ }
  navigate({ page: "live-game", gameId }, { replace: true });
}

export function lobbyReturn(account: number | undefined, gameId: string) {
  try {
    const entry = JSON.parse(sessionStorage.getItem(`play.return.${account}`) ?? "null");
    if (entry?.gameId === gameId && /^[0-9a-f]{32}$/.test(entry.lobby)) return String(entry.lobby);
  } catch { /* No return address in this tab. */ }
  return undefined;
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

// Resolve the lazy LiveGamePage module before changing route so React commits
// the live table synchronously instead of triggering Suspense's 300 ms fallback
// throttle on a chunk that is already cached or prefetched.
export interface LiveGameModule {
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
const launchGameWithPause = (format: string, seats: SeatChoice[], requestId: string, server?: string, title?: string) =>
  withImagesPaused(() => api.launchGame(format, seats, requestId, server, title));
/** Plays a game's lineup again; the site knows its decks. */
export const playAgain = (gameId: string, requestId: string) => withImagesPaused(() => api.playAgain(gameId, requestId));

function beginLaunch(format: string, seats: SeatChoice[], requestId: string, server?: string, title?: string, onCreated?: () => void): boolean {
  if (typeof matchMedia === "function" && matchMedia(PHONE_QUERY).matches) return false;
  markStartingCancelled?.();
  const id = ++startingSeq;
  const gen = sessionGen;
  let cancelled = false;
  markStartingCancelled = () => { cancelled = true; };
  void preloadLiveGameModule();
  const promise = launchGameWithPause(format, seats, requestId, server, title);
  // If the user leaves the starting shell before launch completes, refresh
  // Saved games once the server settles so any created open game surfaces.
  void promise.then(
    result => {
      if (gen !== sessionGen || !result.game) return;
      onCreated?.();
      if (cancelled) bumpSavedGames();
    },
    () => {},
  );
  setStartingLaunch({ id, format, seats, server, title, onCreated, requestId, promise });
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
  ApiError, backHref: href({ page: "play" }),
  // Deck-builder serves exact Scryfall card art from this origin.
  cardImages: "/api/card-images",
  warmDeck: prefetchDeckImages,
  // Signed-in token art by creator (deck-builder `deck/tokens.ts`).
  tokenPrintings: "/api/token-printings",
  gameHref: gameId => href({ page: "live-game", gameId }),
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
  takeLaunch,
  navigateBack: () => navigate({ page: "play" }),
  navigatePlaytest: deckId => navigate({ page: "playtest", deckId }),
  navigateReplay: (gameId, cursor) => navigate({ page: "live-game", gameId, replay: cursor }),
  keepBoard: { notNow: async (gameId, fault) => (await keepBoardModule()).notNow(gameId, fault), kept: async (gameId, deckId) => (await keepBoardModule()).kept(gameId, deckId), Dialog: lazy(keepBoardModule) },
  useSavedGames: () => {
    const version = useSyncExternalStore(subscribeSavedGames, () => savedGamesVersion, () => 0);
    return useQuery(() => api.listGames(), [version]);
  },
  ui: { Button, ButtonLink, ErrorLine, ErrorPanel, useErrorToast, Loading, Toolbar, ConfirmDialog },
};
