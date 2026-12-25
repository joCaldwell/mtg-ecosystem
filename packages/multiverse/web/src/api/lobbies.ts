import type { LobbyRematch, LobbyPreview, LobbyRequests, LobbyView } from "@mtg-ecosystem/deck-builder/contracts";
import type { SharedStart } from "@multiverse/game/contracts";
import { request } from "./transport.ts";

export type { LobbyDeckPick, LobbyPreview, LobbyProblem, LobbySeat, LobbyView, PublicDeck } from "@mtg-ecosystem/deck-builder/contracts";

type Update = "size" | "bot" | "deck" | "ready" | "link" | "remove";
type Response = { lobby: LobbyView };
export const lobbies = {
  preview: (code: string) => request<{ preview: LobbyPreview }>("GET", `/api/public/lobby-links/${code}`),
  join: (code: string) => request<Response>("POST", "/api/lobbies/join", { code }),
  create: (body: LobbyRequests["create"]) => request<Response>("POST", "/api/lobbies", body),
  get: (id: string, signal: AbortSignal) => request<Response>("GET", `/api/lobbies/${id}`, undefined, signal),
  update: <K extends Update>(id: string, action: K, body: LobbyRequests[K]) =>
    request<Response>("POST", `/api/lobbies/${id}/${action}`, body),
  leave: ({ id, revision }: LobbyView) => request<{ ok: true }>("POST", `/api/lobbies/${id}/leave`, { revision }),
  rematch: (id: string, body: LobbyRequests["rematch"], signal: AbortSignal) =>
    request<{ rematch: LobbyRematch | null }>("POST", `/api/lobbies/${id}/rematch`, body, signal),
  start: (body: LobbyRequests["start"]) => request<SharedStart>("POST", "/api/games/shared", body),
};
