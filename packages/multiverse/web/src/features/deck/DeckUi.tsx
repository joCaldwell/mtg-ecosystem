// What is on screen in the deck view that the server does not know about:
// the grouping, the open tab, the open card, the selection, and whether a
// review is in progress. One reducer, so the rules between them live in one
// place — opening a card clears nothing, starting a review switches the panel
// to Review, and so on.

import { createContext, useContext, useEffect, useMemo, useReducer, useRef, type ReactNode, type RefObject } from "react";
import type { SortBy } from "../../domain/cards.ts";
import type { GroupBy } from "../../domain/grouping.ts";
import type { TagMatch } from "../../domain/deckSearch.ts";
import type { CardInfo } from "../../mtg/index.ts";

import type { PanelView } from "./panelViews.ts";
export type PanelTab = PanelView;
export type DeckDialog = "fork" | "compare" | "export" | "import" | "slots" | "delete" | "share";

export interface OpenCard {
  oracleId: string;
  name: string;
  /** A token or emblem the deck makes, opened from the Tokens section. */
  token?: boolean;
  /** Resolved facts for a named card outside a read-only deck's list. */
  info?: CardInfo;
}

export interface DeckUiState {
  groupBy: GroupBy;
  /** The order of the cards inside each group. */
  sortBy: SortBy;
  searchTerm: string;
  tagIds: number[];
  tagMatch: TagMatch;
  tagInverted: boolean;
  tab: PanelTab;
  /** The card shown in the side panel, over whichever tab is open. It need
   *  not be in the deck: a proposed add or a card named in a memory opens too. */
  openCard: OpenCard | null;
  /** oracle_ids the owner has selected for a bulk action. Also reported as focus. */
  selected: string[];
  /** Review mode: pending proposal items are drawn into the list. */
  reviewing: boolean;
  /** Index into the pending review units (domain/review.ts). */
  cursor: number;
  /** Key of the unit whose rejection reason is being typed. */
  rejecting: string | null;
  dialog: DeckDialog | null;
}

type Action =
  | { t: "groupBy"; value: GroupBy }
  | { t: "sortBy"; value: SortBy }
  | { t: "searchTerm"; value: string }
  | { t: "tagIds"; value: number[] }
  | { t: "tagMatch"; value: TagMatch }
  | { t: "tagInverted"; value: boolean }
  | { t: "tab"; value: PanelTab }
  | { t: "openCard"; card: OpenCard | null }
  | { t: "toggleSelected"; oracleId: string }
  | { t: "clearSelection" }
  | { t: "startReview" }
  | { t: "stopReview" }
  | { t: "cursor"; index: number }
  | { t: "rejecting"; key: string | null }
  | { t: "dialog"; value: DeckDialog | null };

const GROUP_BY_KEY = "deck.groupBy";
const SORT_BY_KEY = "deck.sortBy";

function storedSortBy(): SortBy {
  const raw = localStorage.getItem(SORT_BY_KEY);
  return raw === "name" || raw === "price" ? raw : "curve";
}

function reducer(ui: DeckUiState, action: Action): DeckUiState {
  switch (action.t) {
    case "groupBy":
      return { ...ui, groupBy: action.value };
    case "sortBy":
      return { ...ui, sortBy: action.value };
    case "searchTerm":
      return { ...ui, searchTerm: action.value };
    case "tagIds":
      return { ...ui, tagIds: action.value, tagInverted: action.value.length > 0 && ui.tagInverted };
    case "tagMatch":
      return { ...ui, tagMatch: action.value };
    case "tagInverted":
      return { ...ui, tagInverted: action.value };
    case "tab":
      // Choosing a tab is asking to see it, so the card panel gets out of the way.
      return { ...ui, tab: action.value, openCard: null };
    case "openCard":
      return { ...ui, openCard: action.card };
    case "toggleSelected": {
      const rest = ui.selected.filter((id) => id !== action.oracleId);
      return { ...ui, selected: rest.length === ui.selected.length ? [...rest, action.oracleId] : rest };
    }
    case "clearSelection":
      return { ...ui, selected: [] };
    case "startReview":
      return { ...ui, reviewing: true, tab: "review", openCard: null, cursor: 0, rejecting: null };
    case "stopReview":
      return { ...ui, reviewing: false, rejecting: null };
    case "cursor":
      return { ...ui, cursor: Math.max(0, action.index), rejecting: null };
    case "rejecting":
      return { ...ui, rejecting: action.key, ...(action.key ? { tab: "review", openCard: null } : {}) };
    case "dialog":
      return { ...ui, dialog: action.value };
  }
}

