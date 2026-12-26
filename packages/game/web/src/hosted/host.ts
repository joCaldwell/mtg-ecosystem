import type { ComponentType, ReactNode } from "react";
import type { GameAdmission, GameLaunchResult, GameOpening, GameView, HostedHumanSeat, LaunchRequest, MatchView, PassAnswer, PassRequest, SayAnswer, SayRequest, SeatChoice } from "../../../shared/contracts.ts";
import type { PackedReplay, ReplayLink } from "../app/session.ts";
export type { GameOpening, PackedReplay, ReplayLink };
/** One-shot in-memory launch/resume handoff: fresh game record + opening reads. */
export interface StashedLaunch {
  readonly game?: GameView | undefined;
  readonly opening?: GameOpening | undefined;
  /** The viewer's hand by card name, as they arranged it in the playtest the
   * game starts from; core's view gives a hand no order of its own. */
  readonly hand?: readonly string[] | undefined;
}
/** An in-flight game launch shown inside the immediate table shell before the
 * server has minted a game id. Memory only; never stored in URL or storage. */
export interface StartingLaunch extends LaunchRequest {
  readonly id: number;
  readonly onCreated?: (() => void) | undefined;
  readonly promise: Promise<GameLaunchResult>;
}
/** Product navigation, HTTP and visual primitives; no product-private imports. */
export interface GameBrowserHost {
  /** Share the hosted game proxy's requests with the product transport. */
  requestFetch?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
  startRequestBudget?: () => () => void;
  /** Same-origin card image route (deck-builder `/api/card-images`). */
  cardImages?: string;
  /** Load the pictures of the deck the viewer plays, their own or a precon, so a drawn card has its picture; returns how to stop. */
  warmDeck?(deck: number | `precon:${number}`): () => void;
  /** Same-origin token printings route (deck-builder `/api/token-printings`). */
  tokenPrintings?: string;
  /** The signed-in product account, keying browser-local game preferences. */
  account?: string;
  onRename?: () => void;
  /** The final table's result. */
  onRecap?: (finalBoard: GameView["outcome"], replay?: ReplayLink, beforeRematch?: () => Promise<void>) => void;
  /** Between two games of a match: sideboard, then start the next. */
  onSideboard?: (matchId: string) => void;
  recordRounds?: (rounds: import("../../../shared/contracts.ts").GameRound[]) => void;
  /** Archive the viewer's own replay on the server, during play and once their part is over. */
  saveReplay?: (pack: (startIndex?: number) => PackedReplay | null, options?: { final?: boolean }) => Promise<boolean>;
  api: {
    /** `server` names one of the owner's servers; omitted, the site's own host. */
    /** `seats`: the human's deck first, then each bot's. */
    gameAdmission(format: string, seats: SeatChoice[], server?: string, signal?: AbortSignal): Promise<{ admission: GameAdmission }>;
    launchGame(request: LaunchRequest): Promise<GameLaunchResult>;
    /** Start an isolated practice game from a recorded seat-0 decision of a finished game. */
    branchGame?(id: string, cursor: string, decisionToken: string, requestId: string): Promise<GameLaunchResult>;
    resumeGame(id: string): Promise<GameLaunchResult>;
    listGames(): Promise<{ games: GameView[] }>;
    getGame(id: string, signal: AbortSignal): Promise<{ game: GameView }>;
    getReplay?(id: string, signal: AbortSignal): Promise<unknown>;
    /** The viewer's own record of a game, which stays when the game is gone. */
    recap(id: string, signal: AbortSignal): Promise<{ game: GameView }>;
    humanGameSeat(id: string, signal: AbortSignal): Promise<HostedHumanSeat>;
    /** The owner ends the game with no result. */
    endGame(id: string): Promise<{ game: GameView }>;
    /** Leaves a game with other people for good, the host too: a bot plays on, or with nobody left the game ends with no result. */
    leaveGame(id: string): Promise<{ game: GameView }>;
    /** Has the table pass for someone away until they are back. */
    passFor(id: string, request: PassRequest): Promise<PassAnswer>;
    /** Sends a fixed phrase or nudge in a shared game; memory only. */
    say(id: string, request: SayRequest): Promise<SayAnswer>;
    /** The owner gives up an open match, and the game it is in. */
    endMatch(id: string): Promise<{ match: MatchView }>;
    /** The owner removes an ended game, its host's copy included. */
    removeGame(id: string): Promise<{ removed: true }>;
    /** Opens the report `requestId` names, or with a note, sends it. */
    reportGame(id: string, requestId: string, note?: string): Promise<{ sent: boolean }>;
  };
  ApiError: new (status: number, message: string) => Error & { status: number };
  /** Start launching inside an immediate full-screen table shell; returns true
   * when the host took over the launch and navigation, false to stay inline. */
  beginLaunch?(request: LaunchRequest, onCreated?: () => void): boolean;
  /** Go where the viewer chooses who starts a match, or its next game. */
  navigateMatch(match: MatchView): void;
  /** Navigate to the game; optional one-shot launch handoff stays in memory only. */
  navigateGame(id: string, opening?: GameOpening, game?: GameView, hand?: StashedLaunch['hand']): void;
  /** Consume and immediately delete any in-memory launch handoff stashed for `id`. */
  takeLaunch?(id: string): StashedLaunch | undefined;
  /** A shared game's lobby waits for an explicit return to the table. */
  useBackToPlay(lobbyId?: string, finishedGame?: string, beforeRematch?: () => Promise<void>): {
    label: string; href: string; go(): void; rematch?: { note: string; busy: boolean; join(): void } | undefined;
  };
  /** Open a game's recap on Play. */
  navigateRecap(gameId: string, opts?: { replace?: boolean; noReplay?: boolean }): void;
  /** Open a deck's playtest, where a board game began. */
  navigatePlaytest(deckId: number): void;
  /** Return to a finished game's replay at `cursor` (`?replayCursor=<decimal>`, never a token). */
  navigateReplay?(gameId: string, cursor: string, opts?: { replace?: boolean }): void;
  /** Ending a game begun from a playtest with its board as the playtest's.
   * `notNow` says why it can't be done at the moment (`fault`: a rules error
   * stopped the game), `kept` when the board of a game at a limit is from. `Dialog` shows what the
   * playtest can't hold, and calls `end` once the playtest has the board. */
  keepBoard: {
    notNow(gameId: string, fault: boolean): Promise<string | null>;
    kept(gameId: string, deckId: number): Promise<{ readonly turn: string; readonly phase: string } | null>;
    Dialog: ComponentType<{ gameId: string; deckId: number; fault: boolean; end(): Promise<void>; onDone(): void; onClose(): void }>;
  };
  useSavedGames(): SavedGamesQuery;
  ui: {
    Button: ComponentType<{ children?: ReactNode; disabled?: boolean; onClick?: () => void; variant?: "primary" | "ghost"; size?: "sm"; "aria-describedby"?: string }>;
    Toolbar: ComponentType<{ label: string; children: ReactNode }>;
    /** Error form A: one quiet line, for a field, a button row or a dialog. */
    ErrorLine: ComponentType<{ children: ReactNode; action?: { label: string; onAction(): void }; id?: string }>;
    /** Error form B: a neutral panel, for a page or section that cannot work. */
    ErrorPanel: ComponentType<{ title: ReactNode; children?: ReactNode; action?: ReactNode; onRetry?(): void }>;
    /** Error form C: a failed button press, as an error toast with its fix. */
    useErrorToast(durationMs?: number): (message: ReactNode, action?: { label: string; onAction(): void }) => void;
    Loading: ComponentType;
    ConfirmDialog: ComponentType<{ title: ReactNode; children: ReactNode; confirmLabel: string; tone?: "danger"; busy?: boolean; onConfirm(): void; onClose(): void }>;
  };
}

export interface SavedGamesQuery { data: { games: GameView[] } | null; error: string | null; loading: boolean; reload(): void }
