import type { ReactNode } from "react";
import type { DeckSummary, PublicDeckTile } from "../../api/client.ts";
import { href, navigate, requestSignIn } from "../../app/routes.ts";
import { creditedArt, type ArtFacts } from "../../domain/art.ts";
import { ago } from "../../domain/time.ts";
import { ColorIdentity, DeckThumbnail } from "../../mtg/index.ts";
import { Button, ButtonLink, Icon, Menu, Toolbar, ToolbarSeparator } from "../../ui/index.ts";
import styles from "./Showcase.module.css";

export function HomeArt({ cards }: { cards: readonly ArtFacts[] }) {
  const art = creditedArt(cards);
  if (!art.length) return null;
  return <>
    <div className={styles.wall} aria-hidden="true">
      {art.map(card => <img key={card.image_art_crop} alt="" src={card.image_art_crop} fetchPriority="high"
        onError={e => { e.currentTarget.hidden = true; }} />)}
    </div>
    <span className={styles.credit}>Art by {art.map(c => c.artist).join(" / ")}</span>
  </>;
}

type Deck = DeckSummary | PublicDeckTile;

interface OwnerProps {
  selected: DeckSummary;
  folder?: string;
  decks: DeckSummary[];
  onSelect: (id: number) => void;
  stats: { cards: number; power: string; price: string };
  waiting: number;
  onPlaygroup?: () => void;
}

interface VisitorProps {
  selected: PublicDeckTile;
  decks: PublicDeckTile[];
  onSelect: (slug: string) => void;
}

function OwnerActions({ selected: deck, onPlaygroup }: OwnerProps) {
  const deckId = deck.id;
  return <Toolbar label="Deck actions" className={styles.bar}>
    <ButtonLink variant="primary" href={href({ page: "deck", deckId })}>Open deck</ButtonLink>
    <ButtonLink variant="ghost" icon={<Icon name="play" />} href={href({ page: "play", deckId })}>Play</ButtonLink>
    <ButtonLink className={styles.desktop} variant="ghost" href={href({ page: "playtest", deckId })}>Playtest</ButtonLink>
    <ToolbarSeparator />
    {deck.slug && deck.visibility !== "private" && <ButtonLink variant="ghost" aria-label="View shared deck" title="View shared deck"
      href={href({ page: "shared", slug: deck.slug })}><Icon name="globe" /></ButtonLink>}
    <Menu icon="more" label="More actions" align="end" variant="ghost" items={[
      { id: "decks", label: "All decks", onSelect: () => navigate({ page: "decks" }) },
      ...(onPlaygroup ? [{ id: "group", label: "New playgroup", onSelect: onPlaygroup }] : []),
    ]} />
  </Toolbar>;
}

function Pick({ deck, active, onPick, children }: { deck: Deck; active: boolean; onPick: () => void; children: ReactNode }) {
  return <button type="button" className={styles.pick} aria-pressed={active} onClick={onPick}>
    <span className={styles.image}><DeckThumbnail cards={deck.commander_art} className={styles.thumb} /></span>
    <strong>{deck.name}</strong><span>{children}</span>
  </button>;
}

export function HomeShowcase(props: (OwnerProps | VisitorProps) & { onNew: () => void; onImport: () => void }) {
  const deck = props.selected;
  const owner = "stats" in props ? props : null;
  return <div className={styles.home}>
    <HomeArt cards={deck.commander_art} />
    <header className={styles.top}>
      <h1 className="visually-hidden">Home</h1>
      <Toolbar label="Create" className={styles.bar}>
        <Button variant="ghost" icon={<Icon name="import" />} onClick={props.onImport}>Import</Button>
        <Button variant="ghost" icon={<Icon name="plus" />} onClick={props.onNew}>New deck</Button>
      </Toolbar>
    </header>
    <section className={styles.stage} aria-labelledby="featured-title">
      <div className={styles.meta}>
        {"stats" in props ? <>Edited {ago(props.selected.edited_at)}{props.folder && <span className={styles.folder}><Icon name="folder" /> {props.folder}</span>}</> :
          <a href={href({ page: "user", handle: props.selected.owner_handle })}>Shared by {props.selected.owner_handle}</a>}
        {owner && owner.waiting > 0 && <ButtonLink size="sm" variant="glass" className={styles.review}
          href={href({ page: "review", deckId: owner.selected.id })}>
          Review {owner.waiting} {owner.waiting === 1 ? "change" : "changes"}
        </ButtonLink>}
      </div>
      <div aria-live="polite" aria-atomic="true">
        <h2 id="featured-title">{deck.name}</h2>
        <div className={styles.commanders}>{deck.commanders.join(" + ") || "No commander yet"} <ColorIdentity colors={deck.color_identity} /></div>
      </div>
      <div className={styles.actions}>
        {"stats" in props ? <OwnerActions {...props} /> :
          <Toolbar label="Deck actions" className={styles.bar}>
            <ButtonLink variant="primary" href={href({ page: "shared", slug: props.selected.slug })}>View deck</ButtonLink>
            <Button variant="ghost" aria-haspopup="dialog" onClick={() => {
              navigate({ page: "shared", slug: props.selected.slug });
              requestSignIn("Sign in to copy this deck");
            }}>Make a copy</Button>
          </Toolbar>}
        {owner && <dl className={styles.stats}>
          <div><dt>Cards</dt><dd>{owner.stats.cards} / 100</dd></div>
          <div><dt>Power</dt><dd>{owner.stats.power}</dd></div>
          <div><dt>Price</dt><dd>{owner.stats.price}</dd></div>
        </dl>}
      </div>
    </section>
    <div className={styles.heading}>
      <h2>{owner ? "My decks" : "Public decks"}</h2>
      {owner ? <a href={href({ page: "decks" })}>All decks →</a> : <a href={href({ page: "browse" })}>Browse all →</a>}
    </div>
    <div className={styles.picks}>
      {"stats" in props ? props.decks.map(d => <Pick key={d.id} deck={d} active={d.id === props.selected.id}
        onPick={() => props.onSelect(d.id)}>{ago(d.edited_at)}</Pick>) :
        props.decks.map(d => <Pick key={d.slug} deck={d} active={d.slug === props.selected.slug}
          onPick={() => props.onSelect(d.slug)}>{d.owner_handle}</Pick>)}
    </div>
  </div>;
}
