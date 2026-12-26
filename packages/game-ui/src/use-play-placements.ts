import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from 'react';
import { settledBox } from './bar-flow.ts';
import { FIT, RATIO } from './play-fit.ts';
import { writing } from './play-dismiss.ts';
import type { PlayAdapter } from './play-adapter.ts';
import { attachmentTree, decodeHandles } from './play-groups.ts';
import type { PlayCard, PlayTableModel, PlayZone } from './play-model.ts';
import type { PreviewDock } from './PlayPreview.tsx';
import type { PlayStage } from './PlayTable.tsx';
import { boxAt, meets, placeOnStage, PREVIEW_GAIN, PREVIEW_STRIPS, previewMost, readStage } from './preview-place.ts';
import type { Hovered } from './use-play-table.ts';
import styles from './PlayTable.module.css';

/** How long a stage that went stays: its exit, and its own bar's void closing. */
const STAGE_CLOSE_MS = 480;

/** The preview has one home, the field's top right beside the rail, at one
 * size for every card; it moves to the mirrored top left only while the
 * card would sit under it. It follows the live card and goes when the card
 * leaves its element. */
export function usePreviewDock({ root, layout, stageRef, shown, choosing, linked, setShown, setDock, model, adapter, box, cards, alternate, frameHeight, stageBox, givenStage }: {
  root: RefObject<HTMLDivElement | null>;
  layout: RefObject<HTMLDivElement | null>;
  stageRef: RefObject<HTMLDivElement | null>;
  shown: Hovered | null;
  choosing: boolean;
  linked: ReadonlySet<string> | null;
  setShown: (shown: Hovered | null) => void;
  setDock: (fn: (prev: PreviewDock | null) => PreviewDock | null) => void;
  model: PlayTableModel;
  adapter: PlayAdapter;
  box: { width: number; height: number } | null;
  cards: ReadonlyMap<string, PlayCard>;
  alternate: boolean;
  frameHeight: { id: string; height: number } | null;
  stageBox: CSSProperties | null;
  givenStage: PlayStage | null;
}) {
  useLayoutEffect(() => {
    const table = root.current, frame = layout.current;
    if (!shown || !table || !frame) { setDock(() => null); return; }
    if (!shown.element.isConnected) { setShown(null); return; }
    const outer = table.getBoundingClientRect(), inner = frame.getBoundingClientRect();
    const rail = frame.querySelector('[data-play-rail]')?.getBoundingClientRect();
    // The field, or the board beside the rail while choosing an opening hand.
    const field = frame.querySelector('[data-play-field]')?.getBoundingClientRect();
    const start = field?.left ?? inner.left + FIT.pad, end = field?.right ?? (rail?.left ?? inner.right) - FIT.pad;
    const top = field?.top ?? inner.top + FIT.pad, bottom = field?.bottom ?? inner.bottom - FIT.inset;
    // Where the card rests: less any slide its slot is still making (useSlide).
    // A hand card turns and rises inside its slot, which never does: measure the slot.
    const slot = shown.element.closest<HTMLElement>('[data-play-slot]');
    const slide = slot && slot.getAnimations?.().length ? new DOMMatrixReadOnly(getComputedStyle(slot).transform).m41 : 0;
    const rect = (slot?.dataset.size === 'hand' ? slot : shown.element).getBoundingClientRect();
    const card = { left: rect.left - slide, right: rect.right - slide, top: rect.top, bottom: rect.bottom, width: rect.width };
    const live = cards.get(shown.card.id) ?? shown.card;
    // A text face whose rules the card cuts short (PlayCard .textRules) gets a
    // preview that shows them whole, at least PREVIEW_GAIN wider than the card.
    const rules = shown.element.querySelector<HTMLElement>('[data-play-rules]');
    const art = rules?.closest('[data-art]')?.getAttribute('data-art');
    const cut = Boolean(rules && (!art || art === 'text' || art === 'failed') && rules.scrollHeight > rules.clientHeight + 1);
    const most = previewMost(table.ownerDocument.documentElement.clientWidth);
    // Full width unless the field is too short for the image and every strip under it.
    const fitted = Math.min(most, (bottom - top - PREVIEW_STRIPS) / RATIO, end - start);
    const width = Math.max(0, cut ? Math.max(fitted, Math.min(most, card.width * PREVIEW_GAIN, end - start)) : fitted);
    // A card already shown about as large as its preview would be (often
    // the opening hand, a large look) gets none, judged by the measured
    // sizes, unless the preview adds something: counters, marks, facts,
    // ongoing effects, attachments, merged cards, a face-down card's face the viewer may see, with
    // Shift its other face, or why choosing it is dim, such as too little mana. A reference, or a stack banner, row or order row
    // (its art or a thumb, never the card), shows no card, so always gets one.
    const adds = Boolean(shown.reference || slot?.dataset.size === 'banner' || slot?.dataset.size === 'row' || shown.element.closest('[data-order-id]') || cut || live.counters?.length || live.marks?.length || live.limited?.length || live.links?.length || live.facts?.length
      || model.effects?.some((effect) => effect.cards?.includes(live.id)) || attachmentTree(live).length || live.covered?.length
      || (live.faceDown && live.hiddenFace) || (alternate && live.otherFace) || adapter.candidate?.(live.id)?.offers?.some((offer) => offer.quiet));
    const within = (box: { left: number; right: number; top: number; bottom: number }) => ({ left: box.left - outer.left, right: box.right - outer.left, top: box.top - outer.top, bottom: box.bottom - outer.top });
    const bounds = within({ left: inner.left + FIT.pad, right: inner.right - FIT.pad, top: Math.max(outer.top, 0), bottom: Math.min(outer.bottom, table.ownerDocument.documentElement.clientHeight) });
    const settle = (next: PreviewDock | null) => setDock((prev) => JSON.stringify(prev) === JSON.stringify(next) ? prev : next);
    // A card on an open stage previews anywhere on the veiled table, clear of
    // the choices; never smaller than worth showing, so some get none, but a
    // click always asks for one.
    const onStage = stageRef.current;
    if (onStage?.contains(shown.element)) {
      // A stage put away (View table, its end) takes its preview along.
      if (!onStage.hasAttribute('data-open')) { setShown(null); return; }
      const read = readStage(table, onStage, shown.element, { ...bounds, top: Math.max(bounds.top, inner.top - outer.top + FIT.pad), bottom: bounds.bottom - FIT.pad });
      // A row shows its card's art alone, so its height says how large.
      const least = Math.min(read.card.right - read.card.left, (read.card.bottom - read.card.top) / RATIO) * PREVIEW_GAIN;
      const place = least > most && !adds && !shown.asked ? null : placeOnStage(read.stage, read.card, Math.min(most, least), most, frameHeight?.id === live.id ? frameHeight.height : undefined);
      settle(place && { left: place.left, top: place.top, width: place.width, most, floor: read.floor, bounds, card: read.card, stage: { ...read.stage, over: place.over } });
      return;
    }
    if (width < card.width * PREVIEW_GAIN && !adds) { setDock(() => null); return; }
    // Collisions use the rendered preview's height once it has one (measured
    // before paint), else the reserve.
    const height = frameHeight?.id === live.id ? frameHeight.height : width * RATIO + PREVIEW_STRIPS;
    const overlap = (x: number) => Math.max(0, Math.min(card.right, x + width) - Math.max(card.left, x))
      * Math.max(0, Math.min(card.bottom, top + height) - Math.max(card.top, top));
    const home = end - width;
    // The spell standing open there (PlayAnswer) stays readable, unless the card itself would be covered.
    const open = table.querySelector('[data-play-answer]')?.getBoundingClientRect();
    // A pile can point back to the very card under the preview's home.
    // Prefer a clear side, also keeping a decision's choices in view.
    const avoid = linked || choosing && live.links?.length
      ? [...frame.querySelectorAll(choosing ? '[data-play-card][data-candidate]' : '[data-play-card][data-linked]')].map(el => el.getBoundingClientRect()) : [];
    const covers = (left: number) => Number(!!open?.width && meets(open, boxAt({ left, top }, width, height)))
      + avoid.filter(b => meets(b, boxAt({ left, top }, width, bottom - top))).length;
    const x = overlap(home) > overlap(start) || overlap(home) === overlap(start) && covers(home) > covers(start) ? start : home;
    // A face grown past the room left above the bar lies over the bar while it shows.
    settle({ left: x - outer.left, top: top - outer.top, width, most, ...(top + height > bottom ? { above: true } : {}), floor: bottom - outer.top, card: within(card), bounds });
  }, [shown, choosing, linked, model, adapter, box, cards, alternate, frameHeight, stageBox, givenStage]);
}

