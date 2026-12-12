import { lazy, Suspense } from "react";
import type { Route } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { Loading, Page } from "../../ui/index.ts";
import { LargerScreen } from "./LargerScreen.tsx";
import { PhoneDeck } from "./PhoneDeck.tsx";
import { PhoneDecks } from "./PhoneDecks.tsx";
import { PhoneInbox } from "./PhoneInbox.tsx";
import { PhoneShell } from "./PhoneShell.tsx";

const HomePage = lazy(() => import("../home/index.ts").then(module => ({ default: module.HomePage })));
const NotFound = lazy(() => import("../home/index.ts").then(module => ({ default: module.NotFound })));
const PlayPage = lazy(() => import("../play/index.ts").then(module => ({ default: module.PlayPage })));
const BrowsePage = lazy(() => import("../browse/index.ts").then(module => ({ default: module.BrowsePage })));
const ModerationPage = lazy(() => import("../safety/index.ts").then(module => ({ default: module.ModerationPage })));
const PlaygroupsPage = lazy(() => import("../playgroups/index.ts").then(module => ({ default: module.PlaygroupsPage })));
const PlaygroupPage = lazy(() => import("../playgroups/index.ts").then(module => ({ default: module.PlaygroupPage })));
const PublicDeckPage = lazy(() => import("../public/PublicDeckPage.tsx").then(module => ({ default: module.PublicDeckPage })));
const PublicProfilePage = lazy(() => import("../public/PublicProfilePage.tsx").then(module => ({ default: module.PublicProfilePage })));
const ProfileCard = lazy(() => import("../settings/ProfileCard.tsx").then(module => ({ default: module.ProfileCard })));
const ReviewPage = lazy(() => import("../review/index.ts").then(module => ({ default: module.ReviewPage })));
const ServersPage = lazy(() => import("../servers/index.ts").then(module => ({ default: module.ServersPage })));

/** The signed-in app below 720 px (contract §11): read and rule. Only the
 *  desktop-only screens say "Open on a larger screen"; an address that is
 *  nothing says so, as it does on desktop. */
export function PhoneApp({ route }: { route: Route }) {
  const { session } = useSession();
  return (
    <PhoneShell route={route}>
      <Suspense fallback={<Loading />}>{route.page === "home" ? <HomePage />
        : route.page === "play" ? <PlayPage deckId={route.deckId} server={route.server} />
        : route.page === "servers" ? <ServersPage deckId={route.deckId} server={route.server} />
        : route.page === "decks" || route.page === "privacy" || route.page === "terms" ? <PhoneDecks />
        : route.page === "deck" ? <PhoneDeck deckId={route.deckId} />
        : route.page === "review" ? <ReviewPage deckId={route.deckId} key={route.deckId} />
        : route.page === "inbox" ? <PhoneInbox />
        : route.page === "browse" ? <BrowsePage />
        : route.page === "moderation" ? <ModerationPage />
        : route.page === "playgroups" ? <PlaygroupsPage />
        : route.page === "playgroup" ? <PlaygroupPage id={route.id} key={route.id} />
        : route.page === "shared" ? <PublicDeckPage slug={route.slug} comments={route.comments} inApp key={route.slug} />
        : route.page === "user" ? <PublicProfilePage handle={route.handle} inApp key={route.handle} />
        : route.page === "settings" && location.hash === "#profile" && session.mode === "hosted" && session.user
          ? <Page width="md"><ProfileCard /></Page>
        : route.page === "missing" || route.page === "join"
          ? <NotFound />
          : <LargerScreen route={route} />}</Suspense>
    </PhoneShell>
  );
}
