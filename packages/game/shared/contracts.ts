/** Product coordination DTOs, not replacements for native rules/SDK DTOs. */
import type { BoardAnswer, BoardExport, BoardRefusal, BoardStart, DropKind, NotNow } from "@multiverse/game-server-sdk";
import type { CommanderArt, DeckChoice, LobbyDeck } from "@mtg-ecosystem/deck-builder/together";
import type { GameSignal, HostGame, HostGameRef, SeatCall, SeatChange, SeatChanged, SeatMode, SeatPlayer, SeatRequest, SeatWait } from "./together.ts";
export type { BoardExport, BoardRefusal, BoardStart, DropKind, NotNow };
export type * from "./together.ts";
export type GameCards = ReadonlyArray<{ oracle_id: string; role: "card" | "commander" | "companion"; quantity: number }>;
/** Cards beside a deck, which nobody but its player is ever told of. */
export type Sideboard = ReadonlyArray<{ oracle_id: string; quantity: number }>;
/** One of the owner's decks at a revision. The sideboard and its looks are
 * there until a game begins; no game's record has them. */
export interface GameDeck {
  sideboard?: Sideboard;
  side_looks?: Record<string, (string | null)[]>;
  /** By Oracle ID and copy. */
  deck_looks?: Record<string, (string | null)[]>;
  deck_id: number;
  revision: number;
  cards: GameCards;
  sha256: string;
}
/** A Pool B precon (`game-engine/rl/data/poolb-decks.json` id) as played:
 * the host replaced the cards it cannot play with basic lands. */
export interface PreconDeck {
  precon: number;
  name: string;
  cards: GameCards;
  sideboard?: Sideboard;
  sha256: string;
}
export type SeatDeck = GameDeck | PreconDeck;
/** A seat's deck choice; seat 0 is the human player.
 * `controller` must explicitly be `"bot"` for every seat but 0 to enable speculative
 * pre-creation; missing or non-bot opponent seats fail closed. */
export type SeatChoice = ({ deck_id: number; revision: number } | { precon: number }) & { controller?: "human" | "bot" };
/** One card of a precon, by its picture alone (`GET /api/games/precons/:id/pictures`). */
export interface PreconPicture { role: "card" | "commander"; quantity: number; image_normal: string | null }
/** A precon, as the launch page lists it. */
export interface PreconSummary {
  commanders_playable: boolean | null;
  replacements: number | null;
  id: number;
  name: string;
  commanders: string[];
  color_identity: string | null;
  /** The cover card's, for a deck without commanders. */
  commander_art: CommanderArt[];
  /** What a deck without commanders is: "Challenger Deck, 2019". */
  kind?: string;
  /** Built for tournament play, so shuffled bots take it first. */
  strong?: boolean;
}
/** Why live games do not admit a deck, and how many commanders, copies
 * of one commander, companions, cards, cards its format does not allow or
 * unplayable cards that counts. */
export interface BlockedDeck { deck_id: number; reason: "commanders" | "copies" | "companion" | "size" | "sideboard" | "legality" | "cards"; count: number }
/** A seat's deck for admission; `fill`: a precon whose unplayable
 * cards and excess copies the host replaces with basics (game-server `bulk::fill`). */
export interface AdmissionDeck extends AdmittedDeck { fill: boolean }
export interface AdmittedDeck { cards: GameCards; sideboard?: Sideboard }
/** An adapter's answer: supported carries each seat's deck as admitted. */
export type NativeAdmission = Exclude<GameAdmission, { state: "supported" }> | { state: "supported"; identity: GameIdentity; decks: readonly AdmittedDeck[] };
export interface GameIdentity {
  catalog_sha256: string;
  profile: string;
  engine_build_id: string;
  server_build_id: string;
}
/** A deck card the engine cannot play yet; `reasons` are admit-client gap
 * codes (`code` or `code:reason_code`), at least one per card. */
export interface UnplayableCard { oracle_id: string; name?: string; reasons: string[] }
export type GameAdmission =
  | { state: "checking" }
  | { state: "stale_revision"; current_revision: number }
  | { state: "unavailable"; reason: "native_unconfigured" | "native_unavailable" | "identity_mismatch" | "session_incomplete" | "server_offline" | "update_required" | "catalog_changed" | "profile_changed" | "engine_changed" | "server_changed" }
  | { state: "unsupported"; format: string; code: "deck" | "companion" | "catalog"; seat: number; unplayable?: UnplayableCard[]; deck_issues?: string[] }
  | { state: "supported"; identity: GameIdentity; launch_ready: boolean };
