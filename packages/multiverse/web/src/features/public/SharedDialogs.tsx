import { GuestFolders } from "../../app/GuestLibrary.tsx";
import { guestMode } from "../../api/guest-mode.ts";
import { copyPublicDeck } from "../../api/guest-client.ts";
import { useDestination, useFolders } from "../../app/Folders.tsx";
// What a reader can do with a shared deck (contract §18.5): take its list as
// Archidekt text (no account needed), fork it into a deck of their own, or
// compare it with one of their decks, or suggest changes to its owner (§19.1).
// Compare and suggest need a session.

import { useEffect, useId, useState, type FormEvent } from "react";
import { api, errorWords, type CardData, type DeckComparison, type PublicDeckState } from "../../api/client.ts";
import { useCardSearch } from "../../api/useCardSearch.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { navigate } from "../../app/routes.ts";
import { creditedArt } from "../../domain/art.ts";
import { DeckDifferences } from "../deck/index.ts";
import { CardResult } from "../../mtg/index.ts";
import { Button, Checkbox, Chip, Dialog, ErrorLine, Field, Loading, Select, Stack, Text, TextArea, TextField, useToast } from "../../ui/index.ts";

// Report and block ride in this chunk: one fetch for a reader's deck actions.
export { SafetyMenu } from "../safety/SafetyMenu.tsx";
export { CommentsPanel } from "./CommentsPanel.tsx";

export function ExportSharedDialog({ shared, onClose }: { shared: PublicDeckState; onClose: () => void }) {
  const phone = useIsPhone();
  const { toast } = useToast();
  const [printings, setPrintings] = useState(true);
  const [categories, setCategories] = useState(true);
  const [maybe, setMaybe] = useState(false);
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let current = true;
    setText(null);
    setError(null);
    api.publicExport(shared.deck.slug, { printings, categories, includeMaybe: maybe }).then(
      (r) => current && setText(r.text), (e) => current && setError(`Couldn't load the list. ${errorWords(e)}`));
    return () => { current = false; };
  }, [shared.deck.slug, printings, categories, maybe, attempt]);
  async function copy() {
    if (text == null) return;
    try { await navigator.clipboard.writeText(text); toast("List copied."); } catch { toast("Couldn't copy. Select the text and copy it yourself.", { tone: "error" }); }
  }
  return (
    <Dialog title="Export this list" onClose={onClose} placement={phone ? "sheet" : "center"}
      footer={<><Button size={phone ? "touch" : "md"} variant="ghost" onClick={onClose}>Close</Button><Button size={phone ? "touch" : "md"} variant="primary" disabled={text == null} onClick={() => void copy()}>Copy</Button></>}>
      <Stack gap={5}>
        <Text tone="muted" as="p">Archidekt's text format, which most deck sites import. The command zone comes first.</Text>
        {shared.computed.chosen && <Checkbox checked={printings} onChange={setPrintings} label="Include chosen printings" />}
        <Checkbox checked={categories} onChange={setCategories} label="Categories from the owner's slots" />
        {shared.computed.maybe_count > 0 && <Checkbox checked={maybe} onChange={setMaybe} label="Include the maybe list" />}
        {error && <ErrorLine action={{ label: "Try again", onAction: () => setAttempt(n => n + 1) }}>{error}</ErrorLine>}
        {text == null && !error ? <Loading /> : <TextArea readOnly rows={12} value={text ?? ""} aria-label="The list as text" onFocus={(e) => e.currentTarget.select()} />}
      </Stack>
    </Dialog>
  );
}

export function ForkSharedDialog(props: { shared: PublicDeckState; onClose: () => void }) {
  const form = <CopyForm {...props} />;
  return guestMode ? <GuestFolders>{form}</GuestFolders> : form;
}

function CopyForm({ shared, onClose }: { shared: PublicDeckState; onClose: () => void }) {
  const phone = useIsPhone();
  const formId = useId();
  const [name, setName] = useState(`${shared.deck.name} (fork)`);
  const [busy, setBusy] = useState(false);
  const destination = useDestination(undefined, busy);
  const [error, setError] = useState<string | null>(null);
  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true); setError(null);
    try {
      const result = guestMode ? await copyPublicDeck(shared, name.trim()) : await api.forkShared(shared.deck.slug, name.trim());
      await destination.file(result.state.deck.id);
      onClose();
      navigate({ page: "deck", deckId: result.state.deck.id });
    } catch (err) { setError(`Couldn't copy this deck. ${errorWords(err)}`); } finally { setBusy(false); }
  }
  return (
    <Dialog title="Copy to my decks" art={creditedArt(shared.cards.filter((c) => c.role === "commander" && !c.maybe))[0]} onClose={() => { if (!busy) onClose(); }} placement={phone ? "sheet" : "center"}
      footer={<><Button size={phone ? "touch" : "md"} variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button><Button size={phone ? "touch" : "md"} variant="primary" type="submit" form={formId} disabled={busy}>{busy ? "Copying…" : "Copy"}</Button></>}>
      <form id={formId} method="post" onSubmit={submit}>
        <Stack gap={5}>
          <Text tone="muted" as="p">
            {guestMode ? "Saves the list, slots and brief in this browser. Your changes won’t affect the original deck." : <>Makes a private Theorycrafted deck of your own with this list, its slots, tags, brief and engines. Nothing of
            {" "}{shared.deck.owner.handle}'s notes, decisions or power records comes with it. It remembers where it came from.</>}
          </Text>
          {destination.field}
          <Field label="Name for your fork">
            <TextField name="name" required pattern={".*\\S.*"} disabled={busy} value={name} onChange={(e) => setName(e.target.value)} onFocus={(e) => e.currentTarget.select()} data-autofocus="" />
          </Field>
          {error && <ErrorLine>{error}</ErrorLine>}
        </Stack>
      </form>
    </Dialog>
  );
}

export function CompareSharedDialog({ shared, onClose }: { shared: PublicDeckState; onClose: () => void }) {
  const phone = useIsPhone();
  const { decks: library, folderOf } = useFolders();
  const decks = library.data;
  const [mine, setMine] = useState<number | null>(null);
  const [diff, setDiff] = useState<DeckComparison | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (mine == null) { setDiff(null); return; }
    let current = true;
    setDiff(null); setError(null);
    api.compareShared(mine, shared.deck.slug).then((d) => current && setDiff(d), (e) => current && setError(`Couldn't compare these decks. ${errorWords(e)}`));
    return () => { current = false; };
  }, [mine, shared.deck.slug]);
  return (
    <Dialog title={`Compare with ${shared.deck.name}`} width="lg" onClose={onClose} placement={phone ? "sheet" : "center"}
      footer={<Button size={phone ? "touch" : "md"} onClick={onClose}>Close</Button>}>
      <Stack gap={6}>
        <Field label="One of your decks">
          <Select options={[{ value: "", label: "Choose a deck…" }, ...(decks ?? []).map((d) => ({ value: String(d.id), label: d.name, detail: folderOf(d.id)?.name }))]} value={String(mine ?? "")} onChange={(value) => setMine(value === "" ? null : Number(value))} data-autofocus="" />
        </Field>
        {library.error && <ErrorLine>{library.error}</ErrorLine>}
        {decks && decks.length === 0 && <Text tone="muted" as="p">You have no decks yet. Copy this one to start.</Text>}
        {error && <ErrorLine>{error}</ErrorLine>}
        {mine != null && !diff && !error && <Loading />}
        {diff && <DeckDifferences diff={diff} />}
      </Stack>
    </Dialog>
  );
}

export { SuggestDialog } from "./SuggestDialog.tsx";
