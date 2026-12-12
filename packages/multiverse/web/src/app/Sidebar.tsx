import { useLayoutEffect, useRef, useState } from "react";
import { Avatar, DeckThumbnail } from "../mtg/index.ts";
import { BrandMark } from "./BrandMark.tsx";
import { GroupControl, useFolders } from "./Folders.tsx";
import { FolderGroups, useDeckDrag } from "./FolderGroups.tsx";
// The left rail: where to go and which decks exist, with icons and labels. Decks are
// one click away from anywhere; what waits on the owner is an ivory count.

import { api } from "../api/client.ts";
import { useQuery } from "../api/useQuery.ts";
import { DECK_CATEGORY_LABELS } from "../domain/deckCategory.ts";
import { VISIBILITY_ICON, VISIBILITY_LABEL } from "../domain/visibility.ts";
import { usePreferences } from "./Preferences.tsx";
import { useSession } from "./Session.tsx";
import { useSignOut } from "./useSignOut.ts";
import { ContextMenu, type ContextMenuTarget, Dot, Icon, IconButton, TextField } from "../ui/index.ts";
import { useInbox } from "./Inbox.tsx";
import { href, type PageName, type Route } from "./routes.ts";
import styles from "./Sidebar.module.css";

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


const NONE: ReadonlyMap<number, number> = new Map();

