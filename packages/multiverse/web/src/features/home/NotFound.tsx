import { useState } from "react";
import { useSession } from "../../app/Session.tsx";
import { href } from "../../app/routes.ts";
import { artCredit, creditedArt } from "../../domain/art.ts";
import { ButtonLink, Icon, Toolbar } from "../../ui/index.ts";
import styles from "./NotFound.module.css";

export function NotFound() {
  const { session } = useSession();
  const guest = session.mode === "hosted" && !session.user;
  const [failed, setFailed] = useState<string>();
  const [art] = creditedArt(session.backdrop ? [session.backdrop] : []);
  const showArt = art && art.image_art_crop !== failed;

  return <div className={styles.page} data-guest={guest || undefined}>
    {showArt && <div className={styles.art}>
      <img className={styles.wash} src={art.image_art_crop} alt="" />
      <img className={styles.focus} src={art.image_art_crop} alt="" fetchPriority="high"
        onError={() => setFailed(art.image_art_crop)} />
    </div>}
    <div className={styles.message}>
      <p className={styles.status}>404 <span>Page not found</span></p>
      <h1>Lost in the Multiverse</h1>
      <Toolbar label="Find your way back" className={styles.actions}>
        <ButtonLink variant="primary" icon={<Icon name="home" />} href={href({ page: "home" })}>Go home</ButtonLink>
        {guest ? <ButtonLink variant="ghost" href={href({ page: "browse" })}>Browse decks</ButtonLink>
          : <ButtonLink variant="ghost" href={href({ page: "decks" })}>My decks</ButtonLink>}
      </Toolbar>
    </div>
    {showArt && <span className={styles.credit}>{artCredit(art, false)}</span>}
  </div>;
}
