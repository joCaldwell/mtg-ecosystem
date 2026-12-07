// `/d/<slug>` (contract §18.5): a shared deck as anyone its visibility admits may
// read it, signed in or not. Everything on the page is PublicDeckState; the
// owner looking at their own link sees the same page with a note saying so.

import { useEffect, useMemo, useState } from "react";
import { api, ApiError } from "../../api/reader.ts";
import type { PublicDeckState } from "../../api/client.ts";
import { APP_TITLE, href, useScrollRestore } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { fromPublic } from "../../domain/readOnlyDeck.ts";
import { ReadOnlyDeck } from "../deck/index.ts";
import { Banner, Button, EmptyState, Icon, Loading } from "../../ui/index.ts";
import { PublicShell } from "./PublicShell.tsx";
import { SharedDeckHeader } from "./SharedDeckHeader.tsx";
import styles from "./PublicDeckPage.module.css";

type Loaded = { deck: PublicDeckState } | { missing: true } | { error: string };

export function PublicDeckPage({ slug }: { slug: string }) {
  const [response, setResponse] = useState<{ key: string; value: Loaded } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const key = JSON.stringify([slug, attempt]);
  const loaded = response?.key === key ? response.value : null;
  useEffect(() => {
    let current = true;
    api.publicDeck(slug).then(
      (r) => current && setResponse({ key, value: { deck: r.deck } }),
      (e: unknown) => current && setResponse({ key, value: e instanceof ApiError && e.status === 404 ? { missing: true } : { error: e instanceof Error ? e.message : String(e) } }),
    );
    return () => { current = false; };
  }, [slug, attempt]);

  useEffect(() => {
    if (!loaded) return;
    document.title = "deck" in loaded ? `${loaded.deck.deck.name} · ${loaded.deck.deck.owner.handle}`
      : `${"missing" in loaded ? "There is no shared deck here" : "This deck could not be loaded"} · ${APP_TITLE}`;
    // A cold load's head already carries this page's title, so restore the app's own.
    return () => { document.title = APP_TITLE; };
  }, [loaded]);
  useScrollRestore(loaded !== null);

  return (
    <PublicShell>
      {!loaded ? <Loading /> : "missing" in loaded ? (
        <EmptyState heading="h1" title="There is no shared deck here">
          It may be private, or it may have been deleted. Ask whoever sent the link to share it again.
        </EmptyState>
      ) : "error" in loaded ? (
        <EmptyState heading="h1" title="This deck could not be loaded">
          {loaded.error} <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>Retry</Button>
        </EmptyState>
      ) : <SharedDeck shared={loaded.deck} />}
    </PublicShell>
  );
}

function SharedDeck({ shared }: { shared: PublicDeckState }) {
  const { session } = useSession();
  const model = useMemo(() => fromPublic(shared), [shared]);
  // Local mode is one person, who owns every deck; hosted compares handles.
  const own = session.mode === "local" || session.user?.handle === shared.deck.owner.handle;
  const note = own
    ? shared.deck.visibility === "private"
      ? "This is how viewers would see this deck. It is private: only you can open this link. Choose Share in the deck to change that."
      : `This is how viewers see your deck. It is ${shared.deck.visibility}${shared.deck.visibility === "public" ? " and listed on your profile" : ": anyone with the link can read it"}.`
    : null;
  // The owner reaches this page from Share; the way back is their own deck,
  // found among their own summaries (the shared state carries no deck id).
  const [deckId, setDeckId] = useState<number | null>(null);
  const slug = shared.deck.slug;
  useEffect(() => {
    if (!own) return;
    let current = true;
    api.listDecks().then((decks) => { if (current) setDeckId(decks.find((d) => d.slug === slug)?.id ?? null); }, () => {});
    return () => { current = false; };
  }, [own, slug]);
  return (
    <ReadOnlyDeck
      model={model}
      header={<>
        {note && <Banner tone="neutral">
          <span className={styles.note}>
            {deckId != null && (
              <a className={styles.back} href={href({ page: "deck", deckId })} aria-label={`Back to ${shared.deck.name}`} title={`Back to ${shared.deck.name}`}>
                <Icon name="back" />
              </a>
            )}
            <span>{note}</span>
          </span>
        </Banner>}
        <SharedDeckHeader shared={shared} own={own} />
      </>}
    />
  );
}
