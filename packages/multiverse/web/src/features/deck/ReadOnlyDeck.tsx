// The read-only composition of a deck (contract §18.5, §11): the list by slot
// or type, checks, the brief and engines, power, the price and its source, and
// the decisions when there are any. The public page and the phone view are
// both this component: the public page feeds it a shared deck, the phone the
// owner's own deck with its pending proposals drawn in place.
//
// No sidebar, no focus reporting, no hotkeys. A card opens as a sheet on tap.

import { lazy, Suspense, useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import type { CardInfo } from "../../mtg/index.ts";
import { CardOpenProvider, InlineText, RichText, useCardLookup } from "../../mtg/index.ts";
import { bracketLabel } from "../../domain/power.ts";
import { formatPrice } from "../../domain/price.ts";
import { priceSource, type ReadOnlyDeckModel } from "../../domain/readOnlyDeck.ts";
import { ago } from "../../domain/time.ts";
import { Byline, Chip, Eyebrow, Segmented, Stack, Tabs, Text } from "../../ui/index.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { DeckListProvider, useDeckList } from "./DeckListStore.tsx";
import { DeckUiProvider, useDeckUi } from "./DeckUi.tsx";
import { DeckList } from "./list/DeckList.tsx";
import { BriefText } from "./panel/BriefText.tsx";
import { EngineCard } from "./panel/EngineCard.tsx";
import { DeckViewProvider } from "./DeckViewContext.ts";
import type { DeckViewModel } from "./useDeckView.ts";
import { layoutDeck, UNFILED_KEY } from "../../domain/grouping.ts";
import styles from "./ReadOnlyDeck.module.css";

const CardSheet = lazy(() => import("../../mtg/CardSheet.tsx").then(m => ({ default: m.CardSheet })));
const TokenSheet = lazy(() => import("./panel/TokenSheet.tsx").then(m => ({ default: m.TokenSheet })));
// Below the fold in the aside, and outside the public page's first-load budget.
const StatsPanel = lazy(() => import("./panel/StatsPanel.tsx").then(m => ({ default: m.StatsPanel })));
const ChecksPanel = lazy(() => import("./panel/ChecksPanel.tsx").then(m => ({ default: m.ChecksPanel })));

export interface ReadOnlyDeckProps {
  model: ReadOnlyDeckModel;
  /** Owner phone views provide the full proposal-aware view. */
  useView?: () => DeckViewModel;
  /** Drawn above everything: the public page's art header, the phone's title. */
  header?: ReactNode;
  /** The phone view's decision controls; given the units it draws in place. */
  decisions?: (view: DeckViewModel) => ReactNode;
  /** Optional phone link back to the decisions above the list. */
  listNavigation?: ReactNode;
  /** A shared deck's comments (§19.3): the side panel becomes Brief, Stats and this tab. */
  comments?: { label: string; open?: boolean; panel: ReactNode };
}

export function ReadOnlyDeck(props: ReadOnlyDeckProps) {
  return (
    <DeckListProvider state={props.model.list} tokens={props.model.tokens} readOnly viewer={props.model.viewer}>
      <DeckUiProvider>
        <ReadOnlyBody {...props} />
      </DeckUiProvider>
    </DeckListProvider>
  );
}

// Public states contain neither proposals nor private activity, and expose no
// search or tag controls. Avoid loading the editor's review and filter logic.
function usePublicView(): DeckViewModel {
  const { state } = useDeckList();
  const { groupBy, sortBy } = useDeckUi();
  const layout = useMemo(() => {
    const l = layoutDeck(state, groupBy, sortBy);
    // A deck without slots has one group; to a viewer it is the main deck, not "Unfiled".
    return l.groups.length === 1 && l.groups[0].key === UNFILED_KEY ? { ...l, groups: [{ ...l.groups[0], title: "Main deck" }] } : l;
  }, [state, groupBy, sortBy]);
  return useMemo(() => ({
    layout, units: [], marks: new Map(),
    overlay: { cuts: new Set(), addsByGroup: new Map(), projected: new Map(), projectedTotal: state.computed.card_count },
    matches: { active: false, cardIds: new Set(), addIds: new Set() },
  }), [layout, state.computed.card_count]);
}

function ReadOnlyBody({ model, header, decisions, listNavigation, comments, useView = usePublicView }: ReadOnlyDeckProps) {
  const ui = useDeckUi();
  const [tab, setTab] = useState(comments?.open ? "comments" : "brief");
  const view = useView();
  const phone = useIsPhone();
  const { lookup } = useCardLookup();

  // Pending proposals (the owner's phone only) are drawn into the list as on
  // desktop; a shared deck has none.
  const pending = view.units.length > 0;
  const { reviewing, startReview } = ui;
  useEffect(() => {
    if (pending && !reviewing) startReview();
  }, [pending, reviewing, startReview]);

  const known = useMemo(() => {
    const cards = new Map<string, CardInfo>();
    for (const c of model.list.cards) cards.set(c.oracle_id, c);
    for (const p of model.list.proposals) for (const i of p.items) if (!cards.has(i.oracle_id)) cards.set(i.oracle_id, { ...i, name: i.card_name });
    return cards;
  }, [model.list]);
  const open = ui.openCard && !ui.openCard.token ? known.get(ui.openCard.oracleId) ?? ui.openCard.info : null;
  const openToken = ui.openCard?.token ? model.tokens.tokens.find((t) => t.oracle_id === ui.openCard!.oracleId) ?? null : null;
  const { openCardPanel } = ui;
  const close = () => openCardPanel(null);

  // A card named in prose ([[Card Name]]) opens the same sheet.
  const openByName = useCallback((name: string, invoker: HTMLButtonElement) => {
    const hit = [...known.values()].find((c) => c.name === name);
    if (hit?.oracle_id) return openCardPanel({ oracleId: hit.oracle_id, name }, invoker);
    openCardPanel(lookup(name).then(info => info?.oracle_id ? { oracleId: info.oracle_id, name, info } : null), invoker);
  }, [known, lookup, openCardPanel]);

  const { power, price } = model;
  return (
    <CardOpenProvider onOpen={openByName}>
      <DeckViewProvider value={view}>
        <div className={styles.root} data-owner-deck={!model.viewer || undefined} onKeyDown={event => {
          if (event.key === "Escape" && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) ui.cancelCardLookup();
        }}>
          {header}
          {decisions?.(view)}
          <div className={styles.body}>
            <section id="deck-list" tabIndex={-1} className={styles.list} aria-label="Deck list">
              {listNavigation}
              <div className={styles.listHead}>
                <Text size="sm" tone="soft">{model.list.computed.card_count} / 100 cards</Text>
                <Segmented
                  label="Group by"
                  value={ui.groupBy}
                  onChange={ui.setGroupBy}
                  options={[{ value: "slot", label: "By slot" }, { value: "type", label: "By type" }]}
                />
              </div>
              <DeckList view={view} />
            </section>

            <aside className={styles.aside} aria-label="About this deck">
              {comments && <Tabs aria-label="About this deck" value={tab} onChange={setTab}
                tabs={[{ id: "brief", label: "Brief" }, { id: "stats", label: "Stats" }, { id: "comments", label: comments.label }]} />}
              {(!comments || tab === "brief") && <>
              <section className={styles.section}>
                <Eyebrow as="h2">Estimated price</Eyebrow>
                <Text size="xl" as="p">{price.as_of ? formatPrice(price.total_cents, price.currency) : "No prices yet"}</Text>
                <Text size="xs" tone="muted" as="p">
                  Cheapest printings{price.unpriced ? `; ${price.unpriced} unpriced` : ""}
                </Text>
                {price.as_of && <Text size="xs" tone="faint" as="p">{priceSource(price)} daily estimate</Text>}
              </section>

              {/* Shown only with something to show: an unset target is not explained to a reader. */}
              {(power.target || power.assessment) && <section className={styles.section}>
                <Eyebrow as="h2">Power</Eyebrow>
                <div className={styles.power}>
                  {power.target && <Stack gap={1}>
                    <Text size="xs" tone="muted">Target</Text>
                    <Text size="lg">{bracketLabel(power.target.mapping)}</Text>
                    {power.target.mapping.name && <Text size="xs" tone="soft">{power.target.mapping.name}</Text>}
                  </Stack>}
                  {power.assessment && <Stack gap={1}>
                    <Text size="xs" tone="muted">Owner's assessment</Text>
                    <Text size="lg" tone={power.assessment.stale ? "warn" : "soft"}>{bracketLabel(power.assessment.mapping)}</Text>
                    <Text size="xs" tone="muted">{power.assessment.confidence === "tentative" ? "Tentative" : "Supported"} · {ago(power.assessment.created_at)}</Text>
                  </Stack>}
                </div>
                {power.target && power.target.game_changers_max != null && <Text size="sm" tone="muted" as="p">At most {power.target.game_changers_max} Game Changers.</Text>}
                {power.assessment?.stale && <Text size="sm" tone="warn" as="p">The list has changed since this assessment.</Text>}
                {power.target?.notes && <RichText text={power.target.notes} />}
                {power.assessment?.notes && <details className={styles.details}><summary>Assessment reasoning</summary><RichText text={power.assessment.notes} /></details>}
                <Text size="xs" tone="faint" as="p">“B2” is a suggested community bracket for pregame discussion; “?” marks gaps.</Text>
              </section>}

              <section className={styles.section}>
                <BriefText title="Thesis" value={model.brief.thesis} purpose="What the deck is trying to do." />
                <BriefText title="Constraints" value={model.brief.constraints_md} purpose="Budget, pod expectations, cards it will not play." />
                <Eyebrow as="h2">Engines</Eyebrow>
                {model.engines.length === 0
                  ? <Text tone="muted" size="sm" as="p">No engines named.</Text>
                  : model.engines.map((e) => <EngineCard key={e.name} engine={e} />)}
              </section>

              {model.decisions && (
                <section className={styles.section}>
                  <Eyebrow as="h2">Decisions · {model.decisions.length}</Eyebrow>
                  <ol className={styles.decisions}>
                    {model.decisions.map((d, i) => (
                      <li key={`${d.at}-${i}`} className={styles.decision}>
                        <div className={styles.decisionHead}>
                          <Chip tone={d.kind === "accept" ? "add" : d.kind === "reject" ? "cut" : "neutral"}>{d.kind}</Chip>
                          <Text size="xs" tone="muted"><Byline agent={d.by === "agent"}>{d.who ?? (d.by === "agent" ? "an agent" : "the owner")}</Byline> · {ago(d.at)}</Text>
                        </div>
                        <Text size="sm" as="p"><InlineText text={d.summary} /></Text>
                        {d.reason && <Text size="sm" tone="soft" as="p">“<InlineText text={d.reason} />”</Text>}
                      </li>
                    ))}
                  </ol>
                </section>
              )}
              </>}
              {(!comments || tab === "stats") && <>
              <section className={styles.section}>
                <Eyebrow as="h2">Checks</Eyebrow>
                <Suspense fallback={null}><ChecksPanel headingLevel={3} checks={model.checks} /></Suspense>
              </section>
              <section className={styles.section}>
                <Eyebrow as="h2">Stats</Eyebrow>
                <Suspense fallback={null}><StatsPanel headingLevel={3} /></Suspense>
              </section>

              </>}
              {comments && tab === "comments" && <section className={styles.section} aria-label="Comments">{comments.panel}</section>}
            </aside>
          </div>
          <Suspense fallback={null}>{open && <CardSheet key={open.oracle_id} card={open} onClose={close} sheet={phone} />}</Suspense>
          <Suspense fallback={null}>{openToken && <TokenSheet token={openToken} onClose={close} sheet={phone} />}</Suspense>
        </div>
      </DeckViewProvider>
    </CardOpenProvider>
  );
}
