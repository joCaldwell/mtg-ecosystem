import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { DeckThumbnail } from "../mtg/index.ts";
import { BrandMark } from "./BrandMark.tsx";
import { familyOrder } from "../domain/familyOrder.ts";
import { waitingByDeck } from "../domain/inbox.ts";
// The left rail: where to go, which decks exist, and what an agent connected
// right now would be told. Decks are one click away from anywhere, and a deck
// with something waiting on the owner carries the agent colour.

import { api } from "../api/client.ts";
import { useQuery } from "../api/useQuery.ts";
import { DECK_CATEGORY_LABELS } from "../domain/deckCategory.ts";
import { usePreferences } from "./Preferences.tsx";
import { useSession } from "./Session.tsx";
import { ago, parseServerTime } from "../domain/time.ts";
import { Badge, Dot, Icon, IconButton, TextField } from "../ui/index.ts";
import { useFocus } from "./Focus.tsx";
import { useInbox } from "./Inbox.tsx";
import { href, type PageName, type Route } from "./routes.ts";
import styles from "./Sidebar.module.css";
import { VISIBILITY_ICON, VISIBILITY_LABEL } from "../domain/visibility.ts";

const NAV: Array<{ page: PageName | "play"; label: string; icon: "home" | "globe" | "people" | "play" | "inbox" | "decks" | "memories" | "activity" | "settings" }> = [
  { page: "home", label: "Home", icon: "home" },
  { page: "decks", label: "My decks", icon: "decks" },
  { page: "browse", label: "Browse", icon: "globe" },
  { page: "playgroups", label: "Playgroups", icon: "people" },
  { page: "play", label: "Play", icon: "play" },
  { page: "inbox", label: "Inbox", icon: "inbox" },
  { page: "memories", label: "Memories", icon: "memories" },
  { page: "activity", label: "Activity", icon: "activity" },
  { page: "settings", label: "Settings", icon: "settings" },
];