/** Whether a board set up by hand can start a game. `refused` lists every reason. */
export type BoardAdmission = Extract<GameAdmission, { state: "unavailable" | "supported" }> | { state: "refused"; refusals: BoardRefusal[] };
/** An adapter's answer; `invalid`: what was sent is not a board, or is too large. */
export type NativeBoardAdmission = Extract<GameAdmission, { state: "unavailable" }> | { state: "invalid" } | { state: "checked"; identity: GameIdentity; refusals: BoardRefusal[] };
export type GameOutcome = { kind: "win"; winner: number } | { kind: "draw" };
/** `owner_paused`: the owner paused the games on a self-hosted server; like
 * host absence it counts toward neither lifetime nor think time.
 * `owner_ended`: the owner ended the game; it is interrupted with no result.
 * In a shared game a person who runs out of time, leaves, or may no longer play
 * (blocked, banned, deleted) ends nothing while another person plays a seat: a bot
 * takes theirs. With nobody left it is interrupted: `human_timeout` if the last one's
 * time ran out, else `person_gone`, as when the host's account goes.
 * A solo game's `human_timeout` is as ever. Every other pause stands still for all. */
export type GamePause = "consumer_failed" | "rule_fault" | "human_timeout" | "native_unavailable" | "identity_mismatch" | "lifetime_exceeded" | "owner_paused" | "owner_ended" | "person_gone";
/** Who answers for every seat but 0 of a game started from a board. */
export type Opponents = OpponentMode[];
export type OpponentMode = Exclude<SeatMode, "person">;
/** How many players a game began with. */
export const playerCount = (game: Pick<StoredGame, "modes">): number => game.modes.length;
export type LimitStopKind = "paused" | "stopped";
/** Minimal permitted locator for a recorded human decision in a finished game. */
export interface ReplayDecisionLocator {
  readonly game_id: string;
  readonly cursor: string;
  readonly decision_token: string;
}
/** The site's private record of a game, every seat's deck included; it never
 * leaves the coordinator. A browser gets `GameView`, a host `HostGame`. */
