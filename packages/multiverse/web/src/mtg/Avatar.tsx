import { artCredit, type CreditedArt } from "../domain/art.ts";
import styles from "./Avatar.module.css";

/** Shared profile circle. Leave the initial behind the image until it loads. */
export function Avatar({ art, name, online }: { art: CreditedArt | null; name?: string; online?: boolean }) {
  return <span className={styles.avatar} data-online={online || undefined} aria-hidden="true" title={art ? artCredit(art, false) : undefined}>
    {name && <span className={styles.letter}>{[...name][0]?.toUpperCase()}</span>}
    {art && <img key={art.image_art_crop} src={art.image_art_crop} alt="" loading="lazy" decoding="async" onError={e => { e.currentTarget.hidden = true; }} />}
  </span>;
}
