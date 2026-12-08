// The phone shell (contract §11): below 720 px the signed-in app reads and
// rules. A top bar instead of the sidebar, and only the deck list, a deck, and
// the inbox; every other screen says to open it on a larger screen.

import type { ReactNode } from "react";
import { BrandMark } from "../../app/BrandMark.tsx";
import { useInbox } from "../../app/Inbox.tsx";
import { href, type Route } from "../../app/routes.ts";
import { useWindowScroll } from "../../app/windowScroll.ts";
import { Badge } from "../../ui/index.ts";
import styles from "./PhoneShell.module.css";

export function PhoneShell({ route, children }: { route: Route; children: ReactNode }) {
  const { waiting, inPlaygroups } = useInbox();
  const decks = route.page === "decks" || route.page === "deck";
  useWindowScroll();
  return (
    <div className={styles.shell}>
      <header className={styles.bar} data-window-navigation>
        <a className={styles.brand} href={href({ page: "home" })} aria-label="Multiverse home">
          <BrandMark className={styles.mark} />
        </a>
        <nav className={styles.nav} aria-label="Sections">
          <a href={href({ page: "home" })} aria-current={route.page === "home" ? "page" : undefined}>Home</a>
          <a href={href({ page: "decks" })} aria-current={decks ? "page" : undefined}>Decks</a>
          <a href={href({ page: "browse" })} aria-current={route.page === "browse" ? "page" : undefined}>Browse</a>
          {(inPlaygroups || route.page === "playgroups" || route.page === "playgroup") &&
            <a href={href({ page: "playgroups" })} aria-current={route.page === "playgroups" || route.page === "playgroup" ? "page" : undefined}>Groups</a>}
          <a href={href({ page: "play" })} aria-current={route.page === "play" || route.page === "live-game" || route.page === "servers" ? "page" : undefined}>Play</a>
          <a href={href({ page: "inbox" })} aria-current={route.page === "inbox" ? "page" : undefined}>
            Inbox{waiting > 0 && <Badge tone="agent">{waiting}</Badge>}
          </a>
        </nav>
      </header>
      <main id="main-content" tabIndex={-1} aria-label="Multiverse" className={styles.main}>{children}</main>
    </div>
  );
}