export interface StoredGame {
  /** By handle, for a game started from a playtest. */
  board_looks?: Record<string, string>;
  /** The playtest's seat for each of the game's, which has none for whoever was already out. */
  board_seats?: number[];
  id: string;
  /** The format it is played in; for a board, that of the deck it came from. */
  format: string;
  /** Who played each seat when it began, 0 first. It never changes: the host's start is bound to it. */
  modes: SeatMode[];
  /** Began with more than one person, and stays so when they leave. */
  shared?: true;
  /** The owner's deck, seat 0; for a board, the deck whose playtest it came from. */
  deck: SeatDeck;
  /** Every seat but 0, one to five. Null: the game began from a board, which no record carries. */
  others: SeatDeck[] | null;
  identity: GameIdentity;
  /** The match's own catalog, as its host first reported it; under the
   * dynamic profile it is the projection of its cards, not `identity`'s. */
  catalog_sha256?: string;
  state: "provisioning" | "active" | "paused" | "completed" | "interrupted";
  pause: GamePause | null;
  /** The last person: whose time ran out (`human_timeout`), or who is gone (`person_gone`). */
  pause_seat?: number;
  outcome: GameOutcome | null;
  created_at: number;
  updated_at: number;
  /** The people who owe a decision. */
  waits: SeatWait[];
  /** Seats eliminated before the game ended, with the earliest round seen when known. */
  out?: number[];
  out_round?: Record<number, number>;
  /** Seats whose player ever changed, as the host last told, like `waits`. Who
   * is gone for good is `game_people.revoked_at` alone; a sweep gives such a seat to a bot. */
  handed?: ({ seat: number } & SeatPlayer)[];
  /** The lobby a shared game came from. */
  lobby_id?: string;
  /** The game stands still at a limit on its table's size: `paused` when its
   * player can go on, `stopped` when it can't. It stays `active`: its host
   * runs, its seats keep reading, and no think time counts. */
  limit_stop?: LimitStopKind;
  /** When the host published the outcome; its seats keep serving reads until their pages have it. */
  completed_at?: number;
  /** Durable acknowledgment that every automated consumer has stopped. */
  consumers_stopped: boolean;
  /** The owner's self-hosted server running this game; absent for the site's own host. */
  server?: string;
  /** Set while the game is paused because its server is away. Host absence is
   * never a result: it counts toward neither lifetime nor think time. */
  absent_since?: number | null;
  absent_ms?: number;
  /** When the game last resumed after absence; think time restarts here. */
  resumed_at?: number;
  /** The match it is a game of, which one it is and who said who goes first. */
  match?: { id: string; number: number; chooser: number };
  /** Who goes first; absent when its host draws. */
  starting_player?: number;
  /** Set on an isolated practice game branched from a recorded decision;
   * excluded from history, recap, rounds and problem reports. */
  practice?: ReplayDecisionLocator;
}
/** A seat as everyone in the game may know it. */
export interface GameSeatView {
  seat: number;
  /** Null for a seat nobody sits in: a bot's, or one that does nothing. */
  handle: string | null;
  /** Null as `handle` is. */
  online: boolean | null;
  /** How long the game has waited for this person's open decision, in ms when
   * answered: a browser's clock is never compared with the site's. Shared games only;
   * absent when nothing is theirs to decide. */
  waited_ms?: number;
  /** How long their browser has been gone, in ms when answered. Shared games only; absent while it is there. */
  away_ms?: number;
  /** The reader may pass for them now (`POST …/pass`): away for two minutes by the
   * site's clock, still in the game and playing their own seat. It says nothing about
   * a decision, so it may stand where `waited_ms` doesn't. */
  can_pass?: true;
  /** Who plays this person's seat in their place; absent while they do. `bot` is "Bot plays on". */
  played_by?: Exclude<SeatMode, "person">;
  /** `SeatPlayer.changes`; absent for 0. Risen between two reads, the seat was handed over meanwhile.
   * The reader's own: their bearer may be an old one, so the page asks `POST …/seat` again. */
  changes?: number;
  /** They can't come back. Never why: leaving, a block and a ban look the same. */
  gone?: true;
  /** Empty for a game that began from a board. */
  commanders: string[];
  /** What a deck without commanders goes by; null beside commanders and for another person's deck. */
  deck_name: string | null;
  art: CommanderArt[];
  /** Null until the game has a result, except `lost` for a person who is out of
   * a game that others play on. */
  outcome: "won" | "lost" | "draw" | null;
}
/** A game as one of its players' browsers is told of it (server/game-view.ts):
 * of another seat only what the table shows everyone, and no hash that a deck
 * could be checked against. */
export interface GameView extends Pick<StoredGame, "id" | "format" | "state" | "pause" | "pause_seat" | "outcome" | "created_at" | "updated_at" | "limit_stop" | "completed_at" | "consumers_stopped" | "absent_since" | "practice"> {
  /** The reader's seat. */
  viewer: number;
  /** The reader runs the game: its server, title, pause and end are theirs alone. */
  owner: boolean;
  /** The reader ran the game and left its table: it goes on, on their server, and they may still
   * end or resume it, but not sit down again. A guest who left gets 404 instead. */
  left?: true;
  shared: boolean;
  /** The reader's own name for it. */
  title?: string;
  /** For the owner only. */
  server?: string;
  /** The reader's own deck; for a board, the deck whose playtest it came from. */
  deck: { deck_id: number; revision: number } | { precon: number; name: string };
  /** Every seat, 0 first. */
  seats: GameSeatView[];
  from_board: boolean;
  /** Its server is still making room for it; it opens by itself. */
  starting: boolean;
  /** A problem report may keep it, and a finished one can be practised from. */
  reportable: boolean;
  /** The match it is a game of. */
  match?: MatchSummary;
  /** For everyone seated in a shared game: the lobby it came from, for a rematch.
   * It is no right to read that lobby, which decides itself who may. */
  lobby_id?: string;
  /** Transient phrases and nudges for this viewer, kept in memory on the site only. */
  signals?: GameSignal[];
  /** Over, but its host still answers this seat's reads, so its last views can come yet. */
  readable?: true;
}
/** Why a match is over: `decided` has a winner, the rest have none.
 * `replaced`: something else was started; `refused`: a deck is no longer
 * admitted; a pause is that of the game that ended without a result. */
