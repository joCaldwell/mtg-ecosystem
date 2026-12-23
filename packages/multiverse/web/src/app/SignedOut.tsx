import { lazy, Suspense, useSyncExternalStore } from "react";
import { NotFound } from "../features/home/NotFound.tsx";
import { HomeLanding } from "../features/home/HomeLanding.tsx";
import { ButtonLink, Icon } from "../ui/index.ts";
import { BrandMark } from "./BrandMark.tsx";
import { href, parseRoute, requestSignIn, SIGN_IN, signInRequest } from "./routes.ts";
import sidebar from "./Sidebar.module.css";
import styles from "./SignedOut.module.css";
import { useWindowScroll } from "./windowScroll.ts";

const GuestLibrary = lazy(() => import("./GuestLibrary.tsx").then(m => ({ default: m.GuestLibrary })));
const SignInDialog = lazy(() => import("../features/auth/SignInDialog.tsx").then(m => ({ default: m.SignInDialog })));

/** Direct links keep their destination while the visitor signs in. */
export function SignedOut() {
  useWindowScroll();
  const query = new URLSearchParams(location.search);
  const route = parseRoute(location.pathname, location.search);
  const { page } = route;
  const library = page === "decks" || (route.page === "deck" && route.deckId < 0);
  const table = page === "settings" && location.hash === "#table";
  // The table fills the window, as it does signed in.
  if (route.page === "playtest" && route.deckId < 0)
    return <main id="main-content" tabIndex={-1} aria-label="Multiverse" className={styles.table}><GuestLibrary id={route.deckId} playtest /></main>;
  const missing = page === "missing";
  if (!missing && (!library && !table && page !== "home" || query.has("sig") || query.has("error"))) {
    return <SignInDialog key={page} page={page} />;
  }
  return <div className={styles.shell} data-library={library || table || undefined}>
    <aside className={`${sidebar.sidebar} ${styles.side}`} aria-label="Sidebar">
      <div className={`${sidebar.brand} ${styles.brand}`}>
        <a className={sidebar.brandName} href={href({ page: "home" })} aria-label="Multiverse home"><BrandMark /><span>Multiverse</span></a>
      </div>
      <nav className={`${sidebar.nav} ${styles.nav}`} aria-label="Sections">
        <a href={href({ page: "home" })} className={page === "home" ? sidebar.current : undefined} aria-current={page === "home" ? "page" : undefined}><Icon name="home" /><span className={sidebar.label}>Home</span></a>
        <a href={href({ page: "decks" })} className={`${styles.browse} ${library ? sidebar.current : ""}`} aria-current={library ? "page" : undefined}><Icon name="decks" /><span className={sidebar.label}>My decks</span></a>
        <a href={href({ page: "browse" })} className={styles.browse}><Icon name="globe" /><span className={sidebar.label}>Browse</span></a>
        <button type="button" aria-haspopup="dialog" onClick={() => requestSignIn("Sign in to play")}><Icon name="play" /><span className={sidebar.label}>Play</span></button>
        <a href={`${href({ page: "settings" })}#table`} className={`${styles.browse} ${styles.settings} ${table ? sidebar.current : ""}`} aria-label="Settings" aria-current={table ? "page" : undefined}><Icon name="settings" /><span className={sidebar.label}>Settings</span></a>
      </nav>
      <div className={styles.foot}><ButtonLink href={href({ page: "login" })}>Sign in</ButtonLink></div>
    </aside>
    <main id="main-content" tabIndex={-1} aria-label="Multiverse" className={styles.main}>{library || table ? <GuestLibrary table={table} id={route.page === "deck" ? route.deckId : undefined} /> : missing ? <NotFound /> : <HomeLanding />}</main>
  </div>;
}

function subscribe(changed: () => void) {
  window.addEventListener(SIGN_IN, changed);
  return () => window.removeEventListener(SIGN_IN, changed);
}

function close() {
  signInRequest.title = null;
  window.dispatchEvent(new Event(SIGN_IN));
}

/** The sign-in pop-up for a signed-out visitor on any page, shared pages
 *  included. A request made before this loads is shown once it does. */
export function SignInHost() {
  const title = useSyncExternalStore(subscribe, () => signInRequest.title);
  return title === null ? null : <Suspense fallback={null}><SignInDialog title={title} onClose={close} /></Suspense>;
}
