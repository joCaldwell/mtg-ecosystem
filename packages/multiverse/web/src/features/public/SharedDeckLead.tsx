import { PriceLink } from "../deck/index.ts";
// A shared deck's lead (contract §18.5), at the head of the page's side
// column: the cover and deck name, the owner as a
// sentence, the facts in one line, the thesis, and what a reader can do.
// Without a stored artist the picture is left out rather than shown uncredited.

import { useState, lazy, Suspense, type LazyExoticComponent } from "react";
import type { PublicDeckState } from "../../api/client.ts";
import { href } from "../../app/routes.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { useSession } from "../../app/Session.tsx";
import { deckFace } from "../../domain/commander.ts";
import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { wholePrice } from "../../domain/price.ts";
import { priceSource } from "../../domain/readOnlyDeck.ts";
import { ColorIdentity, DeckCover, RichText } from "../../mtg/index.ts";
import { Button, Icon, useToast } from "../../ui/index.ts";
// One import site keeps the public bundle's preload list to one copy.
type Dialogs = typeof import("./SharedDialogs.tsx");
export const dialogs = <K extends keyof Dialogs>(name: K) =>
  lazy(() => import("./SharedDialogs.tsx").then(m => ({ default: m[name] }))) as LazyExoticComponent<Dialogs[K]>;
const CompareSharedDialog = dialogs("CompareSharedDialog");
const ExportSharedDialog = dialogs("ExportSharedDialog");
const ForkSharedDialog = dialogs("ForkSharedDialog");
const SafetyMenu = dialogs("SafetyMenu");
const SuggestDialog = dialogs("SuggestDialog");
import styles from "./SharedDeckLead.module.css";

type Open = "fork" | "compare" | "export" | "suggest" | null;

export function SharedDeckLead({ shared, own }: { shared: PublicDeckState; own: boolean }) {
  const { session } = useSession();
  const { toast } = useToast();
  const [open, setOpen] = useState<Open>(!session.user && location.hash === "#copy" ? "fork" : null);
  const { deck, power } = shared;
  // The owner's own link is a preview of what a reader without an account
  // sees (PublicDeckPage's note says so), so it offers no owner actions.
  const signedIn = !own && (session.mode === "local" || !!session.user);

  const phone = useIsPhone();
  const size = phone ? "touch" : "sm";
  const link = `${location.origin}${href({ page: "shared", slug: deck.slug })}`;

  async function copyLink() {
    try {
      await navigator.clipboard.writeText(link);
      toast("Link copied.");
    } catch {
      toast(`Copy this link: ${link}`);
    }
  }

  const { price, computed } = shared;
  const bracket = power.target?.mapping.bracket;
  const facts = [
    formatOf(deck.format).name,
    `${computed.card_count} card${computed.card_count === 1 ? "" : "s"}`,
    computed.side_count > 0 && `${computed.side_count} sideboard`,
    bracket != null && `bracket ${bracket}`,
  ].filter(Boolean).join(", ");
  const whole = wholePrice(price.total_cents, price.currency);

  return (
    <div className={styles.lead}>
      <DeckCover cards={deckFace(deck, shared.cards)} name={deck.name} />
      <p className={styles.byline}>
        <a href={href({ page: "user", handle: deck.owner.handle })}>{deck.owner.display_name}</a>{"’s deck"}
        {deck.parent && <>, a copy of {deck.parent.slug
          ? <a href={href({ page: "shared", slug: deck.parent.slug })}>{deck.parent.name}</a>
          : deck.parent.name} by {deck.parent.owner_handle}</>}
      </p>
      <p className={styles.facts}>
        <ColorIdentity colors={deck.color_identity} />
        <span>{facts}{computed.chosen ? <>, <PriceLink state={shared} /></> : price.as_of && <>, about <span title={`Every card at its cheapest printing. Prices from ${priceSource(price)}.`}>{whole}</span>{price.unpriced > 0 && ` with ${price.unpriced} unpriced`}</>}
          {deck.copies > 0 && <>, copied {deck.copies === 1 ? "once" : `${deck.copies} times`}</>}</span>
      </p>
      {shared.brief.thesis.trim() && <div className={styles.thesis}><RichText text={shared.brief.thesis} /></div>}
      <div className={styles.actions} role="group" aria-label="Deck actions">
        {!own && <Button size={size} variant="primary" aria-haspopup="dialog" onClick={() => setOpen("fork")}>Copy to my decks</Button>}
        {/* Only a fellow playgroup member the owner hasn't blocked (§19.1). */}
        {signedIn && deck.can_suggest && <Button size={size} aria-haspopup="dialog" onClick={() => setOpen("suggest")}>Suggest changes</Button>}
        {signedIn && <Button size={size} variant="ghost" onClick={() => setOpen("compare")}>Compare</Button>}
        <Button size={size} variant="ghost" onClick={() => setOpen("export")}>Export</Button>
        <Button size={size} variant="ghost" icon={<Icon name="link" />} onClick={() => void copyLink()}>Copy link</Button>
        {/* Report and block (§19): a signed-in reader on someone else's hosted deck. */}
        {signedIn && <Suspense fallback={null}><SafetyMenu handle={deck.owner.handle} slug={deck.slug} deckName={deck.name} size={size} /></Suspense>}
      </div>
      <Suspense fallback={null}>
      {open === "export" && <ExportSharedDialog shared={shared} onClose={() => setOpen(null)} />}
      {open === "fork" && <ForkSharedDialog shared={shared} onClose={() => setOpen(null)} />}
      {open === "compare" && <CompareSharedDialog shared={shared} onClose={() => setOpen(null)} />}
      {open === "suggest" && <SuggestDialog shared={shared} onClose={() => setOpen(null)} />}
      </Suspense>
    </div>
  );
}
