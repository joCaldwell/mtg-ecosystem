import { useEffect, useId, useRef, useState } from 'react';
import { float, useOverlayDismiss } from '@multiverse/game-ui';
import styles from './ReportForm.module.css';

/** "Report a problem" on one game, held by the host so that a table that
 * reloads keeps the form and its note. */
export interface LiveReport {
  /** The open form; null while closed. */
  readonly form: { readonly note: string; readonly state: 'edit' | 'sending' | 'failed' | 'sent' } | null;
  /** The most characters the note holds. */
  readonly noteMax: number;
  readonly open: () => void;
  readonly close: () => void;
  readonly write: (note: string) => void;
  readonly send: () => void;
}

/** `tried`: Send was pressed, so the host may hold this report already. */
interface Draft { readonly game: string; readonly id: string; readonly note: string; readonly state: NonNullable<LiveReport['form']>['state']; readonly open: boolean; readonly tried: boolean }

/** One game's report. `post` without a note opens it, which fixes the moment
 * it is about; with one it sends it. A closed form keeps its unsent note, and
 * the moment that note was begun at. */
export function useReport(game: string, noteMax: number, post: (game: string, id: string, note?: string) => Promise<unknown>): LiveReport {
  const [draft, setDraft] = useState<Draft | null>(null);
  const opening = useRef<Promise<unknown>>(Promise.resolve());
  const mine = draft?.game === game ? draft : null;
  const change = (id: string, next: Partial<Draft>) => setDraft((now) => now?.id === id ? { ...now, ...next } : now);
  return {
    form: mine?.open ? { note: mine.note, state: mine.state } : null,
    noteMax,
    open() {
      if (mine && mine.state !== 'sent' && (mine.note.trim() || mine.tried)) return change(mine.id, { open: true, ...(mine.state === 'failed' ? { state: 'edit' } : {}) });
      const id = crypto.randomUUID();
      setDraft({ game, id, note: '', state: 'edit', open: true, tried: false });
      // Not held up by a lost answer: sending reads the moment itself then.
      opening.current = post(game, id).catch(() => {});
    },
    close() { if (mine) change(mine.id, { open: false }); },
    write(note) { if (mine) change(mine.id, { note }); },
    send() {
      if (!mine || mine.state === 'sending' || mine.state === 'sent') return;
      const { id, note } = mine;
      change(id, { state: 'sending', tried: true });
      void opening.current.then(() => post(game, id, note)).then(() => change(id, { state: 'sent' }),
        // Closed meanwhile, it opens again: a report never fails unseen.
        () => change(id, { state: 'failed', open: true }));
    },
  };
}

/** The report's small form, on the table or in a page. It is no popover and no
 * modal dialog, as an open one holds the table's own keys. */
export function ReportForm({ report }: { readonly report: LiveReport }) {
  const root = useRef<HTMLFormElement>(null), field = useRef<HTMLTextAreaElement>(null);
  const id = useId();
  const state = report.form?.state;
  const sent = state === 'sent';
  const shown = !!report.form;
  // Opened by the player: a form that comes back by itself takes no focus.
  useEffect(() => { if (state === 'edit') field.current?.focus({ preventScroll: true }); }, [shown]); // eslint-disable-line react-hooks/exhaustive-deps
  // Focus goes back to the table rather than nowhere, unless it is there already.
  const leave = () => {
    const page = root.current?.ownerDocument;
    if (page && root.current!.contains(page.activeElement)) page.querySelector<HTMLElement>('[data-play-table]')?.focus({ preventScroll: true });
  };
  const close = () => { leave(); report.close(); };
  useEffect(() => { if (sent) leave(); }, [sent]);
  // Escape on the table closes the thanks; while a note is written it stays the table's.
  useOverlayDismiss(root, sent, close, true);
  if (!report.form) return null;
  const title = sent ? 'Report sent' : 'Report a problem', sending = state === 'sending';
  return <form ref={root} className={`${float.surface} ${styles.form}`} role="dialog" aria-label={title}
    onSubmit={(e) => { e.preventDefault(); report.send(); }}
    onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); close(); } }}>
    <div className={float.head}>
      <span className={float.title}>{title}</span>
      <button type="button" className={float.close} aria-label="Close" onClick={close}>×</button>
    </div>
    {!sent && <div className={styles.note}>
      <label htmlFor={`${id}-note`}>What went wrong? <span>(optional)</span></label>
      <textarea ref={field} id={`${id}-note`} className={float.field} maxLength={report.noteMax} readOnly={sending}
        aria-describedby={`${id}-says`} value={report.form.note} onChange={(e) => report.write(e.target.value)} />
    </div>}
    <div className={styles.foot}>
      <p id={`${id}-says`} role="status" data-tone={state === 'failed' ? 'bad' : undefined}>{sent ? 'Thank you. You can keep playing.'
        : state === 'failed' ? 'Not sent. Your note is still here.' : 'Sends your note and this game so far, including every player\'s cards.'}</p>
      {!sent && <button type="submit" className={float.go} aria-disabled={sending || undefined}>{sending ? 'Sending…' : state === 'failed' ? 'Try again' : 'Send'}</button>}
    </div>
  </form>;
}
