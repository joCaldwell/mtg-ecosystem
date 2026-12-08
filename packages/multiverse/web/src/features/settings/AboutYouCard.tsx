import { useState } from "react";
import { api, errorWords } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useInbox } from "../../app/Inbox.tsx";
import { ago } from "../../domain/time.ts";
import { RichText } from "../../mtg/index.ts";
import { Button, ErrorLine, ErrorPanel, Loading, Meter, Row, Stack, Text, TextArea } from "../../ui/index.ts";
import { DocumentEditCard } from "../decisions/index.ts";
import styles from "./AboutYouCard.module.css";

/** The soft cap on the text's length, contract §6. Mirrors PROFILE_WORD_CAP in the server's documents.ts;
 *  the saved text's own `over_cap` comes from the server, this only draws the bar and judges a draft. */
const SOFT_CAP = 600;

/** Counted the way the server counts: whitespace-separated words of the trimmed text. */
function wordCount(text: string): number {
  const t = text.trim();
  return t ? t.split(/\s+/).length : 0;
}

/** About you (contract §6): the owner's own document, which every connected agent reads first.
 *  Edited directly here; an agent can only propose a change for the owner to decide. */
export function AboutYouCard() {
  const profile = useQuery(() => api.getProfile(), [], "profile");
  const inbox = useInbox();
  // null means not editing. The draft lives here, not in the query, so a live refetch never overwrites it.
  const [draft, setDraft] = useState<string | null>(null);
  // The saved text when editing began, to notice if it changes underneath the draft.
  const [base, setBase] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const saved = profile.data?.profile;
  const pending = (inbox.inbox?.document_edits ?? []).filter((e) => e.kind === "profile");
  const editing = draft !== null;

  function startEditing() {
    if (!saved) return;
    setBase(saved.body_md);
    setDraft(saved.body_md);
    setError(null);
  }

  async function save() {
    if (draft === null) return;
    setBusy(true);
    setError(null);
    try {
      await api.setProfile(draft);
      setDraft(null);
      profile.reload();
    } catch (e) {
      setError(`Couldn't save About you. ${errorWords(e)}`);
    } finally {
      setBusy(false);
    }
  }

  const words = editing ? wordCount(draft) : (saved?.word_count ?? 0);
  const over = editing ? words > SOFT_CAP : (saved?.over_cap ?? false);
  const empty = saved != null && saved.body_md.trim() === "";
  const changedUnderneath = editing && saved != null && saved.body_md !== base;

  return <section id="about-you" aria-labelledby="about-you-title"><Stack gap={5}>
    <Row justify="between" gap={4}>
      <Text as="h2" size="lg" weight="bold" id="about-you-title">About you</Text>
      {saved && !editing && <Button onClick={startEditing}>{empty ? "Write" : "Edit"}</Button>}
    </Row>
    {profile.error && !saved && <ErrorPanel title="Couldn't load About you" onRetry={profile.reload}>{profile.error}</ErrorPanel>}
    {profile.loading && <Loading />}
    {saved && <>
      {editing ? <>
        <TextArea autosize rows={10} value={draft} onChange={(e) => setDraft(e.target.value)} aria-label="About you"
          placeholder={"What do you like to build? What does your playgroup allow?\nWhat will you never play?"} className={styles.editor} autoFocus />
        {changedUnderneath && <Text tone="warn" size="sm">This text changed while you were editing. Saving replaces it with yours.</Text>}
      </> : !empty && <div className={styles.doc}><RichText text={saved.body_md} /></div>}
      {(editing || !empty) && <Row gap={5} align="baseline">
        <Meter className={styles.meter} value={words} max={SOFT_CAP} tone={over ? "warn" : "neutral"} aria-label="Words against the soft cap" />
        <Text tone={over ? "warn" : "faint"} size="sm" className={styles.count}>{words} of about {SOFT_CAP} words</Text>
      </Row>}
      {over && <Text tone="warn" size="sm">Agents load all of this every session; a shorter text leaves them more room for the deck.</Text>}
      {error && <ErrorLine action={{ label: "Try again", onAction: () => void save() }}>{error}</ErrorLine>}
      {editing && <Row gap={4} justify="end">
        <Button variant="ghost" onClick={() => setDraft(null)} disabled={busy}>Cancel</Button>
        <Button variant="primary" onClick={save} disabled={busy || draft === saved.body_md}>{busy ? "Saving…" : "Save"}</Button>
      </Row>}
      {!empty && !editing && <Text tone="faint" size="sm">Saved {ago(saved.updated_at)}</Text>}
    </>}
    {pending.length > 0 && <Stack gap={4} aria-label="Proposed edits to About you">
      <Text as="h3" weight="medium">Proposed edits · {pending.length}</Text>
      {pending.map((edit) => <DocumentEditCard key={edit.id} edit={edit} onRuled={(r) => { inbox.apply(r.inbox); profile.reload(); }} />)}
    </Stack>}
  </Stack></section>;
}
