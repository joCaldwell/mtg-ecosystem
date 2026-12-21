import { useCallback, useEffect, useRef, useState } from 'react';
import { seatHandle } from '../../presentation/live-printings.ts';

/** Where the game stands for the felt: the turn, its player, whether the
 * viewer is out, the next seat still in after the viewer in turn order, and
 * an ended game's winner (none on a draw). */
export type FeltAt = {
  readonly turn: number;
  readonly active: number;
  readonly viewer: number;
  readonly out: boolean;
  readonly next?: number | undefined;
  readonly ended: boolean;
  readonly winner?: number | undefined;
};

/** A board picked by a chip, a digit key or a decision, and when. */
export type FeltPick = { readonly key: string; readonly seat: string | null };

const feltKey = (at: FeltAt) => `${at.turn}:${at.ended}`;

/** The board the felt shows: null for the viewer's, else a seat's handle. A
 * pick holds for the turn it was made in; the next turn, or the game's end,
 * ends it. Unpicked, an ended game shows its winner's board and a viewer who
 * is out follows the turn's player, or the next seat still in while the
 * turn they left in is still theirs; a draw changes nothing (Josh, 2026-12-14). */
export function shownBoard(pick: FeltPick | null, at: FeltAt): string | null {
  if (pick?.key === feltKey(at)) return pick.seat;
  const seat = at.ended && at.winner !== undefined ? at.winner : at.out ? at.active === at.viewer ? at.next ?? at.viewer : at.active : at.viewer;
  return seat === at.viewer ? null : seatHandle(seat);
}

/** The shown board as table focus (`shownBoard`). `release` drops a pick
 * that still shows `seat`. */
export function useBoardFocus(at: FeltAt) {
  const now = useRef(feltKey(at));
  now.current = feltKey(at);
  const [pick, setPick] = useState<FeltPick | null>(null);
  const setFocus = useCallback((seat: string | null) => setPick({ key: now.current, seat }), []);
  const focus = shownBoard(pick, at);
  const shown = useRef(focus);
  shown.current = focus;
  // The board a borrow will put back; a release of that board cancels it.
  const lent = useRef<{ back: string } | null>(null);
  const release = useCallback((seat: string) => {
    if (lent.current?.back === seat) lent.current = null;
    setPick((was) => was?.seat === seat ? null : was);
  }, []);
  // Shows the viewer's board; the call it returns puts back the board it
  // replaced, unless another was picked since, the turn moved on or that
  // board was released.
  const borrow = useCallback(() => {
    const back = shown.current;
    if (back === null) return () => {};
    const mine = { key: now.current, seat: null };
    const loan = { back };
    lent.current = loan;
    setPick(mine);
    return () => {
      if (lent.current !== loan) return;
      lent.current = null;
      setPick((was) => was === mine ? { key: mine.key, seat: back } : was);
    };
  }, []);
  return { focus, setFocus, release, borrow };
}

type BoardFocus = ReturnType<typeof useBoardFocus>;

/** A decision whose cards all sit on one board shows that board once per
 * decision: `split` for card amounts (undefined when mixed or none, null for
 * the viewer's own), `pick` for candidates on one other seat's board. A pick's
 * board goes back once the decision moves on (`settled`: another seat
 * decides), unless the viewer looked elsewhere. While `own` (a payment, or a
 * pick among the viewer's permanents) the viewer's board shows, and the board
 * viewed before comes back once nothing is `held` (an answer in flight). */
export function useDecisionBoard(identity: string, split: string | null | undefined, pick: string | null | undefined, own: boolean, held: boolean, settled: boolean, { setFocus, release, borrow }: BoardFocus) {
  const ownBack = useRef<(() => void) | null>(null);
  useEffect(() => {
    if (own) ownBack.current ??= borrow();
    else if (ownBack.current && !held) {
      ownBack.current();
      ownBack.current = null;
    }
  }, [own, held, borrow]);
  const splitShown = useRef('');
  useEffect(() => {
    if (split === undefined || splitShown.current === identity) return;
    splitShown.current = identity;
    setFocus(split);
  }, [identity, split, setFocus]);
  const pickOpened = useRef<{ identity: string; board: string } | null>(null);
  useEffect(() => {
    const opened = pickOpened.current;
    if (pick) {
      if (opened?.identity === identity) return;
      pickOpened.current = { identity, board: pick };
      setFocus(pick);
    } else if (opened && split === undefined && (opened.identity !== identity || settled)) {
      pickOpened.current = null;
      release(opened.board);
    }
  }, [identity, pick, split, settled, setFocus, release]);
}
