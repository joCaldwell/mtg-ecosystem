import { formatOf, FORMATS, sizeFits } from "@mtg-ecosystem/deck-builder/formats";
import { PriceLink } from "./printing/Choices.tsx";
import { GuestStatus } from "./GuestSave.tsx";
import { useFolders } from "../../app/Folders.tsx";
// The deck's identity and its vital signs (contract §5.1): the commander's art
// art, the name, who may edit it, one line of facts and the counts that open
// their corresponding panels.

import { useState, type FormEvent, type KeyboardEvent, type ReactNode } from "react";
import { api, type DeckCategory } from "../../api/client.ts";
import { href, navigate } from "../../app/routes.ts";
import { canLeadDeck, deckFace } from "../../domain/commander.ts";
import { DECK_CATEGORY_LABELS, DECK_CATEGORY_OPTIONS } from "../../domain/deckCategory.ts";
import { bracketLabel } from "../../domain/power.ts";
import { costCaption, wholePrice } from "../../domain/price.ts";
import { ColorIdentity, CardRef, DeckArt } from "../../mtg/index.ts";
import { Button, ButtonLink, Chip, ConfirmDialog, Explainer, Icon, IconButton, Menu, Text, TextField, Toolbar, ToolbarSeparator, type MenuItem } from "../../ui/index.ts";
import { useDeck, useDeckState } from "./DeckStore.tsx";
import { useDeckUi } from "./DeckUi.tsx";
import styles from "./DeckHeader.module.css";
import { VISIBILITY_LABEL } from "../../domain/visibility.ts";

