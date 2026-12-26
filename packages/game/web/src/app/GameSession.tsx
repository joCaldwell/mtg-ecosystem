import type { Company } from '../features/live/company.ts';
import { type ReactNode, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { browserCommandSession, browserReadSession, PROTOCOL_SCHEMA_SHA256, type BundledOpening } from '../session/effects/browser.ts';
import type { ReadSnapshot } from '../session/controller.ts';
import { keepFinal, type FinalGame } from '../session/effects/final-game.ts';
import { LiveSessionTable, type SiteResult } from './LiveSessionTable.tsx';
import type { Recording } from '../presentation/replay.ts';
import { ownOriginImages } from '../presentation/live-printings.ts';
import { TableBar } from '@multiverse/game-ui';
import { LiveBackControl, type LiveBack } from '../features/live/LiveBar.tsx';

export interface GameSessionProps {
  readonly retryAction?: ReactNode;
  readonly gameId: string;
  /** The seat the site says is this player's; a seat file for another is refused. */
  readonly viewer: number;
  /** Obtained by the host's authenticated coordinator. Memory only. */
  readonly bootstrapFile: File;
  /** Optional one-shot wire reads bundled with launch or seat delivery. */
  readonly opening?: BundledOpening;
  /** The hand's card names in the order the viewer had them before the game. */
  readonly startHand?: readonly string[] | undefined;
  readonly headingLevel?: 1 | 2;
  /** The host's word for a paused or finished game; disables input without
   * settling saved commands. */
  readonly stopped?: string | undefined;
  /** Why an interrupted game ended, shown in the table's end bar. */
  readonly endNote?: string | undefined;
  /** The game will not run again: the session stops reading it once it no longer answers. */
  readonly over?: boolean;
  /** It is over, but its host still answers: the session reads on to the end. */
  readonly readable?: boolean;
  /** Another tab held this game until it was over and gone: this one has no table to show. */
  readonly onShutOut?: () => void;
  /** A finished game's result as the site has it, for a table that never got the last views. */
  readonly result?: SiteResult | null | undefined;
  /** The other people of a shared game. */
  readonly company?: Company | undefined;
  /** Host transport for the app-selected same-origin game proxy. */
  readonly requestFetch?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
  /** The product image route. Standalone tables use text faces. */
  readonly cardImages?: string;
  /** Same-origin token printings route; without it tokens stay bare. */
  readonly tokenPrintings?: string;
  /** The product account, keying browser-local preferences such as phase stops. */
  readonly account?: string;
  /** The way out of the game, at the start of the table's bar. */
  readonly back?: LiveBack | undefined;
}
function OwnedGameSession({ retryAction, gameId, viewer, bootstrapFile, opening, headingLevel = 2, stopped, endNote, over = false, readable = false, onShutOut, result, company, requestFetch, cardImages, tokenPrintings, account, back, startHand }: GameSessionProps) {
  const [session] = useState(() => browserCommandSession(PROTOCOL_SCHEMA_SHA256, {
    endpoint: `/api/games/${gameId}/native`, viewer, ...(requestFetch ? { requestFetch } : {}), ...(opening ? { opening } : {}), ...(cardImages ? { cardImages } : {}),
  }));
  const snapshot = useSyncExternalStore(session.subscribe, session.getSnapshot);
  const images = useMemo(() => cardImages ? ownOriginImages(cardImages) : undefined, [cardImages]);
  useEffect(() => { void session.join(bootstrapFile); return () => session.stop(); }, [session, bootstrapFile]);
  useEffect(() => { if (over && !readable) session.gameOver(); }, [session, over, readable]);
  const shutOut = over && !readable && snapshot.connection === 'blocked';
  useEffect(() => { if (shutOut) onShutOut?.(); }, [shutOut]);
  useEffect(() => { if (snapshot.read?.outcome) keepFinal(gameId, account, snapshot); }, [gameId, account, snapshot.read, snapshot.cards]);
  return <LiveSessionTable emptyActions={retryAction} session={session} snapshot={snapshot} headingLevel={headingLevel} stopped={stopped} endNote={endNote} closed={over} result={result} company={company} startHand={startHand} {...(images ? { images } : {})} {...(tokenPrintings ? { tokenPrintings } : {})} {...(requestFetch ? { requestFetch } : {})} {...(account ? { account } : {})} back={back} />;
}
/** Router-free real session, separate from the harness fixtures. An imported
 * bootstrap never selects a proxy target; the host explicitly selects gameId. */
export function GameSession(props: GameSessionProps) {
  return /^[a-f0-9]{1,64}$/.test(props.gameId) ? <OwnedGameSession key={`${props.gameId}:${props.viewer}`} {...props} /> : <>{props.back && <TableBar start={<LiveBackControl back={props.back} />} />}<p role="alert">This game link is invalid. Open the game from Game history on Play.</p></>;
}

/** A finished game's kept final table or archived replay, read-only: input is off and the bar names the winner. */
export function FinalGameTable({ final, recording, initialReplay, stopped, endNote, result, cardImages, tokenPrintings, requestFetch, account, back }: Omit<GameSessionProps, 'gameId' | 'viewer' | 'company' | 'bootstrapFile' | 'opening' | 'retryAction' | 'headingLevel'> & { readonly final: FinalGame; readonly recording?: Recording | undefined; readonly initialReplay?: number | string | undefined }) {
  const [session] = useState(browserReadSession);
  const images = useMemo(() => cardImages ? ownOriginImages(cardImages) : undefined, [cardImages]);
  // The host published this outcome; the table announces the match as ended, not unconnected.
  const snapshot = useMemo((): ReadSnapshot => ({ ...session.getSnapshot(), connection: 'ended', read: final.read, cards: final.cards }), [session, final]);
  return <LiveSessionTable session={session} snapshot={snapshot} headingLevel={2} stopped={stopped ?? 'Game over'} endNote={endNote} result={result} {...(recording ? { savedRecording: recording } : {})} {...(initialReplay !== undefined ? { initialReplay } : {})} {...(images ? { images } : {})} {...(tokenPrintings ? { tokenPrintings } : {})} {...(requestFetch ? { requestFetch } : {})} {...(account ? { account } : {})} back={back} />;
}
