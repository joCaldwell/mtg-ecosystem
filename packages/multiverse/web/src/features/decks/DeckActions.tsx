import { useFolders } from "../../app/Folders.tsx";
import type { DeckSummary } from "../../api/client.ts";
import { Menu } from "../../ui/index.ts";

export type DeckAction = "rename" | "category" | "delete";

export function DeckActions({ deck, onAction }: { deck: DeckSummary; onAction: (action: DeckAction) => void }) {
  const { edit } = useFolders();
  return (
    <Menu
      label="Actions"
      icon="more"
      ariaLabel={`Actions for ${deck.name}`}
      size="sm"
      align="end"
      items={[
        { id: "rename", label: "Rename", disabled: deck.category === "archived", onSelect: () => onAction("rename") },
        { id: "move", label: "Move to folder", onSelect: () => edit({ kind: "move", deck: deck.id }) },
        { id: "category", label: "Change lifecycle", onSelect: () => onAction("category") },
        { id: "delete", label: "Delete", disabled: deck.category === "archived", tone: "cut", separated: true, onSelect: () => onAction("delete") },
      ]}
    />
  );
}