export type MatchClosed = "decided" | "replaced" | "refused" | GamePause;
/** A match of several games. Its score is only what its games say. */
export interface MatchSummary {
  id: string;
  /** Best of this many; drawn games come on top. */
  length: number;
  closed: MatchClosed | null;
  /** Games won, by seat. */
  wins: number[];
  games: { id: string; number: number; state: StoredGame["state"]; outcome: GameOutcome | null }[];
}
/** `GET /api/games/matches/:id`, and of the open one `/api/games/matches/open`. */
export interface MatchView extends MatchSummary {
  format: string;
  title: string | null;
  server?: string;
  seats: Pick<GameSeatView, "commanders" | "deck_name" | "art">[];
  /** The game its player can start now; null while one runs and once it is over. */
  next: MatchNext | null;
}
export interface PoolCard { oracle_id: string; name: string; mana_cost: string | null; cmc: number; type_line: string; image_normal: string | null; deck: number; sideboard: number }
export interface MatchNext {
  number: number;
  /** The game it follows; null for the first. */
  after: string | null;
  /** Its player says whether they go first. */
  choose: boolean;
  /** Their own cards and where each copy was last; null before the first game, when none may move. */
  pool: PoolCard[] | null;
}
/** `POST /api/games/matches/:id/games`; `deck` and `sideboard` from the second game on. */
export interface MatchGameRequest { request_id: string; after: string | null; deck?: Sideboard; sideboard?: Sideboard; first?: boolean }
/** Raw UTF-8 JSON wire payloads for the first read of a match session.
 * Validated verbatim by the browser SDK before any state is published. */
export interface GameOpeningReads {
  client_config: string;
  resume: string;
}
/** One-shot seat grant + initial wire reads returned by launch or resume.
 * `bootstrap_file` is a credential: hold in memory only and discard on consume. */
export interface GameOpening extends GameOpeningReads {
  bootstrap_file: string;
}
export interface HumanSeatResult {
  bootstrap_file: string;
  opening?: GameOpeningReads;
}
/** A library deck's ID lets a reload use its appearance before the status read returns. */
export interface HostedHumanSeat extends HumanSeatResult {
  deck_id?: number;
  /** Who had played the reader's seat until this call gave it back to them. */
  back_from?: Exclude<SeatMode, "person">;
}
export interface GameLaunchResult<Admission = GameAdmission, Game = GameView> {
  admission: Admission;
  game?: Game;
  opening?: GameOpening;
  /** The match a start made or belongs to while it waits for its player's choice. */
  match?: MatchView;
}
/** Minimal native stop identity survives account deletion until acknowledgment.
 * It contains no account, deck, source, notes or seat credential. */
export type GameStopTarget = Pick<StoredGame, "id" | "identity" | "server">;
/** What a host says of one person's seat. */
export interface NativePerson {
  seat: number;
  /** Stable across native recovery for the current decision; a new decision
   * starts a new wait, polling/heartbeats never reset it. */
  waiting_since: number | null;
  /** Nobody else is told that this decision is open, so nor of its wait. */
  hidden?: true;
  /** The native host paused because this seat's own clock ran out. */
  clock_expired: boolean;
  /** They have left the game, which the others may play on. */
  out: boolean;
  /** Absent while the person has played it all along. With another player there is no wait and no expired clock. */
  handed?: SeatPlayer;
}
export interface Departure { seat: number; round?: number }
/** `consumers` is every seat no person plays, in seat order: none in a game of people only. No credential is returned by status. */
export interface NativeGameStatus {
  /** Public losses in the host’s view, including automated seats. */
  departures?: Departure[];
  identity: GameIdentity;
  /** The match's own catalog ; no seat is told it. */
  catalog_sha256: string;
  consumers: readonly ("running" | "failed" | "stopped")[];
  /** Every person's seat, in seat order. */
  people: readonly NativePerson[];
  /** The native host hit a rules error and paused before it; the game can't continue. */
  rule_fault: boolean;
  /** The native host stands still at a limit on the table's size. */
  limit_stop: LimitStopKind | null;
  outcome: GameOutcome | null;
}
/** Only reviewed human-seat HTTP. Authorization stays in memory. Body retains
 * exact original UTF-8 bytes through the proxy; never parse/re-serialize it. */
