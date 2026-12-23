import { useEffect, useState } from 'react';
import { TableAction, TableDecisionBar } from '@multiverse/game-ui';
import { goingOnWords, goOnRefusal, limitWords, type LimitStop, type LimitWords, type RejectionReason } from '../../presentation/limit-stop.ts';
import type { KeptMoment, LiveBack } from './LiveBar.tsx';
import styles from './LivePlayTable.module.css';

/** The going-on words over the room of the ones they replace, so the bar keeps its size. */
const Held = ({ text, over }: { text: string; over: string | undefined }) => over === undefined ? text
  : <span className={styles.standIn} data-hold={over}><span>{text}</span></span>;

/** The bar above the hand while a limit holds the game: what happened, the
 * ways out and, where the host offers it, Go on. Space never presses it. */
export function LimitPause({ stop, running, card, owner, waiting, back, onGoOn }: {
  readonly stop: LimitStop;
  /** The host is already going on past it. */
  readonly running: boolean;
  readonly card: string | null;
  /** Whether this seat decides; otherwise the bar waits for `waiting`. */
  readonly owner: boolean;
  readonly waiting: string;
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
  const words: LimitWords = going && offer ? goingOnWords(stop.limit, offer.next) : paused;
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
    onClick={() => kept ? keep.ask(() => null) : back.rulesOff!()}>
    <span>Switch rules off</span>
    <small>{kept === 'reading' ? 'Reading the kept board' : kept === 'unread' ? 'Couldn’t read the kept board' : kept ? `Keeps ${kept.turn} board, ${kept.phase}` : 'No board kept. Goes back to the one you started from'}</small>
  </TableAction>;
  const held = (part: 'label' | 'prompt' | 'note') => going && offer ? paused[part] : undefined;
  return <TableDecisionBar label={paused.label} layoutKey={`limit:${stop.limit}:${stop.number}:${typeof kept === 'string' ? kept : !!kept}`}
    name={<Held text={words.label} over={held('label')} />} prompt={<Held text={words.prompt} over={held('prompt')} />}
    note={<span role="status"><Held text={note} over={owner ? held('note') : undefined} /></span>}
    commits={owner ? <>
      {back?.end && <TableAction className={styles.ivory} tone={offer || rulesOff ? 'quiet' : 'go'} disabled={going} onClick={back.end}>End game</TableAction>}
      {rulesOff}
      {offer && <TableAction className={styles.ivory} tone="go" busy={going} disabled={going} onClick={goOn}>Go on</TableAction>}
    </> : null} stack />;
}
