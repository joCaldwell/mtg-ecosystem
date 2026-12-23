// The cards that make a token, drawn as the list draws them, so each one
// hovers, inspects and opens its own details exactly as a row in the list.

import type { DeckToken } from "../../../domain/tokens.ts";
import { useDeckList } from "../DeckListStore.tsx";
import { useDeckUi } from "../DeckUi.tsx";
import { CardRow } from "../list/CardRow.tsx";

export function TokenProducers({ token }: { token: DeckToken }) {
  const { state: { cards, deck }, readOnly } = useDeckList();
  const ui = useDeckUi();
  const selectable = !readOnly && deck.category !== "archived";
  const selectedSet = selectable && ui.selected.length > 0 ? new Set(ui.selected) : null;
  const openId = ui.openCard?.oracleId;
  const touchSelecting = ui.selected.length > 0;
  return (
    <div>
      {token.made_by.map((p) => {
        const card = cards.find((c) => c.oracle_id === p.oracle_id)
          ?? { oracle_id: p.oracle_id, name: p.name, mana_cost: null, type_line: "", oracle_text: "", power: null, toughness: null, loyalty: null };
        return <CardRow key={p.oracle_id} card={card} quantity={p.quantity} bold={p.role === "commander"}
          selectable={selectable} selected={selectedSet?.has(p.oracle_id) ?? false} open={openId === p.oracle_id} touchSelecting={touchSelecting} />;
      })}
    </div>
  );
}
