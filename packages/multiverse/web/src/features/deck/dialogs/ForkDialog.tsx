import { useDestination, useFolders } from "../../../app/Folders.tsx";
import { useId, useState, type FormEvent } from "react";
import { api } from "../../../api/client.ts";
import { navigate } from "../../../app/routes.ts";
import { Button, Dialog, ErrorLine, Field, Stack, Text, TextField } from "../../../ui/index.ts";
import { creditedArt } from "../../../domain/art.ts";
import { useDeck, useDeckState } from "../DeckStore.tsx";
import { useAttempt } from "./useAttempt.ts";

// Spec §5.3. The fork is a new deck, so its state is not applied to this
// deck's store: the route changes and the fork's own page loads it.
export function ForkDialog({ onClose }: { onClose: () => void }) {
  const { deckId } = useDeck();
  const { folderOf } = useFolders();
  const state = useDeckState();
  const { deck } = state;
  const [name, setName] = useState(`${deck.name} (fork)`);
  const { error, busy, attempt } = useAttempt();
  const destination = useDestination(folderOf(deckId)?.id, busy);
  const formId = useId();

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!name.trim() || busy) return;
    const result = await attempt(async () => {
      const fork = await api.forkDeck(deckId, name.trim());
      await destination.file(fork.state.deck.id);
      return fork;
    });
    if (!result) return;
    onClose();
    navigate({ page: "deck", deckId: result.state.deck.id });
  }

  return (
    <Dialog
      title="Fork this deck"
      art={creditedArt(state.cards.filter((c) => c.role === "commander" && !c.maybe))[0]}
      onClose={() => { if (!busy) onClose(); }}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form={formId} disabled={busy}>
            {busy ? "Forking…" : "Fork"}
          </Button>
        </>
      }
    >
      <form id={formId} method="post" onSubmit={submit}>
        <Stack gap={5}>
          <Text tone="muted" as="p">
            Copies the list, slots, tags, maybe list, brief and this deck's memories into a new Theorycrafted deck, and
            keeps this deck as it is. The two then change independently.
          </Text>
          <Field label="Name for the fork">
            <TextField
              name="name"
              required
              pattern={".*\\S.*"}
              disabled={busy}
              value={name}
              onChange={(e) => setName(e.target.value)}
              onFocus={(e) => e.currentTarget.select()}
              data-autofocus=""
            />
          </Field>
          {destination.field}
          {error ? <ErrorLine>{error}</ErrorLine> : null}
        </Stack>
      </form>
    </Dialog>
  );
}
