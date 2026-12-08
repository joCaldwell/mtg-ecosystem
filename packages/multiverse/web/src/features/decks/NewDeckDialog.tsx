import { useId, useState, type FormEvent } from "react";
import type { CardData } from "../../api/client.ts";
import { Button, Dialog, ErrorNote, Eyebrow, Field, Text, TextField } from "../../ui/index.ts";
import { CommanderSearch } from "./CommanderSearch.tsx";
import { freeDeckName, startDeck } from "./startDeck.ts";
import styles from "./NewDeckDialog.module.css";

/** Creates a deck and opens it. The commander comes first and names the deck;
 *  the name stays editable, and a deck can start without one. */
export function NewDeckDialog({ onClose }: { onClose: () => void }) {
  const formId = useId();
  const [commander, setCommander] = useState<CardData | null>(null);
  const [withoutCommander, setWithoutCommander] = useState(false);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function pick(card: CardData) {
    setCommander(card);
    setError(null);
    setName(card.name);
    // A taken name gets a suffix, unless the owner has already typed their own.
    const free = await freeDeckName(card.name).catch(() => card.name);
    setName(current => current === card.name ? free : current);
  }
  async function create(e: FormEvent) {
    e.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      await startDeck(name.trim(), commander?.oracle_id);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  }
  const naming = commander !== null || withoutCommander;

  return (
    <Dialog
      title="New deck"
      busy={busy}
      onClose={() => { if (!busy) onClose(); }}
      footer={
        <>
          {!naming && <Button variant="ghost" onClick={() => setWithoutCommander(true)}>Start without a commander</Button>}
          {naming && <Button type="submit" form={formId} variant="primary" disabled={busy}>
            {busy ? "Creating…" : "Create deck"}
          </Button>}
        </>
      }
    >
      <form id={formId} method="post" onSubmit={create} className={styles.form}>
        {!naming && <CommanderSearch autoFocus onPick={card => void pick(card)} />}
        {commander && <div className={styles.picked}>
          <div className={styles.pickedCard}>
            <Eyebrow>Commander</Eyebrow>
            <strong>{commander.name}</strong>
            <Text size="sm" tone="muted" as="div">{commander.type_line}</Text>
          </div>
          <Button variant="ghost" size="sm" disabled={busy} onClick={() => { setCommander(null); setName(""); }}>Change</Button>
        </div>}
        {naming && <Field label="Deck name">
          <TextField name="name" required pattern={".*\\S.*"} autoFocus disabled={busy} value={name} onChange={(e) => setName(e.target.value)} autoComplete="off" />
        </Field>}
        {error && <ErrorNote>{error}</ErrorNote>}
      </form>
    </Dialog>
  );
}
