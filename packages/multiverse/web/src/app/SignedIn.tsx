import { PlaySetup } from "./PlaySetup.tsx";
import { lazy, useEffect, type ReactNode } from "react";
import { ButtonLink, EmptyState, Page } from "../ui/index.ts";
import { AppShell } from "./AppShell.tsx";
import { useIsPhone } from "./breakpoints.ts";
import { clearDeckImageCache } from "./deck-image-cache.ts";
import { cancelStartingLaunch, clearSessionGameState, loadedLiveGameModule, markLiveGameModule, registerLiveGameLoader, useStartingLaunch } from "./game-host.ts";
import { useSession } from "./Session.tsx";
import { href, parseRoute, type Route } from "./routes.ts";

import { useMediaQuery, PANEL_QUERY, PHONE_QUERY } from "./breakpoints.ts";
// Every screen is a route boundary. Visiting Home must not download the editor,
// review workflow, or phone-only composition before the owner asks for them.
const chunks = {
  deck: () => import("../features/deck/index.ts"),
  decks: () => import("../features/decks/index.ts"),
  browse: () => import("../features/browse/index.ts"),
  inbox: () => import("../features/inbox/index.ts"),
  review: () => import("../features/review/index.ts"),
  memories: () => import("../features/memories/index.ts"),
  activity: () => import("../features/activity/index.ts"),
  phone: () => import("../features/phone/index.ts"),
  playtest: () => import("../features/playtest/index.ts"),
  settings: () => import("../features/settings/index.ts"),
  styleguide: () => import("../features/styleguide/index.ts"),
  home: () => import("../features/home/index.ts"),
  play: () => import("../features/play/index.ts"),
  live_game: () => import("../features/live-game/index.ts"),
  servers: () => import("../features/servers/index.ts"),
  safety: () => import("../features/safety/index.ts"),
  playgroups: () => import("../features/playgroups/index.ts"),
  shared: () => import("../features/public/PublicDeckPage.tsx"),
  profile: () => import("../features/public/PublicProfilePage.tsx"),
};
const DeckPage = lazy(() => chunks.deck().then(m => ({ default: m.DeckPage })));
const BrowsePage = lazy(() => chunks.browse().then(m => ({ default: m.BrowsePage })));
const DecksPage = lazy(() => chunks.decks().then(m => ({ default: m.DecksPage })));
const ReviewPage = lazy(() => chunks.review().then(m => ({ default: m.ReviewPage })));
const InboxPage = lazy(() => chunks.inbox().then(m => ({ default: m.InboxPage })));
const MemoriesPage = lazy(() => chunks.memories().then(m => ({ default: m.MemoriesPage })));
const ActivityPage = lazy(() => chunks.activity().then(m => ({ default: m.ActivityPage })));
const PhoneApp = lazy(() => chunks.phone().then(m => ({ default: m.PhoneApp })));
const PlaytestPage = lazy(() => chunks.playtest().then(m => ({ default: m.PlaytestPage })));
const SettingsPage = lazy(() => chunks.settings().then(m => ({ default: m.SettingsPage })));
const StyleguidePage = lazy(() => chunks.styleguide().then(m => ({ default: m.StyleguidePage })));
const ModerationPage = lazy(() => chunks.safety().then(m => ({ default: m.ModerationPage })));
const HomePage = lazy(() => chunks.home().then(m => ({ default: m.HomePage })));
const NotFound = lazy(() => chunks.home().then(m => ({ default: m.NotFound })));
const PlayPage = lazy(() => chunks.play().then(m => ({ default: m.PlayPage })));
const ConnectServerPage = lazy(() => chunks.servers().then(m => ({ default: m.ConnectServerPage })));
const ServersPage = lazy(() => chunks.servers().then(m => ({ default: m.ServersPage })));
const PlaygroupsPage = lazy(() => chunks.playgroups().then(m => ({ default: m.PlaygroupsPage })));
const PlaygroupPage = lazy(() => chunks.playgroups().then(m => ({ default: m.PlaygroupPage })));
const PublicDeckPage = lazy(() => chunks.shared().then(m => ({ default: m.PublicDeckPage })));
const PublicProfilePage = lazy(() => chunks.profile().then(m => ({ default: m.PublicProfilePage })));
registerLiveGameLoader(chunks.live_game);
const LazyLiveGamePage = lazy(() => chunks.live_game().then(m => { markLiveGameModule(m); return { default: m.LiveGamePage }; }));
const LazyLiveGameStarting = lazy(() => chunks.live_game().then(m => { markLiveGameModule(m); return { default: m.LiveGameStarting }; }));

