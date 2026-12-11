import type { GameBrowserHost } from "@multiverse/game/browser-host";
import { useCallback, type ReactNode } from "react";
import { api, ApiError } from "../api/client.ts";
import { useQuery } from "../api/useQuery.ts";
import { href, navigate } from "./routes.ts";
import { Button, ButtonLink, ConfirmDialog, ErrorLine, ErrorPanel, Loading, Select, useToast } from "../ui/index.ts";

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
  navigateGame: gameId => navigate({ page: "live-game", gameId }),
  navigateBack: () => navigate({ page: "play" }),
  useSavedGames: () => useQuery(() => api.listGames(), []),
  ui: { Button, ButtonLink, ErrorLine, ErrorPanel, useErrorToast, Loading, ConfirmDialog, Select },
};
