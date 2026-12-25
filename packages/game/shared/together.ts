/** Games with several people, from the game's side. The lobby, its problems
 * and the table of who may call what are deck-builder's `./together`. */
import type { LobbyProblem } from "@mtg-ecosystem/deck-builder/together";
import type { GameCards, GameIdentity, GameOpening, GameSeatView, GameView, NativeGameProxyRequest } from "./contracts.ts";

/** Who plays a seat, in the game server's own words. `passive` does nothing. */
export type SeatMode = "person" | "bot" | "passive";

/** Who plays a seat that began as a person's, as its host last told; the host's
 * record is the only truth. Absent wherever it stands: the person always has.
 * `passive`: the table passes for them, until they are back. `bot`: they are gone,
 * or didn't answer for 30 minutes. A seat that began as a bot's never changes. */
export interface SeatPlayer {
  player: SeatMode;
  /** How often that has changed. It tells one absence from the next, so whoever asks for a change names it. */
  changes: number;
}
/** The one operation that changes a seat's player. The host orders it with the
 * players' answers and saves it as one of them. It answers nothing: the open
 * decision keeps its token and its offers, and the host's own policy or the
 * person answers it next. The seat's clock starts anew. Nothing of a choice is in here. */
export interface SeatChange {
  to: SeatMode;
  /** What the site last read of the seat (`SeatPlayer`; 0 where it never changed). */
  changes: number;
  /** The seat's open wait as the host itself told it (`SeatWait.host_since`), or null for none known.
   * Naming one that is answered by now is stale; naming none is not. */
  waiting_since: number | null;
}
/** Every answer says who plays the seat now, so asking again after a lost answer
 * does nothing twice. Only `changed` had an effect.
 * `stale`: it changed, or its person answered, since the site read it.
 * `out`: the seat conceded or lost, so only a bot may still take it. `over`: the game has a result.
 * `stopped`: a rules error stopped the game for good.
 * A clock that ran out and a limit on the table's size refuse nothing: another
 * player is what gets the game past them. No answer at all: the site knows nothing
 * and reads the status. */
export type SeatChanged = { state: "changed" | "stale" | "out" | "over" | "stopped" } & SeatPlayer;

/** Body of `POST /api/games/:id/pass`: whose seat, and its `changes` as the reader saw it.
 * It names no decision, as a `hidden` one is told to nobody: the site adds the one it knows. */
export interface PassRequest { seat: number; changes: number }
/** `passed`: the table passes for that seat now, whoever pressed first. False: it
 * doesn't, because they are back, out or gone, or the game is over; `game` says which. */
export interface PassAnswer { passed: boolean; game: GameView }

/** One account's right to one seat of a game, never from a request: read from the view
 * `game_grants`, or with `left`, which has no row there, from who owns the game.
 * Only `owner` resumes, ends, names or removes it. */
export interface SeatGrant { game_id: string; user_id: number; seat: number; owner: boolean;
  /** The host has left the seat: their computer still runs the game, so `owner` stays, and the seat is closed to them. */
  left?: true }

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

/** Fixed phrases in games with friends; never free text. */
export const TABLE_PHRASES = [
  ["hello", "Hello!"],
  ["nice", "Nice play!"],
  ["thinking", "Thinking..."],
  ["oops", "Oops"],
  ["gg", "Good game"],
] as const;
export type TablePhrase = typeof TABLE_PHRASES[number][0];
export type TableSignal = TablePhrase | "nudge";
/** Body of `POST /api/games/:id/say`: one of the five phrases, or `"nudge"`. */
export interface SayRequest { say: TableSignal }
/** Answer from `POST /api/games/:id/say`: every refusal is `{ sent: false }`, so a nudge reveals no hidden wait. */
export interface SayAnswer { sent: boolean }
/** One transient phrase or nudge carried on `GameView` for at most 10 seconds, in memory only. */
export interface GameSignal { readonly id: string; readonly seat: number; readonly say: TableSignal }
