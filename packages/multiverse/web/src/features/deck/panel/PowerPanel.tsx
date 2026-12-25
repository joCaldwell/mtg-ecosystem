import { useState } from "react";
import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { api, type DocumentEdit } from "../../../api/client.ts";
import { useInbox } from "../../../app/Inbox.tsx";
import { bracketLabel, powerRows } from "../../../domain/power.ts";
import { ago } from "../../../domain/time.ts";
import { CardRef, RichText } from "../../../mtg/index.ts";
import { Button, Byline, Eyebrow, Row, Stack, Text } from "../../../ui/index.ts";
import { DocumentEditCard } from "../../decisions/index.ts";
import { useDeck, useDeckState } from "../DeckStore.tsx";
import { PowerEditor } from "./PowerEditor.tsx";
import { PowerMapping } from "./PowerMapping.tsx";
import styles from "./PowerPanel.module.css";

export function PowerPanel({ edits }: { edits: DocumentEdit[] }) {
  const state = useDeckState();
  const { power, deck } = state;
  const { deckId, run, apply } = useDeck();
  const inbox = useInbox();
  const [editing, setEditing] = useState<"target" | "assessment" | null>(null);
  const readOnly = deck.category === "archived";
  const a = power.assessment;
  const t = power.target;
  const pending = edits.map(edit => <DocumentEditCard key={edit.id} edit={edit} onRuled={r => { apply(r); inbox.apply(r.inbox); }} />);
  // A target may still need a decision after the deck changes format.
  if (!formatOf(deck.format).commanders) return <>{pending}</>;
  // Nothing to compare yet: one line and the two ways to start.
  if (!a && !t && !edits.length) return <>
    <Stack gap={4}>
      <Eyebrow as="h2">Deck power</Eyebrow>
      <Text as="p" tone="soft">Not assessed, and no target set.</Text>
      <Row gap={3}>
        <Button variant="primary" size="sm" disabled={readOnly} onClick={() => setEditing("assessment")}>Assess deck</Button>
        <Button size="sm" disabled={readOnly} onClick={() => setEditing("target")}>Set target</Button>
      </Row>
    </Stack>
    <GameChangers cards={power.game_changers.cards} />
    {editing && !readOnly && <PowerEditor kind={editing} power={power} revision={deck.revision} onClose={() => setEditing(null)} />}
  </>;
  return <>
    {pending}
    <Stack gap={4}>
      <Row justify="between"><Eyebrow as="h2">Deck power</Eyebrow><Button size="sm" reach disabled={readOnly} onClick={() => setEditing("assessment")}>{a ? "Reassess" : "Assess deck"}</Button></Row>
      <div className={styles.summary}>
        <Stack gap={2}><Text size="xs" tone="muted">Current assessment</Text><Text size="xl" tone={a?.stale ? "warn" : "soft"}>{a ? bracketLabel(a.mapping) : "Not assessed"}</Text>
          {a && <Text size="xs" tone="muted"><Byline agent={!a.owner_touched}>{a.author_display ?? a.author}</Byline>, {ago(a.created_at)}</Text>}
        </Stack>
        <Stack gap={2}><Text size="xs" tone="muted">Target</Text><Text size="xl">{t ? bracketLabel(t.mapping) : "Not set"}</Text>
          <Button size="sm" reach disabled={readOnly} onClick={() => setEditing("target")}>{t ? "Edit target" : "Set target"}</Button>
          {t && <Text size="xs" tone="muted"><Byline agent={t.author_via !== "ui"}>{t.author_display ?? t.author}</Byline>, {ago(t.updated_at)}</Text>}
        </Stack>
      </div>
      {a?.stale && <Text as="p" tone="warn" role="status">Cards changed after this assessment. Review it before comparing it with the target.</Text>}
      {a && <Text size="sm" tone="muted">{a.confidence === "tentative" ? "Tentative" : "Supported by evidence"}, from {evidenceLabel(a.evidence)}</Text>}
    </Stack>
    <table className={styles.compare}>
      <caption className={styles.caption}>Power profile comparison</caption>
      <thead><tr><th scope="col">Dimension</th><th scope="col">Target</th><th scope="col">Current{a?.stale ? " (old)" : ""}</th></tr></thead>
      <tbody>{powerRows(power).map(row => <tr key={row.field}><th scope="row">{row.field}</th><td>{row.target}</td><td data-different={power.differences.some(d => d.field === row.field)}>{row.current}</td></tr>)}</tbody>
    </table>
    {power.differences.length > 0 && <Stack gap={3}>
      <Eyebrow as="h3">Differences from target</Eyebrow>
      {power.differences.map(d => <Text key={d.field} tone="warn" size="sm" as="p">{d.field}: {d.current}. Target: {d.target}.</Text>)}
    </Stack>}
    {a?.notes && <Stack gap={3}><Eyebrow as="h3">Assessment reasoning</Eyebrow><RichText text={a.notes} /></Stack>}
    {t?.notes && <Stack gap={3}><Eyebrow as="h3">Target preferences</Eyebrow><RichText text={t.notes} /></Stack>}
    {!!power.game_changers.unknown_cards && <Text as="p" size="sm" tone="warn">{power.game_changers.unknown_cards} card(s) have no Game Changer metadata. Refresh card data in Settings to complete the count.</Text>}
    <GameChangers cards={power.game_changers.cards} />
    {(t || a) && <details className={styles.details}><summary>Why these brackets?</summary><Stack gap={6}>
      {t && <PowerMapping title="Target" mapping={t.mapping} />}
      {a && <PowerMapping title={a.stale ? "Previous assessment" : "Current assessment"} mapping={a.mapping} />}
      <Text as="p" size="sm" tone="muted">Guidance: <a href={power.guidance.expectations_url} target="_blank" rel="noreferrer">Wizards’ bracket expectations</a> and <a href={power.guidance.url} target="_blank" rel="noreferrer">{power.guidance.version} update</a>. Descriptive dimensions are not averaged into a score.</Text>
    </Stack></details>}
    {power.history.length > 1 && <details className={styles.details}><summary>Previous assessments</summary><Stack gap={5}>
      {power.history.slice(1).map(old => <Stack key={old.id} gap={2}>
        <Text size="sm" tone="muted"><Byline agent={!old.owner_touched}>{old.author_display ?? old.author}</Byline>, {bracketLabel(old.mapping)}, {old.confidence === "tentative" ? "tentative" : "supported"}, from {evidenceLabel(old.evidence)}, {ago(old.created_at)}</Text>
        <details><summary>View this assessment</summary><Stack gap={2}>{powerRows({ ...power, assessment: old }).map(row => <Text key={row.field} size="sm" tone="muted">{row.field}: {row.current}</Text>)}</Stack></details>
        <RichText text={old.notes} />
      </Stack>)}
    </Stack></details>}
    <Stack gap={3}>
      {t && !readOnly && <Button size="sm" onClick={() => void run(() => api.setPowerTarget(deckId, null))}>Clear target</Button>}
    </Stack>
    {editing && !readOnly && <PowerEditor kind={editing} power={power} revision={deck.revision} onClose={() => setEditing(null)} />}
  </>;
}

function evidenceLabel(evidence: string): string {
  return evidence === "list" ? "list analysis" : evidence === "goldfish" ? "goldfishing" : "actual games";
}

/** The list's Game Changers as one sentence of card names. */
function GameChangers({ cards }: { cards: ReadonlyArray<{ oracle_id: string; name: string }> }) {
  if (!cards.length) return null;
  return <Stack gap={2}>
    <Eyebrow as="h3">Game Changers in this list ({cards.length})</Eyebrow>
    <Text as="p" tone="soft">{cards.map((c, i) => <span key={c.oracle_id}>{i > 0 && ", "}<CardRef name={c.name} /></span>)}</Text>
  </Stack>;
}