// App.tsx loads this module while the session is checked; start the first
// screen's code with it rather than after the shell renders.
const FIRST_SCREEN: Partial<Record<Route["page"], keyof typeof chunks>> = {
  home: "home", play: "play", "live-game": "live_game", "server-connect": "servers", servers: "servers", playtest: "playtest", deck: "deck", review: "review", decks: "decks", browse: "browse",
  inbox: "inbox", memories: "memories", activity: "activity", settings: "settings", moderation: "safety", design: "styleguide",
  playgroups: "playgroups", playgroup: "playgroups", shared: "shared", user: "profile",
};
if (typeof location !== "undefined") {
  const first = matchMedia(PHONE_QUERY).matches ? "phone" : FIRST_SCREEN[parseRoute(location.pathname, location.search).page];
  if (first) void chunks[first]().catch(() => {});
}

/** The one place a route becomes a screen. A new page is a line here and a
 *  line in routes.ts. */
function screen(route: Route): ReactNode {
  switch (route.page) {
    case "home": return <HomePage />;
    case "play": return <PlayPage deckId={route.deckId} server={route.server} />;
    case "live-game": {
      const Loaded = loadedLiveGameModule()?.LiveGamePage;
      return Loaded ? <Loaded gameId={route.gameId} key={route.gameId} /> : <LazyLiveGamePage gameId={route.gameId} key={route.gameId} />;
    }
    case "server-connect": return <ConnectServerPage />;
    case "servers": return <ServersPage deckId={route.deckId} server={route.server} />;
    case "playtest":
      return <DesktopPlaytest deckId={route.deckId} key={route.deckId} />;
    case "deck":
      return <DeckPage deckId={route.deckId} key={route.deckId} />;
    case "review":
      return <ReviewPage deckId={route.deckId} key={route.deckId} />;
    case "decks":
    case "privacy":
    case "terms":
      return <DecksPage />;
    case "browse":
      return <BrowsePage />;
    case "inbox":
      return <InboxPage entryKey={route.entry} />;
    case "memories":
      return <MemoriesPage />;
    case "activity":
      return <ActivityPage />;
    case "settings":
      return <SettingsPage />;
    case "moderation":
      return <ModerationPage />;
    case "playgroups":
      return <PlaygroupsPage />;
    case "playgroup":
      return <PlaygroupPage id={route.id} key={route.id} />;
    case "design":
      return <StyleguidePage />;
    case "shared":
      return <PublicDeckPage slug={route.slug} comments={route.comments} inApp key={route.slug} />;
    case "user":
      return <PublicProfilePage handle={route.handle} inApp key={route.handle} />;
    case "join":
    case "missing":
      return <NotFound />;
  }
}

/** Below 720 px the signed-in app is the read-and-rule phone view. */
export function SignedIn({ route }: { route: Route }) {
  const { session } = useSession();
  const phone = useIsPhone();
  const starting = useStartingLaunch();
  useEffect(() => () => { clearSessionGameState(); clearDeckImageCache(); }, [session.user?.id]);
  useEffect(() => { if (route.page !== "play" || phone) cancelStartingLaunch(); }, [route.page, phone]);
  if (route.page === "login" || route.page === "signup") route = { page: "home" };
  // Connecting a server is a standalone step, like sign-in, on any screen.
  if (route.page === "server-connect") return screen(route);
  const showStarting = !phone && route.page === "play" && starting !== null;
  const LoadedStarting = showStarting ? loadedLiveGameModule()?.LiveGameStarting : undefined;
  const content = showStarting
    ? LoadedStarting ? <LoadedStarting launch={starting} /> : <LazyLiveGameStarting launch={starting} />
    : screen(route);
  const shell = phone ? <PhoneApp route={route} /> : <AppShell route={route} startingGame={showStarting}>{content}</AppShell>;
  return route.page === "play" || route.page === "servers" ? <PlaySetup>{shell}</PlaySetup> : shell;
}

function DesktopPlaytest({ deckId }: { deckId: number }) {
  const narrow = useMediaQuery(PANEL_QUERY);
  return narrow ? <Page><EmptyState heading="h1" icon="play" title="The playtester needs a window at least 1100 px wide"
    action={<ButtonLink href={href({ page: "deck", deckId })}>Back to the deck</ButtonLink>} /></Page> : <PlaytestPage deckId={deckId} />;
}
