import { GameLaunch as GameGameLaunch, OpenGame as GameOpenGame } from "@multiverse/game/launch";
export { openGame } from "@multiverse/game/launch";
import type { GameRecord } from "../../api/client.ts";
import type { ReactNode } from "react";
import { gameBrowserHost } from "../../app/game-host.ts";
export function GameLaunch({ deckId, revision, decks, server, onLaunching, onConflict }: { deckId: number; revision: number; decks: ReadonlyArray<{ id: number; name: string; revision: number }>; server?: string; onLaunching?(launching: boolean): void; onConflict?(): void }) {
  return <GameGameLaunch host={gameBrowserHost} deckId={deckId} revision={revision} decks={decks} server={server} onLaunching={onLaunching} onConflict={onConflict} />;
}
export function OpenGame({ game, deck, onChanged }: { game: GameRecord; deck?: { name: string; thumbnail: ReactNode } | null; onChanged(): void }) {
  return <GameOpenGame host={gameBrowserHost} game={game} deck={deck} onChanged={onChanged} />;
}
