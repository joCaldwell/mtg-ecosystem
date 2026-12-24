// What is on screen in the deck view that the server does not know about:
// the grouping, the open tab, the open card and the selection. One reducer,
// so the rules between them live in one place — opening a card clears
// nothing, choosing a tab closes the card, and so on.

import { createContext, useContext, useEffect, useMemo, useReducer, useRef, type ReactNode, type RefObject } from "react";
import type { DeckListState } from "../../api/client.ts";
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
  reviewing: boolean;
  /** The card shown in the side panel, over whichever tab is open. It need
   *  not be in the deck: a proposed add or a card named in a memory opens too. */
  openCard: OpenCard | null;
  /** oracle_ids the owner has selected for a bulk action. Also reported as focus. */
  selected: string[];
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
  | { t: "review"; open: boolean }
  | { t: "openCard"; card: OpenCard | null }
  | { t: "toggleSelected"; oracleId: string }
  | { t: "clearSelection" }
  | { t: "dialog"; value: DeckDialog | null };

/** Holds "type" once the owner picks it. Slots is never saved: a deck without any must not open on them. */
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
      return { ...ui, tab: action.value, reviewing: false, openCard: null };
    case "review":
      return { ...ui, reviewing: action.open, openCard: null };
    case "openCard":
      return { ...ui, openCard: action.card };
    case "toggleSelected": {
      const rest = ui.selected.filter((id) => id !== action.oracleId);
      return { ...ui, selected: rest.length === ui.selected.length ? [...rest, action.oracleId] : rest };
    }
    case "clearSelection":
      return { ...ui, selected: [] };
    case "dialog":
      return { ...ui, dialog: action.value };
  }
}

export interface DeckUi extends DeckUiState {
  /** The first inspection trigger, retained through card-to-card browsing. */
  cardOrigin: RefObject<HTMLElement | null>;
  reviewOrigin: RefObject<HTMLElement | null>;
  setGroupBy: (value: GroupBy) => void;
  setSortBy: (value: SortBy) => void;
  setSearchTerm: (value: string) => void;
  setTagIds: (value: number[]) => void;
  setTagMatch: (value: TagMatch) => void;
  setTagInverted: (value: boolean) => void;
  setTab: (value: PanelTab) => void;
  openReview: (invoker?: Element | null) => void;
  closeReview: () => void;
  openCardPanel: (card: OpenCard | null | Promise<OpenCard | null>, invoker?: Element | null) => void;
  cancelCardLookup: () => void;
  toggleSelected: (oracleId: string) => void;
  clearSelection: () => void;
  openDialog: (value: DeckDialog) => void;
  closeDialog: () => void;
}

const DeckUiContext = /* @__PURE__ */ createContext<DeckUi | null>(null);
const DeckUiActionsContext = /* @__PURE__ */ createContext<DeckUiActions | null>(null);

export type DeckUiActions = Omit<DeckUi, keyof DeckUiState>;

/** Mount once the deck has loaded: what `list` holds decides what opens. Without slots that is the card
 *  types, and Stats once there are cards to count. `groupBy` fixes a reader's first grouping and keeps
 *  their choice out of the owner's saved one. */
export function DeckUiProvider({ children, list, groupBy: fixedGroupBy }: { children: ReactNode; list: DeckListState; groupBy?: GroupBy }) {
  const cardOrigin = useRef<HTMLElement | null>(null);
  const reviewOrigin = useRef<HTMLElement | null>(null);
  const currentCard = useRef<OpenCard | null>(null);
  const inspectionEpoch = useRef(0);
  const [ui, dispatch] = useReducer(reducer, null, (): DeckUiState => ({
    groupBy: fixedGroupBy ?? (list.slots.length === 0 || localStorage.getItem(GROUP_BY_KEY) === "type" ? "type" : "slot"),
    sortBy: storedSortBy(),
    searchTerm: "",
    tagIds: [],
    tagMatch: "any",
    tagInverted: false,
    tab: list.slots.length === 0 && list.computed.card_count > 0 ? "stats" : "brief",
    reviewing: false,
    openCard: null,
    selected: [],
    dialog: null,
  }));
  currentCard.current = ui.openCard;

  useEffect(() => () => { inspectionEpoch.current++; }, []);

  const keepGroupBy = fixedGroupBy === undefined;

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
      setGroupBy: (value: GroupBy) => {
        if (keepGroupBy) {
          if (value === "type") localStorage.setItem(GROUP_BY_KEY, value);
          else localStorage.removeItem(GROUP_BY_KEY);
        }
        dispatch({ t: "groupBy", value });
      },
      setSortBy: (value: SortBy) => dispatch({ t: "sortBy", value }),
      setSearchTerm: (value: string) => dispatch({ t: "searchTerm", value }),
      setTagIds: (value: number[]) => dispatch({ t: "tagIds", value }),
      setTagMatch: (value: TagMatch) => dispatch({ t: "tagMatch", value }),
      setTagInverted: (value: boolean) => dispatch({ t: "tagInverted", value }),
      setTab: (value: PanelTab) => { cancelCardLookup(); dispatch({ t: "tab", value }); window.dispatchEvent(new Event("deck-details")); },
      openReview: (invoker = document.activeElement) => {
        cancelCardLookup();
        reviewOrigin.current = invoker instanceof HTMLElement ? invoker : null;
        dispatch({ t: "review", open: true });
      },
      closeReview: () => { cancelCardLookup(); dispatch({ t: "review", open: false }); },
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
      openDialog: (value: DeckDialog) => { cancelCardLookup(); dispatch({ t: "dialog", value }); },
      closeDialog: () => dispatch({ t: "dialog", value: null }),
    };
  }, [keepGroupBy]);

  const fullActions = useMemo(() => ({ ...actions, cardOrigin, reviewOrigin }), [actions]);
  const value = useMemo(() => ({ ...ui, ...fullActions }), [ui, fullActions]);

  return (
    <DeckUiActionsContext.Provider value={fullActions}>
      <DeckUiContext.Provider value={value}>{children}</DeckUiContext.Provider>
    </DeckUiActionsContext.Provider>
  );
}

export function useDeckUi(): DeckUi {
  const ui = useContext(DeckUiContext);
  if (!ui) throw new Error("useDeckUi outside DeckUiProvider");
  return ui;
}

/** Stable action dispatchers that do not re-render callers when selection,
 *  open card, tab or filter state changes. */
export function useDeckUiActions(): DeckUiActions {
  const actions = useContext(DeckUiActionsContext);
  if (!actions) throw new Error("useDeckUiActions outside DeckUiProvider");
  return actions;
}
