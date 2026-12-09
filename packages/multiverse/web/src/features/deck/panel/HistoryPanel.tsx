// The History tab (contract §8): the decisions log is the deck's version history,
// and any entry can be undone. Undo writes a new entry rather than erasing one.

import { api, type LogEntry } from "../../../api/client.ts";
import { useInbox } from "../../../app/Inbox.tsx";
import { Eyebrow, Text, useToast } from "../../../ui/index.ts";
import { LogRow } from "../../decisions/index.ts";
import { useDeck, useDeckState } from "../DeckStore.tsx";
import styles from "./HistoryPanel.module.css";

export function HistoryPanel() {
  const { log, deck } = useDeckState();
  const { deckId, run } = useDeck();
  const { toast } = useToast();
  const inbox = useInbox();

  async function undo(entry: LogEntry) {
    const result = await run(() => api.undo(deckId, entry.id));
    if (!result) return;
    // Undoing a kept or skipped change puts it back in front of the owner.
    inbox.apply(result.inbox);
    if (result.skipped.length > 0)
      toast(`Undone, except what the deck had already moved past: ${result.skipped.join("; ")}.`, { duration: 12000 });
    else toast("Undone. The undo is in the log too.");
  }

  return (
    <>
      <section className={styles.section}>
        <Eyebrow as="h2">History</Eyebrow>
        {log.length === 0 ? (
          <Text tone="muted" size="sm" as="p">
            No decisions yet.
          </Text>
        ) : (
          <div className={styles.list}>
            {log.map((entry) => (
              <LogRow key={entry.id} entry={entry} onUndo={(e) => void undo(e)}
                onToggleHidden={deck.publish_decisions ? (e) => void run(() => api.hideLogEntry(deckId, e.id, !e.hidden)) : undefined} />
            ))}
          </div>
        )}
      </section>
      <Text tone="faint" size="xs" as="p">
        Shows the latest 40 entries.{deck.publish_decisions ? " This deck publishes its decisions: hide an entry to keep it off the shared page." : ""}
      </Text>
    </>
  );
}
