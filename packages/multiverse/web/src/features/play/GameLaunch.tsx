import { GameLaunch as GameGameLaunch, OpenGame as GameOpenGame } from "@multiverse/game/launch";
export { openGame } from "@multiverse/game/launch";
import type { GameRecord, SeatChoice } from "../../api/client.ts";
import type { ReactNode } from "react";
import { gameBrowserHost } from "../../app/game-host.ts";
export function GameLaunch(props: { seats: SeatChoice[]; server?: string; onLaunching(launching: boolean): void; onConflict(): void }) {
  return <GameGameLaunch host={gameBrowserHost} key={JSON.stringify([props.server, props.seats])} {...props} />;
}
export function OpenGame({ game, deck, onChanged }: { game: GameRecord; deck?: { name: string; thumbnail: ReactNode } | null; onChanged(): void }) {
  return <GameOpenGame host={gameBrowserHost} game={game} deck={deck} onChanged={onChanged} />;
}
