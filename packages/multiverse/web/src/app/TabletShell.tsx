// Tablet pieces of the frame, 720–1099 px (AppShell composes them). The
// menu bar opens navigation in a drawer throughout this range. AppShell
// keeps <main> and the sidebar where they are and swaps only these, so an
// iPad rotating across 1100 px does not remount the page.
import { useEffect, useState } from "react";
import { Button, Dialog } from "../ui/index.ts";
import { href, type Route } from "./routes.ts";
import { pendingEdits } from "../domain/inbox.ts";
import { EditCount, useInbox } from "./Inbox.tsx";
import { Sidebar } from "./Sidebar.tsx";
import { useWindowScroll } from "./windowScroll.ts";
import styles from "./AppShell.module.css";

/** Mounted for as long as the tablet frame applies: tablets scroll the
 *  window. Preserve the #9 useWindowScroll contract. */
export function TabletScroll() {
  useWindowScroll();
  return null;
}

/** Below 1100 px: the menu bar and its navigation drawer. */
export function TabletBar({ route }: { route: Route }) {
  const { waiting, inbox } = useInbox();
  const edits = route.page === "deck" && inbox ? pendingEdits(inbox.document_edits).filter(e => e.deck_id === route.deckId).length : 0;
  const names: Record<Route["page"], string> = { home: "Home", login: "Sign in", signup: "Create account", play: "New game", "live-game": "Play", decks: "My decks", browse: "Browse", deck: "Deck details", review: "Changes waiting", playtest: "Playtest", inbox: "Inbox", memories: "Memories", activity: "Activity", settings: "Settings", moderation: "Reports", design: "Design reference", privacy: "Privacy", terms: "Terms", shared: "Shared deck", user: "Profile", "server-connect": "Connect a server", servers: "Servers", playgroups: "Playgroups", playgroup: "Playgroup", join: "Join a playgroup", missing: "Page not found" };
  const [open, setOpen] = useState(false);
  useEffect(() => setOpen(false), [route]);
  // Unmounted when the window widens past the panel breakpoint, so the
  // drawer cannot linger over desktop.
  return <>
    <header className={styles.bar} data-window-navigation>
      <Button size="touch" onClick={() => setOpen(true)} aria-haspopup="dialog">Menu</Button>
      <span className={styles.location}>{route.page === "deck"
        ? <Button size="touch" onClick={() => window.dispatchEvent(new Event("deck-details"))} aria-haspopup="dialog">Deck details <EditCount count={edits} /></Button>
        : names[route.page]}</span>
      <a className={styles.inboxLink} href={href({ page: "inbox" })} aria-current={route.page === "inbox" ? "page" : undefined}>Inbox{waiting > 0 && <> <span className={styles.inboxCount}>{waiting}</span><span className="visually-hidden"> waiting</span></>}</a>
    </header>
    {open && <Dialog title="Navigation" placement="drawer" onClose={() => setOpen(false)}><Sidebar route={route} brand={false} /></Dialog>}
  </>;
}
