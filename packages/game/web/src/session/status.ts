import { seatName } from '../presentation/seat-names.ts';
import type { ReadSnapshot } from './controller.ts';

export function connectionLabel(snapshot: ReadSnapshot): string {
  switch (snapshot.connection) {
    case 'idle': return 'Not connected';
    case 'importing': return 'Checking seat file';
    case 'owning': return 'Acquiring seat ownership';
    case 'blocked': return 'Seat open in another tab';
    case 'locks-unavailable': return 'Browser ownership unavailable';
    case 'authenticating': return snapshot.retry > 0 ? 'Reconnecting' : 'Verifying table identity';
    case 'pending': return 'Waiting for a committed view';
    case 'ready': return `Connected, ${seatName(snapshot.binding?.viewer ?? 0)}`;
    case 'retrying': return snapshot.read ? 'Reconnecting' : `Reconnecting, attempt ${snapshot.retry} of 4`;
    case 'rate-limited': return 'Rate limit or possible contention';
    case 'unavailable': return 'Host temporarily unavailable';
    case 'disconnected': return 'Connection lost';
    case 'unauthorized': return 'Seat authorization rejected';
    case 'incompatible': return 'Incompatible table or presentation';
    case 'invalid-file': return 'Unable to import this seat file';
    case 'ended': return 'Match ended';
  }
}
export function connectionDetail(snapshot: ReadSnapshot): string {
  switch (snapshot.connection) {
    case 'blocked': return 'Close or release the owning tab, then import this seat file again. This tab cannot take over.';
    case 'locks-unavailable': return 'This browser must support Web Locks on the local origin. No host reads have started.';
    case 'invalid-file': return 'Choose the operator’s generated single-seat bootstrap file (up to 4 KiB). The origin must match this client’s configured server.';
    case 'incompatible': return 'The protocol, viewer, match or build did not match this session. Import a compatible file after the operator checks the host.';
    case 'unauthorized': return 'The host did not accept this capability. Ask the local operator for a current single-seat file, then reimport.';
    case 'rate-limited': return 'Automatic retries stopped. This may be rate limiting or another client using the seat; it does not establish which client owns it. Resolve the cause before reimporting.';
    case 'unavailable': return 'The host is unavailable and automatic reads have stopped. The retained view may be stale. Reimport when the host is ready.';
    case 'disconnected': return 'Automatic retries stopped. The retained view may be stale. Check the local host and reimport to reconnect.';
    case 'retrying': return `${snapshot.failure === 'rate-limited' ? 'The host reported HTTP 429.' : snapshot.failure === 'unavailable' ? 'The host is unavailable.' : 'The network request failed.'} Retained observations may be stale; no action is sent.`;
    case 'pending': return 'The host has no committed observation for this seat yet. The session will keep reading.';
    case 'ended': return 'The host published a rules outcome. Read polling has stopped and this tab released ownership.';
    case 'ready': return snapshot.command.phase === 'disabled' ? 'Read-only session. No choices or automatic moves are submitted.' : 'Only explicit opening-hand confirmations can send a choice. Later decisions are unavailable.';
    default: return 'The capability stays in memory. Refreshing or closing this page requires importing the file again.';
  }
}

/** Hosted games obtain their own seat. Never show raw responses or seat credentials. */
export function waitingMessage({ connection, httpStatus, retry }: ReadSnapshot): {
  title: string; detail?: string; busy: boolean; canRetry?: boolean; httpStatus?: number | undefined;
} {
  const failure = (title: string, detail: string, canRetry = true) => ({
    title, detail, canRetry, busy: false, httpStatus,
  });
  switch (connection) {
    case 'blocked': return failure('This game is open in another tab', 'Close the other tab, then try again here.');
    case 'locks-unavailable': return failure('This browser can’t reserve your seat', 'Open the game in a browser that supports Web Locks over HTTPS.', false);
    case 'invalid-file': return failure('Your seat details couldn’t be verified', 'Try again to request a fresh seat for this game.');
    case 'unauthorized': return failure('The server refused access to your seat', 'Check that you’re signed in to the account that started this game, then try again.');
    case 'incompatible':
      if (httpStatus === 404 || httpStatus === 410) return failure('The server couldn’t find this game', 'Go back to Play and check whether the game is still listed in Game history.');
      if (httpStatus) return failure('The server couldn’t open the table', 'Try again. If this keeps happening, check the game server’s status on Play.');
      return failure('The game data doesn’t match this session', 'Refresh the page to load the latest client. If this continues, check that the game server is up to date.');
    case 'rate-limited': return failure('Too many requests to the game server', 'Wait a minute, then try again.');
    case 'unavailable': return failure('The game server is unavailable', 'Check that the server is online, then try again.');
    case 'disconnected': return failure('Lost connection to the game', 'Check your internet connection and the game server, then try again.');
    case 'ended': return { title: 'This game has ended', busy: false };
    case 'retrying': return { title: 'Reconnecting…', detail: `Attempt ${retry} of 4`, busy: true };
    default: return { title: 'Connecting to the game…', busy: true };
  }
}
