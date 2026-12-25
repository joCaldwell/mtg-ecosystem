// Add a card, or search for one (contract §4). One input does both: the card
// named as typed leads the results, and anything else is a query. The
// highlighted result is shown in full beside the list, with where to put it.

import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { api, type SearchSort } from "../../api/client.ts";
import { useCardSearch } from "../../api/useCardSearch.ts";
import { creditedArt } from "../../domain/art.ts";
import { canLeadDeck } from "../../domain/commander.ts";
import { annotateResults, type AnnotatedResult } from "../../domain/search.ts";
import { Button, Checkbox, ErrorLine, Icon, Kbd, placeNear, Select, Text, tokenPx, useHotkeys, useToast } from "../../ui/index.ts";
import { AddBarPreview, type AddTo } from "./AddBarPreview.tsx";
import { AddBarResult } from "./AddBarResult.tsx";
import { useDeck, useDeckState } from "./DeckStore.tsx";
import { useDeckUiActions } from "./DeckUi.tsx";
import { useSharedDeckView } from "./DeckViewContext.ts";
import { revealCardRow } from "./list/DeckListEditorEffects.ts";
import styles from "./AddBar.module.css";

const DEBOUNCE_MS = 75;
const MIN_QUERY = 2;
/** The list grows by a page as it scrolls, up to the most the server returns. */
const PAGE = 100;
const MOST = 500;

const SORT_OPTIONS: Array<{ value: SearchSort; label: string }> = [
  { value: "match", label: "Best match" },
  { value: "name", label: "Name" },
  { value: "mana", label: "Mana value" },
  { value: "price", label: "Most expensive" },
  { value: "cheap", label: "Cheapest" },
];

