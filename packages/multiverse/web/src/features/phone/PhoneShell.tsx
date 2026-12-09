// The phone shell (contract §11): below 720 px the signed-in app reads and
// rules. A top bar names the section and counts the Inbox; a tab bar along the
// bottom holds the sections, as a phone's own apps do.

import type { ReactNode } from "react";
import { BrandMark } from "../../app/BrandMark.tsx";
import { useInbox } from "../../app/Inbox.tsx";
import { href, type Route } from "../../app/routes.ts";
import { useWindowScroll } from "../../app/windowScroll.ts";
import styles from "./PhoneShell.module.css";

type Tab = "home" | "decks" | "browse" | "playgroups" | "play";
const TABS: Array<{ tab: Tab; label: string }> = [
  { tab: "home", label: "Home" }, { tab: "decks", label: "Decks" }, { tab: "browse", label: "Browse" },
  { tab: "playgroups", label: "Groups" }, { tab: "play", label: "Play" },
];

function section(route: Route): Tab | "inbox" | null {
  switch (route.page) {
    case "home": case "browse": case "inbox": return route.page;
    case "decks": case "deck": case "review": return "decks";
    case "shared": case "user": return "browse";
    case "playgroups": case "playgroup": return "playgroups";
    case "play": case "live-game": case "servers": return "play";
    default: return null;
  }
}

export function PhoneShell({ route, children }: { route: Route; children: ReactNode }) {
  const { waiting, inPlaygroups } = useInbox();
  const current = section(route);
  const title = current === "inbox" ? "Inbox" : TABS.find(t => t.tab === current)?.label ?? "Multiverse";
  useWindowScroll();
  return (
    <div className={styles.shell}>
      <header className={styles.bar} data-window-navigation>
        <a className={styles.brand} href={href({ page: "home" })} aria-label="Multiverse home">
          <BrandMark className={styles.mark} />
        </a>
        <span className={styles.title}>{title}</span>
        <a className={styles.inbox} href={href({ page: "inbox" })} aria-current={current === "inbox" ? "page" : undefined}>
          Inbox{waiting > 0 && <> <span className={styles.count}>{waiting}</span><span className="visually-hidden"> waiting</span></>}
        </a>
      </header>
      <main id="main-content" tabIndex={-1} aria-label="Multiverse" className={styles.main}>{children}</main>
      <nav className={styles.tabs} aria-label="Sections" data-phone-tabs>
        {TABS.filter(t => t.tab !== "playgroups" || inPlaygroups || current === "playgroups").map(t =>
          <a key={t.tab} href={href({ page: t.tab })} aria-current={current === t.tab ? "page" : undefined}>{t.label}</a>)}
      </nav>
    </div>
  );
}
