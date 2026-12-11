import type { GameAdmission } from "../../../shared/contracts.ts";

export function admissionMessage(admission: GameAdmission): string {
  switch (admission.state) {
    case "not_checked": return "Check compatibility to start.";
    case "checking": return "Checking deck compatibility…";
    case "stale_revision": return "A chosen deck changed. Review it and check compatibility again.";
    case "unavailable": return "Games are unavailable right now. Try again later.";
    case "unsupported": return (admission.seat ? `Opponent ${admission.seat}'s deck: ` : "") + (admission.deck_issues?.includes("invalid_commander_pair") ? "These two commanders can't be partners." : admission.unplayable?.length ? `${admission.unplayable.length} ${admission.unplayable.length === 1 ? "card is" : "cards are"} not playable yet.` : admission.code === "companion" ? "This game profile does not support companions." : "This deck is not supported by the selected game profile.");
    case "supported": return admission.launch_ready ? "This deck is ready." : "This deck is compatible. Live games are unavailable.";
  }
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
