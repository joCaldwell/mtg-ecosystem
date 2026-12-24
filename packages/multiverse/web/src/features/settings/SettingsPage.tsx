import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useSession } from "../../app/Session.tsx";
import { LegalFooter } from "../auth/index.ts";
import { AccountCard } from "./AccountCard.tsx";
import { AdminCard } from "./AdminCard.tsx";
import { BlockedCard } from "../safety/BlockedCard.tsx";
import { api } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { ErrorPanel, Icon, type IconName, Loading, Page, PageHeader } from "../../ui/index.ts";
import { AgentConnectionCard } from "./AgentConnectionCard.tsx";
import { AboutYouCard } from "./AboutYouCard.tsx";
import { ProfileCard } from "./ProfileCard.tsx";
import { PriceSourceCard } from "./PriceSourceCard.tsx";
import { BudgetsCard } from "./BudgetsCard.tsx";
import { CardDataCard } from "./CardDataCard.tsx";
import { HiddenSettingsSection } from "./useSettingsAutosave.ts";
import styles from "./SettingsPage.module.css";

const TableSettings = lazy(() => import("./TableSettings.tsx"));

interface Section { id: string; label: string; icon: IconName; content: ReactNode }

export function SettingsPage() {
  const { session } = useSession();
  const settings = useQuery(() => api.getSettings(), [], "settings");
  const data = settings.data;
  const hosted = session.mode === "hosted";
  const layout = useRef<HTMLDivElement>(null);
  const table = location.hash === "#table";
  const [visitedTable, setVisitedTable] = useState(table);
  useEffect(() => { if (table) setVisitedTable(true); }, [table]);
  useEffect(() => {
    const timer = setInterval(settings.reload, 30_000);
    return () => clearInterval(timer);
  }, [settings.reload]);

  const sections: Section[] = [];
  if (data) {
    if (hosted && session.user) sections.push({ id: "profile", label: "Public profile", icon: "profile", content: <ProfileCard /> });
    sections.push(
      { id: "connections", label: "Connections", icon: "link", content: <AgentConnectionCard agent={data.agent} onChanged={settings.reload} /> },
      { id: "about-you", label: "About you", icon: "log", content: <AboutYouCard /> },
      { id: "table", label: "Table", icon: "play", content: (table || visitedTable) && <Suspense fallback={<Loading />}><TableSettings /></Suspense> },
      { id: "prices", label: "Prices", icon: "tag", content: <PriceSourceCard source={data.price_source} onSaved={settings.reload} /> },
      { id: "budgets", label: "Memory budgets", icon: "memories", content: <BudgetsCard budgets={data.budgets} usage={data.memory_usage} onSaved={settings.reload} /> },
      { id: "cards", label: "Card data", icon: "decks", content: <CardDataCard cards={data.cards} jobs={data.jobs} onChanged={settings.reload} canRefresh={!hosted || !!session.user?.is_admin} /> },
    );
    if (hosted) {
      sections.push(
        { id: "account", label: "Account", icon: "settings", content: <AccountCard /> },
        { id: "blocked", label: "Blocked people", icon: "people", content: <BlockedCard /> },
      );
      if (session.user?.is_admin) sections.push({ id: "admin", label: "Admin", icon: "warning", content: <AdminCard /> });
    }
  }
  const active = sections.find(section => section.id === location.hash.slice(1)) ?? sections[0];
  useLayoutEffect(() => { layout.current?.scrollIntoView({ block: "start" }); }, [active?.id]);

  return <Page header={<PageHeader hideTitle title="Settings" />}
    footer={hosted && data ? <LegalFooter asOf={data.cards.prices.as_of} /> : undefined}>
    {settings.error && !data && <ErrorPanel title="Couldn't load your settings" onRetry={settings.reload}>{settings.error}</ErrorPanel>}
    {settings.loading && <Loading />}
    {data && <div className={styles.layout} ref={layout}>
      <nav className={styles.index} aria-label="Settings sections">
        {sections.map(section => <a key={section.id} href={`#${section.id}`} aria-current={section === active ? "page" : undefined}>
          <Icon name={section.icon} />{section.label}
        </a>)}
      </nav>
      {/* Keep drafts, pending saves and one-time credentials while switching sections. */}
      <div className={styles.panel}>
        {sections.map(section => <div key={section.id} hidden={section !== active}>
          <HiddenSettingsSection.Provider value={section === active ? null : section.id}>
            {section.content}
          </HiddenSettingsSection.Provider>
        </div>)}
      </div>
    </div>}
  </Page>;
}
