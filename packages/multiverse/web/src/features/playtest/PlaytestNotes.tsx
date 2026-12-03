import { useEffect, useState } from "react";
import { api } from "../../api/client.ts";
import type { DeckState, Memory } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { faceOf } from "../../domain/table.ts";
import { RichText } from "../../mtg/index.ts";
import { Button, Dot, MultiSelect, TextArea, TextField } from "../../ui/index.ts";
import type { PlaytestController } from "./usePlaytest.ts";
import styles from "./PlaytestNotes.module.css";

/** The side drawer: deck-card tags, a playtest observation and the memories
 * already linked to the chosen card or the deck. Card state lives on the card. */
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
    card = object ? s.cards[object.oracle_id] : null;
  const [tagDeck, setTagDeck] = useState(deck);
  useEffect(() => setTagDeck(deck), [deck]);
  const entry =
    card && tagDeck.cards.find((x) => x.oracle_id === card.oracle_id);
  const history = useQuery<{ memories: Memory[] }>(
    () =>
      card
        ? api.cardHistory(s.deck_id, card.oracle_id)
        : api.listMemories({ scope: "deck", deck: s.deck_id }),
    [s.deck_id, card?.oracle_id],
  );
  const [tagName, setTagName] = useState(""),
    [tagError, setTagError] = useState<string | null>(null);
  const [tagBusy, setTagBusy] = useState(false),
    [memoryStatus, setMemoryStatus] = useState<string | null>(null),
    [savingMemory, setSavingMemory] = useState(false);
  const target = card ? card.oracle_id : null;
  useEffect(() => {
    if (!c.ui.draft.text && c.ui.draft.oracle_id !== target)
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
      setTagError(e instanceof Error ? e.message : String(e));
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
      setTagError(e instanceof Error ? e.message : String(e));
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
        ? "Observation saved to the deck."
        : "Save failed. Your text remains here; retry when ready.",
    );
    setSavingMemory(false);
    if (success) {
      history.reload();
      onDeckReload();
    }
  }
  const draftCard = c.ui.draft.oracle_id ? s.cards[c.ui.draft.oracle_id] : null;
  return (
    <div className={styles.panel}>
      <div className={styles.body}>
        {card && object ? (
          <h3 className={styles.subject}>{faceOf(card, object.face).name}</h3>
        ) : (
          <details>
            <summary>
              Deck checks · {deck.checks.length}{" "}
              {deck.checks.length === 1 ? "finding" : "findings"}
            </summary>
            <ul className={styles.findings}>
              {deck.checks.map((finding) => (
                <li key={finding.key}>
                  <Dot tone={finding.severity === "error" ? "cut" : "warn"} />
                  <span>
                    <strong>{finding.title}</strong> {finding.detail}
                  </span>
                </li>
              ))}
              {!deck.checks.length && (
                <li>
                  <Dot tone="add" />
                  <span>Deck checks are clear.</span>
                </li>
              )}
            </ul>
          </details>
        )}
        {card && (
          <section className={styles.section}>
            <h2>Deck-card tags</h2>
            {entry && !object?.token ? (
              <>
                <MultiSelect
                  label="Assign deck-card tags"
                  placeholder={tagBusy ? "Saving tags…" : "Select tags"}
                  options={tagDeck.tags.map((t) => ({
                    value: String(t.id),
                    label: t.name,
                  }))}
                  value={entry.tag_ids.map(String)}
                  onChange={tag}
                  footer={
                    <div className={styles.row}>
                      <TextField
                        aria-label="New tag name"
                        value={tagName}
                        onChange={(e) => setTagName(e.target.value)}
                        placeholder="New tag name"
                      />
                      <Button
                        size="sm"
                        disabled={tagBusy || !tagName.trim()}
                        onClick={() => void createTag()}
                      >
                        Create tag
                      </Button>
                    </div>
                  }
                />
              </>
            ) : (
              <p className={styles.muted}>
                {object?.token
                  ? "Tokens have no deck-card entry. Save a card-linked observation instead."
                  : "This card is no longer in the saved deck. Card-linked observations are still available."}
              </p>
            )}
            {tagError && (
              <p role="alert" className={styles.error}>
                {tagError}
              </p>
            )}
          </section>
        )}
        <section className={styles.section}>
          <h2>Observation</h2>
          <p className={styles.muted}>
            About {draftCard ? draftCard.name : "the whole deck"}
          </p>
          {c.ui.draft.text && c.ui.draft.oracle_id !== target && (
            <Button
              size="sm"
              onClick={() =>
                c.editUi({
                  draft: {
                    ...c.ui.draft,
                    oracle_id: target,
                    request_id: crypto.randomUUID(),
                  },
                })
              }
            >
              {target
                ? "Link this draft to the selected card"
                : "Make this a deck observation"}
            </Button>
          )}
          <TextArea
            aria-label="Playtest observation"
            rows={5}
            value={c.ui.draft.text}
            onChange={(e) => {
              setMemoryStatus(null);
              c.editUi({ draft: { ...c.ui.draft, text: e.target.value } });
            }}
          />
          <Button
            disabled={!c.ui.draft.text.trim() || savingMemory}
            onClick={() => void saveMemory()}
          >
            {savingMemory ? "Saving observation…" : "Save observation"}
          </Button>
          {memoryStatus && <p role="status">{memoryStatus}</p>}
        </section>
        <section className={styles.section}>
          <h2>Existing memories</h2>
          {history.error && <p role="alert">{history.error}</p>}
          {memories.map((m) => (
            <div key={m.id} className={styles.memory}>
              <RichText text={m.text} />
              <small>
                {m.author_display ?? m.author} ·{" "}
                {m.deck_revision === null && "Global · "}
                #{m.id}
              </small>
            </div>
          ))}
          {!memories.length && (
            <p className={styles.muted}>No observations linked here yet.</p>
          )}
        </section>
      </div>
    </div>
  );
}
