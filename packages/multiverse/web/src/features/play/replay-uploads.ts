const uploads = new Map<string, Promise<unknown>>();
/** Replays and rounds still on their way to the server, which outlive the table that sent them. */
export function trackUpload(gameId: string, work: Promise<unknown>): void {
  uploads.set(gameId, work);
  const done = () => { if (uploads.get(gameId) === work) uploads.delete(gameId); };
  work.then(done, done);
}
export const replayUpload = (gameId: string) => uploads.get(gameId);
