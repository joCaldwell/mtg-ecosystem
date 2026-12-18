import type { GameAdmission, GameLaunchResult } from "../../../shared/contracts.ts";

export function admissionMessage(admission: GameAdmission): string {
  switch (admission.state) {
    case "checking": return "Checking decks…";
    case "stale_revision": return "A chosen deck changed. Reload the page to use the latest version.";
    case "unavailable": {
      switch (admission.reason) {
        case "server_offline": return "This game’s server is offline. Start it or reconnect it, then try again.";
        case "update_required": return "This game’s server needs an update. Check its status under Play → Manage servers before resuming.";
        case "native_unconfigured": return "This site has no game server configured. Check your server options on Play.";
        case "native_unavailable": return "The game server couldn’t complete the deck check. Check its connection and try again.";
        case "session_incomplete": return "The server isn’t ready to open a live session. Check its status on Play and try again.";
        case "identity_mismatch": return "The server returned unexpected game data. Check that it’s running the version required by the site.";
        case "catalog_changed": return "The card catalog has changed since this game started. Resuming requires the original catalog.";
        case "profile_changed": return "This game uses a different rules profile. Resuming requires the original profile.";
        case "engine_changed": return "The rules engine has changed since this game started. Resuming requires the original engine version.";
        case "server_changed": return "This game was saved on a different server version. Resuming requires the original version.";
      }
    }
    case "unsupported": return (admission.seat ? `Bot ${admission.seat}'s deck: ` : "") + (admission.deck_issues?.includes("invalid_commander_pair") ? "These two commanders can't be partners." : admission.unplayable?.length ? `${admission.unplayable.length} ${admission.unplayable.length === 1 ? "card is" : "cards are"} not playable yet.` : admission.code === "companion" ? "This game profile does not support companions." : "This deck is not supported by the selected game profile.");
    case "supported": return admission.launch_ready ? "All decks are ready." : "All decks are compatible. Live games are unavailable.";
  }
}

/** Passing the deck check does not guarantee the table restarted. */
export function resumeMessage({ admission, game }: GameLaunchResult): string {
  if (admission.state !== "supported" || !admission.launch_ready) return admissionMessage(admission);
  if (game?.state === "completed" || game?.state === "interrupted") return "This game has ended and can’t be resumed.";
  if (game?.state === "provisioning") return "The server is still preparing the game.";
  if (game?.pause === "rule_fault") return "The game hit a rules error and can’t continue.";
  if (game?.pause === "consumer_failed") return "An automated opponent failed to start. Try resuming again.";
  if (game?.pause === "identity_mismatch") return "The server couldn’t verify the saved table. Check the server version before trying again.";
  return "The decks passed the check, but the server couldn’t restart the table. Check its status on Play.";
}

/** The server's reason when a 4xx answer refused the request before any game
 * existed; null when the response was lost or failed and the outcome is unknown.
 * The caller shows the reason, so it marks the host's error `shown` and the
 * host's fallback toast stays quiet (multiverse api/transport.ts ApiError). */
export function refusalMessage(failure: unknown): string | null {
  const status = (failure as { status?: unknown } | null)?.status;
  if (!(failure instanceof Error && typeof status === "number" && status >= 400 && status < 500)) return null;
  if ("shown" in failure) failure.shown = true;
  return failure.message;
}
