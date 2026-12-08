import type { ReactNode } from "react";
import { artCredit, type ArtFacts, type CreditedArt } from "../../domain/art.ts";
import { DeckThumbnail } from "../../mtg/index.ts";
import styles from "./Playgroups.module.css";

/** A person's face: the commander art of their newest deck the group can
 *  read, credited in its tooltip like the rail's thumbnails. */
export function Avatar({ art, online }: { art: CreditedArt | null; online?: boolean }) {
  return <span className={styles.avatar} data-online={online || undefined} aria-hidden="true" title={art ? artCredit(art, false) : undefined}>
    {art && <img src={art.image_art_crop} alt="" loading="lazy" decoding="async" />}
  </span>;
}

// Must match the server's mention rule (deck-builder/src/playgroups.ts).
const MENTION = /(?<![\w@])@([a-z0-9_-]{3,24})/gi;

/** A post as plain text (§19.3): mentions are emphasised, nothing is a link. */
export function PostBody({ body }: { body: string }) {
  const parts: ReactNode[] = [];
  let at = 0;
  for (const m of body.matchAll(MENTION)) {
    parts.push(body.slice(at, m.index), <span key={m.index} className={styles.mention}>{m[0]}</span>);
    at = m.index + m[0].length;
  }
  parts.push(body.slice(at));
  return <>{parts}</>;
}

export function DeckTile({ href, name, art, meta }: { href: string; name: string; art: readonly ArtFacts[]; meta?: ReactNode }) {
  return <a className={styles.deckLink} href={href}>
    <span className={styles.deckArt}><DeckThumbnail cards={art} /></span>
    <span className={styles.deckName}>{name}</span>
    {meta && <span className={styles.deckMeta}>{meta}</span>}
  </a>;
}
