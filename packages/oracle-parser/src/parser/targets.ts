/** Whether text chooses a target (CR 115.1). A reflexive ability announces its
 * own targets later (603.12, 603.3d), so what it chooses isn't counted. */
export function hasTarget(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(hasTarget);
  const node = value as Record<string, unknown>;
  if (node.effect === "create-reflexive-trigger") return false;
  return "selectionId" in node || node.ref === "target" || node.ref === "any-target"
    || node.player === "target-player" || node.player === "target-opponent" || Object.values(node).some(hasTarget);
}
