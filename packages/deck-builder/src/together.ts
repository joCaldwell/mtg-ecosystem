/** Playing together: what the site, the game server and both browsers agree on.
 * Imports nothing, so every side may read it. Changed only when both agree. */

/** Card art with its credit, or null where none may be shown. */
export interface CommanderArt { oracle_id: string; name: string; image_art_crop: string; artist: string }

/** A deck as everyone in the lobby sees it. Only a precon's list is open: of an
 * own deck nobody else learns its name, id, revision, printings, size or list. */
export type PublicDeck = PublicPrecon | { kind: "own"; commanders: string[]; art: CommanderArt[] };
export interface PublicPrecon {
  kind: "precon";
  precon: number;
  name: string;
  commanders: string[];
  art: CommanderArt[];
  cards: { name: string; quantity: number; role: "card" | "commander" }[];
}
/** What a person plays: a precon, or a deck of their own at the revision they
 * chose. Once that deck is edited it must be chosen again. An imported list is saved
 * as an own deck first. */
export type DeckChoice = { precon: number } | { deck_id: number; revision: number };

export type BasicLand = "Plains" | "Island" | "Swamp" | "Mountain" | "Forest" | "Wastes";
/** Copies of a card the game can't play yet, and the basic land in their place
 * for this game only. A card whose copies become different lands has a row for each. */
export interface Replacement { oracle_id: string; name: string; quantity: number; land: BasicLand }
/** Whether a chosen deck can be played on the lobby's server, for its owner's
 * eyes only: it names their cards. The site works it out from the list of cards
 * that server's release plays, so no list leaves the site before the start. */
export type DeckCheck =
  /** The site doesn't know yet, as while it still loads that list. */
  | { state: "checking" }
  /** Edited or deleted since it was chosen. */
  | { state: "changed" }
  | { state: "playable" }
  /** Playable once its owner agrees to exactly these; `key` stands for the whole set. */
  | { state: "lands"; replacements: Replacement[]; key: string }
  /** Not playable, whatever they agree to. `cards`: the ones at fault, where cards are. */
  | { state: "blocked"; reason: "commanders" | "copies" | "companion" | "size" | "sideboard" | "legality" | "cards" | "refused"; cards: { oracle_id: string; name: string }[] };
/** A person's deck, read for that person and never by the host's right.
 * `shown` and `works` are for everyone in the lobby; `name` and `check` for its owner alone. */
export interface LobbyDeck { shown: PublicDeck; works?: boolean; name: string; check: DeckCheck }
/** The reader's own choice. No other reader's answer holds any of it. */
export interface OwnSelection {
  deck: { precon: number; name: string } | { deck_id: number; revision: number; name: string };
  check: DeckCheck;
}

/** Other players who chose Rematch and are still in the reopened lobby. */
export interface LobbyRematch {
  players: { handle: string; art: CommanderArt | null }[];
}

export interface LobbySeat {
  seat: number;
  /** By handle, never the sign-in name; null while nobody sits here. */
  person: { handle: string; art: CommanderArt | null; online: boolean; at_recap?: true } | null;
  /** A bot sits here: `person` is null, and it is always ready. Without either the seat is free. */
  bot?: true;
  host: boolean;
  deck: PublicDeck | null;
  /** False: "can't be played yet", and no more than that to anyone but its owner.
   * Absent without a deck, and while the check is `checking` or `changed`. `lands` is true. */
  works?: boolean;
  /** Number of copies replaced for this game. Names stay with the owner. */
  replacements?: number;
  /** They agreed to exactly this revision, and to the basic lands their deck needs now. */
  ready: boolean;
}
/** What keeps the game from starting; `seat` where one seat is meant.
 * `not_allowed`: that account can't play now, whatever the reason. `deck`: it
 * can't be played yet. `changed` with a seat: its deck, or the lands it needs, are
 * no longer what its owner agreed to. Everyone reads these, so none names a card. */
