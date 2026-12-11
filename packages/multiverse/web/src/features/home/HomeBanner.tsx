import type { ReactNode } from "react";
import type { ArtFacts } from "../../domain/art.ts";
import { HomeArt } from "./HomeShowcase.tsx";
import styles from "./Showcase.module.css";

/** Session backdrop for first run or an empty public catalog. */
export function HomeBanner({ art, title, children }: {
  art: readonly ArtFacts[] | null; title: string; children: ReactNode;
}) {
  return <div className={styles.home}>
    <HomeArt cards={art ?? []} />
    <div className={styles.stage}>
      <h1>{title}</h1>
      {children}
    </div>
  </div>;
}
