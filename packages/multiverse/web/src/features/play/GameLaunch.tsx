import { GameLaunch as GameGameLaunch } from "@multiverse/game/launch";
import { gameBrowserHost } from "../../app/game-host.ts";
export function GameLaunch({ deckId, revision, server }: { deckId: number; revision: number; server?: string }) {
  return <GameGameLaunch host={gameBrowserHost} deckId={deckId} revision={revision} server={server} />;
}
