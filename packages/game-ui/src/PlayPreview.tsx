import { useState, type CSSProperties } from 'react';
import { attachmentTree, type PlayCard } from './play-model.ts';
import { PlayBadgeView, PlayFaceView } from './PlayCard.tsx';
import styles from './PlayPreview.module.css';

/** The preview's widest face, in px (PlayPreview.module.css). */
export const PREVIEW_W = 320;
/** The preview shrinks to this width to stay clear of the card's row before it covers it. */
export const PREVIEW_MIN = 240;
/** Room under the image for one row of attachment chips. */
export const PREVIEW_CHIPS = 40;

/** Where the preview docks inside the table, in px from its top left. */
export interface PreviewDock {
  readonly left: number;
  readonly top: number;
  readonly width: number;
}

/** A large, readable view of the hovered or focused card, placed by PlayTable
 * clear of the card and its row. Counters and marks sit in a strip under the
 * image, then the attached cards' names as chips: pointing at a chip shows
 * that card here, and `onHold` keeps the preview open meanwhile. It is not a
 * popover, so host shortcuts keep working on the hovered card. */
export function PlayPreview({ card, dock, alternate, textOnly, onHold }: {
  card: PlayCard;
  dock: PreviewDock;
  /** Show the other face (Shift held). */
  alternate: boolean;
  textOnly: boolean;
  onHold?: ((held: boolean) => void) | undefined;
}) {
  const attached = attachmentTree(card);
  const [focus, setFocus] = useState<string | null>(null);
  const current = (focus && attached.find((a) => a.id === focus)) || card;
  const shown = current.face;
  const face = alternate && current.otherFace ? current.otherFace : shown;
  const counters = current.counters ?? [], marks = current.marks ?? [];
  const stats = current.liveStats ?? current.manualStats;
  // A face-down card is the real face for a viewer allowed to see it
  // (CR 708.5), otherwise its back; either way marked, with whatever stats the host states.
  const down = current.faceDown;
  const real = down ? current.hiddenFace : face;
  return <div className={styles.preview} aria-hidden="true" data-play-popup=""
    style={{ left: dock.left, top: dock.top, '--game-preview-w': `${dock.width}px` } as CSSProperties}>
    <div className={styles.frame}>
      <div className={styles.card} data-tapped={current.tapped || undefined}>
        {real ? <PlayFaceView face={real} textOnly={textOnly || !real.image} className={styles.face} />
          : <span className={styles.back} />}
        {down && <span className={styles.downMark}>Face-down</span>}
        {stats && (down || face === shown) && <span className={styles.stats}>{stats}</span>}
      </div>
      {(counters.length > 0 || marks.length > 0) && <div className={styles.state}>
        {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
        {marks.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
      </div>}
      {(current.facts?.length ?? 0) > 0 && <ul className={styles.facts}>
        {current.facts!.map((fact) => <li key={fact}>{fact}</li>)}
      </ul>}
      {current.otherFace && !down && <p className={styles.hint}>{alternate ? `Showing ${face.name}` : `Shift: ${current.otherFace.name}`}</p>}
      {attached.length > 0 && <ul className={styles.attached} aria-label="Attached"
        onPointerEnter={() => onHold?.(true)} onPointerLeave={() => { setFocus(null); onHold?.(false); }}>
        {attached.map((a) => <li key={a.id} className={styles.chip} data-active={focus === a.id || undefined}
          onPointerEnter={() => setFocus(a.id)}>{a.face.name}</li>)}
      </ul>}
    </div>
  </div>;
}
