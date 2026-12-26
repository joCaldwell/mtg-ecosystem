import type { ReactElement, ReactNode } from 'react';

/** The way out of the game. `end`, `rulesOff` and `playtest` are its bar's
 * further choices: end the game, end it and return to its playtest, do that
 * with this board (`ask` gets the round being played, `notNow` says why it
 * can't be done, `kept` reads what a game stopped at a limit kept), and the return once it is over. */
export interface GameWayBack {
  readonly label: string; readonly href?: string | undefined; readonly go: () => void;
  /** Leaves a game that others play on, for good: null once left, else why not. `words` say what becomes of the game. */
  readonly leave?: { readonly words: string; readonly go: () => Promise<string | null> } | undefined;
  /** Set by the table: saves the replay and rounds as far as this tab saw them, also once the seat is gone. */
  readonly keep?: { current: (() => Promise<unknown> | undefined) | undefined; restoring?: Promise<void> | undefined } | undefined;
  readonly end?: (() => void) | undefined; readonly rulesOff?: (() => void) | undefined;
  readonly keepBoard?: { readonly notNow: () => Promise<string | null>; readonly kept?: () => Promise<{ readonly turn: string; readonly phase: string } | null>; readonly ask: () => void } | undefined;
  readonly playtest?: (() => void) | undefined;
}
export interface GameSessionProps {
  readonly gameId: string;
  /** The seat the site says is this player's; a seat file for another is refused. */
  readonly viewer: number;
  readonly bootstrapFile: File;
  /** Optional one-shot wire reads bundled with launch or seat delivery. */
  readonly opening?: { readonly client_config: string; readonly resume: string };
  readonly headingLevel?: 1 | 2;
  /** The host's word for a paused or finished game ("Paused", "Seat 4 wins");
   * disables command controls and shows in the table's bar. */
  readonly stopped?: string | undefined;
  /** Why an interrupted game ended, shown in the table's end bar. */
  readonly endNote?: string | undefined;
  /** The game will not run again: the session stops reading it once it no longer answers. */
  readonly over?: boolean;
  /** The other people of a shared game who are not out of it, as the site told at `at`
   * (`Date.now()`) in its own words (`GameSeatView`). `pass` has the table pass for one until
   * they are back, false when nothing came of it; `back` says who had played the viewer's
   * own seat until this page took it back. */
  readonly company?: { readonly people: readonly { readonly seat: number; readonly online: boolean; readonly waited_ms?: number | undefined; readonly away_ms?: number | undefined;
    readonly can_pass?: boolean | undefined; readonly played_by?: 'passive' | 'bot' | undefined; readonly changes?: number | undefined; readonly gone?: boolean | undefined }[]; readonly at: number;
    readonly pass?: ((seat: number) => Promise<boolean>) | undefined;
    readonly nudge?: (() => Promise<boolean>) | undefined;
    readonly say?: ((phrase: 'hello' | 'nice' | 'thinking' | 'oops' | 'gg') => Promise<boolean>) | undefined;
    readonly sayUntil?: number | undefined;
    readonly signals?: readonly { readonly id: string; readonly seat: number; readonly say: 'hello' | 'nice' | 'thinking' | 'oops' | 'gg' | 'nudge' }[] | undefined;
    readonly seen?: Set<string> | undefined;
    readonly back?: { readonly from: 'passive' | 'bot'; readonly id: string } | undefined } | undefined;
  /** Host transport for the app-selected same-origin game proxy. */
  readonly requestFetch?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
  /** Same-origin card image route, such as `/api/card-images`; every zone,
   * private hand included, then shows images. Without it the table uses text faces. */
  readonly cardImages?: string;
  /** Same-origin token printings route (deck-builder `/api/token-printings`);
   * a token then shows its creator's printing. Without it tokens stay bare. */
  readonly tokenPrintings?: string;
  /** The product account, keying browser-local preferences such as phase stops. */
  readonly account?: string;
  /** The way out of the game at the start of the table bar. */
  readonly back?: GameWayBack | undefined;
}
/** Real session through the host-selected authenticated game endpoint. Requires
 * the coordinator's human-only bootstrap; authorization stays in memory. */
export declare function GameSession(props: GameSessionProps): ReactElement;
/** Release the tab's live recording and saved captions on account change. */
export declare function forgetRecording(): void;
/** A finished game's final table as this tab kept it; opaque to hosts. */
export interface FinalGame { readonly read: unknown; readonly cards: unknown }
/** `gameId`'s final table if this tab kept one for this account (a session that reads an
 * outcome keeps it); read it once, as the page opens. */
export declare function loadFinalGame(gameId: string, account: string | undefined): FinalGame | null;
/** Drops the kept final table of `gameId`, as the tab leaves that game. */
export declare function forgetFinalGame(gameId: string): void;
/** Keeps `gameId`'s final table for this tab; full or unavailable storage keeps none. */
export declare function keepFinal(gameId: string, account: string | undefined, final: FinalGame): void;
/** A kept final table or archived replay, read-only: input is off and the bar names the winner. */
export declare function FinalGameTable(props: Omit<GameSessionProps, 'gameId' | 'viewer' | 'company' | 'bootstrapFile' | 'opening' | 'headingLevel'> & { readonly final: FinalGame; readonly recording?: unknown; readonly initialReplay?: number | string | undefined }): ReactElement;
/** Fixed-layout top bar and felt surface shown immediately while starting or opening a game. */
export declare function LiveTableShell(props: {
  readonly account?: string | undefined;
  readonly back?: GameWayBack | undefined;
  readonly status?: ReactNode;
  readonly busy?: boolean | undefined;
  readonly starting?: boolean | undefined;
  readonly body?: ReactNode;
}): ReactElement;