export function DeckHeader({ compact = false, review }: { compact?: boolean; review: ReactNode }) {
  const state = useDeckState();
  const { run } = useDeck();
  const ui = useDeckUi();
  const { deck, computed, checks, cards } = state;
  const { folderOf, layout, edit } = useFolders();
  const moveDeck = () => edit({ kind: "move", deck: deck.id });
  const guest = deck.id < 0;
  const readOnly = deck.category === "archived";
  const [draft, setDraft] = useState<string | null>(null);
  const [confirmArchive, setConfirmArchive] = useState(false);
  const [lifecyclePill, setLifecyclePill] = useState<HTMLButtonElement | null>(null);
  const [explaining, setExplaining] = useState(false);

  function startRename() {
    setDraft(deck.name);
  }

  async function saveName(e: FormEvent) {
    e.preventDefault();
    const name = draft?.trim();
    if (!name || name === deck.name) return setDraft(null);
    // Keep the field open on failure: the error banner says why.
    if (await run(() => api.renameDeck(deck.id, name))) setDraft(null);
  }

  function onNameKey(e: KeyboardEvent) {
    if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
    if (e.key !== "Escape") return;
    // The deck screen's own Escape would also clear the selection.
    e.stopPropagation();
    setDraft(null);
  }

  const count = computed.card_count, format = formatOf(deck.format);
  // A deck holding only its commander has nothing to assess or check yet.
  const filled = state.cards.some((c) => c.role !== "commander");
  const errors = checks.filter((c) => c.severity === "error").length;
  const warnings = checks.length - errors;
  const commanders = cards.filter((c) => c.role === "commander" && !c.maybe);
  // Cards already in the deck that could lead it, from exact card data.
  const candidates = commanders.length ? [] : cards.filter((c) => !c.maybe && c.role === "card" && c.can_be_commander && canLeadDeck(c));

  function setCategory(category: DeckCategory) {
    void run(() => api.setDeckCategory(deck.id, category));
  }

  // Lifecycle is a state shown as a pill; its menu changes it. Archiving makes
  // the deck read-only, so that one choice asks first. What each lifecycle
  // allows is the menu's last item, set apart from the choices.
  const lifecycleItems: MenuItem[] = [
    ...DECK_CATEGORY_OPTIONS.map((option): MenuItem => ({
      id: option.value,
      label: option.label,
      checked: option.value === deck.category,
      onSelect: () => {
        if (option.value === deck.category) return;
        if (option.value === "archived") setConfirmArchive(true);
        else setCategory(option.value);
      },
    })),
    { id: "who-can-edit", label: "Who can edit?", separated: true, onSelect: () => setExplaining(true) },
  ];

  const moreItems: MenuItem[] = [
    { id: "fork", label: "Fork", icon: "fork", onSelect: () => ui.openDialog("fork") },
    { id: "folder", label: "Move to folder", icon: "folder", onSelect: moveDeck },
    { id: "compare", label: "Compare", icon: "compare", onSelect: () => ui.openDialog("compare") },
    ...(!readOnly ? [{ id: "import", label: "Import", icon: "import" as const, onSelect: () => ui.openDialog("import") }] : []),
    { id: "export", label: "Export", icon: "export", onSelect: () => ui.openDialog("export") },
    { id: "slots", label: "Edit slots and tags", icon: "tag", disabled: readOnly, onSelect: () => ui.openDialog("slots") },
    // One of the two places agents are offered (the other is Settings ▸ Connections).
    { id: "agent", label: "Work with an AI agent", icon: "link", separated: true, onSelect: () => navigate({ page: "settings" }, { hash: "connections" }) },
    { id: "delete", label: "Delete deck", icon: "trash", separated: true, disabled: readOnly, tone: "cut", onSelect: () => ui.openDialog("delete") },
  ];

  const { cost } = computed;
  const { assessment, target } = state.power;
  const power = assessment
    ? `power ${bracketLabel(assessment.mapping)}${assessment.stale ? ", needs review" : ""}${target ? `, target ${bracketLabel(target.mapping)}` : ""}`
    : target ? `power not assessed, target ${bracketLabel(target.mapping)}` : "power not assessed";

  const showPower = !guest && !!format.commanders && (filled || !!assessment || !!target);
  const hasLead = !!format.commanders && (commanders.length > 0 || (candidates.length > 0 && !readOnly) || count > 0);

  // Colourless only once there are cards to say so.
  const coloured = format.commanders ? commanders.length > 0 : count > 0;

  const content = (
    <header className={`${styles.header} ${compact ? styles.compact : ""}`}>
      <div className={styles.main} data-deck-fold>
        {readOnly && !compact && <p className={styles.archiveNotice}>Archived decks are read-only. To make changes, switch this deck to Paper or Theorycrafted{guest ? "." : ", or fork it."}</p>}
        <div className={styles.top}>
          {draft == null ? (
            <h1 className={styles.title}>
              {readOnly ? <span className={styles.name}>{deck.name}</span> : <button type="button" className={styles.name} onClick={startRename}>{deck.name}</button>}
            </h1>
          ) : (
            <form className={styles.rename} onSubmit={saveName}>
              <TextField
                aria-label="Deck name"
                value={draft}
                autoFocus
                onFocus={(e) => e.currentTarget.select()}
                onChange={(e) => setDraft(e.target.value)}
                onKeyDown={onNameKey}
                onBlur={() => setDraft(null)}
              />
            </form>
          )}

          <div className={styles.lifecycle}>
            <Menu
              pill
              label={DECK_CATEGORY_LABELS[deck.category]}
              ariaLabel={`Lifecycle: ${DECK_CATEGORY_LABELS[deck.category]}`}
              items={guest ? lifecycleItems.filter(item => item.id !== "who-can-edit") : lifecycleItems}
              triggerRef={setLifecyclePill}
            />
            {readOnly ? <Chip>{format.name}</Chip> : <Menu pill label={format.name} ariaLabel={`Format: ${format.name}`}
              items={FORMATS.map(({ id, name }): MenuItem => ({ id, label: name, checked: id === format.id,
                onSelect: () => { if (id !== format.id) void run(() => api.setDeckFormat(deck.id, id)); } }))} />}
            <Explainer title="Deck lifecycle" control={{ anchor: lifecyclePill, open: explaining, onClose: () => setExplaining(false) }}>
              <p>Paper requires agent card proposals. Theorycrafted lets agents edit cards directly. Archived is read-only.</p>
              <p>Only you can change lifecycle. Agent edits to the brief and power target always need approval.</p>
            </Explainer>
          </div>
          {!compact && layout.folders.length > 0 && <Button variant="ghost" size="sm" className={styles.folder}
            icon={<Icon name="folder" />} onClick={moveDeck} title="Move to folder">
            <span>{folderOf(deck.id)?.name ?? "Unfiled"}</span>
          </Button>}
          {compact && review}
        </div>

        {!compact && <>
          {(hasLead || deck.parent || deck.upstream) && <p className={styles.sub}>
            {commanders.length > 0 ? commanders.map((c, i) => (
              <span key={c.oracle_id} className={styles.commander}>{i > 0 && " and "}<CardRef name={c.name} card={c} /></span>
            )) : candidates.length > 0 && !readOnly ? (
              <Menu label="Choose commander" size="sm" items={candidates.map((c): MenuItem => ({
                id: c.oracle_id, label: c.name, onSelect: () => void run(() => api.updateCard(deck.id, c.oracle_id, { role: "commander" })),
              }))} />
            ) : hasLead ? (
              <Text tone="warn">No commander yet</Text>
            ) : null}
            {deck.parent && <span>{hasLead ? ", a fork of " : "A fork of "}<a className={styles.link} href={href({ page: "deck", deckId: deck.parent.id })}>{deck.parent.name}</a></span>}
            {deck.upstream && <span>{hasLead || deck.parent ? ", copied from " : "Copied from "}<a className={styles.link} href={href({ page: "shared", slug: deck.upstream.slug })}>{deck.upstream.owner_handle}/{deck.upstream.name}</a></span>}
          </p>}
          {(coloured || cost.as_of || showPower) && <p className={styles.facts}>
            {coloured && <ColorIdentity colors={deck.color_identity} />}
            <span>
              {computed.chosen ? <PriceLink state={state} /> : cost.as_of && <span title={costCaption(cost)}>About {wholePrice(cost.cents, cost.currency)}</span>}
              {cost.as_of && showPower && ", "}
              {showPower && <button type="button" className={styles.powerLink} onClick={() => ui.setTab("power")}>{cost.as_of ? power : power[0].toUpperCase() + power.slice(1)}</button>}
            </span>
          </p>}
          {/* The figures open the tabs that explain them. */}
          <div className={styles.count} role="group" aria-label="Deck counts">
            <button type="button" className={styles.stat} aria-description="Open stats" onClick={() => ui.setTab("stats")}>
              <b className={sizeFits(format, count) ? undefined : styles.warn}>{count}</b> / {format.deck.min} cards
            </button>
            {(format.sideboard > 0 && filled || computed.side_count > 0) && <button type="button" className={styles.stat} aria-description="Open the checks" onClick={() => ui.setTab("checks")}>
              <b className={computed.side_count > format.sideboard ? styles.warn : undefined}>{computed.side_count}</b> / {format.sideboard} sideboard
            </button>}
            {filled && <button type="button" className={styles.stat} aria-description="Open the checks" onClick={() => ui.setTab("checks")}>
              {checks.length === 0 ? <><Icon name="check" size={14} className={styles.clear} /> Checks clear</> : <>
                {errors > 0 && <><b className={styles.error}>{errors}</b> {errors === 1 ? "problem" : "problems"}</>}
                {errors > 0 && warnings > 0 && ", "}
                {warnings > 0 && <><b className={styles.warn}>{warnings}</b> {warnings === 1 ? "warning" : "warnings"}</>}
              </>}
            </button>}
            {review}
          </div>
        </>}
      </div>
      {/* Links, so Play and Playtest open in a new tab too. */}
      <div className={styles.actions} data-deck-actions><Toolbar label="Deck actions">
        {!guest && <ButtonLink variant="primary" size="sm" icon={<Icon name="play" />} href={href({ page: "play", deckId: deck.id })}>Play</ButtonLink>}
        <ButtonLink variant="ghost" size="sm" href={href({ page: "playtest", deckId: deck.id })}>Playtest</ButtonLink>
        {guest ? <GuestStatus /> : <>
          {readOnly && <Button variant="ghost" size="sm" onClick={() => ui.openDialog("fork")} aria-haspopup="dialog">Fork</Button>}
          <ToolbarSeparator />
          {/* The icon shows the sharing state and the name says it. */}
          <IconButton onClick={() => ui.openDialog("share")} aria-haspopup="dialog"
            label={deck.visibility === "private" ? "Share" : `Share, ${VISIBILITY_LABEL[deck.visibility].toLowerCase()}`}>
            <Icon name={deck.visibility === "private" ? "share" : deck.visibility === "public" ? "globe" : "link"} />
          </IconButton>
        </>}
        <Menu icon="more" label="More" align="end" items={guest ? moreItems.filter(item => !["fork", "compare", "agent"].includes(item.id)) : moreItems} />
      </Toolbar></div>
      {confirmArchive && (
        <ConfirmDialog
          title="Archive this deck?"
          confirmLabel="Archive deck"
          onClose={() => setConfirmArchive(false)}
          onConfirm={() => {
            setConfirmArchive(false);
            setCategory("archived");
          }}
        >
          <Text>It becomes read-only for you and your agents until you change its lifecycle again.</Text>
        </ConfirmDialog>
      )}
    </header>
  );
  return compact ? content : <DeckArt cards={deckFace(deck, cards)} variant="editor" priority="high">{content}</DeckArt>;
}
