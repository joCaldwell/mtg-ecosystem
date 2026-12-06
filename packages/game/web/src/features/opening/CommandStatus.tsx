import type { CommandSnapshot } from '../../session/command.ts';
import styles from './CommandStatus.module.css';

/** What the choice status says now, or null when it has nothing to say.
 * `table` drops the plain "choices are ready" line, which the table's own
 * controls already show. */
export function commandMessage(command: CommandSnapshot, connected: boolean, table = false): string | null {
  const message = commandLine(command);
  if (message && !(table && command.phase === 'ready' && !command.disposition)) return message;
  return !connected && command.commandId ? '' : null;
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
    {message && <p role="status" aria-live="polite">{message}</p>}
    {command.phase === 'unresolved' && <button type="button" disabled={!connected} onClick={onRetry}>Check or retry saved choice</button>}
    {!connected && command.commandId && <p>Reconnect by reimporting the same seat file. Releasing or refreshing this page does not undo the saved choice.</p>}
  </section>;
}