export interface NativeGameProxyRequest {
  method: "GET" | "POST";
  path: string;
  body: string;
  authorization: string;
}
export interface NativeGameProxyResponse { status: number; body: string }
/** Monotonic offsets from one attempt's start, saturated at 24 hours. Missing
 * marks mean the boundary was not reached (or its clock was unavailable). */
export interface GameStatusTiming {
  timing_attempt?: 1 | 2 | 3 | 4;
  timing_phase?: "fetch" | "resume" | "identity" | "status_file" | "status_decode" | "compare" | "retry_wait";
  timing_request_ms?: number;
  timing_headers_ms?: number;
  timing_resume_ms?: number;
  timing_file_ms?: number;
  timing_decode_ms?: number;
  timing_compare_ms?: number;
  timing_elapsed_ms?: number;
}
/** `started` is the board the game began from: a card on it that has left the
 * game's board was either left out at the start or has ceased to exist. */
export interface NativeBoard { before: BoardBefore; started: BoardStart; answer: BoardAnswer | { state: "not_now"; reason: NoBoard } }
/** `nothing_kept`: a rules error or a limit stopped the game and its host has no board from before it. */
export type NoBoard = NotNow | "nothing_kept";
/** A rules error or a limit's pause stopped the game, and the board is its last one from before that. */
export type BoardBefore = "error" | "pause" | null;
export type GameBoard = { state: "ready"; before: BoardBefore; started: BoardStart; export: BoardExport; seats: number[] } | { state: "not_now"; reason: NoBoard };
/** Host-private observations only: never append errors, protocol data or credentials.
 * Sinks must be bounded and nonblocking; returned promises are never awaited. */
export type GameDiagnosticEvent =
  | { source: "coordinator"; game_id: string; stage: "ensure" | "status" | "stop";
      phase: "operation" | "cleanup" | "shutdown" | "owner_deleted";
      cause: "started" | "succeeded" | "deadline" | "adapter_failure" | "identity_failure" | "status_invalid";
      /** Actual timer fire minus its monotonic arm + delay; bounded to 24h. */
      deadline_lateness_ms?: number }
  | (GameStatusTiming & { source: "adapter"; game_id: string; stage: "ensure" | "status" | "stop" | "ensure_cleanup" | "child";
      cause: "aborted" | "identity_failure" | "state_unavailable" | "child_already_exited" | "private_file" | "status_decode"
        | "http_failure" | "schema_failure" | "transport_failure" | "adapter_failure" | "startup_protocol" | "startup_failure"
        | "token_mismatch" | "token_mismatch_exhausted"
        | "cleanup_started" | "cleanup_succeeded" | "cleanup_failed" | "child_exit" | "child_exit_during_stop" | "child_error" | "status_timing";
      attempt?: 1 | 2 | 3 | 4;
      /** Optional closed private-file observations; absence retains older sinks. */
      file_scope?: "bootstrap_guard" | "bootstrap_seat" | "operator" | "status";
      file_step?: "guard" | "lstat" | "metadata" | "read";
      file_check?: "identity" | "lifecycle" | "owner" | "links" | "type" | "mode" | "size";
      file_links?: "zero" | "one" | "multiple" | "invalid";
      /** Child exits only. `stderr_tail` holds at most 3 lines that passed the
       * credential screen in native-diagnostics.ts; it is printed locally, never relayed. */
      exit_code?: number; exit_signal?: string; stderr_tail?: string[] });