/** `brand` is off inside the tablet drawer, whose title already names it. */
export function Sidebar({ route, brand = true, collapsed = false, onToggle, toggleDisabled = false }: {
  route: Route; brand?: boolean; collapsed?: boolean; onToggle?: () => void; toggleDisabled?: boolean;
}) {
  const { waiting, inbox, inPlaygroups } = useInbox();
  const deckWaiting = useMemo(() => inbox ? waitingByDeck(inbox) : new Map<number, number>(), [inbox]);
  const { focus } = useFocus();
  const { session } = useSession();
  const { hasAgentActivity, hasMemories } = usePreferences();
  const decks = useQuery(() => api.listDecks(), [], "decks");
  const connections = useQuery(() => api.agentConnections(), [], "agents");
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  const [deckQuery, setDeckQuery] = useState("");
  const filterInput = useRef<HTMLInputElement>(null);
  const deckNav = useRef<HTMLElement>(null);
  const canFilter = brand && !collapsed && (decks.data?.length ?? 0) > 8;
  const query = canFilter ? deckQuery.trim().toLocaleLowerCase() : "";
  const orderedDecks = familyOrder(decks.data ?? []);
  const shownDecks = orderedDecks.filter(({ deck }) => !query || [deck.name, ...deck.commanders].some(name => name.toLocaleLowerCase().includes(query)));
  const currentDeckId = route.page === "deck" || route.page === "playtest" ? route.deckId : null;
  useLayoutEffect(() => {
    if (!brand || currentDeckId == null) return;
    const nav = deckNav.current;
    if (!nav) return;
    const reveal = () => {
      const current = nav.querySelector<HTMLElement>('a[aria-current="page"]');
      if (!current) return false; // The summaries may still be loading.
      const pane = nav.getBoundingClientRect(), item = current.getBoundingClientRect();
      // Only this rail scrolls. A later presence footer can reduce its height.
      if (item.bottom > pane.bottom) nav.scrollTop += item.bottom - pane.bottom;
      else if (item.top < pane.top) nav.scrollTop += item.top - pane.top;
      return true;
    };
    const waiting = new MutationObserver(() => { if (reveal()) waiting.disconnect(); });
    waiting.observe(nav, { childList: true, subtree: true });
    if (reveal()) waiting.disconnect();
    const sizes = new ResizeObserver(() => { reveal(); });
    sizes.observe(nav);
    return () => { waiting.disconnect(); sizes.disconnect(); };
  }, [brand, collapsed, currentDeckId, route.page]);
  const last = connections.data?.find(client => client.last_used_at !== null);
  const recent = !!last?.last_used_at && now - parseServerTime(last.last_used_at) < 5 * 60_000;
  const contact = last?.last_used_at
    ? `Last request: ${last.label} · ${ago(last.last_used_at, now)}`
    : "No agent requests yet";
  // Servers are reached from New game and belong to Play.
  const section = route.page === "live-game" || route.page === "servers" ? "play" : route.page === "playgroup" ? "playgroups" : route.page;
  // Agent pages appear once they are relevant (DESIGN.md, Navigation): Inbox while it
  // holds something, Memories and Activity once an agent is connected or they hold
  // something. The page being viewed always keeps its item.
  const connected = (connections.data?.length ?? 0) > 0;
  const shownNav = NAV.filter(item => item.page === section
    || (item.page === "inbox" ? waiting > 0
      : item.page === "playgroups" ? inPlaygroups
      : item.page === "memories" ? connected || hasMemories
      : item.page === "activity" ? connected || hasAgentActivity : true));
  const user = session.user;
  const publicPage = !!user && !!decks.data?.some(deck => deck.visibility === "public");

  const context = focus
    ? `${focus.stale ? "Last-viewed agent context (stale)" : "Current agent context"}, reported ${focus.ageMinutes} min ago: ${focus.deckName}${focus.selectedCount > 0 ? ` · ${focus.selectedCount} selected` : ""}`
    : "No deck in agent context";
  const presence = `${contact}. ${context}. Open agent settings.`;

  return (
    <aside className={`${styles.sidebar} ${collapsed ? styles.collapsed : ""} ${brand ? "" : styles.inDrawer}`} aria-label="Sidebar">
      {brand && <div className={styles.brand}>
        {onToggle && <IconButton label={collapsed ? "Expand sidebar" : "Collapse sidebar"} aria-expanded={!collapsed} onClick={toggleDisabled ? undefined : onToggle} aria-disabled={toggleDisabled} className={styles.toggle}>
          <Icon name={collapsed ? "sidebarExpand" : "sidebarCollapse"} />
        </IconButton>}
        {!collapsed && <a className={styles.brandName} href={href({ page: "home" })} aria-label="Multiverse home"><BrandMark /><span>Multiverse</span></a>}
      </div>}

      <nav className={styles.nav} aria-label="Sections">
        {shownNav.map((item) => (
          <a
            key={item.page}
            href={href({ page: item.page })}
            className={section === item.page ? styles.current : undefined}
            aria-current={section === item.page ? "page" : undefined}
            aria-label={collapsed ? (item.page === "inbox" && waiting > 0 ? `Inbox, ${waiting} waiting` : item.label) : undefined}
            title={collapsed ? item.label : undefined}
          >
            <Icon name={item.icon} />
            <span className={styles.label}>{item.label}</span>
            {item.page === "inbox" && waiting > 0 && (
              <span className={styles.end}>
                <Badge className={styles.inboxBadge}>{waiting}</Badge>{!collapsed && <span className="visually-hidden"> waiting</span>}
              </span>
            )}
          </a>
        ))}
      </nav>

      <div className={styles.divider} />
      <span className="visually-hidden" role="status">{query && `${shownDecks.length} ${shownDecks.length === 1 ? "match" : "matches"}`}</span>
      {canFilter && <div className={styles.filter}>
        <TextField ref={filterInput} type="search" aria-label="Find a deck or commander in sidebar" placeholder="Find a deck…"
          value={deckQuery} onChange={event => setDeckQuery(event.target.value)}
          onKeyDown={event => { if (event.key === "Escape" && deckQuery) { event.preventDefault(); event.stopPropagation(); setDeckQuery(""); } }} />
      </div>}
      <nav ref={deckNav} className={styles.decks} aria-label="Decks">
        {shownDecks.map(({ deck, fork }) => {
          const open = (route.page === "deck" || route.page === "playtest") && route.deckId === deck.id;
          // The count matches the Inbox badge (proposals and edit groups); the
          // summary's own flag covers the moment before the inbox has loaded.
          const count = deckWaiting.get(deck.id) ?? 0;
          const pending = count > 0 || deck.pending_items + deck.pending_document_edits > 0;
          const waitingText = count > 0 ? `${count} ${count === 1 ? "proposal" : "proposals"} waiting` : "waiting on you";
          return (
            <a
              key={deck.id}
              href={href({ page: "deck", deckId: deck.id })}
              className={[open ? styles.current : "", fork ? styles.fork : "", deck.category === "archived" ? styles.archived : ""].join(" ")}
              aria-current={open ? "page" : undefined}
              aria-label={collapsed ? `${deck.name}${pending ? `, ${waitingText}` : ""}${deck.category !== "paper" ? `, ${DECK_CATEGORY_LABELS[deck.category]}` : ""}${deck.visibility !== "private" ? `, ${deck.visibility}` : ""}` : undefined}
              title={`${deck.name}${deck.category !== "paper" ? ` — ${DECK_CATEGORY_LABELS[deck.category]}` : ""}${pending ? ` — ${waitingText}` : ""}`}
            >
              {/* The thumbnail takes the dot's column. Expanded rows count what waits at
                  their end, as the Inbox does; the rail has no room, so a waiting deck
                  keeps a violet dot on the thumbnail's corner there. */}
              <span className={styles.lead}>
                <DeckThumbnail cards={deck.commander_art} className={styles.thumb} />
                <Dot tone={collapsed && pending ? "agent" : "neutral"} className={collapsed && pending ? styles.pending : styles.fallback} />
              </span>
              <span className={styles.name}>{deck.name}</span>
              {!collapsed && pending && (count > 0
                ? <span className={styles.waiting}><Badge aria-hidden="true" className={styles.waitingBadge}>{count}</Badge><span className="visually-hidden">, {waitingText}</span></span>
                : <span className="visually-hidden">, {waitingText}</span>)}
              {deck.visibility !== "private" && (
                <span className={styles.shared} role="img" aria-label={VISIBILITY_LABEL[deck.visibility]} title={VISIBILITY_LABEL[deck.visibility]}>
                  <Icon name={VISIBILITY_ICON[deck.visibility]} size={12} />
                </span>
              )}
            </a>
          );
        })}
        {query && shownDecks.length === 0 && <div className={styles.noMatches}>
          <span>No decks found</span>
          <button type="button" onClick={() => { setDeckQuery(""); filterInput.current?.focus(); }}>Clear filter</button>
        </div>}
      </nav>

      {/* With an agent connected, both status rows share one full-size Settings
          target; the accessible name and tooltip retain context even when names or
          the rail clip. Without one, the footer is the account. */}
      {connected ? <a href={`${href({ page: "settings" })}#connections`} className={styles.presence}
        title={`${presence} Recent requests do not mean an agent is still connected.`}>
        <span className={styles.who} aria-hidden="true">
          <Dot tone={recent ? "agent" : "neutral"} />
          <span className={styles.presenceText}>
            {last?.last_used_at ? <>
              <span className={styles.agent}>{last.label}</span>
              <span className={styles.when}> · request {ago(last.last_used_at, now)}</span>
            </> : contact}
          </span>
        </span>
        {!collapsed && <span className={styles.focus} aria-hidden="true">
          {focus ? <>
            <span>{focus.stale ? "Last viewed" : "Context"}</span>
            <b className={styles.focusDeck}>{focus.deckName}</b>
            {focus.stale && <span>· {focus.ageMinutes}m</span>}
            {focus.selectedCount > 0 && <span>· {focus.selectedCount} selected</span>}
          </> : "No deck in agent context"}
        </span>}
      </a> : user && <a href={publicPage ? href({ page: "user", handle: user.handle }) : href({ page: "settings" })} className={styles.account}
        aria-label={collapsed ? `@${user.handle}` : undefined} title={publicPage ? "Your public profile" : "Settings"}>
        <Icon name="profile" />
        <span className={styles.label}>@{user.handle}</span>
      </a>}
    </aside>
  );
}
