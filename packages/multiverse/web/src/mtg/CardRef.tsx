import { createContext, useContext, type MouseEvent, type ReactNode } from "react";
import type { CardInfo } from "./CardInfo.ts";
import { useCardHover, useCardInspect } from "./CardHover.tsx";
import styles from "./CardRef.module.css";

type OpenCardReference = (name: string, invoker: HTMLButtonElement) => void;
const OpenCtx = /* @__PURE__ */ createContext<OpenCardReference | null>(null);

/** A screen that can show card details (the deck page) provides this, so a CardRef anywhere under it opens the card. */
export function CardOpenProvider({ onOpen, children }: { onOpen: OpenCardReference; children: ReactNode }) {
  return <OpenCtx.Provider value={onOpen}>{children}</OpenCtx.Provider>;
}

type CardArt = (name: string) => string | undefined;
const ArtCtx = /* @__PURE__ */ createContext<CardArt | null>(null);

/** A screen that has art for the cards it names (the playtest table) provides this, so a CardRef under it shows the art. */
export function CardArtProvider({ art, children }: { art: CardArt; children: ReactNode }) {
  return <ArtCtx.Provider value={art}>{children}</ArtCtx.Provider>;
}

/**
 * A card's name inline in text, with the hover card attached. Clicking calls
 * `onOpen` if given, else the nearest CardOpenProvider, else does nothing.
 * Pass `card` when the caller already has the data, to skip the lookup.
 */
export function CardRef({ name, card, onOpen }: { name: string; card?: CardInfo; onOpen?: (name: string) => void }) {
  const inspect = useCardInspect();
  const hover = useCardHover();
  const fromContext = useContext(OpenCtx);
  const open = onOpen ?? fromContext;
  const art = useContext(ArtCtx)?.(name);
  return (
    <button
      type="button"
      data-card-ref
      className={[styles.ref, open && styles.openable, art && styles.chip].filter(Boolean).join(" ")}
      {...hover(card ?? name)}
      onKeyDown={(e) => { if (e.key === "?") { e.preventDefault(); e.stopPropagation(); inspect(card ?? name); } }}
      onClick={(e: MouseEvent<HTMLButtonElement>) => {
        // A reference inside a clickable row should open the card, not select the row.
        e.stopPropagation();
        if (onOpen) onOpen(name);
        else if (fromContext) fromContext(name, e.currentTarget);
        else inspect(card ?? name);
      }}
    >
      {art && <img src={art} alt="" decoding="async" loading="lazy" />}
      {name}
    </button>
  );
}
