import type { ReactNode } from "react";
import type { ArtFacts } from "../domain/art.ts";
import { useNearView } from "../ui/index.ts";
import { ColorIdentity } from "./ColorIdentity.tsx";
import { DeckPlate } from "./DeckPlate.tsx";
import styles from "./DeckCard.module.css";

/** A grid of deck tiles: three across, two on a tablet or phone. */
export function DeckGrid({ children }: { children: ReactNode }) {
  return <ul className={styles.grid}>{children}</ul>;
}

/** One deck as every gallery shows it: the plate, the name under it, the
 * commanders, then one quiet line that starts with the identity. Hosts put
 * that line's other facts in `children` (an element with `data-end` sits at
 * the right) and may add owner-only `actions` over the plate. The name's link
 * covers the tile; commander links and actions sit above it. */
export function DeckCard({ name, href, art, identity, commanders, lineage, actions, children }: {
  name: string; href: string; art: readonly ArtFacts[]; identity: string; commanders: ReactNode;
  lineage?: ReactNode; actions?: ReactNode; children?: ReactNode;
}) {
  const [ref, near] = useNearView<HTMLLIElement>();
  return <li ref={ref} className={styles.tile}>
    <DeckPlate cards={art} identity={identity} load={near} />
    <h2 className={styles.name}><a className={styles.link} href={href}>{name}</a></h2>
    <div className={styles.commander}>{commanders}</div>
    {lineage && <div className={styles.lineage}>{lineage}</div>}
    <div className={styles.meta}><ColorIdentity colors={identity} />{children}</div>
    {actions && <div className={styles.actions}>{actions}</div>}
  </li>;
}
