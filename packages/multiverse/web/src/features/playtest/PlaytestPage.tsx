import { useEffect, useRef } from "react";
import { GameSurface, TableMat, TableMinWidth } from "@multiverse/game-ui";
import { href } from "../../app/routes.ts";
import { deckFace } from "../../domain/commander.ts";
import { useReportFocus } from "../../app/useReportFocus.ts";
import { api } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { Button, ButtonLink, ErrorPanel, Icon, Loading, Page } from "../../ui/index.ts";
import { BarShell, Identity } from "./PlaytestBar.tsx";
import { PlaytestTable } from "./PlaytestTable.tsx";
import { usePlaytest } from "./usePlaytest.ts";
import styles from "./PlaytestTable.module.css";

/** The playtester, or below the table's narrowest window its message. */
export function PlaytestPage({ deckId }: { deckId: number }) {
  return <TableMinWidth back={{ label: "Back to the deck", href: href({ page: "deck", deckId }) }}><Playtest deckId={deckId} /></TableMinWidth>;
}

function Playtest({ deckId }: { deckId: number }) {
  const deck = useQuery(() => api.getDeck(deckId), [deckId], { resources: ["deck"], deckId }),
    controller = usePlaytest(deckId);
  const frame = controller.view?.session.frame;
  // The first visit deals at once, once: Strict Mode's second effect and a
  // failed start never deal again until the player asks.
  const dealt = useRef(false);
  const none = !!deck.data && !controller.view && !controller.loading && !controller.error && controller.pending === 0;
  useEffect(() => {
    if (!none || dealt.current) return;
    dealt.current = true;
    void controller.start("commander");
  }, [none]); // eslint-disable-line react-hooks/exhaustive-deps
  useReportFocus(deckId, deck.data?.state.deck.name ?? null, [...new Set(controller.ui.selected.flatMap(id => frame?.objects[id] ? [frame.objects[id].oracle_id] : []))]);
  if (deck.loading || (controller.loading && !controller.view))
    return <Loading />;
  if (!deck.data)
    return (
      <Page>
        <ErrorPanel heading="h1" title="Couldn't load this deck" action={<>
          <ButtonLink size="sm" variant="ghost" href={href({ page: "decks" })}>Back to My decks</ButtonLink>
          <Button size="sm" icon={<Icon name="retry" />} onClick={deck.reload}>Try again</Button>
        </>}>{deck.error}</ErrorPanel>
      </Page>
    );
  const state = deck.data.state;
  if (!controller.view)
    // No game yet: the table deals one under the Commander rule, changeable
    // in the opening row. A saved table that cannot be read stays until the
    // player replaces it.
    return (
      <GameSurface className={styles.page}>
        <BarShell identity={<Identity deckId={deckId} name={state.deck.name}
          faces={deckFace(state.deck, state.cards)} />} />
        <TableMat className={styles.emptyMat}>
          {controller.error && controller.pending === 0 && (
            <ErrorPanel title="Couldn't open this table" action={<>
              <Button size="sm" variant="ghost" onClick={() => void controller.start("commander", true)}>New game</Button>
              <Button size="sm" icon={<Icon name="retry" />} onClick={() => { dealt.current = false; void controller.reload(); }}>Try again</Button>
            </>}>{controller.error}</ErrorPanel>
          )}
        </TableMat>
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
