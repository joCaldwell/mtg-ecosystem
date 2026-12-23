import { lazy, Suspense } from "react";
import { Loading, ToastProvider } from "../ui/index.ts";
import { ErrorBoundary } from "./ErrorBoundary.tsx";
import { SessionProvider, useSession } from "./Session.tsx";
import { CardProviders } from "./CardProviders.tsx";
import { isPublicRoute, parseRoute, useRoute, type Route } from "./routes.ts";
import { useRouteAccessibility } from "./routeAccessibility.ts";
const providers = () => import("./Providers.tsx"), signedIn = () => import("./SignedIn.tsx");
const AppProviders = lazy(() => providers().then(m => ({ default: m.AppProviders })));
const SignedIn = lazy(() => signedIn().then(m => ({ default: m.SignedIn })));
// The signed-in app's code downloads while the session is checked, not after.
if (typeof location !== "undefined" && !isPublicRoute(parseRoute(location.pathname, location.search))) {
  void providers().catch(() => {}); void signedIn().catch(() => {});
}
const PublicDeckPage = lazy(() => import("../features/public/PublicDeckPage.tsx").then(m => ({ default: m.PublicDeckPage })));
const PublicProfilePage = lazy(() => import("../features/public/PublicProfilePage.tsx").then(m => ({ default: m.PublicProfilePage })));
// The invite link's page is a chunk of its own: a visitor opening one loads nothing else of playgroups.
const JoinPage = lazy(() => import("../features/playgroups/JoinPage.tsx").then(m => ({ default: m.JoinPage })));
const PublicBrowse = lazy(() => import("../features/browse/index.ts").then(m => ({ default: m.PublicBrowse })));
export function App() {
  const route = useRoute();
  useRouteAccessibility(route);
  const open = isPublicRoute(route);
  return (
    <ErrorBoundary><ToastProvider><a className="skip-link" href="#main-content" onClick={(e) => { e.preventDefault(); document.getElementById("main-content")?.focus(); }}>Skip to main content</a><Suspense fallback={<Loading />}>
      <SessionProvider open={open}>
        {route.page === "join" ? <CardProviders><JoinPage code={route.code} key={route.code} /></CardProviders>
          : route.page === "shared" || route.page === "user" || route.page === "browse" ? <Shared route={route} />
          : <AppProviders><SignedIn route={(route.page === "deck" || route.page === "playtest") && route.deckId < 0 ? { page: "decks" } : route} /></AppProviders>}
      </SessionProvider>
    </Suspense></ToastProvider></ErrorBoundary>
  );
}

/** Browse, a shared deck and a profile are in the app when signed in, and
 *  shared pages in their own frame when not. */
function Shared({ route }: { route: Route }) {
  const { session } = useSession();
  if (session.mode === "local" || session.user) return <AppProviders><SignedIn route={route} /></AppProviders>;
  return <CardProviders>{route.page === "shared" ? <PublicDeckPage slug={route.slug} comments={route.comments} key={route.slug} />
    : route.page === "user" ? <PublicProfilePage handle={route.handle} key={route.handle} /> : <PublicBrowse />}</CardProviders>;
}
