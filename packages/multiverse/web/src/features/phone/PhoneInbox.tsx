// The inbox on a phone: a deck's waiting changes open its review page; brief
// and profile edits are ruled right here as diffs.

import { useLayoutEffect, useRef, useState } from "react";
import { useInbox } from "../../app/Inbox.tsx";
import { navigate } from "../../app/routes.ts";
import { EmptyState, Loading } from "../../ui/index.ts";
import { CommentDetail, InboxEntry, inboxEntries, InviteDetail, MentionDetail } from "../inbox/index.ts";
import { DocumentEditCard } from "../decisions/index.ts";
import styles from "./PhoneInbox.module.css";

export function PhoneInbox({ entry: entryKey }: { entry?: string }) {
  const { inbox, apply } = useInbox();
  const [openKey, setOpenKey] = useState<string | null>(entryKey ?? null);
  const selected = useRef<HTMLLIElement>(null);
  const ready = !!inbox;
  useLayoutEffect(() => { if (entryKey) selected.current?.scrollIntoView({ block: "start" }); }, [entryKey, ready]);
  if (!inbox) return <Loading />;
  const entries = inboxEntries(inbox);
  return (
    <div className={styles.page}>
      <h1 className="visually-hidden">Inbox</h1>
      {entries.length === 0 ? (
        <EmptyState icon="inbox" title="Nothing is waiting on you" />
      ) : (
        <ul className={styles.list}>
          {entries.map((entry) => (
            <li key={entry.key} className={styles.item} ref={openKey === entry.key ? selected : undefined}>
              <InboxEntry
                entry={entry}
                selected={openKey === entry.key}
                onSelect={() => entry.type === "changes"
                  ? navigate({ page: "review", deckId: entry.deckId })
                  : setOpenKey(openKey === entry.key ? null : entry.key)}
              />
              {entry.type === "edit" && openKey === entry.key && (
                <DocumentEditCard edit={entry.edit} showDeck onRuled={(result) => { apply(result.inbox); setOpenKey(null); }} />
              )}
              {entry.type === "invite" && openKey === entry.key && <InviteDetail invite={entry.invite} />}
              {entry.type === "mention" && openKey === entry.key && <MentionDetail mention={entry.mention} />}
              {entry.type === "comment" && openKey === entry.key && <CommentDetail comment={entry.comment} />}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