export type GameDiagnosticSink = (event: GameDiagnosticEvent) => void | Promise<void>;
export interface NativeGameAdapter {
  /** Exact identities are mandatory on admission AND recovery. */
  identity: GameIdentity;
  /** Checks the request's bearer against the seat it names. */
  proxy?(call: SeatRequest, signal: AbortSignal): Promise<NativeGameProxyResponse>;
  /** True only after real durable create/recover + isolated bots + stop proof. */
  lifecycle_qualified: boolean;
  /** The pod, seat 0 first. */
  admit(format: string, decks: readonly AdmissionDeck[], signal: AbortSignal): Promise<NativeAdmission>;
  /** Every reason this board cannot start a game here. */
  checkBoard(board: BoardStart, signal: AbortSignal): Promise<NativeBoardAdmission>;
  /** Must durably deduplicate by game.id, including uncertain create outcomes.
   * Bind every immutable deck, exact identities and every seat's mode. Bot
   * credentials, journals and distinct consumer leases stay in private storage.
   * Retrying ensure must recover the SAME match; never create a replacement.
   * `board` starts a board game; the host keeps it, so later calls omit it. */
  ensure(game: HostGame, signal: AbortSignal, board?: BoardStart): Promise<void>;
  status(game: HostGameRef, signal: AbortSignal): Promise<NativeGameStatus>;
  /** Relay operation `seat`. The site alone asks, with the host's operator
   * capability; no browser reaches it. Rejects when the outcome is unknown.
   * Until the seat is the person's again their bearer still reads and commands nothing,
   * also a command already on its way. Back `to` the person, the old bearer is dead
   * before this answers, and `humanBootstrap` gives the new one. */
  changeSeat(call: SeatCall & { change: SeatChange }, signal: AbortSignal): Promise<SeatChanged>;
  /** A board game as it stands now, hidden cards and all, read with the host's
   * own capability; stopped by a rules error (`fault`) or a limit, as its host
   * last kept it. Only the coordinator may ask; never a seat. */
  board(game: HostGameRef, fault: boolean, signal: AbortSignal): Promise<NativeBoard>;
  /** How many answers the host saved for this game, every seat's, running or
   * not, on any build: a report keeps it as `mtg-server case --before`. */
  lastAnswer(game: HostGameRef, signal: AbortSignal): Promise<number>;
  /** Create an isolated branched practice match on the host from a finished
   * single-human source match at a verified seat-0 decision. */
  branch?(source: HostGameRef, target: HostGameRef, locator: ReplayDecisionLocator, signal: AbortSignal): Promise<{ catalog_sha256: string; initial_boundary: number }>;
  /** Ensure the match is running, read its status, and optionally bundle the
   * human seat's opening reads in one host round trip. `speculative` tracks the
   * match in the host's bounded speculative slot (with a host safety TTL) so it
   * never blocks updates or real games until claimed. */
  ensureWithStatus?(game: HostGame, options: { opening: boolean; speculative?: boolean; board?: BoardStart }, signal: AbortSignal): Promise<{ status: NativeGameStatus; opening?: GameOpening }>;
  /** Promote a speculative match into normal active ownership on the host and
   * clear its speculative idle TTL. Returns false if the host already evicted it. */
  claim?(id: string, signal: AbortSignal): Promise<boolean>;
  /** Fence in-flight ensure calls, pause host execution and join all consumers.
   * Must stop even after ensure timed out with unknown outcome. Abort cannot
   * permit a late operation to spawn unowned consumers. The bridge must also
   * stop consumers if this coordinator process dies. Never invent rules loss. */
  /** `owner_deleted`: the record is gone; also delete the game's stored data. */
  stop(game: GameStopTarget, reason: GamePause | "completed" | "shutdown" | "owner_deleted", signal: AbortSignal): Promise<void>;
  /** Return ONLY generated SeatBootstrap file bytes for the seat named, <=4096
   * bytes, bound to exact match/build and configured same-origin proxy.
   * Caller must validate with the generated SDK before delivery. Never return
   * operator/bot capabilities, arbitrary JSON or a ClientConfig as seat auth. */
  humanBootstrap(call: SeatCall, signal: AbortSignal): Promise<string>;
  /** Fetch that seat's bootstrap and its initial wire reads in one host round trip. */
  humanOpening?(call: SeatCall, signal: AbortSignal): Promise<HumanSeatResult>;
  /** Use the generated native SDK parser, then verify viewer=seat, match_id=id,
   * exact engine/server pins and configured proxy origin. Must return
   * false for extra credentials or an unqualified delivery path. */
  validateHumanBootstrap(bytes: string, call: SeatCall): boolean;
}
/** Connected self-hosted servers (docs/self-hosted-server.md). */
export interface GameServerAdapters {
  /** The adapter for a connected server, undefined while it is away. */
  adapter(server: string): NativeGameAdapter | undefined;
  /** Browser qualification for that connected server's exact build. */
  browser_session_qualified(server: string): boolean;
  /** Connected, and whether this site can launch games on its build. */
  status(server: string): { status: GameServerStatus; engine_build_id: string | null; needed_version: string | null };
  /** Ends the server's connection; it stops its seats and reconnects at once.
   * False while the server is away. */
  restart(server: string): boolean;
  /** Notified on server hello, reconnect or disconnect so site caches drop stale entries. */
  onServerChange(listener: (server: string) => void): void;
}
/** `update_required`: connected, but this site cannot launch games on its build. */
export type GameServerStatus = "online" | "offline" | "update_required";
/** One of the owner's servers on the Servers page and the New game picker. */
export interface GameServerView {
  id: string;
  name: string;
  platform: string;
  version: string;
  last_seen_at: string | null;
  status: GameServerStatus;
  /** The engine build the connected server reports. */
  engine_build_id: string | null;
  /** When an update is required, the version the site offers (`release.json`). */
  needed_version: string | null;
  /** The owner's games on this server, ended ones until the owner removes them. */
  games: GameView[];
}
export interface GameServersView {
  /** The site runs games on its own host too. */
  site_host: boolean;
  servers: GameServerView[];
}
export interface GameCoordinatorOptions {
  /** `tables.deck` of the site's application, on its own server. Callers hold `sql`. */
  lobbyDeck?(user_id: number, choice: DeckChoice): LobbyDeck | undefined;
  native?: NativeGameAdapter;
  servers?: GameServerAdapters;
  /** Optional private diagnostics; failures must never affect game operations. */
  diagnostic?: GameDiagnosticSink;
  /** Requires qualified public session composition, every reachable decision,
   * exact journaling/Web Locks, and authenticated same-origin native proxy. */
  browser_session_qualified?: boolean;
  operation_timeout_ms?: number;
  human_think_time_ms?: number;
  /** How long someone must be away before the others may pass for them; two minutes. */
  away_pass_ms?: number;
  game_lifetime_ms?: number;
  supervision_interval_ms?: number;
  /** Site-side TTL (ms) for an unclaimed speculative match; defaults to 90 s,
   * strictly below the self-hosted bridge's 150 s safety TTL. */
  speculative_ttl_ms?: number;
  now?: () => number;
  /** Draws one of so many seats. */
  draw?: (seats: number) => number;
}

