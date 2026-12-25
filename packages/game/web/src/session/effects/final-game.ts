import type { ReadSnapshot } from '../controller.ts';

/** A finished game's final committed read and the cards it named, as the session received them. */
export type FinalGame = Pick<ReadSnapshot, 'read' | 'cards'>;
/** This tab's last finished game: its id, then its final table, so a reload can show it. */
const FINAL_ID = 'multiverse-game-final-id', FINAL = 'multiverse-game-final';
/** Keeps `gameId`'s final table for this tab; full or unavailable storage keeps none. */
export function keepFinal(gameId: string, final: FinalGame) {
  try {
    sessionStorage.removeItem(FINAL_ID);
    sessionStorage.setItem(FINAL, JSON.stringify({ read: final.read, cards: final.cards }));
    sessionStorage.setItem(FINAL_ID, gameId);
  } catch { try { sessionStorage.removeItem(FINAL); } catch { /* unavailable: the summary stays */ } }
}
/** `gameId`'s final table if this tab kept one; read once, as the page opens. */
export function loadFinalGame(gameId: string): FinalGame | null {
  try {
    const found = sessionStorage.getItem(FINAL_ID) === gameId ? JSON.parse(sessionStorage.getItem(FINAL) ?? 'null') as FinalGame | null : null;
    // A read from an older build, without today's shape, falls back to the summary.
    return found?.read?.outcome && found.read.match_id && found.read.state?.status && Array.isArray(found.cards) ? found : null;
  } catch { return null; }
}
/** Drops the kept final table when the tab leaves `gameId`. */
export function forgetFinalGame(gameId: string) {
  try { if (sessionStorage.getItem(FINAL_ID) === gameId) { sessionStorage.removeItem(FINAL_ID); sessionStorage.removeItem(FINAL); } } catch { /* nothing kept */ }
}
