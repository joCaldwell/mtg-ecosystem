import { SavedGames as GameSavedGames } from "@multiverse/game/saved-games";
import type { ReactNode } from "react";
import { gameBrowserHost } from "../../app/game-host.ts";

export function SavedGames({ query, decks, loading }: { query: ReturnType<typeof gameBrowserHost.useSavedGames>; decks: ReadonlyMap<number, { name: string; thumbnail: ReactNode }> | null; loading: boolean }) {
  return <GameSavedGames host={gameBrowserHost} query={query} decks={decks} decksLoading={loading} />;
}
