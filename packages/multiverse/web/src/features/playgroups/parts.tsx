import type { ReactNode } from "react";
import type { ArtFacts } from "../../domain/art.ts";
import { DeckThumbnail } from "../../mtg/index.ts";
import styles from "./Playgroups.module.css";

export function DeckTile({ href, name, art, meta }: { href: string; name: string; art: readonly ArtFacts[]; meta?: ReactNode }) {
  return <a className={styles.deckLink} href={href}>
    <span className={styles.deckArt}><DeckThumbnail cards={art} /></span>
    <span className={styles.deckName}>{name}</span>
    {meta && <span className={styles.deckMeta}>{meta}</span>}
  </a>;
}
