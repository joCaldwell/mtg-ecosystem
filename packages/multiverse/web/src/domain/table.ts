import type {
  TableCard,
  TableObject,
  Zone,
  TableRow,
} from "../api/client.ts";
export type { TableCard, TableObject, Zone, TableRow };
export const TABLE_ZONES: Zone[] = [
  "library",
  "command",
  "companion",
  "graveyard",
  "exile",
  "stack",
  "hand",
  "battlefield",
];
export const ZONE_LABELS: Record<Zone, string> = {
  library: "Library",
  command: "Command zone",
  companion: "Companion",
  graveyard: "Graveyard",
  exile: "Exile",
  stack: "Stack",
  hand: "Hand",
  battlefield: "Battlefield",
};
export const ROW_LABELS: Record<TableRow, string> = {
  creatures: "Creatures",
  permanents: "Other permanents",
  lands: "Lands",
};
export function faceOf(card: TableCard, face = 0) {
  return card.faces[face] ?? card;
}
