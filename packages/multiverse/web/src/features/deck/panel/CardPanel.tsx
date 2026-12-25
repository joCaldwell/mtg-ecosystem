// A card opened from anywhere on the deck screen (contract §5). It need not be in
// the deck: a proposed add, a card named in a memory and a search result open
// the same way. Facts come from the best source at hand, in order: the deck's
// own row, a proposal item naming it, then a lookup by name.

import { useLive } from "../../../api/live.tsx";
import { useEffect, useId, useState, type Ref } from "react";
import { ptString } from "../../../domain/cards.ts";
import { formatPrice } from "../../../domain/price.ts";
import { pendingOf } from "../../../domain/grouping.ts";
import { CardImage, InlineText, ManaCost, OracleText, RichText, useCardLookup, type CardInfo } from "../../../mtg/index.ts";
import { Box, Button, Chip, Loading, Text } from "../../../ui/index.ts";
import { proposer } from "../../../domain/changeReview.ts";
import { CardPrintings } from "../printing/Choices.tsx";
import { PrintingButtons } from "../printing/OwnerPrinting.tsx";
import { useDeckState } from "../DeckStore.tsx";
import { useDeckUi, type OpenCard } from "../DeckUi.tsx";
import { CardActions } from "./CardActions.tsx";
import { CardControls } from "./CardControls.tsx";
import { CardHistory } from "./CardHistory.tsx";
import panelStyles from "./DeckPanel.module.css";
import { PanelBack } from "./PanelBack.tsx";
import styles from "./CardPanel.module.css";

export function CardPanel({ card: open, backRef, bodyRef }: { card: OpenCard; backRef: Ref<HTMLButtonElement>; bodyRef: Ref<HTMLDivElement> }) {
  const state = useDeckState();
  const ui = useDeckUi();
  const { lookup } = useCardLookup();

  const owned = state.cards.find((c) => c.oracle_id === open.oracleId);
  const slotsOnAdd = !!owned?.maybe && state.deck.category !== "archived";
  const onAddId = useId();
  const proposals = pendingOf(state).filter((i) => i.oracle_id === open.oracleId);
  const proposal = proposals[0];
  // Who proposed a pending item, in words: "deckhelper for rowan" or "sam".
  const proposedBy = proposal ? state.proposals.find((p) => p.id === proposal.proposal_id) : undefined;
  const who = proposedBy ? proposer(proposedBy) : null;
  const seen = state.proposals.flatMap((p) => p.items).find((i) => i.oracle_id === open.oracleId);

  const live = useLive("cards");
  const [looked, setLooked] = useState<CardInfo | null>(null);
  const needsLookup = !owned && !seen;
  useEffect(() => {
    if (!needsLookup) return;
    let current = true;
    void lookup(open.name).then((found) => current && setLooked(found));
    return () => {
      current = false;
    };
  }, [needsLookup, lookup, open.name, live]);

  const info: CardInfo | null = owned ?? (seen ? { ...seen, name: seen.card_name } : looked);
  const where = !owned
    ? "Not in the deck"
    : owned.maybe
      ? "On the maybe list"
      : owned.role === "commander"
        ? "Commander"
        : owned.role === "companion"
          ? "Companion"
          : !owned.side
            ? "In the deck"
            : owned.quantity ? "In the deck and sideboard" : "In the sideboard";
  const pt = info ? ptString(info) : "";
  const type = info ? [info.type_line, pt].filter(Boolean).join(", ") : "";

  return (
    <>
      <div className={panelStyles.navigation} data-inspecting>
        <div className={styles.header}>
          <PanelBack backRef={backRef} />
          <h2 className={styles.name}>{open.name}</h2>
          <div className={styles.status}>
            <Chip>{where}</Chip>
            {proposal && <Chip>Proposed {proposal.action === "printing" ? "printing" : proposal.action === "add" ? "add" : proposal.to_maybe ? "move to Maybe" : "cut"}</Chip>}
          </div>
          {info && <span className={styles.cost}><ManaCost cost={info.mana_cost} /></span>}
        </div>
      </div>
      <div ref={bodyRef} className={panelStyles.body} role="region" aria-label={`Card details for ${open.name}`} tabIndex={0} data-panel-body>
      {proposal && (
        <div className={styles.note}>
          {who && <Text tone="muted" size="xs" weight="medium">{who.agent
            ? `${who.name}${who.on ? ` for ${who.on}` : ""} proposed this`
            : `${who.name} suggested this`}</Text>}
          {proposal.reason && (
            <Text tone="soft" size="sm" as="p">
              <InlineText text={proposal.reason} />
            </Text>
          )}
          {!ui.reviewing && state.deck.category !== "archived" &&
            <div><Button size="sm" onClick={event => ui.openReview(event.currentTarget)}>Review changes</Button></div>}
        </div>
      )}

      {/* What the card is, then what this deck does with it. */}
      <div className={styles.layout}>
        <div className={styles.card}>
          <div className={styles.picture}>
            <CardImage name={open.name} card={info} />
            {owned && !owned.maybe && state.deck.category !== "archived" &&
              <PrintingButtons key={owned.oracle_id} card={owned} />}
          </div>
          <div className={styles.about}>
            {owned && !owned.maybe && <CardPrintings card={owned} />}
            {info && (type || info.cents != null) && <div className={styles.head}>
              {type && <Text as="p">{type}</Text>}
              {info.cents != null && <div className={styles.price}>
                <Text tone="soft" as="p"><Text>{formatPrice(info.cents, info.currency)}</Text> <span className={styles.date}>cheapest printing</span></Text>
                <Text tone="muted" size="sm" as="p">
                  {info.store === "tcgplayer" ? "TCGplayer" : "Cardmarket"} through Scryfall,{" "}
                  {info.as_of ? <Text className={styles.date}>{info.as_of.slice(0, 10)}</Text> : "date unknown"}
                </Text>
              </div>}
            </div>}
          </div>
          <div className={styles.rules}>
            {info ? info.oracle_text && <OracleText text={info.oracle_text} bare /> : <Loading />}
          </div>
        </div>

        {!!owned?.maybe && owned.maybe_note && (
          <section className={styles.maybeNote} aria-label="Maybe note">
            <Text as="h3" size="sm" tone="muted" weight="medium">Maybe note</Text>
            <RichText text={owned.maybe_note} />
          </section>
        )}

        {owned
          ? <Box className={styles.work}>
              <CardControls card={owned} part={slotsOnAdd ? "rest" : "all"} />
              {state.deck.category !== "archived" && <CardActions oracleId={open.oracleId} owned={owned} />}
              {/* A maybe card's slots take effect when it joins the deck, so they sit under that action. */}
              {slotsOnAdd && <section className={styles.onAdd} aria-labelledby={onAddId}>
                <Text as="h3" id={onAddId} size="sm" tone="soft" weight="medium">Slot when added</Text>
                <CardControls card={owned} part="slots" />
              </section>}
            </Box>
          : state.deck.category !== "archived" && <CardActions oracleId={open.oracleId} owned={owned} />}
      </div>

      <div className={styles.history}><CardHistory oracleId={open.oracleId} /></div>
      </div>
    </>
  );
}
