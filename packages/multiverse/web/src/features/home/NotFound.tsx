import { useSession } from "../../app/Session.tsx";
import { href } from "../../app/routes.ts";
import { DeckPlate } from "../../mtg/index.ts";
import { ButtonLink, EmptyState } from "../../ui/index.ts";
import styles from "./NotFound.module.css";

/** An address that is no page: the home art, one line and the way back. */
export function NotFound() {
  const { session } = useSession();
  return <div className={styles.page}>
    <EmptyState heading="h1" title="There is nothing at this address"
      art={session.backdrop ? <DeckPlate cards={[session.backdrop]} identity="" named /> : undefined}
      action={<>
        <ButtonLink variant="primary" href={href({ page: "home" })}>Go home</ButtonLink>
        <ButtonLink variant="ghost" href={href({ page: "decks" })}>My decks</ButtonLink>
      </>} />
  </div>;
}