export interface DeckUi extends DeckUiState {
  /** The first inspection trigger, retained through card-to-card browsing. */
  cardOrigin: RefObject<HTMLElement | null>;
  setGroupBy: (value: GroupBy) => void;
  setSortBy: (value: SortBy) => void;
  setSearchTerm: (value: string) => void;
  setTagIds: (value: number[]) => void;
  setTagMatch: (value: TagMatch) => void;
  setTagInverted: (value: boolean) => void;
  setTab: (value: PanelTab) => void;
  openCardPanel: (card: OpenCard | null | Promise<OpenCard | null>, invoker?: Element | null) => void;
  cancelCardLookup: () => void;
  toggleSelected: (oracleId: string) => void;
  clearSelection: () => void;
  startReview: () => void;
  stopReview: () => void;
  setCursor: (index: number) => void;
  setRejecting: (key: string | null) => void;
  openDialog: (value: DeckDialog) => void;
  closeDialog: () => void;
}

const DeckUiContext = /* @__PURE__ */ createContext<DeckUi | null>(null);

/** `groupBy` fixes a reader's first grouping and keeps their choice out of the owner's saved one. */
export function DeckUiProvider({ children, groupBy: fixedGroupBy }: { children: ReactNode; groupBy?: GroupBy }) {
  const cardOrigin = useRef<HTMLElement | null>(null);
  const currentCard = useRef<OpenCard | null>(null);
  const inspectionEpoch = useRef(0);
  const [ui, dispatch] = useReducer(reducer, null, (): DeckUiState => ({
    groupBy: fixedGroupBy ?? (localStorage.getItem(GROUP_BY_KEY) === "type" ? "type" : "slot"),
    sortBy: storedSortBy(),
    searchTerm: "",
    tagIds: [],
    tagMatch: "any",
    tagInverted: false,
    tab: "brief",
    openCard: null,
    selected: [],
    reviewing: false,
    cursor: 0,
    rejecting: null,
    dialog: null,
  }));
  currentCard.current = ui.openCard;

  useEffect(() => () => { inspectionEpoch.current++; }, []);

  const persistGroupBy = fixedGroupBy === undefined;
  useEffect(() => {
    if (persistGroupBy) localStorage.setItem(GROUP_BY_KEY, ui.groupBy);
  }, [ui.groupBy, persistGroupBy]);

  useEffect(() => {
    localStorage.setItem(SORT_BY_KEY, ui.sortBy);
  }, [ui.sortBy]);

  const actions = useMemo(() => {
    const cancelCardLookup = () => { inspectionEpoch.current++; };
    function showCard(card: OpenCard | null, invoker: Element | null) {
      if (card && !currentCard.current) cardOrigin.current = invoker instanceof HTMLElement ? invoker : null;
      currentCard.current = card;
      dispatch({ t: "openCard", card });
    }
    return {
      setGroupBy: (value: GroupBy) => dispatch({ t: "groupBy", value }),
      setSortBy: (value: SortBy) => dispatch({ t: "sortBy", value }),
      setSearchTerm: (value: string) => dispatch({ t: "searchTerm", value }),
      setTagIds: (value: number[]) => dispatch({ t: "tagIds", value }),
      setTagMatch: (value: TagMatch) => dispatch({ t: "tagMatch", value }),
      setTagInverted: (value: boolean) => dispatch({ t: "tagInverted", value }),
      setTab: (value: PanelTab) => { cancelCardLookup(); dispatch({ t: "tab", value }); window.dispatchEvent(new Event("deck-details")); },
      openCardPanel: (card: OpenCard | null | Promise<OpenCard | null>, invoker = document.activeElement) => {
        const epoch = ++inspectionEpoch.current;
        if (!(card instanceof Promise)) return showCard(card, invoker);
        const route = location.href;
        void card.then(found => {
          if (found && epoch === inspectionEpoch.current && route === location.href && invoker?.isConnected) showCard(found, invoker);
        }, () => {});
      },
      cancelCardLookup,
      toggleSelected: (oracleId: string) => dispatch({ t: "toggleSelected", oracleId }),
      clearSelection: () => dispatch({ t: "clearSelection" }),
      startReview: () => { cancelCardLookup(); dispatch({ t: "startReview" }); },
      stopReview: () => dispatch({ t: "stopReview" }),
      setCursor: (index: number) => dispatch({ t: "cursor", index }),
      setRejecting: (key: string | null) => { if (key) cancelCardLookup(); dispatch({ t: "rejecting", key }); },
      openDialog: (value: DeckDialog) => { cancelCardLookup(); dispatch({ t: "dialog", value }); },
      closeDialog: () => dispatch({ t: "dialog", value: null }),
    };
  }, []);

  return <DeckUiContext.Provider value={{ ...ui, ...actions, cardOrigin }}>{children}</DeckUiContext.Provider>;
}

export function useDeckUi(): DeckUi {
  const ui = useContext(DeckUiContext);
  if (!ui) throw new Error("useDeckUi outside DeckUiProvider");
  return ui;
}
