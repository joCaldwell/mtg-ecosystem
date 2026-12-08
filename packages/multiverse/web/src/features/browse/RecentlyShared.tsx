// Home's "Recently shared": the newest Public decks (§18.6), for everyone.
// A decoration, so a failed or empty read leaves no section and no error.

import { useEffect, useState } from "react";
import type { PublicDeckTile } from "../../api/client.ts";
import { href } from "../../app/routes.ts";
import { ButtonLink } from "../../ui/index.ts";
import { DeckTiles, publicDecks } from "./DeckTile.tsx";
import styles from "./RecentlyShared.module.css";

export function RecentlyShared() {
  const [decks, setDecks] = useState<PublicDeckTile[]>([]);
  useEffect(() => {
    let live = true;
    publicDecks({ sort: "new", limit: 6 }).then(r => { if (live) setDecks(r.decks); }, () => {});
    return () => { live = false; };
  }, []);
  if (decks.length === 0) return null;
  return <section className={styles.shared} aria-labelledby="home-shared-title">
    <div className={styles.heading}><h2 id="home-shared-title">Recently shared</h2><ButtonLink variant="ghost" href={`${href({ page: "browse" })}?sort=new`}>Browse</ButtonLink></div>
    <DeckTiles decks={decks} />
  </section>;
}