export type LobbyProblem = {
  kind: "changed" | "not_open" | "empty_seat" | "no_deck" | "not_ready" | "busy" | "not_allowed" | "deck" | "server_offline" | "update_required" | "failed";
  seat?: number;
};
export interface LobbyView {
  id: string;
  /** Rises with every change of people, decks, server or size, which clears every Ready. */
  revision: number;
  state: "open" | "starting" | "playing" | "closed";
  /** For the host only, while the lobby is open. */
  code?: string;
  code_expires_at?: number;
  server: { name: string; online: boolean };
  /** The reader's seat. */
  you: number;
  /** Absent until they choose a deck. */
  mine?: OwnSelection;
  /** Every seat, the host's first. */
  seats: LobbySeat[];
  /** Latest lineup edit since the reader marked Ready. Only the host can edit bots or size. */
  readyReset?: { kind: "deck" | "bot"; seat: number } | { kind: "size" };
  /** Beyond what the seats show: the server, and why the last start failed. */
  problems: LobbyProblem[];
  /** Only while the viewer still has a seat in the running game. */
  game_id?: string;
}
/** What a link shows before sign-in: nobody but the host is named. */
export interface LobbyPreview {
  host: { handle: string; art: CommanderArt | null };
  players: number;
  /** People only. */
  taken: number;
  /** Bots a joining person can replace once no empty seat remains. */
  bots: number;
  /** `full`: a person sits in every seat. */
  state: "open" | "full" | "expired";
}

/** Players choose their own decks. The host chooses for bots. */
export type LobbyDeckPick = { precon: number } | { deck_id: number; deck_revision: number };
/** Requests. Every one that names a revision is refused when it is stale. */
export interface LobbyRequests {
  /** Two to six seats, as in `size`. */
  create: { server_id: string; players: number; bots?: ({ seat: number } & LobbyDeckPick)[]; request_id: string };
  /** Take a free seat first, then the highest numbered bot. The bot returns
   * when the person leaves. Either change clears everyone's Ready. */
  join: { code: string };
  /** Only "join" expresses interest. It never confirms Ready. */
  rematch: { game_id: string; action: "table" | "recap" | "join" };
  /** Follows the caller, even if other players change the lineup while the picker is open. */
  deck: LobbyDeckPick;
  /** The host's: a bot with this deck takes a free seat or changes its deck; null takes it away.
   * Refused for a person's seat. */
  bot: { revision: number; seat: number } & (LobbyDeckPick | { precon: null });
  /** The host can add bots with new seats. Removing seats never removes people. */
  size: { revision: number; players: number; bots?: ({ seat: number } & LobbyDeckPick)[] };
  /** `lands`: the `key` of the replacements they were shown, which they agree to.
   * Refused as stale if their deck needs others by now, or needs some and none are named. */
  ready: { revision: number; ready: boolean; lands?: string };
  /** The host leaving closes the lobby. */
  leave: { revision: number };
  remove: { revision: number; seat: number };
  link: object;
  close: object;
  start: { lobby_id: string; revision: number; request_id: string };
}

/** `link`: signed in, with a link that still admits people. `host` and `guest`
 * are the lobby's, or for a game its owner and everyone else in it. */
export type Caller = "anyone" | "admin" | "link" | "host" | "guest";
export interface TogetherRoute {
  method: "GET" | "POST" | "DELETE" | "GET|POST";
  /** `:name` is one path segment, a final `*` the rest. */
  path: string;
  callers: readonly Caller[];
  /** The answer to people in a shared game; everyone in a solo game is its host. */
  in_shared_game?: 409;
}
const route = (method: TogetherRoute["method"], path: string, callers: readonly Caller[]): TogetherRoute => ({ method, path, callers });
/** Shows or keeps every hand, or assumes one player: for nobody once a game is shared. */
const solo = (method: TogetherRoute["method"], path: string): TogetherRoute => ({ method, path, callers: ["host"], in_shared_game: 409 });

/** Who may call what. Anyone a row does not name gets 404, as if the thing did
 * not exist. Before that, as everywhere: signed out 401, an agent 403, and a
 * native call without a seat's bearer 401.
 * Only administrators may create lobbies. */