/** A viewer opens beside its pile, growing to the left and up from its
 * bottom, or down from its top where that leaves more room. */
export function useOverlayBox({ layout, overlayRef, promptRef, overlay, overlayAnchor, overlayPlacement, dockHeight, box, model }: {
  layout: RefObject<HTMLDivElement | null>;
  overlayRef: RefObject<HTMLDivElement | null>;
  promptRef: RefObject<HTMLDivElement | null>;
  overlay: ReactNode;
  overlayAnchor: string | null | undefined;
  overlayPlacement: 'pile' | 'dock' | 'popover' | 'card';
  dockHeight: number;
  box: { width: number; height: number } | null;
  model: PlayTableModel;
}) {
  const [overlayBox, setOverlayBox] = useState<CSSProperties | null>(null);
  // A card overlay placed under its source: its content turns to face it.
  const [overlayBelow, setOverlayBelow] = useState(false);
  useLayoutEffect(() => {
    const frame = layout.current;
    setOverlayBelow(false);
    if (!overlay || !frame) { setOverlayBox(null); return; }
    const outer = frame.getBoundingClientRect(), gap = FIT.pad;
    if (overlayPlacement === 'card' && overlayAnchor) {
      const slot = Array.from(frame.querySelectorAll<HTMLElement>('[data-play-ids]'))
        .find((el) => decodeHandles(el.dataset.playIds).includes(overlayAnchor));
      const face = slot?.querySelector(':scope > [data-play-card]');
      const card = face?.getBoundingClientRect();
      const field = frame.querySelector('[data-play-field]')?.getBoundingClientRect() ?? outer;
      const floor = promptRef.current?.getBoundingClientRect().top ?? field.bottom;
      const width = overlayRef.current!.offsetWidth, height = overlayRef.current!.offsetHeight;
      // Place the chooser on clear felt above its source, else below it,
      // sliding it along the source past other cards before using its face.
      const middle = card ? card.left + card.width / 2 : field.left + field.width / 2;
      const cards = Array.from(frame.querySelectorAll('[data-play-field] [data-play-card]'))
        .filter(el => el !== face).map(el => el.getBoundingClientRect());
      const clear = (top: number) => {
        if (top < field.top || top + height > floor) return undefined;
        const obstacles = cards.filter(rect => rect.top < top + height && rect.bottom > top);
        return [middle - width / 2, ...obstacles.flatMap(rect => [rect.left - width - 4, rect.right + 4])]
          .map(x => Math.max(field.left, Math.min(x, field.right - width)))
          .filter(x => x <= middle && x + width >= middle)
          .sort((a, b) => Math.abs(a + width / 2 - middle) - Math.abs(b + width / 2 - middle))
          .find(x => !obstacles.some(rect => rect.left < x + width && rect.right > x));
      };
      // With no clear felt, covering a neighbour beats covering the source.
      const above = Math.min(card?.top ?? floor, floor) - gap - height;
      const sides = [above, ...(card ? [card.bottom + gap] : [])];
      const fits = (y: number) => y >= field.top && y + height <= floor;
      // So does opening over the prompt when its source lies nowhere on the table (a spell adding mana).
      const stacked = sides.find(y => clear(y) !== undefined) ?? sides.find(fits);
      // Too tall for above or below: beside the source, right then left,
      // clear felt first, before its face.
      const besideTop = card ? Math.max(field.top, Math.min(card.top + card.height / 2 - height / 2, floor - height)) : 0;
      const covers = (x: number) => Number(cards.some(r => r.left < x + width && r.right > x && r.top < besideTop + height && r.bottom > besideTop));
      const beside = card && stacked === undefined && fits(besideTop)
        ? [card.right + gap, card.left - gap - width].filter(x => x >= field.left && x + width <= field.right).sort((a, b) => covers(a) - covers(b))[0]
        : undefined;
      const top = beside !== undefined ? besideTop : stacked;
      const left = top === undefined ? undefined
        : beside ?? clear(top) ?? Math.max(field.left, Math.min(middle - width / 2, field.right - width));
      const position = card && top === undefined ? {
        left: card.left - outer.left, top: card.top - outer.top,
        width: card.width, maxHeight: card.height,
      } : {
        left: (left ?? field.left) - outer.left, top: Math.max(field.top, top ?? above) - outer.top,
        maxWidth: field.width, maxHeight: floor - field.top - gap,
      };
      setOverlayBox(prev => JSON.stringify(prev) === JSON.stringify(position) ? prev : position);
      // Below, read from where the box lands against the source, not from its row.
      setOverlayBelow(!!card && 'top' in position && Number(position.top) + outer.top >= card.bottom);
      return;
    }
    const rail = frame.querySelector('[data-play-rail]')?.getBoundingClientRect();
    const pile = overlayAnchor ? Array.from(frame.querySelectorAll<HTMLElement>('[data-play-pile]'))
      .find((el) => el.dataset.playPile === overlayAnchor)?.getBoundingClientRect() : undefined;
    // A popover for a seat opens under the seat's header.
    const seat = overlayAnchor && !pile ? Array.from(frame.querySelectorAll<HTMLElement>('[data-play-seat]'))
      .find((el) => el.dataset.playSeat === overlayAnchor)?.getBoundingClientRect() : undefined;
    if (seat && overlayPlacement === 'popover') {
      // It keeps inside the table: at its own width, and no lower than the bottom.
      const width = overlayRef.current?.offsetWidth || 320;
      const top = Math.min(seat.top - outer.top + FIT.seatStrip, outer.height - gap);
      const below: CSSProperties = {
        insetInlineStart: Math.max(gap, Math.min(seat.left - outer.left, outer.width - width - gap)),
        insetBlockStart: top,
        maxInlineSize: outer.width - gap * 2,
        maxBlockSize: Math.max(0, outer.height - top - gap),
      };
      setOverlayBox((prev) => prev && JSON.stringify(prev) === JSON.stringify(below) ? prev : below);
      return;
    }
    const right = rail ? outer.right - rail.left + gap : gap;
    // It stays on the board, above the hand; an opening hand in the middle leaves it the whole height.
    const hand = frame.querySelector('[data-play-hand]:not([data-reveal="full"] *)')?.getBoundingClientRect();
    const handTop = hand ? outer.bottom - hand.top + FIT.rowGap : FIT.inset;
    const bottom = Math.max(pile ? outer.bottom - pile.bottom : FIT.inset, handTop);
    if (overlayPlacement === 'dock') {
      // Above the prompt row too, so a docked panel never covers the bar.
      const prompt = promptRef.current?.getBoundingClientRect();
      const floor = prompt?.height ? outer.bottom - prompt.top + FIT.rowGap : handTop;
      const docked: CSSProperties = {
        insetInlineStart: FIT.pad, insetInlineEnd: right, insetBlockEnd: floor,
        blockSize: Math.max(0, Math.min(dockHeight, outer.height - floor - gap)),
      };
      setOverlayBox((prev) => prev && JSON.stringify(prev) === JSON.stringify(docked) ? prev : docked);
      return;
    }
    const maxInlineSize = Math.max(0, outer.width - right - gap);
    // A pile high on the rail has more room below its top than above its
    // bottom: there the viewer hangs down from the pile's top instead.
    const up = outer.height - bottom - gap;
    const down = pile ? outer.bottom - handTop - pile.top : 0;
    const next: CSSProperties = pile && down > up
      ? { insetInlineEnd: right, insetBlockStart: pile.top - outer.top, maxInlineSize, maxBlockSize: Math.max(0, down) }
      : { insetInlineEnd: right, insetBlockEnd: bottom, maxInlineSize, maxBlockSize: Math.max(0, up) };
    setOverlayBox((prev) => prev && JSON.stringify(prev) === JSON.stringify(next) ? prev : next);
  }, [overlay, overlayAnchor, overlayPlacement, dockHeight, box, model]);
  return { overlayBox, overlayBelow };
}

