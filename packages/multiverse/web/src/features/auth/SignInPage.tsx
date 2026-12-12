import { useState, type ReactNode } from "react";
import { useQuery } from "../../api/useQuery.ts";
import { BrandMark } from "../../app/BrandMark.tsx";
import { href } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { creditedArt } from "../../domain/art.ts";
import { Icon, IconButton } from "../../ui/index.ts";
import { publicDecks } from "../browse/index.ts";
import styles from "./SignInDialog.module.css";

export function SignInPage({ title, children }: { title: string; children: ReactNode }) {
  const { session } = useSession();
  const { data } = useQuery(() => publicDecks({ sort: "views", limit: 8 }), [], "decks");
  const [selected, select] = useState<string>();
  const [failed, setFailed] = useState<string[]>([]);
  const cards = [...(data?.decks.flatMap(d => creditedArt(d.commander_art)) ?? []),
    ...creditedArt(session.backdrop ? [session.backdrop] : [])];
  const choices = [...new Map(cards.map(c => [c.image_art_crop, c])).values()].filter(c => !failed.includes(c.image_art_crop));
  const index = Math.max(0, choices.findIndex(c => c.image_art_crop === selected));
  const card = choices[index];
  function step(by: number) {
    select(choices[(index + by + choices.length) % choices.length]!.image_art_crop);
  }

  return <main className={styles.page} id="main-content" tabIndex={-1}>
    {card && <img className={styles.art} alt="" key={card.image_art_crop} src={card.image_art_crop} fetchPriority="high"
      onError={() => setFailed(previous => [...previous, card.image_art_crop])} />}
    <a className={styles.brand} href={href({ page: "home" })} aria-label="Multiverse home"><BrandMark />Multiverse</a>
    <div className={styles.panel}>
      <h1 className={styles.heading}>{title}</h1>
      {children}
    </div>
    {card && <div className={styles.credit}>
      <div aria-live="polite" aria-atomic="true"><strong>{card.name}</strong>Art by {card.artist}</div>
      {choices.length > 1 && <div className={styles.controls}>
        <IconButton label="Previous artwork" size="touch" onClick={() => step(-1)}><Icon name="chevronDown" /></IconButton>
        <IconButton label="Next artwork" size="touch" onClick={() => step(1)}><Icon name="chevronDown" /></IconButton>
      </div>}
    </div>}
  </main>;
}
