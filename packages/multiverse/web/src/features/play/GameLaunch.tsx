import { GameLaunch as GameGameLaunch } from "@multiverse/game/launch";
import { gameBrowserHost } from "../../app/game-host.ts";
export function GameLaunch({ deckId, revision, server, onLaunching }: { deckId: number; revision: number; server?: string; onLaunching?(launching: boolean): void }) {
  return <GameGameLaunch host={gameBrowserHost} deckId={deckId} revision={revision} server={server} onLaunching={onLaunching} />;
}
