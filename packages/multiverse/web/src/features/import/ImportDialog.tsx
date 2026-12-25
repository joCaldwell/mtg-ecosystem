import { DEFAULT_FORMAT, FORMATS } from "@mtg-ecosystem/deck-builder/formats";
import { importGuest } from "../../api/guest-client.ts";
import { guestMode } from "../../api/guest-mode.ts";
import { UNFILED_NOTICE, useDestination } from "../../app/Folders.tsx";
import { useEffect, useId, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { api, ApiError, errorWords, type DeckCategory, type Envelope, type ImportChoices, type ImportDiff } from "../../api/client.ts";
import { navigate } from "../../app/routes.ts";
import { DECK_CATEGORY_OPTIONS } from "../../domain/deckCategory.ts";
import { canApply, importName, shownChoices } from "../../domain/import.ts";
import { Button, Dialog, ErrorLine, Field, Select, Text, TextArea, TextField, useToast } from "../../ui/index.ts";
import { ImportResult } from "./ImportResult.tsx";
import { applyImportDraft } from "./workflow.ts";
import styles from "./ImportDialog.module.css";

export interface ImportDialogProps {
  onCreated?: (id: number) => void;
  /** The format a new deck starts with. */
  format?: string;
  folder?: string; deckId?: number | null; onClose: () => void; onApplied?: (result: Envelope) => void;
}

const TYPING_PAUSE_MS = 300;

/** One screen (§12): the list on the left, what it makes on the right. */
export function ImportDialog({ format: initialFormat = DEFAULT_FORMAT.id, folder, deckId = null, onClose, onApplied, onCreated }: ImportDialogProps) {
  const { toast } = useToast();
  const formId = useId();
  const [name, setName] = useState<string | null>(null);
  const [format, setFormat] = useState(initialFormat);
  const [category, setCategory] = useState<DeckCategory>("theorycrafted");
  const [paste, setPaste] = useState("");
  const [note, setNote] = useState("");
  const [choices, setChoices] = useState<ImportChoices>({});
  const [shown, setShown] = useState<{ diff: ImportDiff; fresh: boolean; format: string; paste: string; choices: ImportChoices } | null>(null);
  const [busy, setBusy] = useState(false);
  const destination = useDestination(folder, busy);
  const [unread, setUnread] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  // Retry after a failed apply must reuse the deck that was just created.
  const created = useRef<number | null>(null);
  const textarea = useRef<HTMLTextAreaElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const diff = shown?.diff ?? null;
  // Read against no deck. Once a failed import has made the deck, it can hold cards to cut.
  const fresh = shown?.fresh ?? deckId === null;
  const current = shown?.paste === paste && shown.choices === choices && shown.format === format;
  const deckName = name?.trim() || (diff ? importName(diff) : "");
  const ready = !!diff && current && !busy && canApply(diff);
  useLayoutEffect(() => { if (confirming) back.current?.focus(); }, [confirming]);

  useEffect(() => {
    setConfirming(false); setUnread(null);
    if (!paste.trim()) { setShown(null); return; }
    const abort = new AbortController();
    const timer = setTimeout(() => {
      const target = deckId ?? created.current;
      api.previewImport(target, format, paste, choices, abort.signal).then(
        diff => { if (!abort.signal.aborted) setShown({ diff, fresh: target === null, format, paste, choices }); },
        e => { if (!abort.signal.aborted) setUnread(`Couldn't read this list. ${errorWords(e)}`); },
      );
    }, shown?.paste === paste ? 0 : TYPING_PAUSE_MS);
    return () => { clearTimeout(timer); abort.abort(); };
  }, [deckId, format, paste, choices]);

  function write(text: string) {
    setPaste(text);
    // Line numbers mean other lines once the list is edited.
    if (choices.left_out || choices.printings) setChoices({ ...choices, left_out: undefined, printings: undefined });
  }
  function close() {
    if (busy) return;
    onClose();
    if (created.current !== null) navigate({ page: "deck", deckId: created.current });
  }
  function submit(e: FormEvent) {
    e.preventDefault();
    if (!ready) return;
    if (diff.cut_count > 0 && !confirming) setConfirming(true);
    else void commit(diff);
  }
  async function commit(diff: ImportDiff) {
    setBusy(true); setError(null);
    try {
      const settled = { ...shownChoices(diff), printings: choices.printings };
      const result = guestMode ? await importGuest(deckId, deckName, format, category, paste, diff.revision, note, settled) : await applyImportDraft(api, {
        deckId: deckId ?? created.current, name: deckName, format, category, paste, note, choices: settled, revision: diff.revision,
      }, id => { created.current = id; setName(deckName); });
      const id = result.state.deck.id;
      // The import is in: a folder that can't take the deck is no reason to send it again.
      const filed = deckId !== null || await destination.tryFile(id);
      onApplied?.(result); onClose();
      if (deckId === null) { if (onCreated) onCreated(id); else navigate({ page: "deck", deckId: id }); }
      const { applied, log_id } = result.import;
      toast(`Imported: ${applied.added} added, ${applied.cut} cut${applied.shortlisted ? `, ${applied.shortlisted} to the maybe list` : ""}.${filed ? "" : ` ${UNFILED_NOTICE}`}`, {
        duration: 12000,
        ...(log_id === null ? {} : { action: {
          label: "Undo",
          onAction: function undo() {
            void api.undo(id, log_id).then(undone => {
              onApplied?.(undone);
              toast(undone.skipped.length ? `Undid the import. ${undone.skipped.length} could not be undone: ${undone.skipped.join("; ")}` : "Undid the import.");
            }).catch(e => toast(`Couldn't undo the import. ${errorWords(e)}`, { tone: "error", action: { label: "Try again", onAction: undo } }));
          },
        } }),
      });
    } catch (e) {
      const message = errorWords(e);
      if (e instanceof ApiError && e.status === 409 && (deckId ?? created.current) !== null) {
        // Nothing was written. The owner approves the result for the deck as it is now.
        setError("This deck changed after the list was read. Check the new result, then import again.");
        setChoices({ ...choices });
        return;
      }
      setError(created.current === null ? `Couldn't apply the import. ${message}` : `The deck was created, but its cards weren't added. ${message}`);
    } finally { setBusy(false); }
  }
  /** Selects a line of the list, so a line number leads to its text. */
  function showLine(line: number) {
    const area = textarea.current;
    if (!area) return;
    const lines = paste.split("\n"), start = lines.slice(0, line - 1).join("\n").length + Number(line > 1);
    area.focus();
    area.setSelectionRange(start, start + (lines[line - 1]?.length ?? 0));
    area.scrollTop = area.scrollHeight * (line - 1) / lines.length - area.clientHeight / 2;
  }

  const total = diff?.card_count ?? 0;
  return <Dialog title={deckId === null ? "Import deck" : "Import"} width="xl" busy={busy} onClose={close} bodyClassName={styles.body}
    footer={<div className={styles.footer}>
      {deckId !== null && <Field label="Note for History (optional)" className={styles.note}><TextField form={formId} value={note} disabled={busy} onChange={e => setNote(e.target.value)} /></Field>}
      {unread ? <ErrorLine className={styles.error} action={{ label: "Try again", onAction: () => setChoices({ ...choices }) }}>{unread}</ErrorLine>
        : error && <ErrorLine className={styles.error}>{error}</ErrorLine>}
      {confirming && <Text tone="cut" className={styles.confirm}>Cut {diff?.cut_count} {diff?.cut_count === 1 ? "card" : "cards"}?</Text>}
      <Button ref={back} variant="ghost" disabled={busy} onClick={confirming ? () => setConfirming(false) : close}>{confirming ? "Go back" : "Cancel"}</Button>
      <Button variant="primary" tone={confirming ? "cut" : undefined} type="submit" form={formId} disabled={!ready}>
        {busy ? "Importing…" : fresh && total ? `Import ${total} ${total === 1 ? "card" : "cards"}` : "Import"}
      </Button>
    </div>}>
    <form id={formId} className={styles.form} onSubmit={submit}
      onKeyDown={e => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); e.currentTarget.requestSubmit(); } }}>
      <TextArea ref={textarea} data-autofocus aria-label="List to import" value={paste} disabled={busy} spellCheck={false}
        onChange={e => write(e.target.value)} placeholder="Paste your deck list…" className={styles.paste} />
      <fieldset className={styles.side} disabled={busy}>
        {deckId === null && <div className={styles.metadata}>
          <Field label="Deck name"><TextField value={name ?? deckName} placeholder={deckName} disabled={busy || created.current !== null} onChange={e => setName(e.target.value)} /></Field>
          <Field label="Format"><Select options={FORMATS.map(({ id, name }) => ({ value: id, label: name }))} value={format} disabled={busy || created.current !== null} onChange={setFormat} /></Field>
          <Field label="Lifecycle"><Select options={DECK_CATEGORY_OPTIONS.filter(o => o.value !== "archived").map(({ value, label }) => ({ value, label }))} value={category} disabled={busy || created.current !== null} onChange={value => setCategory(value as DeckCategory)} /></Field>
          {destination.field}
        </div>}
        {diff && <ImportResult diff={diff} fresh={fresh} choices={choices} onChoose={next => { if (!busy) setChoices(next); }} onLine={showLine} />}
      </fieldset>
    </form>
  </Dialog>;
}
