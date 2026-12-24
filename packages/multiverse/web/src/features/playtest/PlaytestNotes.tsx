import { useEffect, useId, useMemo, useState } from "react";
import { api, errorWords } from "../../api/client.ts";
import type { DeckState, Memory } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { faceOf } from "../../domain/table.ts";
import { CardArtProvider, CardRef, RichText } from "../../mtg/index.ts";
import { Button, Dot, ErrorLine, Icon, MultiSelect, TextArea, TextField } from "../../ui/index.ts";
import type { PlaytestController } from "./usePlaytest.ts";
import styles from "./PlaytestNotes.module.css";

/** The side drawer: the deck's checks or the chosen card's tags and, with an
 * account, a playtest observation and the memories already linked to that card
 * or the deck. Card names in them carry the session's art. Card state lives on
 * the card. */
export function PlaytestNotes({
  controller: c,
  deck,
  objectId,
  onDeckReload,
}: {
  controller: PlaytestController;
  deck: DeckState;
  objectId: string | null;
  onDeckReload: () => void;
}) {
  const s = c.view!.session,
    f = s.frame,
    object = objectId ? f.objects[objectId] : null,
    card = object ? s.cards[object.oracle_id] : null,
    guest = s.deck_id < 0;
  const [tagDeck, setTagDeck] = useState(deck);
  useEffect(() => setTagDeck(deck), [deck]);
  const entry =
    card && tagDeck.cards.find((x) => x.oracle_id === card.oracle_id);
  const history = useQuery<{ memories: Memory[] }>(
    async () =>
      guest ? { memories: [] } : card
        ? api.cardHistory(s.deck_id, card.oracle_id)
        : api.listMemories({ scope: "deck", deck: s.deck_id }),
    [s.deck_id, card?.oracle_id],
  );
  const [tagName, setTagName] = useState(""),
    [tagError, setTagError] = useState<string | null>(null);
  const [tagBusy, setTagBusy] = useState(false),
    [memoryStatus, setMemoryStatus] = useState<{ text: string; failed: boolean } | null>(null),
    [savingMemory, setSavingMemory] = useState(false);
  const target = card ? card.oracle_id : null;
  useEffect(() => {
    if (!guest && !c.ui.draft.text && c.ui.draft.oracle_id !== target)
      c.editUi({
        draft: {
          ...c.ui.draft,
          oracle_id: target,
          request_id: crypto.randomUUID(),
        },
      });
  }, [target, c.ui.draft.text]);
  const memories = history.data?.memories ?? [];
  async function tag(ids: string[]) {
    if (!card || !entry || tagBusy) return;
    const oracleId = card.oracle_id;
    setTagBusy(true);
    setTagError(null);
    try {
      const result = await api.updateCard(s.deck_id, oracleId, {
        tag_ids: ids.map(Number),
      });
      setTagDeck(result.state);
      onDeckReload();
    } catch (e) {
      setTagError(`Couldn't change this card's tags. ${errorWords(e)}`);
    } finally {
      setTagBusy(false);
    }
  }
  async function createTag() {
    setTagBusy(true);
    setTagError(null);
    try {
      const result = await api.createTag(s.deck_id, tagName);
      setTagDeck(result.state);
      setTagName("");
      onDeckReload();
    } catch (e) {
      setTagError(`Couldn't create that tag. ${errorWords(e)}`);
    } finally {
      setTagBusy(false);
    }
  }
  async function saveMemory() {
    setSavingMemory(true);
    setMemoryStatus(null);
    const success = await c.saveObservation();
    setMemoryStatus(
      success
        ? { text: "Observation saved to the deck.", failed: false }
        : { text: "Couldn't save this observation. Your text is still here.", failed: true },
    );
    setSavingMemory(false);
    if (success) {
      history.reload();
      onDeckReload();
    }
  }
  const draftCard = c.ui.draft.oracle_id ? s.cards[c.ui.draft.oracle_id] : null;
  // Every name a session card goes by, front faces included, to its art.
  const art = useMemo(() => {
    const byName = new Map<string, string>();
    for (const x of Object.values(s.cards)) {
      if (!x.image_normal) continue;
      for (const name of [x.name, ...x.name.split(" // ")]) byName.set(name.toLowerCase(), x.image_normal);
    }
    return (name: string) => byName.get(name.toLowerCase());
  }, [s.cards]);
  const [checksOpen, setChecksOpen] = useState(false), checksId = useId();
  const checks = deck.checks, worst = checks.some((x) => x.severity === "error") ? "cut" : "warn";
  return (
    <CardArtProvider art={art}>
      <div className={styles.panel}>
        {card && object ? (
          <div className={styles.tags}>
            <span className={styles.subject}><CardRef name={faceOf(card, object.face).name} /></span>
            {entry && !object.token ? (
              <MultiSelect
                label="Assign deck-card tags"
                placeholder={tagBusy ? "Saving tags…" : "Tags"}
                options={tagDeck.tags.map((t) => ({ value: String(t.id), label: t.name }))}
                value={entry.tag_ids.map(String)}
                onChange={tag}
                footer={
                  <div className={styles.row}>
                    <TextField aria-label="New tag name" value={tagName} onChange={(e) => setTagName(e.target.value)} placeholder="New tag name" />
                    <Button size="sm" disabled={tagBusy || !tagName.trim()} onClick={() => void createTag()}>Create tag</Button>
                  </div>
                }
              />
            ) : (
              <p className={styles.muted}>
                {object.token ? "Tokens have no deck-card entry." : "This card is no longer in the saved deck."}
                {!guest && (object.token ? " Save a card-linked observation instead." : " Card-linked observations are still available.")}
              </p>
            )}
            {tagError && <ErrorLine>{tagError}</ErrorLine>}
          </div>
        ) : checks.length ? (
          <div className={styles.checks}>
            <button type="button" className={styles.check} aria-expanded={checksOpen} aria-controls={checksId} onClick={() => setChecksOpen((o) => !o)}>
              <Dot tone={worst} />
              <span className={styles.checkTitle}>{checks[0]!.title}</span>
              {checks.length > 1 && <span className={styles.checkCount} aria-label={`${checks.length} findings`}>{checks.length}</span>}
              <Icon name="chevronDown" size={16} className={styles.chevron} />
            </button>
            <ul id={checksId} className={styles.findings} hidden={!checksOpen}>
              {checks.map((finding) => (
                <li key={finding.key}>
                  <Dot tone={finding.severity === "error" ? "cut" : "warn"} />
                  <span><strong>{finding.title}</strong> {finding.detail}</span>
                </li>
              ))}
            </ul>
          </div>
        ) : (
          <p className={styles.check}><Dot tone="add" /><span className={styles.checkTitle}>Deck checks are clear</span></p>
        )}
        {!guest && <div className={styles.observation}>
          {draftCard ? <CardRef name={draftCard.name} /> : <span className={styles.about}><Icon name="decks" size={14} />Whole deck</span>}
          {c.ui.draft.text && c.ui.draft.oracle_id !== target && (
            <Button size="sm" onClick={() => c.editUi({ draft: { ...c.ui.draft, oracle_id: target, request_id: crypto.randomUUID() } })}>
              {target ? "Link this draft to the selected card" : "Make this a deck observation"}
            </Button>
          )}
          <TextArea
            aria-label="Playtest observation"
            placeholder="Observation"
            rows={5}
            value={c.ui.draft.text}
            onChange={(e) => {
              setMemoryStatus(null);
              c.editUi({ draft: { ...c.ui.draft, text: e.target.value } });
            }}
          />
          <div className={styles.save}>
            {memoryStatus && (memoryStatus.failed
              ? <ErrorLine action={{ label: "Try again", onAction: () => void saveMemory() }}>{memoryStatus.text}</ErrorLine>
              : <p role="status" className={styles.muted}>{memoryStatus.text}</p>)}
            <button type="button" className={styles.go} disabled={!c.ui.draft.text.trim() || savingMemory} onClick={() => void saveMemory()}>
              {savingMemory ? "Saving…" : "Save"}
            </button>
          </div>
        </div>}
        {history.error && <ErrorLine action={{ label: "Try again", onAction: history.reload }}>Couldn't load the deck's memories. {history.error}</ErrorLine>}
        {memories.map((m) => (
          <article key={m.id} className={styles.memory}>
            <RichText text={m.text} />
            <small>
              {[m.author_display ?? m.author, m.deck_revision === null && "Global", `#${m.id}`].filter(Boolean).join(", ")}
            </small>
          </article>
        ))}
      </div>
    </CardArtProvider>
  );
}
