// Picks profile art (contract §18.5): a card, then one of its
// printings' credited art. Loaded only when the dialog opens.

import { useEffect, useState } from "react";
import { api, errorWords, type ArtPrinting, type CardData } from "../../api/client.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { CommanderSearch } from "../decks/CommanderSearch.tsx";
import { Button, Dialog, ErrorLine, Loading, Text } from "../../ui/index.ts";
import type { PickedArt } from "./ProfileCard.tsx";
import styles from "./ProfileArtPicker.module.css";

export function ProfileArtPicker({ slot, onPick, onClose }: { slot: "avatar" | "banner"; onPick: (choice: PickedArt) => void; onClose: () => void }) {
  const phone = useIsPhone(), size = phone ? "touch" : "md";
  const [card, setCard] = useState<CardData | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [found, setFound] = useState<{ key: string; printings: ArtPrinting[] | null; error: string | null } | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const key = JSON.stringify([card?.oracle_id ?? null, attempt]);
  const current = found?.key === key ? found : null;
  useEffect(() => {
    if (!card) return;
    let live = true;
    api.printings(card.oracle_id).then(
      r => live && setFound({ key, printings: r.printings, error: null }),
      (e: unknown) => live && setFound({ key, printings: null, error: errorWords(e) }),
    );
    return () => { live = false; };
  }, [card, attempt, key]);
  const pick = current?.printings?.find(p => p.id === chosen);
  return <Dialog title={card ? `Art for ${card.name}` : `Choose ${slot} art`} width="lg" placement={phone ? "sheet" : "center"} onClose={onClose}
    footer={card && <>
      <Button size={size} variant="ghost" onClick={() => { setCard(null); setChosen(null); }}>Another card</Button>
      <Button size={size} variant="primary" disabled={!pick} onClick={() => pick && onPick({
        printing_id: pick.id, art: { oracle_id: pick.oracle_id, name: card.name, image_art_crop: pick.image_art_crop, artist: pick.artist },
      })}>Use this art</Button>
    </>}>
    {!card ? <CommanderSearch anyCard autoFocus label="Search for a card" onPick={setCard} />
      : !current ? <Loading />
      : current.error ? <ErrorLine action={{ label: "Try again", onAction: () => setAttempt(n => n + 1) }}>Couldn't load this card's art. {current.error}</ErrorLine>
      : !current.printings!.length ? <Text tone="muted" as="p">No printing of this card has credited art. Choose another card.</Text>
      : <ul className={styles.grid} data-slot={slot} aria-label="Printings">
            {current.printings!.map(p => <li key={p.id}>
              <button type="button" className={styles.option} aria-pressed={p.id === chosen} onClick={() => setChosen(p.id)}>
                <img src={p.image_art_crop} alt="" loading="lazy" decoding="async" />
                <span className={styles.caption}>Art by {p.artist}<span>{p.set_name}, {p.released_at.slice(0, 4)}</span></span>
              </button>
            </li>)}
          </ul>}
  </Dialog>;
}
