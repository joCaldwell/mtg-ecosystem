import type { GameBrowserHost, GameOpening } from "@multiverse/game/browser-host";
import { useCallback, type ReactNode } from "react";
import { api, ApiError } from "../api/client.ts";
import { useQuery } from "../api/useQuery.ts";
import { href, navigate } from "./routes.ts";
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

function useErrorToast() {
  const { toast } = useToast();
  return useCallback((message: ReactNode, action?: { label: string; onAction(): void }) => { toast(message, { tone: "error", ...(action ? { action } : {}) }); }, [toast]);
}

export const gameBrowserHost: GameBrowserHost = {
  api, ApiError, backHref: href({ page: "play" }),
  // Deck-builder serves exact Scryfall card art from this origin.
  cardImages: "/api/card-images",
  // Signed-in token art by creator (deck-builder `deck/tokens.ts`).
  tokenPrintings: "/api/token-printings",
  gameHref: gameId => href({ page: "live-game", gameId }),
  navigateGame: (gameId, opening) => { if (opening) stashOpening(gameId, opening); else clearPendingOpenings(); navigate({ page: "live-game", gameId }); },
  takeOpening,
  navigateBack: () => navigate({ page: "play" }),
  useSavedGames: () => useQuery(() => api.listGames(), []),
  ui: { Button, ButtonLink, ErrorLine, ErrorPanel, useErrorToast, Loading, ConfirmDialog },
};
