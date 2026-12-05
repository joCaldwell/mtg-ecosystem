import { GameSurface, TableMat } from "@multiverse/game-ui";
import { useReportFocus } from "../../app/useReportFocus.ts";
import { api } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { navigate } from "../../app/routes.ts";
import { Button, EmptyState, Loading, Page } from "../../ui/index.ts";
import { NewGameDialog } from "./NewGameDialog.tsx";
import { BarShell, Identity } from "./PlaytestBar.tsx";
import { PlaytestTable } from "./PlaytestTable.tsx";
import { usePlaytest } from "./usePlaytest.ts";
import styles from "./PlaytestTable.module.css";

export function PlaytestPage({ deckId }: { deckId: number }) {
  const deck = useQuery(() => api.getDeck(deckId), [deckId], { resources: ["deck"], deckId }),
    controller = usePlaytest(deckId);
  const frame = controller.view?.session.frame;
  useReportFocus(deckId, deck.data?.state.deck.name ?? null, [...new Set(controller.ui.selected.flatMap(id => frame?.objects[id] ? [frame.objects[id].oracle_id] : []))]);
  if (deck.loading || (controller.loading && !controller.view))
    return <Loading />;
  if (!deck.data)
    return (
      <Page>
        <EmptyState title="The deck could not be loaded">
          {deck.error}
          <Button onClick={deck.reload}>Retry</Button>
        </EmptyState>
      </Page>
    );
  const state = deck.data.state;
  if (!controller.view)
    // No game yet: an empty table under the new-game dialog, so starting one
    // feels like sitting down rather than filling in a form. Closing it
    // leaves the way it came.
    return (
      <GameSurface className={styles.page}>
        <BarShell identity={<Identity deckId={deckId} name={state.deck.name}
          commanders={state.cards.filter((c) => c.role === "commander" && !c.maybe)} />} />
        <TableMat className={styles.emptyMat} />
        <NewGameDialog
          deckName={state.deck.name}
          commanders={state.cards.filter((c) => c.role === "commander" && !c.maybe)}
          replaces={controller.error ? "unreadable" : undefined}
          error={controller.error}
          busy={controller.pending > 0}
          onRetry={() => void controller.reload()}
          onStart={(mode) => void controller.start(mode, !!controller.error)}
          onClose={() => navigate({ page: "deck", deckId })}
        />
      </GameSurface>
    );
  return (
    <PlaytestTable
      controller={controller}
      deck={state}
      onDeckReload={deck.reload}
    />
  );
}
