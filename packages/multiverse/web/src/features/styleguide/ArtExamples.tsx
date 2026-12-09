import styles from "./ArtExamples.module.css";
import { useSession } from "../../app/Session.tsx";
import type { ArtFacts } from "../../domain/art.ts";
import { DeckArt, DeckPlate, DeckThumbnail } from "../../mtg/index.ts";
import { Section, Stack, Text } from "../../ui/index.ts";

// Fixed examples, so the reference looks the same for every viewer. These are
// stored bulk facts copied from the cards table (checked 2026-10-26), not
// typed from memory; the backdrop is the session's own visit choice.
const AKIRI: ArtFacts = { oracle_id: "3e0a0276-b640-41c7-95bd-ba3067f5c911", name: "Akiri, Line-Slinger", artist: "David Gaillet",
  image_art_crop: "https://cards.scryfall.io/art_crop/front/3/b/3b951e0c-a4dd-4a20-87c6-eaa947e33aa4.jpg?1783937085" };
const ALENA: ArtFacts = { oracle_id: "ca349ba9-b5ea-48e6-a617-c9b7f2708853", name: "Alena, Kessig Trapper", artist: "Zoltan Boros",
  image_art_crop: "https://cards.scryfall.io/art_crop/front/9/0/90c51949-b1ef-4c6e-98b0-4fb33a81db24.jpg?1783928824" };
const RUNE_TAIL: ArtFacts = { oracle_id: "710f1f8a-e5f7-4889-9f12-2611f42d5c73", name: "Rune-Tail, Kitsune Ascendant // Rune-Tail's Essence", artist: "Randy Gallegos",
  image_art_crop: "https://cards.scryfall.io/art_crop/front/4/2/42ba0e13-d20f-47f9-9c86-2b0b13c39ada.jpg?1783944168" };
const PAIR = [AKIRI, ALENA];

function Example({ label, children }: { label: string; children: string }) {
  return <div className={styles.body}><Text weight="medium">{label}</Text><Text as="p" tone="muted" size="sm">{children}</Text></div>;
}

export function ArtExamples() {
  const { session } = useSession();
  return <Section title="Deck art"><Stack gap={6}>
    <Text>Real Scryfall crops, each credited inside its own crop. Frames reserve their space before images load.</Text>
    <div className={styles.grid}>
      <figure className={styles.plate}><DeckPlate cards={[AKIRI]} identity="W" /><Example label="Plate, single">Deck tiles and the public deck page. The art keeps its own size inside a mat tinted by the deck's colours; the commander is named beside it, so the credit is the artist alone.</Example></figure>
      <figure className={styles.plate}><DeckPlate cards={PAIR} identity="WR" /><Example label="Plate, partners">Two crops share the plate, one credit in each.</Example></figure>
      <figure className={styles.plate}><DeckPlate cards={[RUNE_TAIL]} identity="W" /><Example label="Plate, double-faced">Credited by its front face.</Example></figure>
      <figure className={styles.plate}><DeckPlate cards={[]} identity="" /><Example label="No commander">An empty plate keeps the tile's shape.</Example></figure>
      <figure className={styles.plate}><DeckPlate cards={[{ ...AKIRI, artist: null }]} identity="W" /><Example label="Unknown artist">Uncredited art is never drawn.</Example></figure>
      <DeckArt cards={[ALENA]} identity="G"><Example label="Strip">First run and not found: a band of art over a short note.</Example></DeckArt>
    </div>
    <DeckArt cards={PAIR} variant="editor" identity="WR"><Example label="Editor">The deck editor. Commander art fades into the title's black canvas.</Example></DeckArt>
    <DeckArt cards={PAIR} variant="banner" identity="WR"><Example label="Banner">Phone deck header.</Example></DeckArt>
    <DeckArt cards={session.backdrop ? [session.backdrop] : [ALENA]} variant="backdrop"><Example label="Backdrop">Sign-in and first run. No card is named nearby, so the credit names it.</Example></DeckArt>
    <div className={styles.thumbs}>
      <DeckThumbnail cards={[AKIRI]} className={styles.dim} /><Text size="sm" tone="muted">Rail thumbnail, dimmed</Text>
      <DeckThumbnail cards={PAIR} /><Text size="sm" tone="muted">Current or hovered; partners split it. Decorative, credit in the tooltip.</Text>
    </div>
    <Text size="xs" tone="muted">Editor headers, banners, showcases and backdrops load first; roster and rail art loads as it nears view.</Text>
  </Stack></Section>;
}
