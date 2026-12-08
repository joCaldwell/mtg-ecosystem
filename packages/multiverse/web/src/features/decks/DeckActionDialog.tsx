import { useVoice } from "../../app/Preferences.tsx";
import { useId, useState, type FormEvent } from "react";
import { api, errorWords, type DeckCategory, type DeckSummary } from "../../api/client.ts";
import { DECK_CATEGORY_LABELS, DECK_CATEGORY_OPTIONS } from "../../domain/deckCategory.ts";
import { creditedArt } from "../../domain/art.ts";
import { Button, ConfirmDialog, Dialog, ErrorLine, Field, Select, Stack, TextField, useToast } from "../../ui/index.ts";
import type { DeckAction } from "./DeckActions.tsx";

export function DeckActionDialog({ deck, action, onClose, onSaved }: {
  deck: DeckSummary;
  action: DeckAction;
  onClose: () => void;
  onSaved: () => void;
}) {
  const voice = useVoice();
  const formId = useId();
  const { toast } = useToast();
  const [name, setName] = useState(deck.name);
  const [category, setCategory] = useState<DeckCategory>(deck.category);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const art = creditedArt(deck.commander_art)[0];
  const unchanged = action === "rename" ? name.trim() === deck.name : action === "category" ? category === deck.category : false;

  async function submit(e?: FormEvent) {
    e?.preventDefault();
    if (busy || unchanged || (action === "rename" && !name.trim())) return;
    setBusy(true);
    setError(null);
    try {
      if (action === "rename") {
        await api.renameDeck(deck.id, name.trim());
        toast(`Renamed "${deck.name}" to "${name.trim()}".`, { art });
      } else if (action === "category") {
        await api.setDeckCategory(deck.id, category);
        toast(`"${deck.name}" is now ${DECK_CATEGORY_LABELS[category]}.`, { art });
      } else {
        await api.deleteDeck(deck.id);
        toast(`Deleted "${deck.name}".`, { art });
      }
      onSaved();
      onClose();
    } catch (err) {
      setError(`Couldn't ${action === "delete" ? "delete" : "save"} this deck. ${errorWords(err)}`);
      setBusy(false);
    }
  }

  if (action === "delete")
    return (
      <ConfirmDialog
        title={`Delete ${deck.name}?`}
        confirmLabel={busy ? "Deleting…" : "Delete deck"}
        cancelLabel="Keep deck"
        tone="danger"
        busy={busy}
        onConfirm={() => void submit()}
        onClose={onClose}
      >
        The deck, its brief and its history are removed for good; forks stay.
        {error && <ErrorLine>{error}</ErrorLine>}
      </ConfirmDialog>
    );

  return (
    <Dialog
      title={action === "rename" ? "Rename deck" : "Change lifecycle"}
      art={art}
      onClose={() => { if (!busy) onClose(); }}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>Cancel</Button>
          <Button type="submit" form={formId} variant="primary" disabled={busy || unchanged}>
            {busy ? "Saving…" : "Save changes"}
          </Button>
        </>
      }
    >
      <form id={formId} method="post" onSubmit={submit}>
        <Stack gap={4}>
          {action === "rename" ? (
            <Field label="Deck name">
              <TextField name="name" required pattern={".*\\S.*"} data-autofocus value={name} disabled={busy} onFocus={(e) => e.currentTarget.select()} onChange={(e) => setName(e.target.value)} autoComplete="off" />
            </Field>
          ) : (
            <Field label={`Lifecycle for ${deck.name}`} hint={voice("Paper is a deck you play. Theorycrafted is a work in progress. Archived is read-only. Only you can change this.", "Paper requires agent card proposals; Theorycrafted allows direct agent card edits; Archived is read-only. Only you can change lifecycle.")}>
              <Select data-autofocus options={DECK_CATEGORY_OPTIONS.map(({ value, label }) => ({ value, label }))} value={category} disabled={busy} onChange={(value) => setCategory(value as DeckCategory)} />
            </Field>
          )}
          {error && <ErrorLine>{error}</ErrorLine>}
        </Stack>
      </form>
    </Dialog>
  );
}
