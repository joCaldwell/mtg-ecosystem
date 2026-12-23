import { useState } from "react";
import { useQuery } from "../../api/useQuery.ts";
import { navigate } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { Button, Loading, Page } from "../../ui/index.ts";
import { LegalFooter } from "../auth/LegalFooter.tsx";
import { publicDecks } from "../browse/index.ts";
import { HomeBanner } from "./HomeBanner.tsx";
import { HomeShowcase } from "./HomeShowcase.tsx";
import { RecentlyShared } from "./RecentlyShared.tsx";

export function HomeLanding() {
  const { session } = useSession();
  const { data, loading } = useQuery(() => publicDecks({ sort: "views", limit: 4 }), [], "decks");
  const [slug, select] = useState<string>();
  const decks = data?.decks ?? [];
  const selected = decks.find(d => d.slug === slug) ?? decks[0];
  return <Page width="full" footer={<LegalFooter />}>
    {loading ? <Loading /> : selected ?
      <HomeShowcase selected={selected} decks={decks} onSelect={select}
        onNew={() => navigate({ page: "decks" }, { hash: "new" })} onImport={() => navigate({ page: "decks" }, { hash: "import" })} /> :
      <HomeBanner art={session.backdrop ? [session.backdrop] : null} title="Build Commander decks. Play them with your playgroup.">
        <Button variant="primary" aria-haspopup="dialog" onClick={() => navigate({ page: "decks" }, { hash: "new" })}>New deck</Button>
      </HomeBanner>}
    {!loading && <RecentlyShared exclude={decks} />}
  </Page>;
}
