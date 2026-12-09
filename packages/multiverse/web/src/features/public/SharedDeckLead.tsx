// A shared deck's lead (contract §18.5), at the head of the page's side
// column: the commander's art as a plate, the deck's name and owner as a
// sentence, the facts in one line, the thesis, and what a reader can do.
// Without a stored artist the picture is left out rather than shown uncredited.

import { useState, lazy, Suspense, type LazyExoticComponent } from "react";
import type { PublicDeckState } from "../../api/client.ts";
import { href, requestSignIn } from "../../app/routes.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { useSession } from "../../app/Session.tsx";
import { priceSource } from "../../domain/readOnlyDeck.ts";
import { ColorIdentity, DeckPlate, RichText } from "../../mtg/index.ts";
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
  const [open, setOpen] = useState<Open>(null);
  const { deck, power } = shared;
  // The owner's own link is a preview of what a reader without an account
  // sees (PublicDeckPage's note says so), so it offers no owner actions.
  const signedIn = !own && (session.mode === "local" || !!session.user);
  // Local mode has no sign-in to offer.
  const offerSignIn = !signedIn && session.mode !== "local";
  const phone = useIsPhone();
  const size = phone ? "touch" : "sm";
  const commanders = shared.cards.filter((c) => c.role === "commander" && !c.maybe);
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
    `${computed.card_count} card${computed.card_count === 1 ? "" : "s"}`,
    bracket != null && `bracket ${bracket}`,
  ].filter(Boolean).join(", ");
  const whole = `${price.currency === "EUR" ? "€" : "$"}${Math.round(price.total_cents / 100).toLocaleString("en-US")}`;

  return (
    <div className={styles.lead}>
      <DeckPlate cards={commanders} identity={deck.color_identity} priority="high" />
      <h1 className={styles.title}>{deck.name}</h1>
      <p className={styles.byline}>
        <a href={href({ page: "user", handle: deck.owner.handle })}>{deck.owner.display_name}</a>{"’s deck"}
        {deck.parent && <>, a copy of {deck.parent.slug
          ? <a href={href({ page: "shared", slug: deck.parent.slug })}>{deck.parent.name}</a>
          : deck.parent.name} by {deck.parent.owner_handle}</>}
      </p>
      <p className={styles.facts}>
        <ColorIdentity colors={deck.color_identity} />
        <span>{facts}{price.as_of && <>, about <span title={`Every card at its cheapest printing. Prices from ${priceSource(price)}.`}>{whole}</span>{price.unpriced > 0 && ` with ${price.unpriced} unpriced`}</>}
          {deck.copies > 0 && <>, copied {deck.copies === 1 ? "once" : `${deck.copies} times`}</>}</span>
      </p>
      {shared.brief.thesis.trim() && <div className={styles.thesis}><RichText text={shared.brief.thesis} /></div>}
      <div className={styles.actions} role="group" aria-label="Deck actions">
        {signedIn ? <Button size={size} variant="primary" onClick={() => setOpen("fork")}>Copy to my decks</Button>
          : offerSignIn && <Button size={size} variant="primary" aria-haspopup="dialog" onClick={() => requestSignIn("Sign in to copy this deck")}>Copy to my decks</Button>}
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