/** The stage lifecycle: exit delay, Escape toggle, inerting the veiled table,
 * and returning focus to the stage when reopened. */
export function useTableStage({ root, layout, stageRef, listedRef, givenStage }: {
  root: RefObject<HTMLDivElement | null>;
  layout: RefObject<HTMLDivElement | null>;
  stageRef: RefObject<HTMLDivElement | null>;
  listedRef: RefObject<PlayZone | null>;
  givenStage: PlayStage | null;
}) {
  // The stage as shown: one that went stays, closing and inert, while its
  // exit runs; then it unmounts. Its floating bar goes at once, so the
  // void closes behind it.
  const lastStage = useRef<PlayStage | null>(null);
  if (givenStage) lastStage.current = givenStage;
  const [, setStageGone] = useState(0);
  useEffect(() => {
    if (givenStage || !lastStage.current) return;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const timer = setTimeout(() => { lastStage.current = null; setStageGone((n) => n + 1); }, still ? 0 : STAGE_CLOSE_MS);
    return () => clearTimeout(timer);
  }, [givenStage]);
  const stage = givenStage ?? (lastStage.current && { ...lastStage.current, open: false, bar: null });
  const staged = Boolean(stage);
  const origin = stage?.origin ?? null;
  const stageBarRef = useRef<HTMLDivElement>(null);
  // Esc toggles the stage, wherever focus is, once everything nearer took
  // its turn (bubbling to the window): a field, an open menu, dialog or
  // viewer, the stack list, or the stage's own drag.
  const toggleStage = useRef<(() => void) | null>(null);
  toggleStage.current = givenStage?.onToggle ?? null;
  useEffect(() => {
    const doc = root.current?.ownerDocument;
    if (!staged || !doc) return;
    const esc = (e: KeyboardEvent) => {
      const target = e.target as Element | null;
      if (e.key !== 'Escape' || e.defaultPrevented || !toggleStage.current || listedRef.current
        || target?.closest?.('input:not([data-esc-stage]), textarea, select, [role="menu"], [role="dialog"], dialog')
        || doc.querySelector('dialog[open], [popover]:popover-open:not([aria-hidden]), [data-play-overlay]')) return;
      e.preventDefault();
      e.stopPropagation();
      toggleStage.current();
    };
    doc.defaultView?.addEventListener('keydown', esc);
    return () => doc.defaultView?.removeEventListener('keydown', esc);
  }, [staged]);
  // Open, the stage alone takes focus: the table under the veil is inert.
  const stageOpenNow = Boolean(stage?.open);
  useEffect(() => {
    const el = layout.current;
    if (!el) return;
    for (const child of el.children) {
      if (child.matches(`.${styles.prompt}, .${styles.stage}, .${styles.veil}`)) continue;
      if (stageOpenNow && !child.hasAttribute('inert')) { child.setAttribute('inert', ''); child.setAttribute('data-stage-inert', ''); }
      else if (!stageOpenNow && child.hasAttribute('data-stage-inert')) { child.removeAttribute('inert'); child.removeAttribute('data-stage-inert'); }
    }
  });
  // Back from the table, or asked for again as it closes, focus returns to a
  // search's box, else to the stage's first card (where one must be picked), or to the Gallery.
  const stageOpen = stage?.open;
  const wasOpen = useRef(stageOpen);
  useEffect(() => {
    if (stageOpen && wasOpen.current === false && !writing(stageRef.current?.ownerDocument))
      (stageRef.current?.querySelector<HTMLElement>('[data-search]:not([inert] *), [data-rests]') ?? stageRef.current?.querySelector<HTMLElement>('[data-face]') ?? stageRef.current?.querySelector<HTMLElement>('[tabindex="-1"]'))?.focus({ preventScroll: true });
    wasOpen.current = stageOpen;
  }, [stageOpen]);
  return { stage, staged, origin, stageBarRef, stageOpenNow };
}

