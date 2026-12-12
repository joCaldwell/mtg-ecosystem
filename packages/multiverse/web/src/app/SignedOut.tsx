import { lazy, Suspense, useSyncExternalStore } from "react";
import { HomeLanding } from "../features/home/HomeLanding.tsx";
import { ButtonLink, Icon } from "../ui/index.ts";
import { BrandMark } from "./BrandMark.tsx";
import { href, parseRoute, requestSignIn, SIGN_IN, signInRequest } from "./routes.ts";
import sidebar from "./Sidebar.module.css";
import styles from "./SignedOut.module.css";
import { useWindowScroll } from "./windowScroll.ts";

const SignInDialog = lazy(() => import("../features/auth/SignInDialog.tsx").then(m => ({ default: m.SignInDialog })));

/** Direct links keep their destination while the visitor signs in. */
export function SignedOut() {
  useWindowScroll();
  const query = new URLSearchParams(location.search);
  const { page } = parseRoute(location.pathname, location.search);
  if (page !== "home" || query.has("sig") || query.has("error")) {
    return <SignInDialog key={page} page={page} />;
  }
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
      <div className={styles.foot}><ButtonLink href={href({ page: "login" })}>Sign in</ButtonLink></div>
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
