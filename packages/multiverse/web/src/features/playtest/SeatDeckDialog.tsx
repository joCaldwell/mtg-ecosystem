import { useEffect, useState } from "react";
import { api, errorWords, type DeckSummary } from "../../api/client.ts";
import { Button, Dialog, ErrorLine, Select } from "../../ui/index.ts";

/** Chooses the deck a seat plays: this test's deck (a mirror) or another of
 * the player's own. The server deals it with the same access as opening it. */
export function SeatDeckDialog({ seatName, current, chosen, busy, onPlay, onClose }: {
  seatName: string;
  /** The deck under test. */
  current: { id: number; name: string };
  /** The deck the seat plays now, if any. */
  chosen: number | null;
  busy: boolean;
  onPlay: (deckId: number) => void;
  onClose: () => void;
}) {
  const [decks, setDecks] = useState<Pick<DeckSummary, "id" | "name">[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [value, setValue] = useState(String(chosen ?? current.id));
  useEffect(() => {
    const abort = new AbortController();
    void api.listDecks().then(
      (list) => { if (!abort.signal.aborted) setDecks(list); },
      (e) => { if (!abort.signal.aborted) setError(`Couldn't load your other decks. ${errorWords(e)}`); },
    );
    return () => abort.abort();
  }, []);
  const options = [current, ...(decks ?? []).filter((deck) => deck.id !== current.id)]
    .map((deck) => ({ value: String(deck.id), label: deck.name }));
  return (
    <Dialog title={`${seatName} plays`} onClose={onClose} busy={busy}
      footer={<>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="primary" disabled={busy || !value} onClick={() => onPlay(Number(value))}>Deal</Button>
      </>}>
      <Select aria-label="Deck" data-autofocus options={options} value={value} onChange={setValue} />
      {error && <ErrorLine>{error}</ErrorLine>}
    </Dialog>
  );
}