/** The stage spans the board over the battlefield, down to the bar, and
 * follows the bar's height; a bar that replaces another is watched anew.
 * While it closes, its bar already gone, it keeps the box it had. */
export function useStageBox({ layout, stageBarRef, promptRef, staged, leaving, origin, box, model, setStageBox }: {
  layout: RefObject<HTMLDivElement | null>;
  stageBarRef: RefObject<HTMLDivElement | null>;
  promptRef: RefObject<HTMLDivElement | null>;
  staged: boolean;
  leaving: boolean;
  origin: string | null;
  box: { width: number; height: number } | null;
  model: PlayTableModel;
  setStageBox: (fn: (prev: CSSProperties | null) => CSSProperties | null) => void;
}) {
  const barOf = () => (stageBarRef.current ?? promptRef.current)?.querySelector<HTMLElement>('section') ?? null;
  const [stageFoot, setStageFoot] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => { if (!leaving) setStageFoot(staged ? barOf() : null); });
  useLayoutEffect(() => {
    const frame = layout.current;
    if (leaving) return;
    if (!staged || !frame) { setStageBox(() => null); return; }
    const measure = () => {
      const outer = frame.getBoundingClientRect();
      const field = frame.querySelector('[data-play-field]')?.getBoundingClientRect();
      const bar = barOf();
      if (!field) return;
      const floor = bar?.offsetHeight ? settledBox(bar).top - FIT.rowGap : field.bottom;
      const top = field.top - outer.top, left = field.left - outer.left;
      const pile = origin ? Array.from(frame.querySelectorAll<HTMLElement>('[data-play-pile]'))
        .find((el) => el.dataset.playPile === origin)?.getBoundingClientRect() : undefined;
      // What the widest preview, which may also cover the rail, takes of the box's right side.
      const aside = previewMost(frame.ownerDocument.documentElement.clientWidth) + FIT.pad * 2 - (outer.right - field.right);
      // Over the seats, veiled meanwhile, is room for more than the box holds.
      const next = { left, width: field.width, top, height: Math.max(0, floor - field.top), '--game-stage-head': `${Math.max(0, top - FIT.pad)}px`, '--game-stage-aside': `${Math.max(0, aside)}px`,
        ...pile ? { '--game-stage-from': `${pile.left + pile.width / 2 - field.left}px ${pile.top + pile.height / 2 - field.top}px` } : {} } as CSSProperties;
      setStageBox((prev) => prev && JSON.stringify(prev) === JSON.stringify(next) ? prev : next);
    };
    measure();
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    observer?.observe(frame);
    const flow = stageFoot?.querySelector('[data-flow]');
    if (flow) observer?.observe(flow);
    return () => observer?.disconnect();
  }, [staged, leaving, origin, box, model, stageFoot]);
}
