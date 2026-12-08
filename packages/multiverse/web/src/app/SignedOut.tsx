import { lazy, Suspense, useEffect, useSyncExternalStore } from "react";
import { HomeLanding } from "../features/home/HomeLanding.tsx";
import { Button, Icon } from "../ui/index.ts";
import { BrandMark } from "./BrandMark.tsx";
import { href, parseRoute, requestSignIn, SIGN_IN, signInRequest } from "./routes.ts";
import sidebar from "./Sidebar.module.css";
import styles from "./SignedOut.module.css";
import { useWindowScroll } from "./windowScroll.ts";

const SignInDialog = lazy(() => import("../features/auth/SignInDialog.tsx").then(m => ({ default: m.SignInDialog })));

/** The site before sign-in: the signed-in frame with only what a visitor can
 *  use, and Home's landing in it. A page that needs an account keeps its
 *  address and opens the sign-in pop-up over Home, so sign-in returns there;
 *  so does a returning provider error or an agent's OAuth request (`sig`).
 *  Narrow screens scroll the window, as the tablet frame does. */
export function SignedOut() {
  useWindowScroll();
  useEffect(() => {
    const query = new URLSearchParams(location.search);
    if (parseRoute(location.pathname, location.search).page !== "home" || query.has("sig") || query.has("error")) requestSignIn();
  }, []);
  return <div className={styles.shell}>
    <aside className={`${sidebar.sidebar} ${styles.side}`} aria-label="Sidebar">
      <div className={`${sidebar.brand} ${styles.brand}`}>
        <a className={sidebar.brandName} href={href({ page: "home" })} aria-label="Multiverse home"><BrandMark /><span>Multiverse</span></a>
      </div>
      <nav className={`${sidebar.nav} ${styles.nav}`} aria-label="Sections">
        <a href={href({ page: "home" })} className={sidebar.current} aria-current="page"><Icon name="home" /><span className={sidebar.label}>Home</span></a>
        <a href={href({ page: "browse" })} className={styles.browse}><Icon name="globe" /><span className={sidebar.label}>Browse</span></a>
        <button type="button" aria-haspopup="dialog" onClick={() => requestSignIn("Sign in to play")}><Icon name="play" /><span className={sidebar.label}>Play</span></button>
      </nav>
      <div className={styles.foot}><Button variant="primary" aria-haspopup="dialog" onClick={() => requestSignIn()}>Sign in</Button></div>
    </aside>
    <main id="main-content" tabIndex={-1} aria-label="Multiverse" className={styles.main}><HomeLanding /></main>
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
