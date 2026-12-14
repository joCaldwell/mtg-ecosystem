import { type ReactNode, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { browserCommandSession, browserReadSession, PROTOCOL_SCHEMA_SHA256, type BundledOpening } from '../session/effects/browser.ts';
import type { ReadSnapshot } from '../session/controller.ts';
import { LiveSessionTable } from './LiveSessionTable.tsx';
import { ownOriginImages } from '../presentation/live-play.ts';
import { TableBar } from '@multiverse/game-ui';
import { LiveBackControl, type LiveBack } from '../features/live/LiveBar.tsx';

export interface GameSessionProps {
  readonly retryAction?: ReactNode;
  readonly gameId: string;
  /** Obtained by the host's authenticated coordinator. Memory only. */
  readonly bootstrapFile: File;
  /** Optional one-shot wire reads bundled with launch or seat delivery. */
  readonly opening?: BundledOpening;
  readonly headingLevel?: 1 | 2;
  /** The host's word for a paused or finished game; disables input without
   * settling saved commands. */
  readonly stopped?: string | undefined;
  /** Host transport for the app-selected same-origin game proxy. */
  readonly requestFetch?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
  /** The product image route. Standalone tables use text faces. */
  readonly cardImages?: string;
  /** Same-origin token printings route; without it tokens stay bare. */
  readonly tokenPrintings?: string;
  /** The product account, keying browser-local preferences such as phase stops. */
  readonly account?: string;
  /** The way out of the game, at the start of the table's bar and in its ⋯ menu. */
  readonly back?: LiveBack | undefined;
}
function OwnedGameSession({ retryAction, gameId, bootstrapFile, opening, headingLevel = 2, stopped, requestFetch, cardImages, tokenPrintings, account, back }: GameSessionProps) {
  const [session] = useState(() => browserCommandSession(PROTOCOL_SCHEMA_SHA256, {
    endpoint: `/api/games/${gameId}/native`, ...(requestFetch ? { requestFetch } : {}), ...(opening ? { opening } : {}), ...(cardImages ? { cardImages } : {}),
  }));
  const snapshot = useSyncExternalStore(session.subscribe, session.getSnapshot);
  const images = useMemo(() => cardImages ? ownOriginImages(cardImages) : undefined, [cardImages]);
  useEffect(() => { void session.join(bootstrapFile); return () => session.stop(); }, [session, bootstrapFile]);
  useEffect(() => { if (snapshot.read?.outcome) keepFinal(gameId, snapshot); }, [gameId, snapshot.read, snapshot.metadata]);
  return <LiveSessionTable emptyActions={retryAction} session={session} snapshot={snapshot} headingLevel={headingLevel} stopped={stopped} {...(images ? { images } : {})} {...(tokenPrintings ? { tokenPrintings } : {})} {...(requestFetch ? { requestFetch } : {})} {...(account ? { account } : {})} back={back} />;
}
/** Router-free real session, separate from the harness fixtures. An imported
 * bootstrap never selects a proxy target; the host explicitly selects gameId. */
export function GameSession(props: GameSessionProps) {
  return /^[a-f0-9]{1,64}$/.test(props.gameId) ? <OwnedGameSession key={props.gameId} {...props} /> : <>{props.back && <TableBar start={<LiveBackControl back={props.back} />} />}<p role="alert">This game link is invalid. Open the game from Saved games on Play.</p></>;
}

/** This tab's last finished game: its id, then its final committed read and
 * printed metadata as the session received them, so a reload can show the table. */
const FINAL_ID = 'multiverse-game-final-id', FINAL = 'multiverse-game-final';
function keepFinal(gameId: string, snapshot: Pick<ReadSnapshot, 'read' | 'metadata'>) {
  try {
    sessionStorage.removeItem(FINAL_ID);
    sessionStorage.setItem(FINAL, JSON.stringify({ read: snapshot.read, metadata: snapshot.metadata }));
    sessionStorage.setItem(FINAL_ID, gameId);
  } catch { try { sessionStorage.removeItem(FINAL); } catch { /* unavailable: the summary stays */ } }
}
/** A finished game's final read and printed metadata, as this tab kept them. */
export type FinalGame = Pick<ReadSnapshot, 'read' | 'metadata'>;
/** `gameId`'s final table if this tab kept one; read once, as the page opens. */
export function loadFinalGame(gameId: string): FinalGame | null {
  try {
    const found = sessionStorage.getItem(FINAL_ID) === gameId ? JSON.parse(sessionStorage.getItem(FINAL) ?? 'null') as FinalGame | null : null;
    return found?.read?.outcome ? found : null;
  } catch { return null; }
}
/** Drops the kept final table when the tab leaves `gameId`. */
export function forgetFinalGame(gameId: string) {
  try { if (sessionStorage.getItem(FINAL_ID) === gameId) { sessionStorage.removeItem(FINAL_ID); sessionStorage.removeItem(FINAL); } } catch { /* nothing kept */ }
}
/** A finished game's kept final table, read-only: input is off and the bar names the winner. */
export function FinalGameTable({ final, stopped, cardImages, tokenPrintings, requestFetch, account, back }: Omit<GameSessionProps, 'gameId' | 'bootstrapFile' | 'opening' | 'retryAction' | 'headingLevel'> & { readonly final: FinalGame }) {
  const [session] = useState(browserReadSession);
  const images = useMemo(() => cardImages ? ownOriginImages(cardImages) : undefined, [cardImages]);
  const snapshot = useMemo((): ReadSnapshot => ({ ...session.getSnapshot(), read: final.read, metadata: final.metadata }), [session, final]);
  return <LiveSessionTable session={session} snapshot={snapshot} headingLevel={2} stopped={stopped ?? 'Game over'} {...(images ? { images } : {})} {...(tokenPrintings ? { tokenPrintings } : {})} {...(requestFetch ? { requestFetch } : {})} {...(account ? { account } : {})} back={back} />;
}
