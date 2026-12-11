import type { ComponentType, ReactNode } from "react";
import type { GameAdmission, GameLaunchResult, GameRecord, PreconSummary, SeatChoice } from "../../../shared/contracts.ts";
/** Product navigation, HTTP and visual primitives; no product-private imports. */
export interface GameBrowserHost {
  /** Share the hosted game proxy's requests with the product transport. */
  requestFetch?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
  startRequestBudget?: () => () => void;
  /** Same-origin card image route (deck-builder `/api/card-images`). */
  cardImages?: string;
  /** Same-origin token printings route (deck-builder `/api/token-printings`). */
  tokenPrintings?: string;
  /** The signed-in product account, keying browser-local game preferences. */
  account?: string;
  api: {
    /** `server` names one of the owner's servers; omitted, the site's own host. */
    /** `seats`: the human's deck first, then the three bots'. */
    gameAdmission(seats: SeatChoice[], server?: string): Promise<{ admission: GameAdmission }>;
    launchGame(seats: SeatChoice[], requestId: string, server?: string): Promise<GameLaunchResult>;
    listPrecons(): Promise<{ precons: PreconSummary[] }>;
    resumeGame(id: string): Promise<GameLaunchResult>;
    listGames(): Promise<{ games: GameRecord[] }>;
    getGame(id: string, signal: AbortSignal): Promise<{ game: GameRecord }>;
    humanGameSeat(id: string, signal: AbortSignal): Promise<{ bootstrap_file: string }>;
    /** The owner ends the game with no result. */
    endGame(id: string): Promise<{ game: GameRecord }>;
    /** The owner removes an ended game, its host's copy included. */
    removeGame(id: string): Promise<{ removed: true }>;
  };
  ApiError: new (status: number, message: string) => Error & { status: number };
  gameHref(id: string): string;
  navigateGame(id: string): void;
  backHref: string;
  /** Go to `backHref` in place; without it the page loads it. */
  navigateBack?(): void;
  useSavedGames(): SavedGamesQuery;
  ui: {
    Button: ComponentType<{ children?: ReactNode; disabled?: boolean; onClick?: () => void; variant?: "primary" | "ghost"; size?: "sm"; "aria-describedby"?: string }>;
    ButtonLink: ComponentType<{ children?: ReactNode; href: string }>;
    /** Error form A: one quiet line, for a field, a button row or a dialog. */
    ErrorLine: ComponentType<{ children: ReactNode; action?: { label: string; onAction(): void } }>;
    /** Error form B: a neutral panel, for a page or section that cannot work. */
    ErrorPanel: ComponentType<{ title: ReactNode; children?: ReactNode; action?: ReactNode; onRetry?(): void }>;
    /** Error form C: a failed button press, as an error toast with its fix. */
    useErrorToast(): (message: ReactNode, action?: { label: string; onAction(): void }) => void;
    Loading: ComponentType;
    Select: ComponentType<{ options: { value: string; label: string }[]; value: string; onChange(value: string): void; disabled?: boolean; "aria-labelledby"?: string }>;
    ConfirmDialog: ComponentType<{ title: ReactNode; children: ReactNode; confirmLabel: string; tone?: "danger"; busy?: boolean; onConfirm(): void; onClose(): void }>;
  };
}

export interface SavedGamesQuery { data: { games: GameRecord[] } | null; error: string | null; loading: boolean; reload(): void }
