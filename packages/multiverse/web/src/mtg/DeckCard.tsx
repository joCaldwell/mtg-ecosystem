import { createContext, useContext, type HTMLAttributes, type ReactNode } from "react";
import { creditedArt, type ArtFacts } from "../domain/art.ts";
import { Icon, Segmented, useLocalStorage, useNearView } from "../ui/index.ts";
import { ColorIdentity } from "./ColorIdentity.tsx";
import { DeckPlate } from "./DeckPlate.tsx";
import styles from "./DeckCard.module.css";

type View = "cover" | "panorama" | "compact" | "plate";
const Layout = /* @__PURE__ */ createContext<View>("plate");

/** Only the layout preference persists. Each library has its own gallery. */
export function useDeckView(page: "decks" | "browse" | "profile") {
  const [mode, setMode] = useLocalStorage(`${page}.view`, raw => raw === "compact" ? "compact" : "gallery", String);
  const view: View = mode === "compact" ? "compact" : page === "browse" ? "panorama" : "cover";
  const switcher = <Segmented className={styles.switcher} label="Deck layout" value={mode} onChange={setMode} options={[
    { value: "gallery", title: "Gallery", label: <><Icon name="grid" /><span className="visually-hidden">Gallery</span></> },
    { value: "compact", title: "Compact", label: <><Icon name="log" /><span className="visually-hidden">Compact</span></> },
  ]} />;
  return { view, switcher };
}

export function DeckGrid({ children, view = "plate" }: { children: ReactNode; view?: View }) {
  return <Layout.Provider value={view}><ul className={styles.grid} data-view={view}>{children}</ul></Layout.Provider>;
}

function GalleryArt({ cards, load, priority }: { cards: readonly ArtFacts[]; load: boolean; priority?: "high" }) {
  const art = creditedArt(cards);
  return <div className={styles.art}>
    {load && art.map(card => <img key={card.oracle_id} src={card.image_art_crop} alt="" decoding="async" fetchPriority={priority}
      onError={event => { event.currentTarget.hidden = true; }} />)}
    {load && art.length > 0 && <span className={styles.credit}><span className="visually-hidden">Art by </span>{art.map(c => c.artist).join(" / ")}</span>}
  </div>;
}

/** A shared deck is already open, so its cover carries the page heading without a link. */
export function DeckCover({ cards, name }: { cards: readonly ArtFacts[]; name: string }) {
  return <header className={styles.cover}>
    <GalleryArt cards={cards} load priority="high" />
    <h1 className={styles.caption}>{name}</h1>
  </header>;
}

/** The name link covers the tile. Commander links, owner and actions stay interactive above it. */
export function DeckCard({ name, href, art, identity, commanders, lineage, actions, children, drag }: {
  name: string; href: string; art: readonly ArtFacts[]; identity: string; commanders: ReactNode;
  drag?: HTMLAttributes<HTMLLIElement>; lineage?: ReactNode; actions?: ReactNode; children?: ReactNode;
}) {
  const [ref, near] = useNearView<HTMLLIElement>();
  const view = useContext(Layout);
  const pips = <ColorIdentity colors={identity} />;
  const title = <h2 className={styles.name}><a className={styles.link} href={href}>{name}</a></h2>;
  const leader = <div className={styles.commander}>{commanders}</div>;
  const fork = lineage && <div className={styles.lineage}>{view !== "plate" && <Icon name="fork" />}{lineage}</div>;
  return <li {...drag} ref={ref} className={view === "cover" ? `${styles.tile} ${styles.cover}` : styles.tile}>
    {view === "plate" ? <>
      <DeckPlate cards={art} identity={identity} load={near} />
      {title}{leader}{fork}
      <div className={styles.meta}>{pips}{children}</div>
    </> : <>
      <GalleryArt cards={art} load={near} />
      <div className={styles.caption}>
        {title}{leader}<span className={styles.identity}>{pips}</span>
      </div>
      <div className={styles.meta}>{children}{fork}</div>
    </>}
    {actions && <div className={styles.actions}>{actions}</div>}
  </li>;
}
