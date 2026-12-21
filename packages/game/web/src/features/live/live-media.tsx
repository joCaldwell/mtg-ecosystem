import { PlayImg, type PlayCard } from '@multiverse/game-ui';
import { decisionImage, type PrintedSource } from '../../presentation/live-printings.ts';
import styles from './LivePlayTable.module.css';

/** A card thumbnail inside a bar button, menu or notice. */
export function livePicture(image: string | null | undefined) {
  return image ? <PlayImg className={styles.thumb} src={image} alt="" referrerPolicy="no-referrer" decoding="async" /> : null;
}

/** A source's image by its object, else by its printed card. */
export function liveThumb(
  cardAt: (id: string) => PlayCard | undefined,
  printed: ReadonlyMap<string, PrintedSource>,
  object: string | null | undefined,
  oracle: string | null | undefined,
) {
  return livePicture(decisionImage(object ? cardAt(object) : undefined, oracle ? printed.get(oracle) : undefined));
}
