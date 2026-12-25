/** Playing together: what the site, the game server and both browsers agree on.
 * Imports nothing, so every side may read it. Changed only when both agree. */

/** Card art with its credit, or null where none may be shown. */
export interface CommanderArt { oracle_id: string; name: string; image_art_crop: string; artist: string }

/** A deck as everyone in the lobby sees it. Only a precon's list is open. */
export type PublicDeck = {
  kind: "precon";
  precon: number;
  name: string;
  commanders: string[];
  art: CommanderArt[];
  cards: { name: string; quantity: number; role: "card" | "commander" }[];
};
export interface LobbySeat {
  seat: number;
  /** By handle, never the sign-in name; null while the seat is free. */
  person: { handle: string; art: CommanderArt | null; online: boolean } | null;
  host: boolean;
  deck: PublicDeck | null;
  /** They agreed to exactly this revision. */
  ready: boolean;
}
/** What keeps the game from starting; `seat` where one seat is meant.
 * `not_allowed`: that account can't play now, whatever the reason. */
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
  /** Every seat, the host's first. */
  seats: LobbySeat[];
  /** Beyond what the seats show: the server, and why the last start failed. */
  problems: LobbyProblem[];
  game_id?: string;
}
/** What a link shows before sign-in: nobody but the host is named. */
export interface LobbyPreview {
  host: { handle: string; art: CommanderArt | null };
  players: number;
  taken: number;
  state: "open" | "full" | "expired";
}

/** Requests. Every one that names a revision is refused when it is stale. */
export interface LobbyRequests {
  create: { server_id: string; players: number; request_id: string };
  join: { code: string };
  deck: { revision: number; precon: number };
  ready: { revision: number; ready: boolean };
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
 * native call without a seat's bearer 401. */
export const LOBBY_ROUTES = {
  create: route("POST", "/api/lobbies", ["admin"]),
  preview: route("GET", "/api/public/lobby-links/:code", ["anyone"]),
  join: route("POST", "/api/lobbies/join", ["link"]),
  read: route("GET", "/api/lobbies/:id", ["host", "guest"]),
  deck: route("POST", "/api/lobbies/:id/deck", ["host", "guest"]),
  ready: route("POST", "/api/lobbies/:id/ready", ["host", "guest"]),
  leave: route("POST", "/api/lobbies/:id/leave", ["host", "guest"]),
  link: route("POST", "/api/lobbies/:id/link", ["host"]),
  remove: route("POST", "/api/lobbies/:id/remove", ["host"]),
  close: route("POST", "/api/lobbies/:id/close", ["host"]),
} as const satisfies Record<string, TogetherRoute>;
export const GAME_ROUTES = {
  start: route("POST", "/api/games/shared", ["host"]),
  read: route("GET", "/api/games/:id", ["host", "guest"]),
  list: route("GET", "/api/games", ["host", "guest"]),
  seat: route("POST", "/api/games/:id/seat", ["host", "guest"]),
  native: route("GET|POST", "/api/games/:id/native/*", ["host", "guest"]),
  leave: route("POST", "/api/games/:id/leave", ["guest"]),
  recap: route("GET", "/api/games/:id/recap", ["host", "guest"]),
  resume: route("POST", "/api/games/:id/resume", ["host"]),
  end: route("POST", "/api/games/:id/end", ["host"]),
  title: route("POST", "/api/games/:id/title", ["host"]),
  remove: route("DELETE", "/api/games/:id", ["host"]),
  replay: solo("GET|POST", "/api/games/:id/replay"),
  rounds: solo("POST", "/api/games/:id/rounds"),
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