/** `brand` is off inside the tablet drawer, whose title already names it. */
export function Sidebar({ route, brand = true, collapsed = false, onToggle, toggleDisabled = false }: {
  route: Route; brand?: boolean; collapsed?: boolean; onToggle?: () => void; toggleDisabled?: boolean;
}) {
  const { waiting, inPlaygroups, deckWaiting: counts } = useInbox();
  const deckWaiting = counts ?? NONE;
  const { session } = useSession();
  const { signOut, signingOut } = useSignOut();
  const { hasAgentActivity, hasMemories } = usePreferences();
  const { decks, visibleGroups, layout, folderOf, edit } = useFolders();
  const drag = useDeckDrag();
  const [menu, setMenu] = useState<{ target: ContextMenuTarget; deck: number; name: string } | null>(null);
  const connections = useQuery(() => api.agentConnections(), [], "agents");
  const [deckQuery, setDeckQuery] = useState("");
  const filterInput = useRef<HTMLInputElement>(null);
  const deckNav = useRef<HTMLElement>(null);
  const canFilter = !collapsed && ((decks.data?.length ?? 0) > 8 || layout.folders.length > 0);
  const query = canFilter ? deckQuery.trim().toLocaleLowerCase() : "";
  const orderedDecks = visibleGroups.flatMap(group => group.rows);
  const shownDecks = orderedDecks.filter(({ deck }) => !query || [deck.name, ...deck.commanders, folderOf(deck.id)?.name ?? (layout.folders.length ? "Unfiled" : "")].some(name => name.toLocaleLowerCase().includes(query)));
  const currentDeckId = route.page === "deck" || route.page === "review" || route.page === "playtest" ? route.deckId : null;
  useLayoutEffect(() => {
    if (!brand || currentDeckId == null) return;
    const nav = deckNav.current;
    if (!nav) return;
    const reveal = () => {
      const current = nav.querySelector<HTMLElement>('a[aria-current="page"], [data-active="true"]');
      if (!current) return false; // The summaries may still be loading.
      const pane = nav.getBoundingClientRect(), item = current.getBoundingClientRect();
      // Only this rail scrolls.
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
  }, [brand, collapsed, currentDeckId, route.page, layout.revision]);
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
              <span className={styles.count}>{waiting}{!collapsed && <span className="visually-hidden"> waiting</span>}</span>
            )}
          </a>
        ))}
      </nav>

      {collapsed ? <div className={styles.divider} /> : <div className={styles.heading}>
        <h2>Your decks</h2>
        <GroupControl rail />
        <IconButton size={brand ? "sm" : "touch"} label="New folder" aria-haspopup="dialog" onClick={() => edit({ kind: "create" })}>
          <Icon name="folderPlus" size={16} />
        </IconButton>
        <IconButton size={brand ? "sm" : "touch"} label="Add deck" aria-haspopup="dialog" onClick={() => edit({ kind: "newDeck" })}>
          <Icon name="plus" size={16} />
        </IconButton>
      </div>}
      <span className="visually-hidden" role="status">{query && `${shownDecks.length} ${shownDecks.length === 1 ? "match" : "matches"}`}</span>
      {canFilter && <div className={styles.filter}>
        <TextField ref={filterInput} type="search" aria-label="Find a deck or commander in sidebar" placeholder={layout.folders.length ? "Find a deck or folder…" : "Find a deck…"}
          value={deckQuery} onChange={event => setDeckQuery(event.target.value)}
          onKeyDown={event => { if (event.key === "Escape" && deckQuery) { event.preventDefault(); event.stopPropagation(); setDeckQuery(""); } }} />
      </div>}
      <nav ref={deckNav} className={styles.decks} aria-label="Decks">
        <FolderGroups rail collapsed={collapsed} filtered={!!query} current={currentDeckId} rows={shownDecks}>
          {members => members.map(({ deck, fork }) => {
            const open = (route.page === "deck" || route.page === "review" || route.page === "playtest") && route.deckId === deck.id;
            // The count matches the Inbox badge (waiting changes and edit groups); the
            // summary's own flag covers the moment before the inbox has loaded.
            const count = deckWaiting.get(deck.id) ?? 0;
            const pending = count > 0 || deck.pending_items + deck.pending_document_edits > 0;
            const waitingText = count > 0 ? `${count} ${count === 1 ? "change" : "changes"} waiting` : "waiting on you";
            const label = `${deck.name}${pending ? ` ${waitingText}` : ""}, ${DECK_CATEGORY_LABELS[deck.category]}${deck.visibility !== "private" ? `, ${deck.visibility}` : ""}`;
            return (
              <a
                key={deck.id}
                {...drag(deck.id)}
                onContextMenu={event => {
                  if (event.shiftKey) return;
                  event.preventDefault();
                  setMenu({ deck: deck.id, name: deck.name,
                    target: { element: event.currentTarget, x: event.clientX, y: event.clientY } });
                }}
                href={href({ page: "deck", deckId: deck.id })}
                className={[open ? styles.current : "", fork ? styles.fork : "", deck.category === "archived" ? styles.archived : ""].join(" ")}
                aria-current={open ? "page" : undefined}
                aria-label={collapsed ? label : undefined}
                title={label}
              >
                {/* The thumbnail takes the dot's column. Expanded rows count what waits at
                    their end, as the Inbox does; the rail has no room, so a waiting deck
                    keeps an ivory dot on the thumbnail's corner there. */}
                <span className={styles.lead}>
                  <DeckThumbnail cards={deck.commander_art} className={styles.thumb} />
                  <Dot tone="neutral" className={collapsed && pending ? styles.pending : styles.fallback} />
                </span>
                <span className={styles.name}>{deck.name}</span>
                {!collapsed && (layout.grouping === "lifecycle" || deck.category === "paper") && <span className="visually-hidden">{DECK_CATEGORY_LABELS[deck.category]}</span>}
                {!collapsed && <span className={styles.status}>
                  {count > 0 && <span className={styles.count}>{count}<span className="visually-hidden"> {count === 1 ? "change" : "changes"} waiting</span></span>}
                  {pending && !count && <span className="visually-hidden">waiting on you</span>}
                  {deck.visibility !== "private" && <span role="img" title={VISIBILITY_LABEL[deck.visibility]} aria-label={VISIBILITY_LABEL[deck.visibility]}>
                    <Icon name={VISIBILITY_ICON[deck.visibility]} />
                  </span>}
                  {layout.grouping !== "lifecycle" && deck.category !== "paper" && <span role="img" title={DECK_CATEGORY_LABELS[deck.category]} aria-label={DECK_CATEGORY_LABELS[deck.category]}>
                    <Icon name={deck.category} />
                  </span>}
                </span>}
              </a>
            );
          })}
        </FolderGroups>
        {query && shownDecks.length === 0 && <div className={styles.noMatches}>
          <span>No decks found</span>
          <button type="button" onClick={() => { setDeckQuery(""); filterInput.current?.focus(); }}>Clear filter</button>
        </div>}
      </nav>

      {menu && <ContextMenu target={menu.target} label={menu.name} onClose={() => setMenu(null)} items={[
        { id: "tab", label: "Open in new tab", onSelect: () => window.open(href({ page: "deck", deckId: menu.deck }), "_blank", "noopener") },
        { id: "move", label: "Move to folder", onSelect: () => edit({ kind: "move", deck: menu.deck }) },
        { id: "create", label: "New folder with this deck", onSelect: () => edit({ kind: "create", deck: menu.deck }) },
      ]} />}
      {user && <div className={styles.account}>
        <a href={publicPage ? href({ page: "user", handle: user.handle }) : href({ page: "settings" })} className={styles.person}
          aria-label={collapsed ? user.handle : undefined} title={publicPage ? "Your public profile" : "Settings"}>
          <Avatar art={user.avatar ?? user.default_avatar} name={user.display_name} />
          <span className={styles.label}>{user.handle}</span>
        </a>
        {session.mode === "hosted" && <IconButton label="Sign out"
          size={brand ? "md" : "touch"} disabled={signingOut} onClick={signOut}>
          <Icon name="signOut" size={16} />
        </IconButton>}
      </div>}
    </aside>
  );
}
