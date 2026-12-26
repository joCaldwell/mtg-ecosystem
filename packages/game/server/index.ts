import { readFileSync } from "node:fs";
import type { ApplicationFactory } from "@mtg-ecosystem/deck-builder/application";
import type { GameCoordinatorOptions } from "../shared/contracts.ts";
import { createGameCoordinator } from "./games.ts";
import { hash } from "./games-admission.ts";
import { openPrecon } from "./game-view.ts";
import { handleGameRequest } from "./routes.ts";
import { createServerRelay, type ServerRelayOptions } from "./server-relay.ts";
import { parseRelease, type ServerRelease } from "./relay-protocol.ts";
import { lobbyDeck, parsePlayableAsset, playableList, type PlayableAsset, type PlayableList } from "./playable.ts";
export { nativeLifecycleFromEnvironment } from "./native-lifecycle.ts";
export { nativeAdmissionFromEnvironment } from "./native-admission.ts";
export interface GameApplicationOptions extends Omit<GameCoordinatorOptions, "servers"> {
  /** Accept the owners' self-hosted servers over the relay. Each connected
   * server's identity is browser-qualified only when this says so. */
  self_hosted?: Pick<ServerRelayOptions, "build_qualified" | "limits" | "release">;
  /** The playable list the deck builder marks cards with; defaults to release.json's. */
  playable?: { asset: PlayableAsset | null; fetchBytes?: (url: string) => Promise<Uint8Array> };
}
const trackedRelease = (): unknown => JSON.parse(readFileSync(new URL("./release.json", import.meta.url), "utf8"));
/** The tracked `multiverse-server` download, null before the first is published. */
export function currentServerRelease(): ServerRelease | null {
  const value = trackedRelease();
  if (value === null) return null;
  return parseRelease(value) ?? (() => { throw new Error("server/release.json is not a release"); })();
}
export function gameApplication(options: GameApplicationOptions = {}): ApplicationFactory {
  return ports => {
    const { self_hosted, playable: source, ...coordinator } = options;
    const playable = playableList(source ? source.asset : parsePlayableAsset(trackedRelease()), source?.fetchBytes);
    // Read inside transactions, so kept from the last time it was asked for.
    let known: PlayableList | null = null;
    const current = () => { if (!known) void playable().then(list => { known = list; }); return known; };
    let games: ReturnType<typeof createGameCoordinator> | undefined;
    // A server that comes back resumes the games its absence paused.
    const relay = self_hosted && createServerRelay(ports, { release: currentServerRelease(), ...self_hosted,
      updateBlocked: (server, user) => games!.updateBlocked(server, user), online: () => void games?.tick().catch(() => {}) });
    games = createGameCoordinator(ports, { ...coordinator, lobbyDeck: (user, choice) => lobbyDeck(ports, current(), user, choice), ...(relay ? { servers: relay.adapters } : {}) });
    return {
      matches: url => url.pathname === "/api/games" || url.pathname.startsWith("/api/games/"),
      handle: request => handleGameRequest(games!, { list: playable, ports }, request),
      // Removing a server drops its connection and ends its games, no result.
      ...(relay ? { upgrade: request => relay.upgrade(request), revoked: server => { relay.revoke(server); void games!.serverRemoved(server).catch(() => {}); } } : {}),
      tables: {
        serverStatus: server => relay?.adapters.status(server).status ?? "offline",
        rules(server) {
          const identity = relay?.adapters.adapter(server)?.identity, list = current();
          return identity && list ? hash([identity, list.sha256]) : null;
        },
        precon: id => openPrecon(ports, id),
        deck: (user, _server, choice) => lobbyDeck(ports, current(), user, choice),
        game: (actor, id) => games!.savedView(actor, id),
      },
      start: () => { current(); games!.start(); },
      // Stop games first so their servers hear it, then drop connections.
      close: async () => { await games!.close(); relay?.close(); },
    };
  };
}
