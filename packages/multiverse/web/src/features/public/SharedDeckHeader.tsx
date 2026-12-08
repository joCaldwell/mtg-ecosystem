// A shared deck's header (contract §18.5): the commander's art crop with its
// artist line, the deck's name and owner, and what a reader can do with it.
// The art is the stored Scryfall CDN URL; without a stored artist the
// picture is left out rather than shown uncredited.

import { Fragment, useState, lazy, Suspense, type LazyExoticComponent } from "react";
import type { PublicDeckState } from "../../api/client.ts";
import { href, requestSignIn } from "../../app/routes.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { useSession } from "../../app/Session.tsx";
import { bracketLabel } from "../../domain/power.ts";
import { DECK_CATEGORY_LABELS } from "../../domain/deckCategory.ts";
import { CardRef, ColorIdentity, DeckArt } from "../../mtg/index.ts";
import { Button, Chip, Icon, Toolbar, useToast } from "../../ui/index.ts";
// One import site keeps the public bundle's preload list to one copy.
type Dialogs = typeof import("./SharedDialogs.tsx");
export const dialogs = <K extends keyof Dialogs>(name: K) =>
  lazy(() => import("./SharedDialogs.tsx").then(m => ({ default: m[name] }))) as LazyExoticComponent<Dialogs[K]>;
const CompareSharedDialog = dialogs("CompareSharedDialog");
const ExportSharedDialog = dialogs("ExportSharedDialog");
const ForkSharedDialog = dialogs("ForkSharedDialog");
const SafetyMenu = dialogs("SafetyMenu");
const SuggestDialog = dialogs("SuggestDialog");
import styles from "./SharedDeckHeader.module.css";
import { VISIBILITY_ICON, VISIBILITY_LABEL } from "../../domain/visibility.ts";

type Open = "fork" | "compare" | "export" | "suggest" | null;

export function SharedDeckHeader({ shared, own }: { shared: PublicDeckState; own: boolean }) {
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

  return (
    <DeckArt cards={commanders} identity={deck.color_identity} variant="editor" priority="high">
      <div className={styles.text}>
        <h1 className={styles.title}>{deck.name}</h1>
        <div className={styles.meta}>
          <Chip>{DECK_CATEGORY_LABELS[deck.category]}</Chip>
          {deck.visibility !== "private" && (
            <span className={styles.visibility}>
              <Icon name={VISIBILITY_ICON[deck.visibility]} />
              {VISIBILITY_LABEL[deck.visibility]}
            </span>
          )}
          <ColorIdentity colors={deck.color_identity} />
          <span className={styles.counts}>{deck.views} view{deck.views === 1 ? "" : "s"} · {deck.copies} cop{deck.copies === 1 ? "y" : "ies"}</span>
        </div>
        <p className={styles.byline}>
          {/* A profile exists only while its owner has a public deck (§18.5); an
              unlisted deck cannot know that, so it names the owner without a link. */}
          by {deck.visibility === "public"
            ? <a href={href({ page: "user", handle: deck.owner.handle })}>{deck.owner.display_name}</a>
            : deck.owner.display_name}{" "}
          <span className={styles.handle}>@{deck.owner.handle}</span>
          {deck.parent && (
            <>
              {" · forked from "}
              {deck.parent.slug
                ? <a href={href({ page: "shared", slug: deck.parent.slug })}>{deck.parent.owner_handle}/{deck.parent.name}</a>
                : <>{deck.parent.owner_handle}/{deck.parent.name}</>}
            </>
          )}
        </p>
        <p className={styles.commanders}>
          {commanders.length
            ? commanders.map((c, i) => <Fragment key={c.oracle_id}>{i > 0 && " + "}<CardRef name={c.name} /></Fragment>)
            : "No commander yet"}
          {power.target && <span className={styles.bracket}> · target {bracketLabel(power.target.mapping)}{power.target.mapping.name ? ` ${power.target.mapping.name}` : ""}</span>}
        </p>
        {/* One glass bar over the art, as on the owner's deck; short labels fit a phone. */}
        <Toolbar label="Deck actions" className={styles.actions}>
          {signedIn ? <Button size={size} variant="primary" onClick={() => setOpen("fork")}>Copy to my decks</Button>
            : offerSignIn && <Button size={size} variant="primary" aria-haspopup="dialog" onClick={() => requestSignIn("Sign in to copy this deck")}>Copy to my decks</Button>}
          {/* Only a fellow playgroup member the owner hasn't blocked (§19.1). */}
          {signedIn && deck.can_suggest && <Button size={size} variant="ghost" aria-haspopup="dialog" onClick={() => setOpen("suggest")}>Suggest changes</Button>}
          {signedIn && <Button size={size} variant="ghost" onClick={() => setOpen("compare")}>Compare</Button>}
          <Button size={size} variant="ghost" onClick={() => setOpen("export")}>Export</Button>
          <Button size={size} variant="ghost" icon={<Icon name="link" />} onClick={() => void copyLink()}>Copy link</Button>
          {/* Report and block (§19): a signed-in reader on someone else's hosted deck. */}
          {signedIn && <Suspense fallback={null}><SafetyMenu handle={deck.owner.handle} slug={deck.slug} deckName={deck.name} size={size} /></Suspense>}
        </Toolbar>
      </div>
      <Suspense fallback={null}>
      {open === "export" && <ExportSharedDialog shared={shared} onClose={() => setOpen(null)} />}
      {open === "fork" && <ForkSharedDialog shared={shared} onClose={() => setOpen(null)} />}
      {open === "compare" && <CompareSharedDialog shared={shared} onClose={() => setOpen(null)} />}
      {open === "suggest" && <SuggestDialog shared={shared} onClose={() => setOpen(null)} />}
      </Suspense>
    </DeckArt>
  );
}
