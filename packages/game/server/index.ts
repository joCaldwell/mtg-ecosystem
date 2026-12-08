import { readFileSync } from "node:fs";
import type { ApplicationFactory } from "@mtg-ecosystem/deck-builder/application";
import type { GameCoordinatorOptions } from "../shared/contracts.ts";
import { createGameCoordinator } from "./games.ts";
import { handleGameRequest } from "./routes.ts";
import { createServerRelay, type ServerRelayOptions } from "./server-relay.ts";
import { parseRelease, type ServerRelease } from "./relay-protocol.ts";
export { nativeLifecycleFromEnvironment } from "./native-lifecycle.ts";
export { nativeAdmissionFromEnvironment } from "./native-admission.ts";
export interface GameApplicationOptions extends Omit<GameCoordinatorOptions, "servers"> {
  /** Accept the owners' self-hosted servers over the relay. Each connected
   * server's identity is browser-qualified only when this says so. */
  self_hosted?: Pick<ServerRelayOptions, "browser_session_qualified" | "limits" | "release">;
}
/** The tracked `multiverse-server` download, null before the first is published. */
export function currentServerRelease(): ServerRelease | null {
  const value = JSON.parse(readFileSync(new URL("./release.json", import.meta.url), "utf8"));
  if (value === null) return null;
  return parseRelease(value) ?? (() => { throw new Error("server/release.json is not a release"); })();
}
export function gameApplication(options: GameApplicationOptions = {}): ApplicationFactory {
  return ports => {
    const { self_hosted, ...coordinator } = options;
    let games: ReturnType<typeof createGameCoordinator> | undefined;
    // A server that comes back resumes the games its absence paused.
    const relay = self_hosted && createServerRelay(ports, { release: currentServerRelease(), ...self_hosted, online: () => void games?.tick().catch(() => {}) });
    games = createGameCoordinator(ports, { ...coordinator, ...(relay ? { servers: relay.adapters } : {}) });
    return {
      matches: url => url.pathname === "/api/games" || url.pathname.startsWith("/api/games/"),
      handle: request => handleGameRequest(games!, request),
      // Removing a server drops its connection and ends its games, no result.
      ...(relay ? { upgrade: request => relay.upgrade(request), revoked: server => { relay.revoke(server); void games!.serverRemoved(server).catch(() => {}); } } : {}),
      start: () => games!.start(),
      // Stop games first so their servers hear it, then drop connections.
      close: async () => { await games!.close(); relay?.close(); },
    };
  };
}
