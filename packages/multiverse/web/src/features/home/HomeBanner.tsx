import { useId, type ReactNode } from "react";
import type { ArtFacts } from "../../domain/art.ts";
import { DeckArt } from "../../mtg/index.ts";
import { Eyebrow } from "../../ui/index.ts";
import styles from "./HomePage.module.css";

/** Home's one art banner, whoever is looking: credited art, a heading and what to do next. */
export function HomeBanner({ art, identity, eyebrow, title, meta, children }: {
  art: readonly ArtFacts[] | null; identity?: string; eyebrow?: string; title: ReactNode; meta?: ReactNode; children: ReactNode;
}) {
  const id = useId();
  return <section className={styles.banner} aria-labelledby={id}>
    <DeckArt cards={art} identity={identity} variant="feature" priority="high">
      <div className={styles.bannerContent}>
        {eyebrow && <Eyebrow>{eyebrow}</Eyebrow>}
        <h2 id={id}>{title}</h2>
        {meta && <p className={styles.meta}>{meta}</p>}
        {children}
      </div>
    </DeckArt>
  </section>;
}
