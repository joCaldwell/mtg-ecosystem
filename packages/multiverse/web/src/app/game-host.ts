import type { GameBrowserHost } from "@multiverse/game/browser-host";
import { api, ApiError } from "../api/client.ts";
import { useQuery } from "../api/useQuery.ts";
import { href, navigate } from "./routes.ts";
import { Button, ButtonLink, ConfirmDialog, ErrorNote, Loading } from "../ui/index.ts";
export const gameBrowserHost: GameBrowserHost = {
  api, ApiError, backHref: href({ page: "play" }),
  // Deck-builder serves exact Scryfall card art from this origin.
  cardImages: "/api/card-images",
  gameHref: gameId => href({ page: "live-game", gameId }),
  navigateGame: gameId => navigate({ page: "live-game", gameId }),
  navigateBack: () => navigate({ page: "play" }),
  useSavedGames: () => useQuery(() => api.listGames(), []),
  ui: { Button, ButtonLink, ErrorNote, Loading, ConfirmDialog },
};
