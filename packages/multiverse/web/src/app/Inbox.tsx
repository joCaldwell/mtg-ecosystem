// What is waiting on the owner, across every deck. One fetch shared by the
// sidebar badge and the inbox page; a decision's response carries the fresh
// inbox, which is applied here instead of refetching.

import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { api, type Inbox } from "../api/client.ts";
import { useQuery } from "../api/useQuery.ts";
import { Dot } from "../ui/index.ts";
import styles from "./Inbox.module.css";
import { waitingByDeck, waitingCount } from "../domain/inbox.ts";

interface InboxStore {
  inbox: Inbox | null;
  /** All open decisions, invitations and unread notices. */
  waiting: number;
  /** Playgroups shows in the nav once someone is in one or invited (DESIGN.md). */
  inPlaygroups: boolean;
  /** Null until the shared inbox is available; counts use proposals/edit groups. */
  deckWaiting: ReadonlyMap<number, number> | null;
  apply: (inbox: Inbox) => void;
  reload: () => void;
}

const InboxContext = /* @__PURE__ */ createContext<InboxStore>({ inbox: null, waiting: 0, inPlaygroups: false, deckWaiting: null, apply: () => {}, reload: () => {} });

export function InboxProvider({ children }: { children: ReactNode }) {
  const query = useQuery(() => api.getInbox(), [], "inbox");
  const [inbox, setInbox] = useState<Inbox | null>(null);
  useEffect(() => {
    if (query.data) setInbox(query.data);
  }, [query.data]);
  const deckWaiting = useMemo(() => inbox ? waitingByDeck(inbox) : null, [inbox]);
  const apply = useCallback((next: Inbox) => setInbox(next), []);
  return (
    <InboxContext.Provider value={{ inbox, waiting: inbox ? waitingCount(inbox) : 0, inPlaygroups: !!inbox && (inbox.playgroups.member_of > 0 || inbox.playgroups.invites.length > 0), deckWaiting, apply, reload: query.reload }}>
      {children}
    </InboxContext.Provider>
  );
}

/** Only unread comments and mentions get a dot. The total includes open decisions. */
export function InboxCount({ className }: { className?: string }) {
  const { waiting, inbox } = useInbox();
  if (!waiting || !inbox) return null;
  const unread = inbox.comments.length + inbox.playgroups.mentions.length;
  return <span className={`${styles.count} ${className ?? ""}`}>
    {unread > 0 && <Dot className={styles.unread} aria-hidden="true" />}
    {waiting}<span className="visually-hidden"> waiting{unread > 0 && `, ${unread} unread`}</span>
  </span>;
}

export function useInbox(): InboxStore {
  return useContext(InboxContext);
}
