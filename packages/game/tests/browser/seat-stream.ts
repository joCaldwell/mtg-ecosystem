import type { Route } from '@playwright/test';
import type { StreamPage } from '@multiverse/game-server-sdk';

/** Answers a seat stream request: holds it until `entries()` has news past its cursor, then sends them as one event. */
export async function fulfillStream(route: Route, entries: () => StreamPage['entries'] = () => []): Promise<void> {
  const after = BigInt(new URL(route.request().url()).searchParams.get('after') ?? '0');
  const page = route.request().frame().page();
  for (;;) {
    const news = entries().filter(item => BigInt(item.cursor) > after);
    if (news.length) {
      const body = `data: ${JSON.stringify({ protocol_version: 2, entries: news, next: news.at(-1)!.cursor, has_more: false })}\n\n`;
      return route.fulfill({ contentType: 'text/event-stream', body }).catch(() => {});
    }
    if (page.isClosed()) return;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
}
