import { useVoice } from "../../app/Preferences.tsx";
import { useState } from "react";
import { api, errorWords } from "../../api/client.ts";
import { Button, ErrorLine, Field, TextArea } from "../../ui/index.ts";
import styles from "./AddMemory.module.css";

/** Write a memory yourself: it is yours from the start, and stated. */
export function AddMemory({
  scope,
  deckId,
  onAdded,
  scopeLabel,
}: {
  scope: "global" | "deck";
  deckId?: number;
  onAdded: () => void;
  scopeLabel?: string;
}) {
  const voice = useVoice();
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit() {
    setError(null);
    setBusy(true);
    try {
      await api.addMemory({ text, scope, deck_id: deckId ?? null });
      setText("");
      onAdded();
    } catch (e) {
      setError(`Couldn't save this memory. ${errorWords(e)}`);
    } finally {
      setBusy(false);
    }
  }

  return (
    <form
      method="post"
      className={styles.form}
      onSubmit={(e) => {
        e.preventDefault();
        if (text.trim() && !busy) void submit();
      }}
    >
      <Field label="New memory"><TextArea
        name="memory"
        required
        disabled={busy}
        autosize
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          e.currentTarget.setCustomValidity(e.target.value.trim() ? "" : "Write a memory before saving.");
        }}
        placeholder="Write a memory. Name cards as [[Card Name]]."
      /></Field>
      {error && <ErrorLine>{error}</ErrorLine>}
      <div className={styles.row}>
        <span className={styles.hint}>{scopeLabel ?? voice("Keep one preference or lesson and its reason. You can change it later.", "A memory you write is yours. Agents can read it and never change it.")}</span>
        <Button type="submit" size="sm" variant="primary" disabled={busy}>
          Remember
        </Button>
      </div>
    </form>
  );
}
