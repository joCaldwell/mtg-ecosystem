import type { GameBrowserHost, GameOpening } from "@multiverse/game/browser-host";
import { useCallback, type ComponentType, type ReactNode } from "react";
import { api, ApiError } from "../api/client.ts";
import { useQuery } from "../api/useQuery.ts";
import { href, navigate } from "./routes.ts";
import { cancelDeckImagePrefetch, pauseDeckImagePrefetch } from "./deck-image-cache.ts";
import { Button, ButtonLink, ConfirmDialog, ErrorLine, ErrorPanel, Loading, useToast } from "../ui/index.ts";

/** Ephemeral in-memory handoff for one launch/resume opening bundle (never URL,
 * history.state, Web Storage, or logs; docs/game-client.md). */
let pendingOpening: { gameId: string; opening: GameOpening; timer: ReturnType<typeof setTimeout> } | null = null;
export function clearPendingOpenings(): void {
  if (pendingOpening) { clearTimeout(pendingOpening.timer); pendingOpening = null; }
}
function stashOpening(gameId: string, opening: GameOpening): void {
  clearPendingOpenings();
  const timer = setTimeout(clearPendingOpenings, 60_000);
  pendingOpening = { gameId, opening, timer };
}
function takeOpening(gameId: string): GameOpening | undefined {
  if (!pendingOpening || pendingOpening.gameId !== gameId) return undefined;
  const { opening } = pendingOpening;
  clearPendingOpenings();
  return opening;
}

// Resolve the lazy LiveGamePage module before changing route so React commits
// the live table synchronously instead of triggering Suspense's 300 ms fallback
// throttle on a chunk that is already cached or prefetched.
type LiveGameComponent = ComponentType<{ gameId: string }>;
let liveGamePage: LiveGameComponent | null = null;
let liveGameLoader: (() => Promise<{ LiveGamePage: LiveGameComponent }>) | null = null;
let liveGamePreload: Promise<LiveGameComponent | null> | null = null;
export function registerLiveGameLoader(loader: () => Promise<{ LiveGamePage: LiveGameComponent }>): void {
  liveGameLoader = loader;
}
export function loadedLiveGamePage(): LiveGameComponent | null { return liveGamePage; }
export function markLiveGamePage(page: LiveGameComponent): void { liveGamePage = page; }
/** Fetch and resolve the lazy LiveGamePage chunk ahead of navigation (e.g. while
 * the start screen is idle) so clicking Start never waits for chunk download or
 * evaluation, nor trips React Suspense's fallback throttle. */
export function preloadLiveGamePage(): Promise<LiveGameComponent | null> {
  if (liveGamePage) return Promise.resolve(liveGamePage);
  if (!liveGameLoader) return Promise.resolve(null);
  if (!liveGamePreload) {
    liveGamePreload = liveGameLoader().then(
      m => { liveGamePage = m.LiveGamePage; return liveGamePage; },
      () => { liveGamePreload = null; return null; },
    );
  }
  return liveGamePreload;
}

function useErrorToast(durationMs?: number) {
  const { toast } = useToast();
  return useCallback((message: ReactNode, action?: { label: string; onAction(): void }) => {
    toast(message, { tone: "error", ...(action ? { action } : {}), ...(durationMs === undefined ? {} : { duration: durationMs }) });
  }, [toast, durationMs]);
}

export const gameBrowserHost: GameBrowserHost = {
  api: {
    ...api,
    launchGame: async (seats, requestId, server) => {
      const release = pauseDeckImagePrefetch();
      try {
        const result = await api.launchGame(seats, requestId, server);
        if (result.admission.state === "supported" && result.admission.launch_ready && result.game?.state === "active") cancelDeckImagePrefetch();
        return result;
      } finally {
        release();
      }
    },
    resumeGame: async id => {
      const release = pauseDeckImagePrefetch();
      try {
        const result = await api.resumeGame(id);
        if (result.admission.state === "supported" && result.admission.launch_ready && result.game?.state === "active") cancelDeckImagePrefetch();
        return result;
      } finally {
        release();
      }
    },
  },
  ApiError, backHref: href({ page: "play" }),
  // Deck-builder serves exact Scryfall card art from this origin.
  cardImages: "/api/card-images",
  // Signed-in token art by creator (deck-builder `deck/tokens.ts`).
  tokenPrintings: "/api/token-printings",
  gameHref: gameId => href({ page: "live-game", gameId }),
  navigateGame: (gameId, opening) => {
    cancelDeckImagePrefetch();
    if (opening) stashOpening(gameId, opening); else clearPendingOpenings();
    if (!liveGamePage && liveGameLoader) {
      void preloadLiveGamePage().finally(() => navigate({ page: "live-game", gameId }));
      return;
    }
    navigate({ page: "live-game", gameId });
  },
  takeOpening,
  navigateBack: () => navigate({ page: "play" }),
  useSavedGames: () => useQuery(() => api.listGames(), []),
  ui: { Button, ButtonLink, ErrorLine, ErrorPanel, useErrorToast, Loading, ConfirmDialog },
};
