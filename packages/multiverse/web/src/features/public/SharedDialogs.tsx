// What a reader can do with a shared deck (contract §18.5): take its list as
// Archidekt text (no account needed), fork it into a deck of their own, or
// compare it with one of their decks, or suggest changes to its owner (§19.1).
// Fork, compare and suggest need a session.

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
  const [categories, setCategories] = useState(true);
  const [maybe, setMaybe] = useState(false);
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let current = true;
    setText(null);
    setError(null);
    api.publicExport(shared.deck.slug, { categories, includeMaybe: maybe }).then(
      (r) => current && setText(r.text), (e) => current && setError(`Couldn't load the list. ${errorWords(e)}`));
    return () => { current = false; };
  }, [shared.deck.slug, categories, maybe, attempt]);
  async function copy() {
    if (text == null) return;
    try { await navigator.clipboard.writeText(text); toast("List copied."); } catch { toast("Couldn't copy. Select the text and copy it yourself.", { tone: "error" }); }
  }
  return (
    <Dialog title="Export this list" onClose={onClose} placement={phone ? "sheet" : "center"}
      footer={<><Button size={phone ? "touch" : "md"} variant="ghost" onClick={onClose}>Close</Button><Button size={phone ? "touch" : "md"} variant="primary" disabled={text == null} onClick={() => void copy()}>Copy</Button></>}>
      <Stack gap={5}>
        <Text tone="muted" as="p">Archidekt's text format, which most deck sites import. The command zone comes first.</Text>
        <Checkbox checked={categories} onChange={setCategories} label="Categories from the owner's slots" />
        {shared.computed.maybe_count > 0 && <Checkbox checked={maybe} onChange={setMaybe} label="Include the maybe list" />}
        {error && <ErrorLine action={{ label: "Try again", onAction: () => setAttempt(n => n + 1) }}>{error}</ErrorLine>}
        {text == null && !error ? <Loading /> : <TextArea readOnly rows={12} value={text ?? ""} aria-label="The list as text" onFocus={(e) => e.currentTarget.select()} />}
      </Stack>
    </Dialog>
  );
}

export function ForkSharedDialog({ shared, onClose }: { shared: PublicDeckState; onClose: () => void }) {
  const phone = useIsPhone();
  const formId = useId();
  const [name, setName] = useState(`${shared.deck.name} (fork)`);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true); setError(null);
    try {
      const result = await api.forkShared(shared.deck.slug, name.trim());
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
            Makes a private Theorycrafted deck of your own with this list, its slots, tags, brief and engines. Nothing of
            {" "}{shared.deck.owner.handle}'s notes, decisions or power records comes with it. It remembers where it came from.
          </Text>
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
  const [decks, setDecks] = useState<Array<{ id: number; name: string }> | null>(null);
  const [mine, setMine] = useState<number | null>(null);
  const [diff, setDiff] = useState<DeckComparison | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    api.listDecks().then(d => current && setDecks(d), e => current && setError(`Couldn't load your decks. ${errorWords(e)}`));
    return () => { current = false; };
  }, []);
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
          <Select options={[{ value: "", label: "Choose a deck…" }, ...(decks ?? []).map((d) => ({ value: String(d.id), label: d.name }))]} value={String(mine ?? "")} onChange={(value) => setMine(value === "" ? null : Number(value))} data-autofocus="" />
        </Field>
        {decks && decks.length === 0 && <Text tone="muted" as="p">You have no decks yet. Copy this one to start.</Text>}
        {error && <ErrorLine>{error}</ErrorLine>}
        {mine != null && !diff && !error && <Loading />}
        {diff && <DeckDifferences diff={diff} />}
      </Stack>
    </Dialog>
  );
}

const SUGGEST_NOTE = 1000, SUGGEST_CARDS = 30;

/** "Suggest changes" (§19.1): a playgroup member sends the owner one proposal
 * of adds (within the deck's colour identity), cuts from its list and a note.
 * It lands in the owner's Inbox, attributed to the sender. */
