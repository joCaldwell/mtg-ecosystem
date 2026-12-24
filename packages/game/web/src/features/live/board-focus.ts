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

/** A board picked by a chip, a digit key or a decision, and when. `since`:
 * the draft's steps before it opened, for one a decision opened or put back;
 * Esc takes back the steps after them before it closes the board. `aimed`: the
 * viewer opened it to choose a target there. */
export type FeltPick = { readonly key: string; readonly seat: string | null; since?: number | undefined; readonly aimed?: boolean | undefined };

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
  const now = useRef(at);
  now.current = at;
  const [pick, setPick] = useState<FeltPick | null>(null);
  // The pick as it stands, for several changes before the next render.
  const held = useRef(pick);
  const put = useCallback((next: FeltPick | null) => { held.current = next; setPick(next); }, []);
  // The boards the pick asked for now has its choices on.
  const aims = useRef<ReadonlySet<string | null> | null>(null);
  const setFocus = useCallback((seat: string | null) => put({ key: feltKey(now.current), seat, aimed: seat !== null && !!aims.current?.has(seat) }), [put]);
  const doneAiming = useCallback(() => { if (held.current?.aimed) put(null); }, [put]);
  // What each borrow will put back; a release of that board forgets it.
  const loans = useRef(new Set<{ back: FeltPick | null }>());
  const release = useCallback((seat: string) => {
    for (const loan of loans.current) if (loan.back?.seat === seat) loan.back = null;
    if (held.current?.seat === seat) put(null);
  }, [put]);
  // Shows a board, the viewer's for null; the call it returns puts back what
  // it replaced, open since `was`, unless another was picked or the turn moved on.
  const borrow = useCallback((seat: string | null = null, since?: number, was?: number) => {
    if (shownBoard(held.current, now.current) === seat) return () => {};
    const mine = { key: feltKey(now.current), seat, since }, loan = { back: held.current?.aimed && seat === null ? null : held.current };
    if (loan.back && was !== undefined) loan.back.since = was;
    loans.current.add(loan);
    put(mine);
    return () => { if (loans.current.delete(loan) && held.current === mine) put(loan.back); };
  }, [put]);
  return { focus: shownBoard(pick, at), since: pick?.key === feltKey(at) ? pick.since : undefined, setFocus, release, borrow, aims, doneAiming };
}

type BoardFocus = ReturnType<typeof useBoardFocus>;

/** A decision whose cards all sit on one board shows that board once per
 * decision: `split` for card amounts (undefined when mixed or none, null for
 * the viewer's own), `pick` for candidates on one other seat's board. A pick's
 * board goes back once the decision moves on (`settled`: another seat
 * decides), unless the viewer looked elsewhere. While `own` (a payment, or a
 * pick among the viewer's permanents) the viewer's board shows, and the board
 * viewed before comes back once nothing is `held` (an answer in flight).
 * An opponent chosen to pair with something on their own board (`partner`)
 * shows it from that step of the draft on: taking the step back, or the
 * decision moving on, puts back the board before it (open since `shownSince`).
 * A board the viewer opened to choose a target closes once the cast is done
 * (`idle`: priority again, or another seat decides), and choosing attackers
 * (`attack`) starts on the viewer's own. */
export function useDecisionBoard(identity: string, split: string | null | undefined, pick: string | null | undefined, partner: string | null, steps: number, shownSince: number, own: boolean, held: boolean, settled: boolean, idle: boolean, attack: boolean, { setFocus, release, borrow, doneAiming }: BoardFocus) {
  const paired = useRef<{ identity: string; partner: string | null; steps: number; opened: { at: number; back: () => void }[] }>({ identity: '', partner: null, steps: 0, opened: [] });
  useEffect(() => {
    const was = paired.current, same = was.identity === identity && !settled, { opened } = was;
    while (opened.length && (!same || steps < opened.at(-1)!.at)) opened.pop()!.back();
    if (same && partner && partner !== was.partner && steps > was.steps) opened.push({ at: steps, back: borrow(partner, steps - 1, shownSince) });
    paired.current = { identity, partner, steps, opened };
  }, [identity, partner, steps, shownSince, settled, borrow]);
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
  useEffect(() => { if (idle) doneAiming(); }, [idle, doneAiming]);
  // Last, over any board the effects above put back.
  const attackShown = useRef('');
  useEffect(() => {
    if (!attack || attackShown.current === identity) return;
    attackShown.current = identity;
    setFocus(null);
  }, [attack, identity, setFocus]);
}
