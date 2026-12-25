// "Suggest changes" (§19.1): a playgroup member sends the owner a list of
// changes. Each is a card to add, a card to cut, or one for the other (a swap
// the owner keeps or skips as one), with its own optional reason; a note
// covers the whole suggestion. It lands in the owner's Inbox, attributed to
// the sender.

import { inDeck } from "@mtg-ecosystem/deck-builder/formats";
import { nameIncludes } from "@mtg-ecosystem/deck-builder/card-names";
import { useId, useState, type FormEvent } from "react";
import { api, errorWords, type CardData, type PublicDeckState } from "../../api/client.ts";
import { useCardSearch } from "../../api/useCardSearch.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { CardResult } from "../../mtg/index.ts";
import { Button, Dialog, ErrorLine, Field, Icon, IconButton, Stack, Text, TextArea, TextField, useToast } from "../../ui/index.ts";
import styles from "./SuggestDialog.module.css";

const NOTE = 1000, CARDS = 30, REASON = 500;

interface Cut { oracle_id: string; name: string }
interface Row { id: number; add?: CardData; cut?: Cut; reason: string }

export function SuggestDialog({ shared, onClose }: { shared: PublicDeckState; onClose: () => void }) {
  const phone = useIsPhone();
  const { toast } = useToast();
  const formId = useId(), listId = useId();
  const [query, setQuery] = useState("");
  const [rows, setRows] = useState<Row[]>([]);
  const [next, setNext] = useState(1);
  const [pairing, setPairing] = useState<number | null>(null);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const identity = shared.deck.color_identity.toLowerCase() || "c";
  const search = useCardSearch(query.trim() ? `${query.trim()} id:${identity}` : "", { filterIdentity: false, minLength: 2, debounceMs: 200, scope: identity });
  const deckCards: Cut[] = shared.cards.filter(c => inDeck(c) && c.role !== "commander").map(c => ({ oracle_id: c.oracle_id, name: c.name }));
  const listed = new Set(shared.cards.filter(inDeck).map(c => c.oracle_id));
  const results = (search.results ?? []).filter(c => !listed.has(c.oracle_id) && !rows.some(r => r.add?.oracle_id === c.oracle_id)).slice(0, 6);
  const cutIds = new Set(rows.flatMap(r => (r.cut ? [r.cut.oracle_id] : [])));
  const cuttable = deckCards.filter(c => !cutIds.has(c.oracle_id));
  const count = rows.reduce((n, r) => n + (r.add ? 1 : 0) + (r.cut ? 1 : 0), 0);
  const full = count >= CARDS;

  const update = (id: number, change: Partial<Row>) => setRows(rs => rs.map(r => (r.id === id ? { ...r, ...change } : r)));
  function addRow(row: Omit<Row, "id" | "reason">) {
    if (full) return;
    setRows(rs => [...rs, { id: next, reason: "", ...row }]);
    setNext(n => n + 1);
  }

  async function send(e: FormEvent) {
    e.preventDefault();
    if (busy || !count) return;
    setBusy(true); setError(null);
    try {
      await api.suggest(shared.deck.slug, {
        note: note.trim(),
        changes: rows.map(r => ({ ...(r.add ? { add: r.add.oracle_id } : {}), ...(r.cut ? { cut: r.cut.oracle_id } : {}), ...(r.reason.trim() ? { reason: r.reason.trim() } : {}) })),
      });
      onClose();
      toast(`Suggestion sent to @${shared.deck.owner.handle}.`);
    } catch (err) { setError(`Couldn't send the suggestion. ${errorWords(err)}`); setBusy(false); }
  }

  const size = phone ? "touch" : "md";
  return (
    <Dialog title="Suggest changes" onClose={() => { if (!busy) onClose(); }} placement={phone ? "sheet" : "center"}
      footer={<><Button size={size} variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
        <Button size={size} variant="primary" type="submit" form={formId} disabled={busy || !count}>{busy ? "Sending…" : rows.length ? `Send ${rows.length} ${rows.length === 1 ? "change" : "changes"}` : "Send"}</Button></>}>
      <form id={formId} method="post" onSubmit={send}>
        <Stack gap={5}>
          <Text tone="muted" as="p">@{shared.deck.owner.handle} sees this in their Inbox and keeps or skips each change.</Text>
          <Field label="Add a card" hint={full ? `At most ${CARDS} cards in one suggestion.` : "Within the deck's colour identity."}>
            <TextField value={query} disabled={busy || full} placeholder="Search for a card" role="combobox" aria-expanded={results.length > 0} aria-controls={listId}
              onChange={e => setQuery(e.target.value)} onKeyDown={e => { if (e.key === "Enter") { e.preventDefault(); if (results[0]) { addRow({ add: results[0] }); setQuery(""); } } }} data-autofocus="" />
          </Field>
          {search.error && <ErrorLine>{`Couldn't search. ${search.error}`}</ErrorLine>}
          {results.length > 0 && <div id={listId} role="listbox" aria-label="Cards to add">
            {results.map((c, i) => <CardResult key={c.oracle_id} id={`${listId}-${i}`} card={c} highlighted={i === 0} onPick={() => { addRow({ add: c }); setQuery(""); }} onHighlight={() => {}} compact />)}
          </div>}
          <Field label="Cut a card">
            <CutPicker cards={cuttable} disabled={busy || full} placeholder="Find a card in the deck" onPick={cut => addRow({ cut })} />
          </Field>

          {rows.length > 0 && <ol className={styles.rows} aria-label="Your changes">
            {rows.map(r => (
              <li key={r.id} className={styles.row}>
                <div className={styles.cards}>
                  {r.add && <span className={styles.add}>+ {r.add.name}</span>}
                  {r.add && r.cut && <span className={styles.for}>for</span>}
                  {r.cut && <span className={styles.cut}>− {r.cut.name}</span>}
                  {r.add && !r.cut && pairing !== r.id && cuttable.length > 0 &&
                    <Button size="sm" variant="ghost" disabled={busy || full} onClick={() => setPairing(r.id)}>Cut a card for it</Button>}
                  {r.add && r.cut && <Button size="sm" variant="ghost" disabled={busy} onClick={() => update(r.id, { cut: undefined })}>Unpair</Button>}
                  <IconButton className={styles.remove} label={`Remove ${[r.add?.name, r.cut?.name].filter(Boolean).join(" for ")}`} size="sm" disabled={busy}
                    onClick={() => { setRows(rs => rs.filter(x => x.id !== r.id)); if (pairing === r.id) setPairing(null); }}><Icon name="close" /></IconButton>
                </div>
                {pairing === r.id && <CutPicker cards={cuttable} disabled={busy} autoFocus placeholder={`Cut which card for ${r.add!.name}?`}
                  onPick={cut => { update(r.id, { cut }); setPairing(null); }} onCancel={() => setPairing(null)} />}
                <TextField value={r.reason} maxLength={REASON} disabled={busy} placeholder="Why? Optional"
                  aria-label={`Why ${[r.add && `add ${r.add.name}`, r.cut && `cut ${r.cut.name}`].filter(Boolean).join(" and ")}, optional`}
                  onChange={e => update(r.id, { reason: e.target.value })} />
              </li>
            ))}
          </ol>}

          <Field label="Note" hint={note.length > NOTE - 100 ? `${NOTE - note.length} characters left` : "Optional. What the changes are for, as a whole."}>
            <TextArea rows={2} maxLength={NOTE} value={note} disabled={busy} placeholder="Tighter mana for game one" onChange={e => setNote(e.target.value)} />
          </Field>
          {error && <ErrorLine>{error}</ErrorLine>}
        </Stack>
      </form>
    </Dialog>
  );
}

