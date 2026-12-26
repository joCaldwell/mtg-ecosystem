import { sizeText, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { Computed, Finding } from "../api/client.ts";

// The server reports only failing checks (src/deck/checks.ts). The checks
// that always run and read straight off `computed`, or off the absence of
// their finding key, can be named as passing without recounting anything.
// Conditional checks (pairs, engines, companions, power) are left out: their
// absence does not mean they ran.
export function passingChecks(checks: Finding[], computed: Computed, format: Format): string[] {
  const clear = (...codes: Computed["problems"][number]["code"][]) => !computed.problems.some((p) => codes.includes(p.code));
  const failed = (...prefixes: string[]) => checks.some((f) => prefixes.some((p) => f.key === p || f.key.startsWith(`${p}:`)));
  return [
    clear("size") && `${sizeText(format)} cards`,
    computed.side_count > 0 && clear("sideboard_size") && `Sideboard of up to ${format.sideboard}`,
    format.commanders && clear("commanders") && !failed("commander_ineligible") && "Eligible commander",
    format.commanders && clear("color_identity") && "Colour identity",
    clear("banned", "not_legal", "legality_unknown") && `${format.name} legality`,
    clear("copies", "restricted") && "Copy limits",
  ].filter((label): label is string => Boolean(label));
}
