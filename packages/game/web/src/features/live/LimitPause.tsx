import { useEffect, useState, type ReactNode } from 'react';
import { TableAction, TableDecisionBar } from '@multiverse/game-ui';
import { goingOnWords, goOnRefusal, limitWords, type LimitStop, type LimitWords, type RejectionReason } from '../../presentation/limit-stop.ts';
import type { KeptMoment, LiveBack } from './LiveBar.tsx';
import styles from './LivePlayTable.module.css';

/** Words over the room of all that can show there, so the bar keeps its size as they change. */
export const Held = ({ text, room }: { text: string; room: readonly string[] }) => <span className={styles.standIn}><span>{text}</span>
  {room.map((words) => <span key={words} data-hold={words} aria-hidden="true" />)}</span>;
const NONE_KEPT = 'No board kept. Goes back to the one you started from';

/** The bar above the hand while a limit holds the game: what happened, the
 * ways out and, where the host offers it, Go on. Space never presses it. */
export function LimitPause({ stop, running, card, owner, waiting, passFor, back, onGoOn }: {
  readonly stop: LimitStop;
  /** The host is already going on past it. */
  readonly running: boolean;
  readonly card: string | null;
  /** Whether this seat decides; otherwise the bar waits for `waiting`. */
  readonly owner: boolean;
  readonly waiting: string;
  /** The way on when that person is away. */
  readonly passFor?: ReactNode;
  readonly back: LiveBack | undefined;
  /** Null once the host took it, else why not in `goOnRefusal`'s terms. */
  readonly onGoOn: (to: number) => Promise<{ readonly refused: RejectionReason | null } | null>;
}) {
  // One press belongs to the stop it answered: a new stop asks afresh.
  const [sent, setSent] = useState<{ readonly stop: LimitStop; readonly refused?: string } | null>(null);
  const mine = sent?.stop === stop ? sent : null;
  const going = running || (!!mine && mine.refused === undefined);
  const offer = stop.go_on;
  const paused = limitWords(stop, card);
  const onward = offer && goingOnWords(stop.limit, offer);
  const words: LimitWords = going && onward || paused;
  // It counts while it works, so a long wait doesn't look like a stuck game.
  const [since, setSince] = useState(0);
  useEffect(() => {
    setSince(0);
    if (!going) return;
    const timer = setInterval(() => setSince((s) => s + 1), 1000);
    return () => clearInterval(timer);
  }, [stop, going]);
  const note = !owner ? `Waiting for ${waiting}.` : !going && mine?.refused || words.note;
  const goOn = () => {
    if (going || !offer) return;
    setSent({ stop });
    void onGoOn(offer.to).then((answer) => { if (answer) setSent({ stop, refused: goOnRefusal(answer.refused) }); });
  };
  // A playtest's table: the board kept for it, once read.
  const keep = owner ? back?.keepBoard : undefined, read = keep?.kept;
  const [kept, setKept] = useState<KeptMoment | null | 'reading' | 'unread'>('reading');
  useEffect(() => {
    if (!read || running) return;
    let open = true, again: ReturnType<typeof setTimeout> | undefined;
    // The site learns of the stop a moment after this table does.
    const load = (tries: number): unknown => read().then((moment) => { if (open) setKept(moment); },
      () => { if (open) { if (tries) again = setTimeout(() => load(tries - 1), 1000); else setKept('unread'); } });
    load(4);
    return () => { open = false; clearTimeout(again); };
  }, [stop, running, !read]); // eslint-disable-line react-hooks/exhaustive-deps
  const rulesOff = keep && back?.rulesOff && <TableAction className={`${styles.twoLines} ${styles.ivory}`} tone={offer ? 'quiet' : 'go'} disabled={going || kept === 'reading'}
    onClick={() => kept ? keep.ask() : back.rulesOff!()}>
    <span>Switch rules off</span>
    <small><Held room={[NONE_KEPT]} text={kept === 'reading' ? 'Reading the kept board' : kept === 'unread' ? 'Couldn’t read the kept board' : kept ? `Keeps ${kept.turn} board, ${kept.phase}` : NONE_KEPT} /></small>
  </TableAction>;
  const room = (part: 'label' | 'prompt' | 'note') => onward ? [paused[part], onward[part]] : [paused[part]];
  return <TableDecisionBar label={paused.label} layoutKey={`limit:${stop.limit}:${stop.number}:${owner}:${!!passFor}:${typeof kept === 'string' ? kept : !!kept}`}
    name={<Held text={words.label} room={room('label')} />} prompt={<Held text={words.prompt} room={room('prompt')} />}
    note={<><span role="status"><Held text={note} room={owner ? room('note') : []} /></span>{onward && <span className={styles.elapsed} data-on={(going && since > 0) || undefined} aria-hidden="true">Working · {since} s</span>}</>}
    commits={owner ? <>
      {back?.end && <TableAction className={styles.ivory} tone={offer || rulesOff ? 'quiet' : 'go'} disabled={going} onClick={back.end}>End game</TableAction>}
      {rulesOff}
      {offer && <TableAction className={styles.ivory} tone="go" busy={going} disabled={going} onClick={goOn}>Go on</TableAction>}
    </> : passFor} stack />;
}
