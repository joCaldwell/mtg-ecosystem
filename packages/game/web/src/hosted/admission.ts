import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import type { GameAdmission, GameLaunchResult } from "../../../shared/contracts.ts";

// CardGapCode from the host's deck inspection. Keep diagnostic details out of Play.
function cardReason(code: string, format: string): string {
  switch (code) {
    case "unsupported_commander_type": return "can't be a commander";
    case "not_legal": return `isn't legal in ${format}`;
    case "banned": return `is banned in ${format}`;
    case "restricted": return `is limited to one copy in ${format}`;
    case "color_identity": return "is outside the commander's color identity";
    case "basic_land_color": return "can produce a color outside the commander's color identity";
    case "invalid_quantity": return "has an invalid quantity";
    case "duplicate_oracle_id": return "is listed more than once";
    case "too_many_copies": return `has more copies than ${format} allows`;
    case "invalid_oracle_id":
    case "archive_missing": return "wasn't found in the card catalog";
    default: return "isn't playable in live games yet";
  }
}

/** Show a single refusal inline. Keep the list for decks with several issues. */
export function admissionNotice(admission: GameAdmission) {
  if (admission.state !== "unsupported") return { message: statusMessage(admission), cards: [] };
  if (admission.deck_issues?.includes("outside_with_sideboard")) {
    return { message: "Learn and outside-game cards require empty sideboards at this table.", cards: [] };
  }
  const prefix = admission.seat ? `Bot ${admission.seat}'s deck: ` : "";
  const format = formatOf(admission.format).name;
  const cards = (admission.unplayable ?? []).map(card => {
    const codes = card.reasons.map(reason => reason.split(":", 1)[0]!);
    const reason = [...new Set(codes.map(code => cardReason(code, format)))].join(" and ");
    const hint = codes.includes("unsupported_commander_type") ? " Try a legendary creature." : "";
    return { id: card.oracle_id, name: card.name || "This card", reason: `${reason}.${hint}` };
  });
  if (admission.deck_issues?.includes("invalid_commander_pair")) {
    return { message: prefix + "These two commanders can't be partners.", cards };
  }
  if (cards.length === 1) {
    const { name, reason } = cards[0]!;
    return { message: `${prefix}${name} ${reason}`, cards: [] };
  }
  if (cards.length) return { message: `${prefix}${cards.length} cards need attention.`, cards };
  const message = admission.code === "companion" ? "This game profile does not support companions." : "This deck is not supported by the selected game profile.";
  return { message: prefix + message, cards };
}

export function admissionMessage(admission: GameAdmission): string {
  return admissionNotice(admission).message;
}

function statusMessage(admission: Exclude<GameAdmission, { state: "unsupported" }>): string {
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
