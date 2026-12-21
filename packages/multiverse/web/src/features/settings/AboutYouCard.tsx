import { useState } from "react";
import { api } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useInbox } from "../../app/Inbox.tsx";
import { RichText } from "../../mtg/index.ts";
import { Box, Button, ErrorLine, ErrorPanel, Loading, Meter, Row, Stack, Text, TextArea } from "../../ui/index.ts";
import { DocumentEditCard } from "../decisions/index.ts";
import styles from "./AboutYouCard.module.css";
import { useSettingsAutosave } from "./useSettingsAutosave.ts";

/** The soft cap on the text's length. Mirrors PROFILE_WORD_CAP in the server's documents.ts. */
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
  const [editing, setEditing] = useState(false);
  const saved = profile.data?.profile;
  const pending = (inbox.inbox?.document_edits ?? []).filter((e) => e.kind === "profile");
  const field = useSettingsAutosave({
    saved: saved?.body_md ?? "",
    label: "About you",
    normalize: value => value.trim(),
    write: async value => {
      const result = await api.setProfile(value);
      profile.reload();
      return result.profile.body_md;
    },
  });
  const words = wordCount(field.value);
  const over = words > SOFT_CAP;
  const showGuide = !editing && words === 0;

  return <section id="about-you" aria-labelledby="about-you-title"><Stack gap={6} className={styles.content}>
    <Row justify="between" gap={4}>
      <Text as="h2" size="lg" weight="bold" id="about-you-title">About you</Text>
      {saved && !editing && !showGuide && <Button onClick={() => setEditing(true)}>Edit</Button>}
    </Row>
    {profile.error && !saved && <ErrorPanel title="Couldn't load About you" onRetry={profile.reload}>{profile.error}</ErrorPanel>}
    {profile.loading && <Loading />}
    {saved && <>
      <Stack gap={3}>
        {showGuide && <Text as="p" size="lg">What do you like to play? Mention your budget, house rules, or cards you avoid.</Text>}
        <Text as="p" id="about-you-help" tone="muted" size="sm">
          Connected agents use these notes to tailor deck suggestions each session. Your notes stay off your public profile.
        </Text>
      </Stack>
      {showGuide ? <>
        <Box className={styles.example}>
          <Text weight="bold">Example</Text>
          <Text as="p" tone="soft">“I like winning through combat. My group avoids infinite combos, and I try to spend under $5 per card. If a card costs more, suggest a cheaper alternative.”</Text>
        </Box>
        <Row><Button variant="primary" onClick={() => setEditing(true)}>Write about yourself</Button></Row>
      </> : editing ? <TextArea autosize rows={10} value={field.value} aria-label="About you" aria-describedby="about-you-help"
        onChange={e => field.edit(e.target.value)} onFocus={field.focus} onBlur={field.blur}
        onCompositionStart={field.compositionStart} onCompositionEnd={field.compositionEnd}
        placeholder={"What do you like to build? What does your playgroup allow?\nWhat will you never play?"} className={styles.editor} autoFocus />
        : <RichText text={field.value} />}
      {!showGuide && <Row gap={5} align="baseline">
        <Meter className={styles.meter} value={words} max={SOFT_CAP} tone={over ? "warn" : "neutral"} aria-label="Words against the soft cap" />
        <Text tone={over ? "warn" : "faint"} size="sm" className={styles.count}>{words} of about {SOFT_CAP} words</Text>
      </Row>}
      {over && <Text tone="warn" size="sm">Shorter notes leave agents more room for your deck.</Text>}
      {field.error && <ErrorLine action={{ label: "Try again", onAction: field.flush }}>{field.error}</ErrorLine>}
      {editing && <Row justify="end"><Button variant="ghost" onClick={() => { field.blur(); setEditing(false); }}>Done editing</Button></Row>}
    </>}
    {pending.length > 0 && <Stack gap={4} aria-label="Proposed edits to About you">
      <Text as="h3" weight="medium">Proposed edits {pending.length}</Text>
      {pending.map((edit) => <DocumentEditCard key={edit.id} edit={edit} onRuled={(r) => { inbox.apply(r.inbox); profile.reload(); }} />)}
    </Stack>}
  </Stack></section>;
}
