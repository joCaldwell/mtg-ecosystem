import { api } from "../../../api/client.ts";
import { navigate } from "../../../app/routes.ts";
import { ConfirmDialog, ErrorLine, Text } from "../../../ui/index.ts";
import { useDeck, useDeckState } from "../DeckStore.tsx";
import { useAttempt } from "./useAttempt.ts";

// What is listed here is what deleteDeck removes: every table that refers to
// the deck cascades (schema in src/db.ts). Global memories do not refer to
// a deck and stay; a fork only loses its link to this deck (parent_id is set
// to null), so it is never deleted along with it.
export function DeleteDeckDialog({ onClose }: { onClose: () => void }) {
  const { deckId } = useDeck();
  const { deck } = useDeckState();
  const { error, busy, attempt } = useAttempt();

  async function confirm() {
    if (busy) return;
    const result = await attempt(() => api.deleteDeck(deckId));
    if (!result) return;
    onClose();
    navigate({ page: "decks" });
  }

  return (
    <ConfirmDialog
      title={`Delete ${deck.name}?`}
      confirmLabel={busy ? "Deleting…" : "Delete deck"}
      cancelLabel="Keep deck"
      tone="danger"
      onConfirm={confirm}
      onClose={onClose}
      busy={busy}
    >
      The deck, its brief and its history are removed for good; forks stay.
      <Text role="status" tone="muted" as="span" className="visually-hidden">{busy ? "Deleting the deck." : ""}</Text>
      {error ? <ErrorLine>{error}</ErrorLine> : null}
    </ConfirmDialog>
  );
}
