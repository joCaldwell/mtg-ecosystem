// The frame of a shared page (contract §18.5): no sidebar, no inbox. A top bar
// with the app's name and the way into your own decks or to sign in.

import type { ReactNode } from "react";
import { BrandMark } from "../../app/BrandMark.tsx";
import { href, requestSignIn } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { useWindowScroll } from "../../app/windowScroll.ts";
import { Page } from "../../ui/index.ts";
import styles from "./PublicShell.module.css";

export function PublicShell({ children }: { children: ReactNode }) {
  const { session } = useSession();
  const signedIn = session.mode === "local" || !!session.user;
  useWindowScroll();
  return (
    <div className={styles.shell}>
      <header className={styles.bar}>
        <a className={styles.brand} href={href({ page: "home" })}>
          <span><BrandMark className={styles.mark} />Multiverse</span>
        </a>
        <nav className={styles.nav} aria-label="Account">
          {signedIn
            ? <a href={href({ page: "decks" })}>My decks</a>
            : <button type="button" onClick={() => requestSignIn()} aria-haspopup="dialog">Sign in</button>}
        </nav>
      </header>
      <main id="main-content" tabIndex={-1} aria-label="Shared content" className={styles.main}>{children}</main>
      <footer className={styles.footer}>
        Multiverse is unofficial Fan Content permitted under the Fan Content Policy. Not approved/endorsed by Wizards.
        Portions of the materials used are property of Wizards of the Coast. ©Wizards of the Coast LLC. Card data,
        images and price estimates from Scryfall.
      </footer>
    </div>
  );
}

/** A shared page in the shared frame, or as one of the signed-in app's pages. */
export function PublicFrame({ inApp, children }: { inApp: boolean; children: ReactNode }) {
  return inApp ? <Page width="full" className={styles.inApp}>{children}</Page> : <PublicShell>{children}</PublicShell>;
}
