import { useState } from "react";
import { api, errorWords } from "../../api/client.ts";
import { useSession } from "../../app/Session.tsx";
import { navigate } from "../../app/routes.ts";
import { DeckArt } from "../../mtg/index.ts";
import { Button, EmptyState, ErrorLine } from "../../ui/index.ts";

/** No decks yet: the home art, one line, a new deck or the sample. Import is in the page header. */
export function FirstRun({ onCreate }: { onCreate: () => void }) {
  const { session } = useSession();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function sample() {
    if (busy) return;
    setBusy(true); setError(null);
    try { const { state } = await api.createSample(); navigate({ page: "deck", deckId: state.deck.id }); }
    catch (e) { setError(`Couldn't create the sample deck. ${errorWords(e)}`); setBusy(false); }
  }
  return <>
    <EmptyState heading="h2" title="Your first deck starts here"
      art={session.backdrop ? <DeckArt cards={[session.backdrop]} variant="strip" /> : undefined}
      action={<>
        <Button variant="primary" onClick={onCreate} aria-haspopup="dialog">New deck</Button>
        {(session.user || session.mode === "local") && <Button variant="ghost" disabled={busy} onClick={() => void sample()}>{busy ? "Creating sample…" : "Try the sample deck"}</Button>}
      </>} />
    {error && <ErrorLine action={{ label: "Try again", onAction: () => void sample() }}>{error}</ErrorLine>}
  </>;
}
