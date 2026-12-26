import { createContext, useContext, type ReactNode } from 'react';
import type { BeginDrag, RegisterDrop } from './play-drag.tsx';
import type { PlayAdapter, PlayMenuTarget, PlaySettings } from './play-adapter.ts';
import type { PlayEffect } from './play-effect-model.ts';
import type { PlayCard, PlayFace } from './play-model.ts';

export interface PlayContextValue {
  readonly adapter: PlayAdapter;
  readonly cards: ReadonlyMap<string, PlayCard>;
  readonly settings: PlaySettings;
  readonly selected: ReadonlySet<string>;
  readonly select: (ids: readonly string[], mode: 'replace' | 'toggle' | 'add') => void;
  /** Shows `card` in the preview, anchored at `element`. A `reference` (a
   * name in text) never shows the card itself, so it always gets the preview.
   * `covered`, an index of `card.covered`, shows that card large instead. A stack lights all the `seats` it attacks. */
  readonly hover: (card: PlayCard | null, element: HTMLElement | null, reference?: boolean, covered?: number, seats?: readonly string[]) => void;
  /** Whether the pointer lies still and the keyboard is on another card: `element`, unless it is the one shown, comes and goes under it unheard. */
  readonly yields: (element: HTMLElement) => boolean;
  /** Shows `card` in the preview at once, as a click to inspect it. */
  readonly inspect: (card: PlayCard, element: HTMLElement, covered?: number) => void;
  readonly openMenu: (target: PlayMenuTarget, x: number, y: number, element: HTMLElement, longPress?: boolean) => void;
  /** Opens a pile's menu, when the host offers one. */
  readonly openPileMenu: (id: string, x: number, y: number, element: HTMLElement) => void;
  /** The stack zone's id, when the table shows a stack. */
  readonly stackZone: string | null;
  /** The handles being dragged, or null. Drop targets ask the adapter about them. */
  readonly dragging: readonly string[] | null;
  /** Every card in the dragged card's stack, when one stacked card is dragged. */
  readonly draggingStack: readonly string[] | null;
  /** Starts a press that drags `ids` once it moves (play-drag.tsx). */
  readonly beginDrag: BeginDrag;
  readonly registerDrop: RegisterDrop;
  /** The drop target under the pointer during a drag, so only it highlights. */
  readonly over: string | null;
  /** Opens the counter panel for a battlefield card. */
  readonly openCounters: (id: string, element: HTMLElement) => void;
  /** The card whose counter panel is open: it keeps an outline. */
  readonly counting: string | null;
  /** Whether the viewer may act on this card: its own seat, never its
   * host's, decides. A card it may not act on previews only. */
  readonly actable: (id: string) => boolean;
  /** The viewer's own seat, or the one whose side they play. */
  readonly mine: (seat: string | undefined) => boolean;
  readonly renderText?: ((face: PlayFace) => ReactNode) | undefined;
  /** How a card takes part in the effect the host lights: its source or a
   * card it applies to. Undefined while no effect is lit. */
  readonly lit?: ((id: string) => 'source' | 'target' | undefined) | undefined;
  /** Only the visible ends of direct links, without the Effects seat lights. */
  readonly linked: ReadonlySet<string> | null;
  readonly setLinked: ((ids: ReadonlySet<string> | null) => void) | undefined;
  /** Lights these cards, and the chips of boards not shown that hold them,
   * until the returned call takes it back. */
  readonly light: (ids: readonly string[]) => () => void;
  /** The effects marked on a card or a seat, while the host shows effect
   * marks (PlaySettings.effectMarks). Table-wide effects are never here. */
  readonly marks?: { readonly card: (id: string) => readonly PlayEffect[]; readonly seat: (id: string) => readonly PlayEffect[] } | undefined;
  /** Shows the tip for the mark at `at` beside `element`; null hides it.
   * The table finds the mark's effects again on every render. */
  readonly tip: (at: PlayTipAt | null, element?: HTMLElement | null) => void;
}

/** What a tip points at: one mark group (markGroups' key) on a card's stack
 * or a seat. */
export type PlayTipAt =
  | { readonly cards: readonly string[]; readonly group: string }
  | { readonly seat: string; readonly group: string };

export const PlayContext = createContext<PlayContextValue | null>(null);

export function usePlay(): PlayContextValue {
  const value = useContext(PlayContext);
  if (!value) throw new Error('Play table parts render inside PlayTable');
  return value;
}