/** Find a card in the deck by typing part of its name. */
function CutPicker({ cards, disabled, placeholder, autoFocus, onPick, onCancel }: {
  cards: Cut[]; disabled: boolean; placeholder: string; autoFocus?: boolean;
  onPick: (cut: Cut) => void; onCancel?: () => void;
}) {
  const [text, setText] = useState("");
  const listId = useId();
  const words = text.trim();
  const found = words ? cards.filter(c => nameIncludes(c.name, words)).slice(0, 6) : [];
  const pick = (c: Cut) => { onPick(c); setText(""); };
  return (
    <div className={styles.picker}>
      <TextField value={text} disabled={disabled} placeholder={placeholder} role="combobox" aria-expanded={found.length > 0} aria-controls={listId}
        aria-label={placeholder} autoFocus={autoFocus} onChange={e => setText(e.target.value)}
        onKeyDown={e => {
          if (e.key === "Enter") { e.preventDefault(); if (found[0]) pick(found[0]); }
          else if (e.key === "Escape" && onCancel) { e.preventDefault(); e.stopPropagation(); onCancel(); }
        }} />
      {found.length > 0 && <div id={listId} role="listbox" aria-label="Cards in the deck" className={styles.found}>
        {found.map((c, i) => <button key={c.oracle_id} type="button" role="option" aria-selected={i === 0} className={styles.option} onClick={() => pick(c)}>− {c.name}</button>)}
      </div>}
      {words && found.length === 0 && <Text tone="muted" size="sm" as="p">No card in the deck matches.</Text>}
    </div>
  );
}
