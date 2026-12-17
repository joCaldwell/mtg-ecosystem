import { useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { attachmentTree, type PlayCandidate, type PlayCard, type PlayEffect } from './play-model.ts';
import { PlayBadgeView, PlayFaceView } from './PlayCard.tsx';
import { PlayEffectLines } from './PlayEffects.tsx';
import { PlayManaText } from './PlayMana.tsx';
import styles from './PlayPreview.module.css';

/** The preview's widest face, in px (PlayPreview.module.css). */
export const PREVIEW_W = 320;
/** Room under the image for the state strip, other-face hint and one row of
 * attachment chips, reserved for every card so the size never changes. */
export const PREVIEW_STRIPS = 40 + 24 + 40;

/** The least size, in px, a preview's rules text steps down to before the face grows taller. */
const TEXT_FLOOR = 11;
/** A text face's font is this share of its width (PlayCard .text). */
const TEXT_SHARE = .085;

/** Fits a text face's whole rules text on the preview's `card`, `width` px
 * wide: its font steps down from the card's own toward TEXT_FLOOR, then the
 * face grows taller than the print. Art faces show the print and are left be. */
function fitText(card: HTMLElement, width: number) {
  card.style.removeProperty('--game-text-w');
  card.style.removeProperty('--game-preview-h');
  delete card.dataset.grow;
  const text = card.querySelector<HTMLElement>('[data-play-rules]')?.parentElement;
  const over = () => Boolean(text && text.scrollHeight > text.clientHeight + 1);
  if (!text || !over()) return;
  const size = (font: number) => card.style.setProperty('--game-text-w', `${font / TEXT_SHARE}px`);
  let fits = Math.min(TEXT_FLOOR, width * TEXT_SHARE), cuts = width * TEXT_SHARE;
  size(fits);
  if (over()) {
    card.dataset.grow = '';
    // The live stats' room grows with the face (PlayPreview .card), so settle on a height that holds both.
    for (let step = 0; step < 3 && over(); step++) card.style.setProperty('--game-preview-h', `${text.scrollHeight}px`);
    return;
  }
  // The largest size that fits, to a few hundredths of a px.
  for (let step = 0; step < 6; step++) {
    const middle = (fits + cuts) / 2;
    size(middle);
    if (over()) cuts = middle; else fits = middle;
  }
  size(fits);
}

/** Where the preview docks inside the table, in px from its top left. */
export interface PreviewDock {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  /** Over the decision bar: the face grew past the room above it. */
  readonly above?: boolean;
}

/** A large, readable view of the hovered or focused card, placed by PlayTable
 * at its fixed home. Counters and marks sit in a strip under the
 * image, then the attached cards' names as chips: pointing at a chip shows
 * that card here, and `onHold` keeps the preview open meanwhile. It is not a
 * popover, so host shortcuts keep working on the hovered card. */
export function PlayPreview({ card, dock, alternate, textOnly, effects, offers, onHold, onMeasure }: {
  card: PlayCard;
  dock: PreviewDock;
  /** Show the other face (Shift held). */
  alternate: boolean;
  textOnly: boolean;
  /** The table's ongoing effects: those on the shown card are listed. */
  effects?: readonly PlayEffect[] | undefined;
  /** What choosing the card does now, as the host words it (PlayCandidate.offers). */
  offers?: PlayCandidate['offers'];
  onHold?: ((held: boolean) => void) | undefined;
  /** The frame's rendered height while it shows `card` itself, before paint. */
  onMeasure?: ((height: number) => void) | undefined;
}) {
  const attached = attachmentTree(card);
  const [focus, setFocus] = useState<string | null>(null);
  const current = (focus && attached.find((a) => a.id === focus)) || card;
  const shown = current.face;
  const face = alternate && current.otherFace ? current.otherFace : shown;
  const counters = current.counters ?? [], marks = current.marks ?? [];
  const stats = current.liveStats ?? current.manualStats;
  const on = effects?.filter((effect) => effect.cards?.includes(current.id)) ?? [];
  // Only rules text and a stack object's modes, X and costs (card and core text)
  // show mana as symbols; other facts can carry a player's own name.
  const rules = new Set([...current.rules ?? [], ...current.onStack?.lines ?? []]);
  // A face-down card is the real face for a viewer allowed to see it
  // (CR 708.5), otherwise its back; either way marked, with whatever stats the host states.
  const down = current.faceDown;
  const real = down ? current.hiddenFace : face;
  const facts = (current.facts ?? []).filter((fact) => !(textOnly && real === shown && fact === current.imageFact));
  const frame = useRef<HTMLDivElement>(null), faceBox = useRef<HTMLDivElement>(null);
  // Fitted before the frame is measured, so the dock places its final height,
  // and measured again as the art arrives or fails and the face changes size.
  useLayoutEffect(() => {
    if (faceBox.current) fitText(faceBox.current, dock.width);
    const element = frame.current;
    if (focus || !element) return;
    onMeasure?.(element.offsetHeight);
    const observer = new ResizeObserver(() => onMeasure?.(element.offsetHeight));
    observer.observe(element);
    return () => observer.disconnect();
  });
  return <div className={styles.preview} aria-hidden="true" data-play-popup="" data-above={dock.above || undefined}
    style={{ left: dock.left, top: dock.top, '--game-preview-w': `${dock.width}px` } as CSSProperties}>
    <div ref={frame} className={styles.frame}>
      <div ref={faceBox} className={styles.card} data-tapped={current.tapped || undefined}>
        {real ? <PlayFaceView face={real} textOnly={textOnly || !real.image} className={styles.face} priority="high" />
          : <span className={styles.back} />}
        {down && <span className={styles.downMark}>Face-down</span>}
        {stats && (down || face === shown) && <span className={styles.stats}>{stats}</span>}
      </div>
      {current === card && (offers?.length ?? 0) > 0 && <ul className={styles.offers} data-play-offers="">
        {offers!.map((offer, i) => <li key={i} data-quiet={offer.quiet || undefined}><PlayManaText text={offer.label} /></li>)}
      </ul>}
      {(counters.length > 0 || marks.length > 0) && <div className={styles.state}>
        {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
        {marks.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
      </div>}
      {facts.length > 0 && <ul className={styles.facts}>
        {facts.map((fact, i) => <li key={i}>{rules.has(fact) ? <PlayManaText text={fact} /> : fact}</li>)}
      </ul>}
      {on.length > 0 && <PlayEffectLines effects={on} card={current.id} className={styles.effects} />}
      {current.otherFace && !down && <p className={styles.hint}>{alternate ? `Showing ${face.name}` : `Shift: ${current.otherFace.name}`}</p>}
      {attached.length > 0 && <ul className={styles.attached} aria-label="Attached"
        onPointerEnter={() => onHold?.(true)} onPointerLeave={() => { setFocus(null); onHold?.(false); }}>
        {attached.map((a) => <li key={a.id} className={styles.chip} data-active={focus === a.id || undefined}
          onPointerEnter={() => setFocus(a.id)}>{a.face.name}</li>)}
      </ul>}
    </div>
  </div>;
}