export const LOBBY_ROUTES = {
  create: route("POST", "/api/lobbies", ["admin"]),
  preview: route("GET", "/api/public/lobby-links/:code", ["anyone"]),
  join: route("POST", "/api/lobbies/join", ["link"]),
  read: route("GET", "/api/lobbies/:id", ["host", "guest"]),
  rematch: route("POST", "/api/lobbies/:id/rematch", ["host", "guest"]),
  deck: route("POST", "/api/lobbies/:id/deck", ["host", "guest"]),
  bot: route("POST", "/api/lobbies/:id/bot", ["host"]),
  size: route("POST", "/api/lobbies/:id/size", ["host"]),
  ready: route("POST", "/api/lobbies/:id/ready", ["host", "guest"]),
  leave: route("POST", "/api/lobbies/:id/leave", ["host", "guest"]),
  link: route("POST", "/api/lobbies/:id/link", ["host"]),
  remove: route("POST", "/api/lobbies/:id/remove", ["host"]),
  close: route("POST", "/api/lobbies/:id/close", ["host"]),
} as const satisfies Record<string, TogetherRoute>;
/** People in a running shared game:
 * - `pass`: anybody still playing asks the table to pass for someone away for two minutes
 *   (`PassRequest`, `PassAnswer` in game/shared/together.ts). It holds until that person is back.
 * - `say`: one of five fixed phrases, or a nudge for a visible wait of 30 seconds or more; memory only.
 * - `seat`: sitting down. It also gives the caller their seat back from the table or, after
 *   30 minutes without an answer, from the bot. The page calls it again by itself.
 * - `leave`: for good, running or paused; a bot plays on. It answers with the last view they get:
 *   a guest's next request gets 404. The host keeps `read`, `list`, `resume`, `end` and `remove`,
 *   as the game stays on their server and counts as their open game, but `seat`, `native`, `pass` and `say`
 *   answer 404. Whoever is already out gets 409.
 * A block, a ban or a deleted account sets `game_people.revoked_at` as before and now means what
 * `leave` means. The game ends only when no person plays a seat any more, or its host's account
 * or server is gone.
 * `recap`, `replay`, `rounds`, `title` and a guest's `remove` are about the caller's own record of the game,
 * which they keep after leaving and when the game is gone; nobody ever reaches another person's. */
export const GAME_ROUTES = {
  start: route("POST", "/api/games/shared", ["host"]),
  read: route("GET", "/api/games/:id", ["host", "guest"]),
  list: route("GET", "/api/games", ["host", "guest"]),
  seat: route("POST", "/api/games/:id/seat", ["host", "guest"]),
  native: route("GET|POST", "/api/games/:id/native/*", ["host", "guest"]),
  pass: route("POST", "/api/games/:id/pass", ["host", "guest"]),
  say: route("POST", "/api/games/:id/say", ["host", "guest"]),
  leave: route("POST", "/api/games/:id/leave", ["host", "guest"]),
  recap: route("GET", "/api/games/:id/recap", ["host", "guest"]),
  resume: route("POST", "/api/games/:id/resume", ["host"]),
  end: route("POST", "/api/games/:id/end", ["host"]),
  title: route("POST", "/api/games/:id/title", ["host", "guest"]),
  remove: route("DELETE", "/api/games/:id", ["host", "guest"]),
  replay: route("GET|POST", "/api/games/:id/replay", ["host", "guest"]),
  rounds: route("POST", "/api/games/:id/rounds", ["host", "guest"]),
  /** Playing a finished game's lineup again: `again` in the body. */
  again: solo("POST", "/api/games"),
  board: solo("GET", "/api/games/:id/board"),
  board_ready: solo("GET", "/api/games/:id/board/ready"),
  report: solo("POST", "/api/games/:id/report"),
  branch: solo("POST", "/api/games/:id/branch"),
  /** One's own servers: `host` is the server's owner. */
  servers: route("GET", "/api/games/servers", ["host"]),
  server_pause: route("POST", "/api/games/servers/:id/pause", ["host"]),
  server_restart: route("POST", "/api/games/servers/:id/restart", ["host"]),
} as const satisfies Record<string, TogetherRoute>;
/** Every row of both: their names overlap, so never spread one over the other. */
export const TOGETHER_ROUTES: readonly TogetherRoute[] = [...Object.values(LOBBY_ROUTES), ...Object.values(GAME_ROUTES)];
/** A row's path as a pattern whose groups are its segments, in order. */
export const routePattern = (path: string): RegExp => new RegExp(`^${path.replace(/:\w+/g, "([0-9A-Za-z]+)").replace(/\*$/, "(.+)")}$`);
