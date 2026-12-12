import { useFolders } from "../../app/Folders.tsx";
import { useState } from "react";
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
  const { decks, folderOf } = useFolders();
  const [value, setValue] = useState(String(chosen ?? current.id));
  const options = [current, ...(decks.data ?? []).filter((deck) => deck.id !== current.id)]
    .map((deck) => ({ value: String(deck.id), label: deck.name, detail: folderOf(deck.id)?.name }));
  return (
    <Dialog title={`${seatName} plays`} onClose={onClose} busy={busy}
      footer={<>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="primary" disabled={busy || !value} onClick={() => onPlay(Number(value))}>Deal</Button>
      </>}>
      <Select aria-label="Deck" data-autofocus options={options} value={value} onChange={setValue} />
      {decks.error && <ErrorLine>{decks.error}</ErrorLine>}
    </Dialog>
  );
}
