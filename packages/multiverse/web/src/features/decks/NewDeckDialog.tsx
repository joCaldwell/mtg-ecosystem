import { DEFAULT_FORMAT, formatOf, FORMATS } from "@mtg-ecosystem/deck-builder/formats";
import { useDestination } from "../../app/Folders.tsx";
import { useEffect, useId, useState, type FormEvent } from "react";
import { errorWords, type CardData } from "../../api/client.ts";
import { Button, Dialog, ErrorLine, Field, Select, Text, TextField } from "../../ui/index.ts";
import { CommanderSearch } from "./CommanderSearch.tsx";
import { nextFreeName, startDeck, takenDeckNames } from "./startDeck.ts";
import styles from "./NewDeckDialog.module.css";

/** Creates a deck and opens it. In a format with commanders the commander comes
 *  first and names the deck; the name stays editable, and a deck can start without one. */
export function NewDeckDialog({ folder, onClose }: { folder?: string; onClose: () => void }) {
  const formId = useId();
  const [format, setFormat] = useState(DEFAULT_FORMAT.id);
  const [commander, setCommander] = useState<CardData | null>(null);
  const [withoutCommander, setWithoutCommander] = useState(false);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const destination = useDestination(folder, busy);
  const [error, setError] = useState<string | null>(null);
  // The owner's deck names, so a taken one is caught before Create.
  const [taken, setTaken] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => { void takenDeckNames().then(setTaken, () => {}); }, []);
  // A commander's name gets a suffix, unless the owner has already typed their own.
  useEffect(() => { if (commander) setName(current => current === commander.name ? nextFreeName(current, taken) : current); }, [commander, taken]);
  const clash = taken.has(name.trim().toLocaleLowerCase());

  function pick(card: CardData) {
    setCommander(card);
    setError(null);
    setName(card.name);
  }
  async function create(e: FormEvent) {
    e.preventDefault();
    if (!name.trim() || clash || busy) return;
    setBusy(true);
    setError(null);
    try {
      await startDeck(name.trim(), format, commander?.oracle_id, destination.file);
      onClose();
    } catch (err) {
      setError(`Couldn't create this deck. ${errorWords(err)}`);
      setBusy(false);
    }
  }
  const naming = commander !== null || withoutCommander || !formatOf(format).commanders;

  return (
    <Dialog
      title="New deck"
      busy={busy}
      onClose={() => { if (!busy) onClose(); }}
      footer={
        <>
          {!naming && <Button onClick={() => setWithoutCommander(true)}>Start without a commander</Button>}
          {naming && <Button type="submit" form={formId} variant="primary" disabled={busy || clash}>
            {busy ? "Creating…" : "Create deck"}
          </Button>}
        </>
      }
    >
      <form id={formId} method="post" onSubmit={create} className={styles.form}>
        <Field label="Format"><Select disabled={busy} value={format} options={FORMATS.map(({ id, name }) => ({ value: id, label: name }))}
          onChange={id => { setFormat(id); if (!formatOf(id).commanders && commander) { setCommander(null); setName(""); } }} /></Field>
        {!naming && <CommanderSearch autoFocus onPick={pick} />}
        {commander && <div className={styles.picked}>
          <div className={styles.pickedCard}>
            <strong>{commander.name}</strong>
            <Text size="sm" tone="muted" as="div">{commander.type_line}</Text>
          </div>
          <Button variant="ghost" size="sm" disabled={busy} onClick={() => { setCommander(null); setName(""); }}>Change</Button>
        </div>}
        {naming && <Field label="Deck name">
          <TextField name="name" required pattern={".*\\S.*"} autoFocus disabled={busy} value={name} onChange={(e) => setName(e.target.value)} autoComplete="off" />
        </Field>}
        {naming && destination.field}
        {clash ? <ErrorLine action={{ label: `Use “${nextFreeName(name.trim(), taken)}”`, onAction: () => setName(nextFreeName(name.trim(), taken)) }}>
          You already have a deck with this name.</ErrorLine>
          : error && <ErrorLine>{error}</ErrorLine>}
      </form>
    </Dialog>
  );
}
