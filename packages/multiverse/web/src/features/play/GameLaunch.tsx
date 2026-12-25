import { GameLaunch as GameGameLaunch, OpenGame as GameOpenGame, OpenMatch as GameOpenMatch } from "@multiverse/game/launch";
export { admissionMessage, matchGame, matchScore, opened, openGame, REPORT_NOTE_MAX, ReportForm, seatNames, useReport } from "@multiverse/game/launch";
import type { GameView, SeatChoice } from "../../api/client.ts";
import { gameBrowserHost } from "../../app/game-host.ts";
export function GameLaunch(props: { title?: string; onCreated(): void; options?: React.ReactNode; format: string; seats: SeatChoice[]; length: number; server?: string; onLaunching(launching: boolean): void; onConflict(): void }) {
  return <GameGameLaunch host={gameBrowserHost} key={JSON.stringify([props.server, props.format, props.seats])} {...props} />;
}
export function OpenGame(props: { game: GameView; deckName?: string | null; rename?: React.ReactNode; onChanged(): void }) {
  return <GameOpenGame host={gameBrowserHost} {...props} />;
}
export function OpenMatch(props: Omit<React.ComponentProps<typeof GameOpenMatch>, "host">) {
  return <GameOpenMatch host={gameBrowserHost} {...props} />;
}
