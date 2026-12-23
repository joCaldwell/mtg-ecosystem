import { lazy, type ReactNode } from "react";
import { guestLayout } from "../api/guest-library.ts";
import { useQuery } from "../api/useQuery.ts";
import { ErrorPanel, Loading, Page, PageHeader } from "../ui/index.ts";
import { CardProviders } from "./CardProviders.tsx";
import { GuestPreferencesProvider } from "./Preferences.tsx";
import { FolderProvider } from "./Folders.tsx";

const TableSettings = lazy(() => import("../features/settings/TableSettings.tsx"));
const DecksPage = lazy(() => import("../features/decks/index.ts").then(m => ({ default: m.DecksPage })));
const DeckPage = lazy(() => import("../features/deck/index.ts").then(m => ({ default: m.DeckPage })));
const PlaytestPage = lazy(() => import("../features/playtest/index.ts").then(m => ({ default: m.PlaytestPage })));

export function GuestFolders({ children }: { children: ReactNode }) {
  const layout = useQuery(() => guestLayout(), []);
  if (layout.error) return <ErrorPanel title="Couldn’t open decks in this browser" onRetry={layout.reload}>{layout.error}</ErrorPanel>;
  if (layout.loading) return <Loading />;
  return <FolderProvider layout={layout.data ?? undefined} reload={layout.reload}>{children}</FolderProvider>;
}

export function GuestLibrary({ id, playtest, table }: { id?: number; playtest?: boolean; table?: boolean }) {
  return <CardProviders><GuestFolders>
    {table || playtest ? <GuestPreferencesProvider playtest={playtest}>
      {id !== undefined ? <PlaytestPage key={id} deckId={id} /> :
        <Page header={<PageHeader hideTitle title="Settings" />}><TableSettings /></Page>}
    </GuestPreferencesProvider> : id === undefined ? <DecksPage /> : <DeckPage key={id} deckId={id} />}
  </GuestFolders></CardProviders>;
}
