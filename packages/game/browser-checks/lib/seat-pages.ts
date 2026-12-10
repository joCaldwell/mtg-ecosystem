import type { StreamPage } from "@multiverse/game-server-sdk";

type Tappable = {
  exposeBinding(name: string, callback: (source: unknown, data: string) => unknown): Promise<unknown>;
  addInitScript(script: (delay: number) => void, delay: number): Promise<unknown>;
};

/** Hands each page a seat's `/events` stream delivers to `onPage`, in order; `delayMs` holds each chunk back to simulate relay distance. */
export async function tapSeatPages(target: Tappable, onPage: (page: StreamPage) => Promise<void> | void, delayMs = 0): Promise<void> {
  // A held stream never completes as a Playwright response, so the page tees its body.
  let chain: Promise<void> = Promise.resolve();
  await target.exposeBinding("__seatPage", (_source, data) => {
    const run = chain.then(() => onPage(JSON.parse(data) as StreamPage));
    chain = run.catch(() => {});
    return run;
  });
  await target.addInitScript((delay: number) => {
    const w = window as unknown as { __seatPage(data: string): Promise<void> };
    const original = window.fetch.bind(window);
    window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
      const response = await original(input, init);
      const url = new URL(typeof input === "string" ? input : input instanceof URL ? input.href : input.url, location.href);
      if (!url.pathname.endsWith("/events") || !response.ok || !response.body) return response;
      const decoder = new TextDecoder();
      let buffer = "";
      const body = response.body.pipeThrough(new TransformStream<Uint8Array, Uint8Array>({
        async transform(chunk, controller) {
          if (delay) await new Promise(done => setTimeout(done, delay));
          buffer += decoder.decode(chunk, { stream: true });
          const events = buffer.split("\n\n");
          buffer = events.pop()!;
          for (const event of events) for (const line of event.split("\n")) if (line.startsWith("data: ")) void w.__seatPage(line.slice(6)).catch(() => {});
          controller.enqueue(chunk);
        },
      }));
      return new Response(body, { status: response.status, statusText: response.statusText, headers: response.headers });
    };
  }, delayMs);
}
