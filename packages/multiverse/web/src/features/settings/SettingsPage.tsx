import { useEffect, useLayoutEffect } from "react";
import { useSession } from "../../app/Session.tsx";
import { LegalFooter } from "../auth/index.ts";
import { AccountCard } from "./AccountCard.tsx";
import { AdminCard } from "./AdminCard.tsx";
import { BlockedCard } from "../safety/BlockedCard.tsx";
import { api } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { ErrorPanel, Loading, Page, PageHeader } from "../../ui/index.ts";
import { AgentConnectionCard } from "./AgentConnectionCard.tsx";
import { AboutYouCard } from "./AboutYouCard.tsx";
import { ProfileCard } from "./ProfileCard.tsx";
import { PriceSourceCard } from "./PriceSourceCard.tsx";
import { BudgetsCard } from "./BudgetsCard.tsx";
import { CardDataCard } from "./CardDataCard.tsx";
import styles from "./SettingsPage.module.css";

/** Connections (agents and About you), memory budgets, and card data (contract §10.1, §7, §6). */
export function SettingsPage() {
  const {session} = useSession();
  const settings = useQuery(() => api.getSettings(), [], "settings");
  const data = settings.data;
  useEffect(() => { const timer=setInterval(settings.reload,30_000); return () => clearInterval(timer); },[settings.reload]);
  // A link to a section (#connections, #about-you) lands on it once the sections exist.
  const ready = data !== null;
  useLayoutEffect(() => { if (ready && location.hash) document.getElementById(location.hash.slice(1))?.scrollIntoView({ block: "start" }); }, [ready]);

  return (
    <Page
      width="lg"
      header={<PageHeader hideTitle title="Settings" />}
    >
      {settings.error && !data && <ErrorPanel title="Couldn't load your settings" onRetry={settings.reload}>{settings.error}</ErrorPanel>}
      {settings.loading && <Loading />}
      {data && (
        <div className={styles.cards}>
          <AgentConnectionCard agent={data.agent} onChanged={settings.reload} />
          {session.mode === "hosted" && session.user && <ProfileCard />}
          <AboutYouCard />
          <PriceSourceCard source={data.price_source} onSaved={settings.reload} />
          <BudgetsCard budgets={data.budgets} usage={data.memory_usage} onSaved={settings.reload} />
          <CardDataCard cards={data.cards} jobs={data.jobs} onChanged={settings.reload} canRefresh={session.mode === "local" || !!session.user?.is_admin} />
          {session.mode === "hosted" && <AccountCard />}
          {session.mode === "hosted" && <BlockedCard />}
          {session.mode === "hosted" && !!session.user?.is_admin && <AdminCard />}
          {session.mode === "hosted" && <LegalFooter asOf={data.cards.prices.as_of} />}
        </div>
      )}
    </Page>
  );
}
