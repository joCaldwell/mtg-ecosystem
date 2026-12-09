import type { CSSProperties } from "react";
import { creditedArt, type ArtFacts } from "../domain/art.ts";
import styles from "./DeckPlate.module.css";

const TINTS: Record<string, string> = { W: "var(--identity-w)", U: "var(--identity-u)", B: "var(--identity-b)", R: "var(--identity-r)", G: "var(--identity-g)" };

/** The identity's colours averaged, as the plate's mat. */
function mat(identity: string): string {
  const tints = [...identity.toUpperCase()].map(c => TINTS[c]).filter((t): t is string => !!t);
  if (!tints.length) return "var(--raised)";
  const average = tints.reduce((avg, tint, i) => `color-mix(in srgb, ${avg} ${(i / (i + 1)) * 100}%, ${tint})`);
  return `color-mix(in srgb, ${average} var(--plate-mat), var(--surface))`;
}

/** Commander art in a mat of the deck's colour identity: never wider than the
 * art_crop itself (no upscaling, no dimming), the artist inset on a glass pill.
 * Partners split the frame. `load` false keeps the frame and defers the
 * download; the frame's size never depends on the image. Decorative: the deck
 * is named beside it, so only the artist is credited unless `named`. */
export function DeckPlate({ cards, identity, load = true, priority, named = false, className }: {
  cards: readonly ArtFacts[] | null | undefined; identity: string;
  load?: boolean; priority?: "auto" | "high"; named?: boolean; className?: string;
}) {
  const art = creditedArt(cards);
  return <div className={`${styles.plate} ${className ?? ""}`} style={{ "--mat": mat(identity) } as CSSProperties}>
    <div className={styles.frame}>{art.map(c => <div className={styles.crop} key={c.oracle_id}>
      {load && <img src={c.image_art_crop} alt="" width="626" height="457" decoding="async" fetchPriority={priority} onError={e => { e.currentTarget.parentElement!.dataset.failed = ""; }} />}
      {load && <span className={styles.credit}><span className="visually-hidden">Art by </span>{named ? `${c.artist}, ${c.name}` : c.artist}</span>}
    </div>)}</div>
  </div>;
}
