import { requestSignIn } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { Button, Page, PageHeader } from "../../ui/index.ts";
import { LegalFooter } from "../auth/LegalFooter.tsx";
import { HomeBanner } from "./HomeBanner.tsx";
import styles from "./HomePage.module.css";

/** Home for a visitor who is not signed in: the same page, before any decks. */
export function HomeLanding() {
  const { session } = useSession();
  return <Page header={<PageHeader title="Home" />}>
    <HomeBanner art={session.backdrop ? [session.backdrop] : null} title="Build Commander decks. Play them with your playgroup.">
      <div className={styles.actions}><Button variant="primary" aria-haspopup="dialog" onClick={() => requestSignIn()}>Sign in</Button></div>
    </HomeBanner>
    <div className={styles.legal}><LegalFooter /></div>
  </Page>;
}
