import { PlayImg, type PlayCard } from '@multiverse/game-ui';
import { seenFaceDown } from '@multiverse/game-ui/badges';
import { decisionImage, type PrintedSource } from '../../presentation/live-printings.ts';
import styles from './LivePlayTable.module.css';

/** A card thumbnail inside a bar button, menu or notice. */
export function livePicture(image: string | null | undefined) {
  return image ? <PlayImg className={styles.thumb} src={image} alt="" referrerPolicy="no-referrer" decoding="async" /> : null;
}

/** A source's image by its object, a face-down card's only where the viewer may look at it, else by its printed card. */
export function liveThumb(
  cardAt: (id: string) => PlayCard | undefined,
  printed: ReadonlyMap<string, PrintedSource>,
  object: string | null | undefined,
  oracle: string | null | undefined,
) {
  const card = object ? cardAt(object) : undefined, seen = card && seenFaceDown(card);
  return livePicture(seen?.image ?? decisionImage(card, oracle ? printed.get(oracle) : undefined));
}
