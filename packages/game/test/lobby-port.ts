import { ServiceError, type ApplicationPorts, type DeckCheck, type FrozenLobby, type LobbyPort, type LobbyProblem } from "@mtg-ecosystem/deck-builder/application";

export interface StandInLobby {
  id: string; server_id: string; revision: number;
  state: "open" | "starting" | "playing"; game_id?: string; problem?: LobbyProblem; ended: number;
  /** What the host said of the refused seat's deck, for its owner. */
  refused?: Extract<DeckCheck, { state: "blocked" }>;
  seats: FrozenLobby["seats"];
}
/** One lobby where everybody is always Ready: the game's side of a start, tried
 * without the lobby's own code. Kept in the connection, so a transaction undoes it. */
export function standInLobby(ports: ApplicationPorts, first: StandInLobby) {
  const { database: db } = ports;
  db.exec("CREATE TEMP TABLE stand_in(lobby TEXT)");
  db.prepare("INSERT INTO stand_in VALUES(?)").run(JSON.stringify(first));
  const lobby = () => JSON.parse((db.prepare("SELECT lobby FROM stand_in").get() as { lobby: string }).lobby) as StandInLobby;
  const set = (next: Partial<StandInLobby>) => { db.prepare("UPDATE stand_in SET lobby=?").run(JSON.stringify({ ...lobby(), ...next })); };
  const lobbies: LobbyPort = {
    caller(actor, id) {
      const seat = lobby().seats.find(seat => !seat.bot && seat.user_id === actor.user_id)?.seat;
      return id !== first.id || seat === undefined ? null : seat ? "guest" : "host";
    },
    freeze(actor, id, revision) {
      if (lobbies.caller(actor, id) !== "host") throw new ServiceError("This table is no longer available.", 404);
      const { state, revision: now, server_id, seats } = lobby();
      if (revision !== now) return { problem: { kind: "changed" } };
      if (state !== "open") return { problem: { kind: "not_open" } };
      set({ state: "starting" });
      return { server_id, seats };
    },
    commit(id, revision, game_id) {
      if (id !== first.id || revision !== lobby().revision || lobby().state !== "starting") throw new ServiceError("The table changed while the game was starting.", 409);
      set({ state: "playing", game_id });
    },
    release(id, revision, problem, refused) {
      if (id === first.id && revision === lobby().revision && lobby().state === "starting") set({ state: "open", revision: revision + 1, problem, refused });
    },
    ended(game_id) { if (game_id === lobby().game_id) set({ ended: lobby().ended + 1 }); },
    busy: users => lobby().state === "starting" ? users.filter(user => lobby().seats.some(seat => !seat.bot && seat.user_id === user)) : [],
  };
  return { ports: { ...ports, lobbies }, lobby, set };
}