import type { GameRound } from "../web/src/presentation/round-types.ts";
export type { GameRound, RoundSeat } from "../web/src/presentation/round-types.ts";
export type { StoredReplay } from "../web/src/presentation/replay-format.ts";
export interface GameReplaySummary {
  rounds: number[];
  partial: boolean;
}
/** What a game's result means for one person; null when it means nothing for them, or there is none. */
export type OwnResult = GameSeatView["outcome"];
export interface GameHistoryItem {
  id: string;
  /** The reader's seat. */
  viewer: number;
  result: OwnResult;
  format: string;
  title: string | null;
  outcome: GameOutcome | null;
  ended: number;
  round: number | null;
  deckId?: number;
  preconName?: string;
  /** None for a game that began from a board. */
  seats: Pick<GameSeatView, "handle" | "commanders" | "deck_name" | "art" | "played_by">[];
  /** In the history a match is one item, with its last game's ID and its own outcome. */
  match?: MatchSummary;
}
/** From the reader's own record alone, which stays when the game is gone. */
export interface GameRecap {
  item: GameHistoryItem;
  /** `active` as long as it runs on, and then nothing more is told of it. */
  game: GameView;
  /** Every deck of the game is still as it was played, so the same lineup can play again. */
  rematch: boolean;
  rounds: GameRound[];
  cards: { name: string; quantity: number; role: GameCards[number]["role"] }[];
  replay?: GameReplaySummary;
}
/** What a launch sends. `seats`: the human's deck first, then each bot's.
 * `server` names one of the owner's servers; omitted, the site's own host.
 * `length`: the most games of a match, 1 for a single game. */
export interface LaunchRequest {
  readonly format: string;
  readonly seats: SeatChoice[];
  readonly requestId: string;
  readonly server?: string | undefined;
  readonly title?: string | undefined;
  readonly length: number;
}
