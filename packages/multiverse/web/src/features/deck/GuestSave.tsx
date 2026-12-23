import { useEffect, useState, useSyncExternalStore } from "react";
import { pendingSave, resolveSave } from "../../api/guest-client.ts";
import { errorWords } from "../../api/client.ts";
import { navigate } from "../../app/routes.ts";
import { Button, ConfirmDialog, Dialog, Icon, Row, Text, useToast } from "../../ui/index.ts";
import { useDeck } from "./DeckStore.tsx";
import { useDeckUi } from "./DeckUi.tsx";
import styles from "./GuestSave.module.css";

function subscribe(change: () => void) {
  window.addEventListener("guest-library", change);
  return () => window.removeEventListener("guest-library", change);
}

function useDraft() {
  const { deckId } = useDeck();
  return useSyncExternalStore(subscribe, () => pendingSave(deckId));
}

export function GuestStatus() {
  const draft = useDraft();
  const ui = useDeckUi();
  const [info, show] = useState(false);
  return <>
    <button type="button" className={draft ? styles.warn : styles.saved}
      onClick={() => draft ? document.getElementById("guest-save")?.focus() : show(true)}>
      <Icon name={draft ? "warning" : "check"} size={14} />
      {draft ? draft.reason === "conflict" ? "Two versions" : "Changes not saved" : "Saved in this browser"}
    </button>
    {info && <Dialog title="Saved in this browser" onClose={() => show(false)} footer={<>
      <Button onClick={() => { show(false); ui.openDialog("export"); }}>Export list</Button>
      <Button variant="primary" onClick={() => show(false)}>Done</Button>
    </>}>
      <Text as="p">Anyone using this browser profile can open this deck. Clearing site data removes it. Export the card list to keep a copy elsewhere.</Text>
    </Dialog>}
  </>;
}

export function GuestRecovery() {
  const draft = useDraft();
  const { deckId, apply } = useDeck();
  const ui = useDeckUi();
  const { toast } = useToast();
  const [confirm, ask] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (draft) document.getElementById("guest-save")?.scrollIntoView({ block: "nearest" });
  }, [draft]);
  if (!draft) return null;
  const conflict = draft.reason === "conflict";
  async function resolve(choice: "copy" | "discard" | "retry") {
    setBusy(true);
    try {
      const result = await resolveSave(deckId, choice);
      if (!result) navigate({ page: "decks" });
      else if ("reload" in result) {
        // Drop the old tab’s open form drafts as well as its pending snapshot.
        window.location.reload();
      } else if (choice === "copy") {
        navigate({ page: "deck", deckId: result.state.deck.id });
        toast("You’re editing the copy.");
      } else {
        apply(result);
        if (choice === "retry") toast("Your changes were saved.");
      }
    } catch (error) { toast(errorWords(error), { tone: "error" }); }
    finally { setBusy(false); ask(false); }
  }
  return <div className={styles.banner} id="guest-save" tabIndex={-1} role="alert">
    <div>
      <strong>{conflict ? "Another tab changed this deck" : "This browser couldn’t save your changes"}</strong>
      <Text as="p" tone="muted">{conflict ? "Keep both to save these edits as a copy. Loading the newer version discards them."
        : "Your edits are still in this tab. Try again or export the list before closing it."}</Text>
    </div>
    <Row gap={3} wrap>
      <Button disabled={busy} onClick={() => conflict ? ask(true) : ui.openDialog("export")}>{conflict ? "Load newer" : "Export list"}</Button>
      <Button disabled={busy} variant="primary" onClick={() => void resolve(conflict ? "copy" : "retry")}>{conflict ? "Keep both" : "Try again"}</Button>
    </Row>
    {confirm && <ConfirmDialog title="Load the newer version?" confirmLabel="Discard edits" tone="danger" busy={busy}
      onClose={() => ask(false)} onConfirm={() => void resolve("discard")}>
      This will discard the edits in this tab. If the deck was deleted, you’ll return to My decks.
    </ConfirmDialog>}
  </div>;
}
