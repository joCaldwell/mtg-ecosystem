import type { CommandSnapshot } from '../../session/command.ts';
import styles from './CommandStatus.module.css';

/** What the choice status says now, or null when it has nothing to say.
 * `table` says only what the table's own controls do not: a refused or
 * uncertain choice, or storage that blocks sending, in a few words. */
export function commandMessage(command: CommandSnapshot, connected: boolean, table = false): string | null {
  // On the table a dropped connection has its own note; the brief re-verify
  // after each move must not leave an empty box behind.
  if (table) return tableLine(command);
  const message = commandLine(command);
  if (message) return message;
  return !connected && command.commandId ? '' : null;
}
function tableLine(command: CommandSnapshot): string | null {
  switch (command.phase) {
    case 'ready': return command.disposition === 'rejected' ? 'Choice refused · choose again' : null;
    // Accepted and pending is the normal path: the table's own busy state says it.
    case 'unresolved': return command.failure === 'transport' ? 'Choice not confirmed' : null;
    case 'awaiting-refresh': return command.disposition === 'rejected' ? 'Choice refused · refreshing' : null;
    case 'blocked': return command.failure === 'binding' ? 'Sending blocked: saved choice is for another table' : 'Sending blocked: browser storage unavailable';
    default: return null;
  }
}
function commandLine(command: CommandSnapshot): string | null {
  switch (command.phase) {
    case 'disabled': return null;
    case 'scanning': return 'Checking for a saved choice before enabling actions.';
    case 'ready': return command.disposition === 'rejected' ? 'The table rejected the previous choice. The view has refreshed. Review and explicitly confirm a new choice.'
      : command.disposition === 'consumed' ? 'The table used your choice. Review the next decision.' : 'Choices are ready. Nothing is sent until you confirm.';
    case 'persisting': return 'Saving your choice safely. Please wait.';
    case 'sending': return 'Sending your saved choice. Further choices are disabled.';
    case 'unresolved': return command.failure === 'transport' ? 'The result is uncertain. Your saved choice is retained; reconnect or retry to check it.'
      : 'Your choice is pending. Waiting for the table to confirm whether it was used.';
    case 'awaiting-refresh': return command.disposition === 'rejected' ? 'The table rejected this choice. Refreshing the view before a new confirmation.' : 'Choice confirmed. Refreshing the table before enabling another choice.';
    case 'blocked': return command.failure === 'binding' ? 'A saved choice belongs to a different table build. Sending is blocked; keep the original seat file and ask the operator to restore that table.'
      : 'Safe choice storage is unavailable or damaged. Sending is blocked. Restore browser storage, then release and reimport your seat file. Saved uncertain choices must be preserved.';
  }
}

/** Status is separate from rules outcomes. Accepted and missing status never
 * imply consumption. No universal undo or local ambiguity-clearing control.
 * `table` shows it as one line of the row above the hand. */
export function CommandStatus({ command, connected, onRetry, table = false }: {
  readonly command: CommandSnapshot; readonly connected: boolean; readonly onRetry: () => void; readonly table?: boolean;
}) {
  const message = commandMessage(command, connected, table);
  if (message === null) return null;
  return <section className={table ? styles.inline : styles.status} aria-label="Choice status">
    {message && <p role="status" aria-live="polite" title={table ? commandLine(command) ?? undefined : undefined}>{message}</p>}
    {command.phase === 'unresolved' && <button type="button" disabled={!connected} onClick={onRetry}>{table ? 'Retry' : 'Check or retry saved choice'}</button>}
    {!connected && command.commandId && !table && <p>Reconnect by reimporting the same seat file. Releasing or refreshing this page does not undo the saved choice.</p>}
  </section>;
}
