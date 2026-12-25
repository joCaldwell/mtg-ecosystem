import { useEffect, useId, useRef } from 'react';
import styles from './ConcedeDialog.module.css';

/** Conceding (CR 104.3a) asks first: Cancel has focus, so Space, Enter and
 * Escape keep playing; only a deliberate press on Concede sends it. It waits
 * open for the host (`busy`) and shows a refusal. */
export function ConcedeDialog(props: Omit<OutProps, keyof typeof CONCEDE>) { return <OutDialog {...props} {...CONCEDE} />; }
const CONCEDE = { title: 'Concede this game?', body: 'You lose and leave the game. This can\'t be undone.', confirm: 'Concede', sending: 'Conceding…' };

/** Leaving for good, asked the same way. */
export function LeaveDialog(props: Omit<OutProps, 'title' | 'confirm' | 'sending'>) {
  return <OutDialog {...props} title="Leave this game?" confirm="Leave game" sending="Leaving…" />;
}

interface OutProps { readonly title: string; readonly body: string; readonly confirm: string; readonly sending: string;
  readonly busy: boolean; readonly refused: string | null; readonly onConfirm: () => void; readonly onClose: () => void }
function OutDialog({ title, body, confirm, sending, busy, refused, onConfirm, onClose }: OutProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const el = dialog.current;
    if (el && !el.open) el.showModal();
  }, []);
  return <dialog ref={dialog} className={styles.dialog} aria-labelledby={id} onClose={onClose}>
    <h2 id={id} className={styles.title}>{title}</h2>
    <p className={styles.body}>{body}</p>
    {refused && <p className={styles.refused} role="alert">{refused}</p>}
    <div className={styles.foot}>
      <button type="button" className={styles.cancel} autoFocus onClick={() => dialog.current?.close()}>Keep playing</button>
      <button type="button" className={styles.concede} disabled={busy} aria-busy={busy || undefined} onClick={onConfirm}>{busy ? sending : confirm}</button>
    </div>
  </dialog>;
}
