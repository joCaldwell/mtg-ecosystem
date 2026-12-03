import { attachmentTree, type PlayCard } from './play-model.ts';
import { PlayBadgeView, PlayFaceView } from './PlayCard.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayPreview.module.css';

/** The preview's widest face, in px (PlayPreview.module.css). */
export const PREVIEW_W = 320;

/** Where the preview docks inside the table, in px from its top left. */
export interface PreviewDock { readonly left: number; readonly top: number; readonly width: number }

/** A large, readable view of the hovered or focused card, in one docked spot
 * so it never covers the cards around the one it shows. It is not a popover,
 * so host shortcuts keep working on the hovered card. */
export function PlayPreview({ card, dock, alternate, textOnly }: {
  card: PlayCard;
  dock: PreviewDock;
  /** Show the other face (Shift held). */
  alternate: boolean;
  textOnly: boolean;
}) {
  const face = alternate && card.otherFace ? card.otherFace : card.face;
  const counters = card.counters ?? [], marks = card.marks ?? [], attached = attachmentTree(card);
  const stats = card.liveStats ?? card.manualStats;
  return <div className={styles.preview} aria-hidden="true" style={{ left: dock.left, top: dock.top, inlineSize: dock.width }}>
    <div className={styles.card} data-tapped={card.tapped || undefined}>
      <PlayFaceView face={face} textOnly={textOnly || !face.image} className={styles.face} />
      {stats && face === card.face && <span className={styles.stats}>{stats}</span>}
    </div>
    {(counters.length > 0 || marks.length > 0 || attached.length > 0) && <div className={styles.state}>
      {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
      {marks.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
      {attached.map((a) => <span key={a.id} className={styles.attached}><PlayIcon name="link" />{a.face.name}</span>)}
    </div>}
    {card.otherFace && <p className={styles.hint}>{alternate ? `Showing ${face.name}` : `Shift: ${card.otherFace.name}`}</p>}
  </div>;
}