export function AddBar() {
  const state = useDeckState();
  const { deckId, run } = useDeck();
  const ui = useDeckUiActions();
  const { marks, playable } = useSharedDeckView();
  const { toast } = useToast();

  const [query, setQuery] = useState("");
  const [everyColour, setEveryColour] = useState(false);
  const [open, setOpen] = useState(false);
  const [sort, setSort] = useState<SearchSort>("match");
  const [limit, setLimit] = useState(PAGE);
  const [slotId, setSlotId] = useState<number | null>(null);
  const slot = state.slots.find((s) => s.id === slotId) ?? null;
  const input = useRef<HTMLInputElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const drop = useRef<HTMLDivElement>(null);
  const resultList = useRef<HTMLDivElement>(null);
  const pressedInside = useRef(false);
  const adding = useRef(false);
  const interaction = useRef(0);
  const [pending, setPending] = useState(false);
  const listId = useId();
  const anchorName = `--add-bar-${listId.replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const nativePopover = typeof HTMLElement !== "undefined" && Object.hasOwn(HTMLElement.prototype, "popover");
  const anchored = nativePopover && typeof CSS !== "undefined" && CSS.supports("position-area: block-end") && CSS.supports("position-try-order: most-block-size");

  const hasCommander = state.cards.some((c) => c.role === "commander");
  const identityScope = everyColour ? null : `${hasCommander}:${state.deck.color_identity}`;
  // The search is limited to the commander's colours unless asked otherwise.
  const limited = !everyColour && hasCommander;
  // Each keystroke supersedes the last search; a changed query or colour
  // scope invalidates the previous options at render time, so Enter cannot
  // pick a stale card.
  const { results, total, closest, error, loading, previous, answers, stalled, retry } = useCardSearch(query, {
    deckId, filterIdentity: !everyColour, sort, limit, minLength: MIN_QUERY, debounceMs: DEBOUNCE_MS, scope: `${state.deck.format}:${identityScope ?? ""}`,
  });
  // Each search starts at its first result; a longer list keeps the place.
  const [picked, setPicked] = useState({ answers, index: 0 });
  const pick = useCallback((index: number) => setPicked({ answers, index }), [answers]);

  function close() {
    interaction.current++;
    setOpen(false);
  }

  function setColourScope(on: boolean) {
    interaction.current++;
    setEveryColour(on);
    setLimit(PAGE);
    input.current?.focus({ preventScroll: true });
  }

  // Keep the dropdown in the field's DOM order for Tab, including without
  // the Popover API. Pointer and focus departures dismiss the surface.
  useEffect(() => {
    const anchor = box.current;
    if (!open || !anchor) return;
    // The sort menu is drawn in the page body, but React's event tree has it inside.
    const onDown = () => {
      if (!pressedInside.current) close();
      pressedInside.current = false;
    };
    const observer = new IntersectionObserver(([entry]) => { if (!entry.isIntersecting) close(); });
    observer.observe(anchor);
    document.addEventListener("pointerdown", onDown);
    return () => {
      observer.disconnect();
      document.removeEventListener("pointerdown", onDown);
    };
  }, [open]);

  // A deck that so far holds only its commander opens ready to fill the rest.
  const onlyCommanders = hasCommander && state.cards.every((c) => c.role === "commander");
  const [startEmpty] = useState(onlyCommanders);
  useEffect(() => { if (startEmpty) input.current?.focus({ preventScroll: true }); }, [startEmpty]);

  useHotkeys({
    "/": (e) => {
      e.preventDefault();
      input.current?.focus();
    },
  });

  const rows: AnnotatedResult[] = useMemo(
    () => annotateResults(results ?? previous ?? [], state, marks, playable),
    [results, previous, state, marks, playable],
  );
  const shown = open && (loading || results !== null || error !== null);
  const highlighted = picked.answers === answers ? Math.min(picked.index, Math.max(rows.length - 1, 0)) : 0;
  // While a search runs, the last one's rows stay in view but cannot be picked.
  const ready = !loading && !error && rows.length > 0;
  // The highlighted card is already here: Enter views it instead of adding.
  const viewing = !!rows[highlighted] && (rows[highlighted].inDeck || rows[highlighted].onSide || rows[highlighted].onMaybe);
  // With no commander yet, a card that can legally lead the deck is added as its commander.
  const led = !!formatOf(state.deck.format).commanders;
  const leads = led && !viewing && !hasCommander && !!rows[highlighted] && canLeadDeck(rows[highlighted].card);
  // No match inside the commander's colours: the empty state offers the
  // wider search as a button, in place of the footer's checkbox.
  const offerEveryColour = limited && !loading && !error && results !== null && rows.length === 0;

  useLayoutEffect(() => {
    const source = box.current;
    const panel = drop.current;
    if (!shown || !source || !panel) return;
    if (nativePopover) panel.showPopover();
    const hide = () => { if (nativePopover && panel.matches(":popover-open")) panel.hidePopover(); };
    if (anchored) return hide;

    const gap = tokenPx("--s-2");
    const margin = tokenPx("--s-4");
    const place = () => {
      const rect = source.getBoundingClientRect();
      const room = Math.max(rect.top, innerHeight - rect.bottom) - gap - margin;
      panel.style.maxHeight = `${Math.max(0, room)}px`;
      const { left, top } = placeNear(rect, panel.getBoundingClientRect(), { gap, margin });
      Object.assign(panel.style, { left: `${left}px`, top: `${top}px`, visibility: "visible" });
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(source);
    observer.observe(panel);
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
      hide();
    };
  }, [shown, anchored, nativePopover]);

  // Keep the highlighted row in view as the arrows move through a long list,
  // and at each new search; a list that only grew stays where it was scrolled.
  // Only the results scroll: scrollIntoView could also move the window,
  // which would close the results.
  useEffect(() => {
    const list = resultList.current;
    const row = shown ? list?.querySelector('[aria-selected="true"]') : null;
    if (!list || !row) return;
    const r = row.getBoundingClientRect();
    const c = list.getBoundingClientRect();
    if (r.top < c.top) list.scrollTop -= c.top - r.top;
    else if (r.bottom > c.bottom) list.scrollTop += r.bottom - c.bottom;
  }, [shown, highlighted, answers]);

  async function add(r: AnnotatedResult, how: AddTo = {}) {
    const { card } = r;
    const into = how.role ? null : slot;
    // Already here: the useful thing is to look at it, not to add a copy.
    if (r.inDeck || r.onSide || r.onMaybe) {
      ui.openCardPanel({ oracleId: card.oracle_id, name: card.name });
      close();
      return;
    }
    if (adding.current) return;
    adding.current = true;
    setPending(true);
    const started = interaction.current;
    const invoker = document.activeElement;
    const result = await run(() => api.addCard(deckId, card.oracle_id, { ...how, slotId: into?.id }));
    adding.current = false;
    setPending(false);
    if (!result) return;

    // Deck membership adds create a log entry. Shortlisting is organization
    // outside the 100, so its undo removes the newly shortlisted card directly.
    const entry = result.state.log.reduce<{ id: number } | null>((a, b) => (!a || b.id > a.id ? b : a), null);
    const message = how.maybe
      ? `Added ${card.name} to the maybe list.`
      : how.side
        ? `Added ${card.name} to the sideboard.`
      : how.role === "commander"
        ? `Added ${card.name} as the commander.`
        : `Added ${card.name}${into ? ` to ${into.name}` : ""}. The deck is at ${result.state.computed.card_count} cards.`;
    const undo = how.maybe
      ? () => api.removeCard(deckId, card.oracle_id, { quantity: 0, side: 0, maybe: true })
      : entry && deckId > 0 ? () => api.undo(deckId, entry.id) : undefined;
    toast(message, {
      art: creditedArt(result.state.cards.filter((c) => c.oracle_id === card.oracle_id))[0],
      action: undo ? { label: "Undo", onAction: () => void run(undo) } : undefined,
      // A long maybe list hides the new card; this finds it for the owner.
      secondaryAction: how.maybe ? {
        label: "View card",
        onAction: () => {
          revealCardRow(document, card.oracle_id);
          ui.openCardPanel({ oracleId: card.oracle_id, name: card.name });
        },
      } : undefined,
    });
    // Keep shortlist results and their updated membership marks ready for the
    // next card. Selecting the query lets typing replace it immediately.
    if (started !== interaction.current || invoker !== document.activeElement || !box.current?.contains(invoker)) return;
    input.current?.focus({ preventScroll: true });
    if (how.maybe) {
      input.current?.select();
      setOpen(true);
      return;
    }
    setQuery("");
    setLimit(PAGE);
    close();
  }

  /** What Enter does, in the field and among the slots. */
  function commit(maybe: boolean) {
    void add(rows[highlighted], maybe ? { maybe } : leads ? { role: "commander" } : {});
  }

  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
    if (!ready) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      interaction.current++;
      setOpen(true);
      const step = e.key === "ArrowDown" ? 1 : -1;
      pick((highlighted + step + rows.length) % rows.length);
    } else if (e.key === "Enter" && shown) {
      e.preventDefault();
      commit(e.shiftKey);
    }
  }

  return (
    // Focus leaving for anything outside the bar closes the results. A press
    // inside them keeps focus in the field (below), and the colour checkbox
    // is inside, so neither counts.
    <div
      ref={box}
      className={styles.wrap}
      style={anchored ? { anchorName } : undefined}
      onPointerDownCapture={() => { pressedInside.current = true; }}
      onBlur={(e) => { if (!box.current?.contains(e.relatedTarget as Node | null)) close(); }}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
        e.preventDefault(); // Keep native popover and screen cancellation out of this field.
        e.stopPropagation();
        input.current?.focus({ preventScroll: true });
        close();
      }}
    >
      <label className={styles.bar}>
        <span className={styles.addLabel}><Icon name="plus" size={14} /> Add cards</span>
        <input
          ref={input}
          className={styles.input}
          value={query}
          placeholder="Card name or query…"
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          enterKeyHint="search"
          spellCheck={false}
          role="combobox"
          aria-label="Add cards"
          aria-expanded={shown && ready}
          aria-controls={shown && ready ? listId : undefined}
          aria-autocomplete="list"
          aria-activedescendant={shown && ready ? `${listId}-${highlighted}` : undefined}
          onChange={(e) => {
            interaction.current++;
            setQuery(e.target.value);
            setLimit(PAGE);
            setOpen(true);
          }}
          onFocus={() => setOpen(true)}
          onKeyDown={onKeyDown}
        />
        <Kbd>/</Kbd>
      </label>

      {shown && (
        // Pressing inside must not pull focus out of the input.
        <div
          ref={drop}
          popover={nativePopover ? "manual" : undefined}
          data-anchored={anchored || undefined}
          tabIndex={-1}
          style={anchored ? { positionAnchor: anchorName } : undefined}
          data-results={rows.length > 0 && !error || undefined}
          className={styles.drop}
          onMouseDown={(e) => { if (e.target instanceof Element && e.target.closest('[role="option"]')) e.preventDefault(); }}
          onKeyDown={(e) => {
            if (e.key !== "Enter" || !ready || !(e.target instanceof HTMLInputElement) || e.target.type !== "radio") return;
            e.preventDefault();
            commit(e.shiftKey);
          }}
        >
          {error ? (
            <ErrorLine className={styles.none}>Couldn't search cards. {error}</ErrorLine>
          ) : rows.length > 0 ? (
            <div className={styles.body} inert={loading}>
              <div ref={resultList} data-card-list id={listId} tabIndex={-1} role={ready ? "listbox" : undefined}
                aria-label={ready ? "Card search results" : undefined} className={styles.results}
                onScroll={({ currentTarget: list }) => {
                  if (results && results.length < Math.min(total, MOST) && limit <= results.length
                    && list.scrollHeight - list.scrollTop < 3 * list.clientHeight) setLimit(limit + PAGE);
                }}>
                {rows.map((r, i) => (
                  <AddBarResult key={r.card.oracle_id} id={`${listId}-${i}`} result={r} index={i} highlighted={i === highlighted} onHighlight={pick} />
                ))}
              </div>
              <AddBarPreview key={rows[highlighted].card.oracle_id} result={rows[highlighted]} slot={slot} onSlot={setSlotId} leads={leads} pending={pending}
                onView={() => void add(rows[highlighted])} onAdd={(how) => void add(rows[highlighted], how)} />
            </div>
          ) : !loading && (
            <div className={styles.none}>
              <Text role="status" tone="muted">
                {limited ? "No cards match this search in the deck's colours." : "No cards match this search."}
              </Text>
              {offerEveryColour && (
                <Button size="sm" onClick={() => setColourScope(true)}>
                  Search every colour
                </Button>
              )}
              {/* The syntax only where it helps: when nothing came back. */}
              <Text tone="faint" size="xs" as="p" className={styles.syntax}>Search by name, or use o:text t:type mv&lt;=2.</Text>
            </div>
          )}
          <div className={styles.foot}>
            <span className={styles.hints}>
              {ready && (viewing ? (
                <span><Kbd>↵</Kbd> view</span>
              ) : (
                <>
                  <span><Kbd>↵</Kbd> {leads ? "add as commander" : "add"}</span>
                  <span><Kbd>⇧↵</Kbd> maybe list</span>
                </>
              ))}
              <span><Kbd>Esc</Kbd> close</span>
            </span>
            <span className={styles.limit}>
              {stalled ? <>
                <ErrorLine>Couldn't load more cards.</ErrorLine>
                <Button size="sm" onClick={() => { input.current?.focus({ preventScroll: true }); retry(); }}>Try again</Button>
              </> : (loading || ready) && <span role="status">
                {loading ? "Searching…" : closest ? "No such name. Closest matches" : results!.length >= MOST && total > MOST
                  ? `First ${MOST} of ${total.toLocaleString("en-US")} cards`
                  : `${total.toLocaleString("en-US")} ${total === 1 ? "card" : "cards"}`}
              </span>}
              {rows.length > 0 && !error && !closest && <Select fitLabel aria-label="Sort results" options={SORT_OPTIONS} value={sort}
                onChange={(value) => { interaction.current++; setSort(value as SearchSort); setLimit(PAGE); }} />}
              {/* The empty state's button does the same; one offer at a time. */}
              {!led ? null : !hasCommander ? "No commander yet, so every colour"
                : !offerEveryColour && <Checkbox checked={everyColour} onChange={setColourScope} label="Search every colour" />}
            </span>
          </div>
        </div>
      )}
    </div>
  );
}
