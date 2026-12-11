import type { PublicDeckTile } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { href } from "../../app/routes.ts";
import { DeckThumbnail } from "../../mtg/index.ts";
import { publicDecks } from "../browse/index.ts";
import styles from "./Showcase.module.css";

export function RecentlyShared({ exclude = [] }: { exclude?: PublicDeckTile[] }) {
  const { data } = useQuery(() => publicDecks({ sort: "new", limit: 3 + exclude.length }), [exclude.length], "decks");
  const shown = data?.decks.filter(d => !exclude.some(e => e.slug === d.slug)).slice(0, 3);
  if (!shown?.length) return null;
  return <section className={styles.shared} aria-labelledby="home-shared-title">
    <div className={styles.heading}>
      <h2 id="home-shared-title">Recently shared</h2>
      <a href={`${href({ page: "browse" })}?sort=new`}>Browse all →</a>
    </div>
    <div className={styles.rows}>{shown.map(d => <a key={d.slug} href={href({ page: "shared", slug: d.slug })}>
      <DeckThumbnail cards={d.commander_art} className={styles.mini} />
      <span><strong>{d.name}</strong>{d.owner_handle}</span>
    </a>)}</div>
  </section>;
}
