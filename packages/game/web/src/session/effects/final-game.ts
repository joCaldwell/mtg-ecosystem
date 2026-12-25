import type { ReadSnapshot } from '../controller.ts';

/** A finished game's final committed read and the cards it named, as the session received them. */
export type FinalGame = Pick<ReadSnapshot, 'read' | 'cards'>;
/** This tab's last finished game: whose and which, then its final table, so a reload can show it. */
const FINAL_ID = 'multiverse-game-final-id', FINAL = 'multiverse-game-final';
const idOf = (gameId: string, account: string | undefined) => JSON.stringify([account ?? null, gameId]);
/** Keeps `gameId`'s final table for this tab; full or unavailable storage keeps none. */
export function keepFinal(gameId: string, account: string | undefined, final: FinalGame) {
  try {
    sessionStorage.removeItem(FINAL_ID);
    sessionStorage.setItem(FINAL, JSON.stringify({ read: final.read, cards: final.cards }));
    sessionStorage.setItem(FINAL_ID, idOf(gameId, account));
  } catch { try { sessionStorage.removeItem(FINAL); } catch { /* unavailable: the summary stays */ } }
}
/** `gameId`'s final table if this tab kept one for this account; read once, as the page opens. */
export function loadFinalGame(gameId: string, account: string | undefined): FinalGame | null {
  try {
    const found = sessionStorage.getItem(FINAL_ID) === idOf(gameId, account) ? JSON.parse(sessionStorage.getItem(FINAL) ?? 'null') as FinalGame | null : null;
    // A read from an older build, without today's shape, falls back to the summary.
    return found?.read?.outcome && found.read.match_id && found.read.state?.status && Array.isArray(found.cards) ? found : null;
  } catch { return null; }
}
/** Drops the kept final table when the tab leaves `gameId`. */
export function forgetFinalGame(gameId: string, account: string | undefined) {
  try { if (sessionStorage.getItem(FINAL_ID) === idOf(gameId, account)) { sessionStorage.removeItem(FINAL_ID); sessionStorage.removeItem(FINAL); } } catch { /* nothing kept */ }
}
