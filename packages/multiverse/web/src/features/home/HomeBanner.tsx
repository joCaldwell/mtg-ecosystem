import { useId, type ReactNode } from "react";
import type { ArtFacts } from "../../domain/art.ts";
import { DeckPlate } from "../../mtg/index.ts";
import styles from "./HomePage.module.css";

/** Home's one plate, whoever is looking: credited art beside the page's
 * heading and what to do next. A deck's identity mats its plate; a backdrop
 * has none, so its credit names the card too. */
export function HomeBanner({ art, identity, title, meta, children }: {
  art: readonly ArtFacts[] | null; identity?: string; title: ReactNode; meta?: ReactNode; children: ReactNode;
}) {
  const id = useId();
  return <section className={`${styles.hero} ${art?.length ? "" : styles.plain}`} aria-labelledby={id}>
    {art?.length ? <DeckPlate cards={art} identity={identity ?? ""} priority="high" named={identity === undefined} /> : null}
    <div className={styles.heroText}>
      <h1 id={id}>{title}</h1>
      {meta && <p className={styles.meta}>{meta}</p>}
      {children}
    </div>
  </section>;
}
