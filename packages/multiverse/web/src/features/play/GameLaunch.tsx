import { GameLaunch as GameGameLaunch, OpenGame as GameOpenGame } from "@multiverse/game/launch";
export { admissionMessage, opened, openGame } from "@multiverse/game/launch";
import type { GameRecord, SeatChoice } from "../../api/client.ts";
import { gameBrowserHost } from "../../app/game-host.ts";
export function GameLaunch(props: { title?: string; onCreated(): void; options?: React.ReactNode; seats: SeatChoice[]; server?: string; onLaunching(launching: boolean): void; onConflict(): void }) {
  return <GameGameLaunch host={gameBrowserHost} key={JSON.stringify([props.server, props.seats])} {...props} />;
}
export function OpenGame(props: { game: GameRecord; deckName?: string | null; rename?: React.ReactNode; onChanged(): void }) {
  return <GameOpenGame host={gameBrowserHost} {...props} />;
}
