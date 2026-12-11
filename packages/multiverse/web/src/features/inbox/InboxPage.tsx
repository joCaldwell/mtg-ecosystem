import { useVoice } from "../../app/Preferences.tsx";
import { useEffect, useRef, useState } from "react";
import { href, navigate, useScrollRestore } from "../../app/routes.ts";
import { useMediaQuery, PANEL_QUERY } from "../../app/breakpoints.ts";
import { useInbox } from "../../app/Inbox.tsx";
import { Button, ButtonLink, EmptyState, Loading, Page, PageHeader, SplitPane, useHotkeys } from "../../ui/index.ts";
import { DocumentEditCard } from "../decisions/index.ts";
import { inboxEntries, type Entry } from "./entries.ts";
import { InboxEntry } from "./InboxEntry.tsx";
import { CommentDetail, InviteDetail, MentionDetail } from "./PlaygroupEntry.tsx";
import { ProposalHistory } from "./ProposalHistory.tsx";
import { DeckProvider } from "../deck/index.ts";
import { ReviewGate } from "../review/index.ts";
import styles from "./InboxPage.module.css";

/**
 * Everything waiting on the owner, across decks (contract §8, §11). A deck's
 * waiting changes are reviewed here, the same review as on the deck's own page.
 */
export function InboxPage({ entryKey }: { entryKey?: string }) {
  const tablet = useMediaQuery(PANEL_QUERY);
  const voice = useVoice();
  const { inbox, apply } = useInbox();
  const [history, setHistory] = useState(false);
  const [selectedKey, setSelectedKey] = useState<string | null>(null);

  const entries = inbox ? inboxEntries(inbox) : [];
  const found = entries.findIndex((e) => e.key === (entryKey ?? selectedKey));
  // Where the selection was, so one that disappears hands over to its neighbour.
  const lastIndex = useRef(0);
  const index = found >= 0 ? found : Math.min(lastIndex.current, entries.length - 1);
  const selected = entryKey && found < 0 ? null : entries[index] ?? null;
  const detailOpen = entryKey != null;
  // A deck's review stays open after Apply empties it, so its receipt and
  // Undo remain until the owner picks something else.
  // Until then the list highlights nothing, and the entry that took the
  // review's place in the list does not replace it.
  const reviewed = useRef<Extract<Entry, { type: "changes" }> | null>(null);
  const wanted = entryKey ?? selectedKey;
  const held = reviewed.current && !entries.some((e) => e.key === reviewed.current!.key) && (wanted == null || wanted === reviewed.current.key)
    ? reviewed.current : null;
  if (!held && selected?.type === "changes") reviewed.current = selected;
  useScrollRestore(inbox != null);
  useEffect(() => {
    if (index >= 0) lastIndex.current = index;
  }, [index]);

  const step = (by: number) => {
    const next = entries[Math.min(Math.max(index + by, 0), entries.length - 1)];
    if (next) {
      setSelectedKey(next.key);
      if (detailOpen) navigate({ page: "inbox", entry: next.key });
    }
  };
  useHotkeys({
    j: () => step(1),
    k: () => step(-1),
    enter: (e) => {
      if (!selected) return;
      // Native controls own Enter, including disclosure summaries.
      const target = e.target instanceof HTMLElement ? e.target.closest("button, a, summary") : null;
      if (target) return;
      if (tablet && !detailOpen) {
        e.preventDefault();
        navigate({ page: "inbox", entry: selected.key });
      }
    },
  });

  const header = (
    <>
      <a className={styles.back} href={href({ page: "inbox" })}>← Back to inbox</a>
      <PageHeader hideTitle={!(tablet && detailOpen && selected)}
        title={tablet && detailOpen && selected ? { changes: "Changes waiting", edit: "Document edit", invite: "Invite", mention: "Mention", comment: "Comment" }[selected.type] : "Inbox"}
        actions={inbox != null && !(tablet && detailOpen) ?
          <Button variant="ghost" aria-expanded={history} onClick={() => setHistory(!history)}>{history ? "Hide proposal history" : "Show proposal history"}</Button> : undefined}
      />
    </>
  );

  if (!inbox) {
    return (
      <div className={styles.page} data-detail={detailOpen || undefined}>
        <Page scroll={false} header={header}><Loading /></Page>
      </div>
    );
  }

  return (
    <div className={styles.page} data-detail={detailOpen || undefined}>
      <Page scroll={entries.length === 0 && !held} header={header}>
        {history && <div className={styles.history}><ProposalHistory unreviewed={inbox.unreviewed} /></div>}
        {entries.length === 0 && !held ? <EmptyState heading="h2" icon="inbox" title={detailOpen ? "This item is no longer waiting" : "Nothing is waiting on you"}
          action={detailOpen ? <ButtonLink href={href({ page: "inbox" })}>Back to inbox</ButtonLink>
            : undefined} /> :
        <SplitPane
          className={styles.panes}
          list={entries.length === 0 ? <EmptyState icon="inbox" title="Nothing is waiting on you" /> : entries.map((entry) => (
            <InboxEntry
              key={entry.key}
              entry={entry}
              selected={!held && entry.key === selected?.key}
              href={href({ page: "inbox", entry: entry.key })}
              onSelect={() => setSelectedKey(entry.key)}
            />
          ))}
          detail={
            held ? (
              <DeckProvider key={held.key} deckId={held.deckId}><ReviewGate heading="h2" /></DeckProvider>
            ) : selected?.type === "changes" ? (
              <DeckProvider key={selected.key} deckId={selected.deckId}><ReviewGate heading="h2" /></DeckProvider>
            ) : selected?.type === "edit" ? (
              <DocumentEditCard key={selected.key} edit={selected.edit} showDeck onRuled={(result) => apply(result.inbox)} />
            ) : selected?.type === "invite" ? (
              <InviteDetail key={selected.key} invite={selected.invite} />
            ) : selected?.type === "mention" ? (
              <MentionDetail key={selected.key} mention={selected.mention} />
            ) : selected?.type === "comment" ? (
              <CommentDetail key={selected.key} comment={selected.comment} />
            ) : (
              <div className={styles.empty}>
                <EmptyState icon="inbox" title={detailOpen ? "This item is no longer waiting" : voice("Nothing is waiting on you", "Your decisions are queued for your agent's next session")} />
              </div>
            )
          }
        />}
      </Page>
    </div>
  );
}
