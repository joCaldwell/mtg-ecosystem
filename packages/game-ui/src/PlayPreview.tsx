import type { CSSProperties } from 'react';
import { attachmentTree, type PlayCard } from './play-model.ts';
import { PlayBadgeView, PlayFaceView } from './PlayCard.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayPreview.module.css';

/** The preview's widest face, in px (PlayPreview.module.css). */
export const PREVIEW_W = 320;
/** The preview shrinks to this width to stay clear of the card's row before it covers it. */
export const PREVIEW_MIN = 240;
/** The column of attachment thumbnails beside the face, with its gap. */
export const PREVIEW_SIDE = 92;

/** Where the preview docks inside the table, in px from its top left, and
 * which side of the face its attachment thumbnails take. */
export interface PreviewDock {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly thumbs: 'start' | 'end';
}

/** A large, readable view of the hovered or focused card, placed by PlayTable
 * clear of the card and its row. Counters and marks sit in a strip under the
 * image; attached cards show as thumbnails beside it. It is not a popover, so
 * host shortcuts keep working on the hovered card. */
export function PlayPreview({ card, dock, alternate, textOnly }: {
  card: PlayCard;
  dock: PreviewDock;
  /** Show the other face (Shift held). */
  alternate: boolean;
  textOnly: boolean;
}) {
  const shown = card.face;
  const face = alternate && card.otherFace ? card.otherFace : shown;
  const counters = card.counters ?? [], marks = card.marks ?? [], attached = attachmentTree(card);
  const stats = card.liveStats ?? card.manualStats;
  return <div className={styles.preview} aria-hidden="true" data-thumbs={dock.thumbs}
    style={{ left: dock.left, top: dock.top, '--game-preview-w': `${dock.width}px` } as CSSProperties}>
    <div className={styles.frame}>
      {/* A face-down card leads with what every player sees: its back, marked,
          with its 2/2 state. A viewer allowed to see the real face (CR 708.5)
          gets it beside the back. */}
      {card.faceDown ? <div className={styles.down}>
        <div className={styles.card} data-tapped={card.tapped || undefined}>
          <span className={styles.back} />
          <span className={styles.downMark}><PlayIcon name="eye" />{card.face.name}</span>
          {stats && <span className={styles.stats}>{stats}</span>}
        </div>
        {card.hiddenFace && <div className={styles.secret}>
          <span className={styles.card}><PlayFaceView face={card.hiddenFace} textOnly={textOnly || !card.hiddenFace.image} className={styles.face} /></span>
          <span className={styles.secretName}>{card.hiddenFace.name}</span>
        </div>}
      </div> : <div className={styles.card} data-tapped={card.tapped || undefined}>
        <PlayFaceView face={face} textOnly={textOnly || !face.image} className={styles.face} />
        {stats && face === shown && <span className={styles.stats}>{stats}</span>}
      </div>}
      {(counters.length > 0 || marks.length > 0) && <div className={styles.state}>
        {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
        {marks.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
      </div>}
      {card.otherFace && <p className={styles.hint}>{alternate ? `Showing ${face.name}` : `Shift: ${card.otherFace.name}`}</p>}
    </div>
    {attached.length > 0 && <ul className={styles.thumbs} aria-label="Attached">
      {attached.map((a) => <li key={a.id} className={styles.thumb}>
        <span className={styles.thumbCard}><PlayFaceView face={a.face} textOnly={textOnly || !a.face.image} /></span>
        <span className={styles.thumbName}>{a.face.name}</span>
      </li>)}
    </ul>}
  </div>;
}
