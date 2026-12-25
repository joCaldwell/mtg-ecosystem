/** Games with several people, from the game's side. The lobby, its problems
 * and the table of who may call what are deck-builder's `./together`. */
import type { LobbyProblem } from "@mtg-ecosystem/deck-builder/together";
import type { GameCards, GameIdentity, GameOpening, GameSeatView, GameView, NativeGameProxyRequest } from "./contracts.ts";

/** Who plays a seat, in the game server's own words. `passive` does nothing. */
export type SeatMode = "person" | "bot" | "passive";

/** One account's right to one seat of a game, read from the view `game_grants`
 * and never from a request. Only `owner` resumes, ends, names or removes it. */
export interface SeatGrant { game_id: string; user_id: number; seat: number; owner: boolean }

/** A person's open decision. Hosts' clocks are never compared with the site's:
 * `since` is site time, `host_since` only tells one wait from the next. Of a
 * `hidden` one the others are told nothing. */
export interface SeatWait { seat: number; since: number; host_since: number; hidden?: true }

/** Every relay call about a match but its first. The match's own catalog is absent until its host reports it. */
export interface HostGameRef { id: string; identity: GameIdentity; catalog_sha256?: string }
/** What a host needs to create or recover a match: no names, accounts or deck names. */
export interface HostGame extends HostGameRef {
  format: string;
  /** Every seat, 0 first. */
  modes: SeatMode[];
  /** The decks as played, seat 0 first; null for a game that begins from a board. */
  decks: { cards: GameCards; looks?: Record<string, (string | null)[]> }[] | null;
  /** Seat 0's; part of the start the host saved. */
  deck_sha256: string;
  board_looks?: Record<string, string>;
  /** Who goes first; the host draws when nobody is named. */
  starting_player?: number;
  /** Its host must already hold it: a practice game is never dealt anew. */
  practice?: true;
}
/** A call for one seat, which the host checks against that seat's own bearer. */
export interface SeatCall extends HostGameRef { seat: number }
export interface SeatRequest extends SeatCall { request: NativeGameProxyRequest }

/** `GET /api/games/:id/recap` for a shared game: its result and nothing else. Any other game's is a `GameRecap`. */
export interface SharedRecap { shared: true; id: string; seats: Pick<GameSeatView, "seat" | "handle" | "commanders" | "deck_name" | "outcome">[] }

/** The host's answer from `POST /api/games/shared`. */
export type SharedStart = { problem: LobbyProblem } | { game: GameView; opening?: GameOpening };
