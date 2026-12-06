import { createContext, useContext, type ReactNode } from 'react';
import type { PlayAdapter, PlayCard, PlayEffect, PlayFace, PlayMenuTarget, PlaySettings } from './play-model.ts';

/** The drag payload type for table objects: a JSON array of handles. */
export const PLAY_DRAG_TYPE = 'application/x-play-objects';

export interface PlayContextValue {
  readonly adapter: PlayAdapter;
  readonly settings: PlaySettings;
  readonly selected: ReadonlySet<string>;
  readonly select: (ids: readonly string[], mode: 'replace' | 'toggle' | 'add') => void;
  /** Shows `card` in the preview, anchored at `element`. A `reference` (a
   * name in text) never shows the card itself, so it always gets the preview. */
  readonly hover: (card: PlayCard | null, element: HTMLElement | null, reference?: boolean) => void;
  readonly openMenu: (target: PlayMenuTarget, x: number, y: number, element: HTMLElement) => void;
  /** Opens a pile's menu, when the host offers one. */
  readonly openPileMenu: (id: string, x: number, y: number, element: HTMLElement) => void;
  /** The handles being dragged, or null. Drop targets ask the adapter about them. */
  readonly dragging: readonly string[] | null;
  /** Every card in the dragged card's stack, when one stacked card is dragged. */
  readonly draggingStack: readonly string[] | null;
  readonly setDragging: (dragging: readonly string[] | null, stack?: readonly string[] | null) => void;
  /** The drop target under the pointer during a drag, so only it highlights. */
  readonly over: string | null;
  readonly setOver: (key: string | null) => void;
  /** Opens the counter panel for a battlefield card. */
  readonly openCounters: (id: string, element: HTMLElement) => void;
  /** The card whose counter panel is open: it keeps an outline. */
  readonly counting: string | null;
  /** Whether the viewer may act on this card: its own seat, never its
   * host's, decides. A card it may not act on previews only. */
  readonly actable: (id: string) => boolean;
  readonly renderText?: ((face: PlayFace) => ReactNode) | undefined;
  /** How a card takes part in the effect the host lights: its source or a
   * card it applies to. Undefined while no effect is lit. */
  readonly lit?: ((id: string) => 'source' | 'target' | undefined) | undefined;
  /** The effects marked on a card or a seat, while the host shows effect
   * marks (PlaySettings.effectMarks). Table-wide effects are never here. */
  readonly marks?: { readonly card: (id: string) => readonly PlayEffect[]; readonly seat: (id: string) => readonly PlayEffect[] } | undefined;
  /** Shows the marks' tip for `effects` beside `element`; null hides it. */
  readonly tip: (effects: readonly PlayEffect[] | null, element?: HTMLElement | null) => void;
}

export const PlayContext = createContext<PlayContextValue | null>(null);

export function usePlay(): PlayContextValue {
  const value = useContext(PlayContext);
  if (!value) throw new Error('Play table parts render inside PlayTable');
  return value;
}

export function readDrag(data: DataTransfer): string[] {
  try {
    const ids: unknown = JSON.parse(data.getData(PLAY_DRAG_TYPE));
    return Array.isArray(ids) ? ids.filter((id): id is string => typeof id === 'string') : [];
  } catch {
    return [];
  }
}

export function carriesPlay(data: DataTransfer): boolean {
  return Array.from(data.types).includes(PLAY_DRAG_TYPE);
}
