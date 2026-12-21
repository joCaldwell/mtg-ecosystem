import { useEffect, useId, useRef } from 'react';
import styles from './ConcedeDialog.module.css';

/** Conceding (CR 104.3a) asks first: Cancel has focus, so Space, Enter and
 * Escape keep playing; only a deliberate press on Concede sends it. It waits
 * open for the host (`busy`) and shows a refusal. */
export function ConcedeDialog({ busy, refused, onConcede, onClose }: { readonly busy: boolean; readonly refused: string | null;
  readonly onConcede: () => void; readonly onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const el = dialog.current;
    if (el && !el.open) el.showModal();
  }, []);
  return <dialog ref={dialog} className={styles.dialog} aria-labelledby={id} onClose={onClose}>
    <h2 id={id} className={styles.title}>Concede this game?</h2>
    <p className={styles.body}>You lose and leave the game. This can't be undone.</p>
    {refused && <p className={styles.refused} role="alert">{refused}</p>}
    <div className={styles.foot}>
      <button type="button" className={styles.cancel} autoFocus onClick={() => dialog.current?.close()}>Keep playing</button>
      <button type="button" className={styles.concede} disabled={busy} aria-busy={busy || undefined} onClick={onConcede}>{busy ? 'Conceding…' : 'Concede'}</button>
    </div>
  </dialog>;
}