export function SuggestDialog({ shared, onClose }: { shared: PublicDeckState; onClose: () => void }) {
  const phone = useIsPhone();
  const { toast } = useToast();
  const formId = useId(), listId = useId();
  const [query, setQuery] = useState("");
  const [adds, setAdds] = useState<CardData[]>([]);
  const [cuts, setCuts] = useState<string[]>([]);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const identity = shared.deck.color_identity.toLowerCase() || "c";
  const search = useCardSearch(query.trim() ? `${query.trim()} id:${identity}` : "", { filterIdentity: false, minLength: 2, debounceMs: 200, scope: identity });
  const list = shared.cards.filter(c => !c.maybe && c.role !== "commander");
  const names = new Map(list.map(c => [c.oracle_id, c.name]));
  const listed = new Set(shared.cards.filter(c => !c.maybe).map(c => c.oracle_id));
  const results = (search.results ?? []).filter(c => !listed.has(c.oracle_id) && !adds.some(a => a.oracle_id === c.oracle_id)).slice(0, 6);
  const count = adds.length + cuts.length;
  const full = count >= SUGGEST_CARDS;
  function add(card: CardData) { if (!full) setAdds(a => [...a, card]); setQuery(""); }
  async function send(e: FormEvent) {
    e.preventDefault();
    if (busy || (!count && !note.trim())) return;
    setBusy(true); setError(null);
    try {
      await api.suggest(shared.deck.slug, { note: note.trim(), add: adds.map(a => a.oracle_id), cut: cuts });
      onClose();
      toast(`Suggestion sent to @${shared.deck.owner.handle}.`);
    } catch (err) { setError(`Couldn't send the suggestion. ${errorWords(err)}`); setBusy(false); }
  }
  const size = phone ? "touch" : "md";
  return (
    <Dialog title="Suggest changes" onClose={() => { if (!busy) onClose(); }} placement={phone ? "sheet" : "center"}
      footer={<><Button size={size} variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
        <Button size={size} variant="primary" type="submit" form={formId} disabled={busy || (!count && !note.trim())}>{busy ? "Sending…" : "Send"}</Button></>}>
      <form id={formId} method="post" onSubmit={send}>
        <Stack gap={5}>
          <Text tone="muted" as="p">@{shared.deck.owner.handle} sees this in their Inbox and decides what to take.</Text>
          <Field label="Add cards" hint={full ? `At most ${SUGGEST_CARDS} cards in one suggestion.` : "Within the deck's colour identity."}>
            <TextField value={query} disabled={busy || full} placeholder="Search for a card" role="combobox" aria-expanded={results.length > 0} aria-controls={listId}
              onChange={e => setQuery(e.target.value)} onKeyDown={e => { if (e.key === "Enter") { e.preventDefault(); if (results[0]) add(results[0]); } }} data-autofocus="" />
          </Field>
          {search.error && <ErrorLine>{`Couldn't search. ${search.error}`}</ErrorLine>}
          {results.length > 0 && <div id={listId} role="listbox" aria-label="Cards to add">
            {results.map((c, i) => <CardResult key={c.oracle_id} id={`${listId}-${i}`} card={c} highlighted={i === 0} onPick={() => add(c)} onHighlight={() => {}} compact />)}
          </div>}
          {adds.length > 0 && <div role="list" aria-label="Suggested adds">
            {adds.map(c => <Chip key={c.oracle_id} tone="add" role="listitem" onClick={() => setAdds(a => a.filter(x => x !== c))} aria-label={`Remove ${c.name}`}>+ {c.name} ×</Chip>)}
          </div>}
          <Field label="Cut cards">
            <Select options={[{ value: "", label: full ? `At most ${SUGGEST_CARDS} cards` : "Choose a card to cut…" },
              ...list.filter(c => !cuts.includes(c.oracle_id)).map(c => ({ value: c.oracle_id, label: c.name }))]}
              value="" disabled={busy || full} onChange={v => { if (v) setCuts(c => [...c, v]); }} />
          </Field>
          {cuts.length > 0 && <div role="list" aria-label="Suggested cuts">
            {cuts.map(id => <Chip key={id} tone="cut" role="listitem" onClick={() => setCuts(c => c.filter(x => x !== id))} aria-label={`Keep ${names.get(id)}`}>− {names.get(id)} ×</Chip>)}
          </div>}
          <Field label="Note" hint={note.length > SUGGEST_NOTE - 100 ? `${SUGGEST_NOTE - note.length} characters left` : undefined}>
            <TextArea rows={3} maxLength={SUGGEST_NOTE} value={note} disabled={busy} placeholder="Why these changes?" onChange={e => setNote(e.target.value)} />
          </Field>
          {error && <ErrorLine>{error}</ErrorLine>}
        </Stack>
      </form>
    </Dialog>
  );
}
