// Bulk actions on the cards the owner has selected (contract §5.3). Each call
// returns the whole deck, so they run one after another and the last one's
// state is what the list shows; one failure stops the rest and leaves the
// selection in place for a retry.

import { useRef, useState } from "react";
import { api, type Envelope } from "../../../api/client.ts";
import { Button, Icon, ConfirmDialog, Menu, Text, useToast, type MenuItem } from "../../../ui/index.ts";
import { useDeck, useDeckState } from "../DeckStore.tsx";
import { useDeckUi } from "../DeckUi.tsx";
import { PrintingButtons } from "../printing/OwnerPrinting.tsx";
import styles from "./SelectionBar.module.css";

type Patch = Parameters<typeof api.updateCard>[2];

const plural = (n: number) => (n === 1 ? "1 card" : `${n} cards`);

export function SelectionBar() {
  const state = useDeckState();
  const { deckId, run } = useDeck();
  const ui = useDeckUi();
  const { toast } = useToast();
  const [confirmCut, setConfirmCut] = useState(false);
  const [busy, setBusy] = useState(false);
  const writing = useRef(false);
  const bar = useRef<HTMLDivElement>(null);
  const selected = useRef(ui.selected);
  selected.current = ui.selected;

  // A card an agent removed since it was selected is simply skipped.
  const cards = state.cards.filter((c) => ui.selected.includes(c.oracle_id));
  if (ui.selected.length === 0) return null;

  function clearSelection() {
    if (bar.current?.contains(document.activeElement)) {
      bar.current.closest("[data-deck-page]")?.querySelector<HTMLElement>("[data-deck-list]")?.focus({ preventScroll: true });
    }
    ui.clearSelection();
  }

  /** Send `request` for each selected card in turn; resolves to how many
   * succeeded. A failure stops the batch and keeps the selection for another go. */
  async function each(request: (oracleId: string) => () => Promise<Envelope>, skip?: (oracleId: string) => boolean) {
    if (writing.current) return null;
    writing.current = true;
    setBusy(true);
    let done = 0;
    try {
      for (const c of cards) {
        if (skip?.(c.oracle_id)) continue;
        if (!(await run(request(c.oracle_id), words => `Stopped after ${done} of ${cards.length} cards. ${words}`))) return null;
        done++;
      }
      if (selected.current === ui.selected) clearSelection();
      return done;
    } finally {
      writing.current = false;
      setBusy(false);
    }
  }

  async function patchAll(patch: (oracleId: string) => Patch, summary: (n: number) => string) {
    const n = await each((id) => () => api.updateCard(deckId, id, patch(id)));
    if (n != null) toast(summary(n));
  }

  async function maybeAll() {
    // The maybe list holds a card, not copies, so one that is also in the sideboard stays.
    const split = cards.filter(c => c.quantity && c.side).length;
    const n = await each(id => {
      const c = cards.find(card => card.oracle_id === id)!;
      return () => api.updateCard(deckId, id, { maybe: true, expected: { quantity: c.quantity, side: c.side } });
    }, id => cards.some(c => c.oracle_id === id && c.quantity && c.side));
    if (n != null) toast([n > 0 && `Moved ${plural(n)} to the maybe list.`, split > 0 && `${plural(split)} also in the sideboard stayed.`].filter(Boolean).join(" "));
  }

  async function tagAll(tagId: number, tagName: string, remove = false) {
    const has = (id: string) => !!cards.find((c) => c.oracle_id === id)?.tag_ids.includes(tagId);
    const n = await each(
      (id) => {
        const tags = cards.find((c) => c.oracle_id === id)?.tag_ids ?? [];
        return () => api.updateCard(deckId, id, { tag_ids: remove ? tags.filter((tag) => tag !== tagId) : [...tags, tagId] });
      },
      (id) => remove ? !has(id) : has(id),
    );
    if (n != null) toast(n === 0 ? `No tags changed.` : remove ? `Removed ${tagName} from ${plural(n)}.` : `Tagged ${plural(n)} ${tagName}.`);
  }

  async function cutAll() {
    setConfirmCut(false);
    const n = await each(id => {
      const c = cards.find(card => card.oracle_id === id)!;
      const expected = c.maybe ? { quantity: 0, side: 0, maybe: true } : { quantity: c.quantity, side: c.side };
      // The rows selected are the deck's: copies in the sideboard stay.
      return () => c.side ? api.updateCard(deckId, id, { quantity: 0, expected }) : api.removeCard(deckId, id, expected);
    });
    if (n != null) toast(`Cut ${plural(n)}. Each one is in History and can be undone.`);
  }

  const slotItems: MenuItem[] = [
    ...state.slots.map((s) => ({
      id: `slot-${s.id}`,
      label: s.name,
      disabled: busy,
      onSelect: () => void patchAll(() => ({ slot_id: s.id }), (n) => `Filed ${plural(n)} into ${s.name}.`),
    })),
    {
      id: "unfiled",
      label: "Clear primary slot",
      disabled: busy,
      onSelect: () => void patchAll(() => ({ slot_id: null }), (n) => `Cleared the primary slot of ${plural(n)}.`),
    },
  ];

  const secondaryItems: MenuItem[] = state.slots.flatMap(s => [
    { id: `also-${s.id}`, label: `Add ${s.name}`, disabled: busy,
      onSelect: () => void patchAll(id => {
        const c = cards.find(c => c.oracle_id === id)!;
        return { secondary_slot_ids: c.slot_id === s.id ? c.secondary_slot_ids : [...new Set([...c.secondary_slot_ids, s.id])] };
      }, n => `Added ${s.name} as a secondary purpose for ${plural(n)} where it was not already primary.`) },
    { id: `unalso-${s.id}`, label: `Remove ${s.name}`, disabled: busy,
      onSelect: () => void patchAll(id => ({ secondary_slot_ids: cards.find(c => c.oracle_id === id)!.secondary_slot_ids.filter(slot => slot !== s.id) }),
        n => `Removed ${s.name} as a secondary purpose from ${plural(n)}.`) },
  ]);

  const tagItems: MenuItem[] = state.tags.length
    ? state.tags.flatMap((t) => [
        { id: `tag-${t.id}`, label: `Add ${t.name}`, onSelect: () => void tagAll(t.id, t.name), disabled: busy },
        { id: `untag-${t.id}`, label: `Remove ${t.name}`, onSelect: () => void tagAll(t.id, t.name, true), disabled: busy },
      ])
    : [{ id: "none", label: "No tags yet. Add them under Edit slots and tags.", onSelect: () => {}, disabled: true }];

  return (
    <div ref={bar} className={styles.bar} role="group" aria-label="Selected cards" aria-busy={busy} data-deck-selection>
      <Text role="status" weight="bold" size="sm">
        {ui.selected.length} selected
      </Text>
      {ui.selected.length === 1 && cards[0] && !cards[0].maybe &&
        <PrintingButtons key={cards[0].oracle_id} card={cards[0]} disabled={busy} />}
      <Menu size="sm" label="Primary slot" items={slotItems} />
      {secondaryItems.length > 0 && <Menu size="sm" label="Secondary slots" items={secondaryItems} />}
      <Menu size="sm" label="Tag" items={tagItems} />
      <Button
        size="sm"
        aria-disabled={busy}
        onClick={() => void maybeAll()}
      >
        To maybe
      </Button>
      <Button
        size="sm"
        tone="cut"
        icon={<Icon name="trash" />}
        aria-disabled={busy}
        onClick={() => { if (!writing.current) cards.length > 1 ? setConfirmCut(true) : void cutAll(); }}
      >
        Cut
      </Button>
      <Button size="sm" variant="ghost" kbd="Esc" aria-disabled={busy} onClick={() => { if (!writing.current) clearSelection(); }}>
        Clear
      </Button>
      {confirmCut && (
        <ConfirmDialog
          title={`Cut ${plural(cards.length)}?`}
          confirmLabel={`Cut ${plural(cards.length)}`}
          cancelLabel="Keep them"
          tone="danger"
          onConfirm={() => void cutAll()}
          onClose={() => setConfirmCut(false)}
        >
          Each cut is logged, so History can undo it.
        </ConfirmDialog>
      )}
    </div>
  );
}
