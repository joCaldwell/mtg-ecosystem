// Playing with friends (contract §18.9): who may ask, and what they may send.
// No lobby exists yet: every route answers as if there were nothing there.
import type { Actor } from "./actor.ts";
import { requireUi } from "./actor.ts";
import type { FrozenLobby, LobbyPort } from "./application.ts";
import { ServiceError } from "./errors.ts";
import { isAdmin } from "./safety.ts";
import type { Database } from "./sqlite.ts";
import { LOBBY_ROUTES, type Caller, type LobbyRequests } from "./together.ts";

const gone = () => new ServiceError("This table is no longer available.", 404);
const ID = /^[a-f0-9]{32}$/, CODE = /^[0-9A-Za-z]{12}$/, REQUEST = /^[A-Za-z0-9_-]{16,128}$/;

type Body = Record<string, unknown>;
function whole(value: unknown, name: string, min: number, max = Number.MAX_SAFE_INTEGER): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < min || value > max) throw new ServiceError(`${name} must be a whole number from ${min}${max < Number.MAX_SAFE_INTEGER ? ` to ${max}` : ""}`);
  return value;
}
function text(value: unknown, shape: RegExp, problem: string): string {
  if (typeof value !== "string" || !shape.test(value)) throw new ServiceError(problem);
  return value;
}
const revision = (body: Body) => whole(body.revision, "revision", 0);
/** What each route takes, rebuilt field by field. */
export const lobbyRequest = {
  create: body => ({ server_id: text(body.server_id, ID, "Choose one of your servers"), players: whole(body.players, "players", 2, 6),
    request_id: text(body.request_id, REQUEST, "Use a stable request ID (16–128 letters, numbers, _ or -)") }),
  join: body => ({ code: text(body.code, CODE, "That link is not complete") }),
  deck: body => ({ revision: revision(body), precon: whole(body.precon, "precon", 1) }),
  ready: body => {
    if (typeof body.ready !== "boolean") throw new ServiceError("ready must be true or false");
    return { revision: revision(body), ready: body.ready };
  },
  leave: body => ({ revision: revision(body) }),
  remove: body => ({ revision: revision(body), seat: whole(body.seat, "seat", 1, 5) }),
  link: () => ({}),
  close: () => ({}),
} satisfies { [K in Exclude<keyof LobbyRequests, "start">]: (body: Body) => LobbyRequests[K] };

/** Who the account is to a lobby, or null. */
export function lobbyCaller(db: Database, actor: Actor, id: string): "host" | "guest" | null {
  const row = db.prepare("SELECT l.user_id = s.user_id AS host FROM lobby_seats s JOIN game_lobbies l ON l.id = s.lobby_id WHERE l.id = ? AND s.user_id = ?").get(id, actor.user_id) as { host: number } | undefined;
  return row ? row.host ? "host" : "guest" : null;
}
/** The caller a request comes from, as the route table names them. */
function callerOf(db: Database, name: keyof typeof LOBBY_ROUTES, actor: Actor, id: string | undefined, body: Body): Caller | null {
  if (name === "create") return isAdmin(db, actor) ? "admin" : null;
  if (name === "join") return typeof body.code === "string" && db.prepare("SELECT 1 FROM game_lobbies WHERE code = ? AND code_expires_at > ?").get(body.code, Date.now()) ? "link" : null;
  return lobbyCaller(db, actor, id ?? "");
}
export function handleLobby(db: Database, name: keyof typeof LOBBY_ROUTES, actor: Actor | null, id: string | undefined, body: Body): never {
  if (name === "preview") throw gone();
  requireUi(actor!, "play with friends");
  const caller = callerOf(db, name, actor!, id, body);
  if (!caller || !(LOBBY_ROUTES[name].callers as readonly Caller[]).includes(caller)) throw gone();
  if (name !== "read") lobbyRequest[name](body);
  throw gone();
}

/** The coordinator's side. Nothing can be frozen, so nothing is ever starting. */
export const lobbyPort = (db: Database): LobbyPort => ({
  caller: (actor, id) => lobbyCaller(db, actor, id),
  freeze: (): FrozenLobby => { throw gone(); },
  commit: () => { throw new ServiceError("The table changed while the game was starting.", 409); },
  release: () => {},
  ended: () => {},
  busy: () => [],
});
