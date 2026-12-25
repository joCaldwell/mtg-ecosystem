// Per-document in-memory cache of the signed-in owner's picked deck card art.
// Uses the existing own-origin `/api/card-images/private/grid/...` route
// (`Cache-Control: no-store`, no browser disk cache, no service worker;
// docs/game-client.md). Keeping strong references to decoded Image elements in
// JS memory lets newly mounted table cards hit Blink's MemoryCache with zero
// network delay across `/play` -> `/play/games/:id` -> `Back to Play`, and
// drops completely on sign-out or account change.
import { api, type DeckCard } from "../api/client.ts";

const UUID = "[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}";
const PRIVATE_GRID = new RegExp(`^/api/card-images/private/grid/(?:front|back)/${UUID}@\\d{1,12}$`);
/** An own deck by its id, or a precon by its own. */
export type WarmDeck = number | `precon:${number}`;
const MAX_CACHED_IMAGES = 150;
const MAX_DECK_URL_ENTRIES = 16;
const MAX_CONCURRENCY = 4;
const MAX_CONSECUTIVE_ERRORS = 3;

type PicturedCard = Pick<DeckCard, "role" | "quantity" | "image_normal"> & Partial<Pick<DeckCard, "maybe">>;
export interface DeckPrefetchPlan {
  readonly commanders: readonly string[];
  readonly cards: readonly string[];
}

/** Pick own-origin main-deck grid URLs to warm: commanders first, then high-quantity
 * cards (e.g. basic lands cover ~30% of draws in 1–2 requests), deduplicated. */
export function selectDeckPrefetchUrls(cards: ReadonlyArray<PicturedCard>): DeckPrefetchPlan {
  const commanders: string[] = [];
  const seen = new Set<string>();
  for (const card of cards) {
    if (card.maybe || card.role !== "commander" || !card.image_normal || !PRIVATE_GRID.test(card.image_normal) || seen.has(card.image_normal)) continue;
    seen.add(card.image_normal);
    commanders.push(card.image_normal);
  }
  const rest = cards
    .filter((card): card is PicturedCard & { image_normal: string } =>
      !card.maybe && card.role !== "commander" && !!card.image_normal && PRIVATE_GRID.test(card.image_normal))
    .slice()
    .sort((a, b) => b.quantity - a.quantity);
  const main: string[] = [];
  for (const card of rest) {
    if (seen.has(card.image_normal)) continue;
    seen.add(card.image_normal);
    main.push(card.image_normal);
  }
  return { commanders, cards: main };
}

export interface PrefetchImageHandle {
  referrerPolicy: string;
  decoding: string;
  fetchPriority: string;
  src: string;
  readonly naturalWidth: number;
  onload: (() => void) | null;
  onerror: (() => void) | null;
  decode?: () => Promise<void>;
  removeAttribute?: (name: string) => void;
}

export interface DeckImageCacheDeps {
  loadDeck(deckId: WarmDeck, signal: AbortSignal): Promise<{ deck?: { revision: number }; cards: ReadonlyArray<PicturedCard> }>;
  createImage(): PrefetchImageHandle | null;
  maxImages?: number;
  concurrency?: number;
}

export function createDeckImageCache(deps: DeckImageCacheDeps) {
  const maxImages = deps.maxImages ?? MAX_CACHED_IMAGES;
  const concurrency = deps.concurrency ?? MAX_CONCURRENCY;
  const images = new Map<string, PrefetchImageHandle>();
  const deckPlans = new Map<WarmDeck, { revision: number; plan: DeckPrefetchPlan }>();
  const inflightUrls = new Set<string>();
  let generation = 0;
  let pauseCount = 0;
  let activeRun: {
    readonly gen: number;
    readonly deckId: WarmDeck;
    revision: number | undefined;
    readonly queue: Array<{ url: string; priority: "high" | "low" }>;
    readonly inflight: Map<string, PrefetchImageHandle>;
    readonly abort: AbortController;
    active: number;
    errors: number;
    cancelled: boolean;
  } | null = null;

  function touchImage(url: string, img: PrefetchImageHandle): void {
    images.delete(url);
    images.set(url, img);
    while (images.size > maxImages) {
      const oldest = images.keys().next().value;
      if (oldest === undefined) break;
      images.delete(oldest);
    }
  }

  function pump(run: NonNullable<typeof activeRun>): void {
    while (pauseCount === 0 && !run.cancelled && run.gen === generation && run.active < concurrency && run.queue.length > 0) {
      const next = run.queue.shift()!;
      if (images.has(next.url)) {
        touchImage(next.url, images.get(next.url)!);
        continue;
      }
      if (inflightUrls.has(next.url)) continue;
      const img = deps.createImage();
      if (!img) { run.cancelled = true; return; }
      run.active++;
      run.inflight.set(next.url, img);
      inflightUrls.add(next.url);
      const runGen = run.gen;
      const finish = (ok: boolean) => {
        img.onload = null;
        img.onerror = null;
        run.inflight.delete(next.url);
        inflightUrls.delete(next.url);
        run.active = Math.max(0, run.active - 1);
        if (run.cancelled || runGen !== generation) return;
        if (ok && img.naturalWidth > 0) {
          run.errors = 0;
          touchImage(next.url, img);
          if (typeof img.decode === "function") void img.decode().catch(() => {});
        } else if (!ok) {
          run.errors++;
          if (run.errors >= MAX_CONSECUTIVE_ERRORS) run.cancelled = true;
        }
        pump(run);
      };
      img.referrerPolicy = "no-referrer";
      img.decoding = "async";
      img.fetchPriority = next.priority;
      img.onload = () => finish(true);
      img.onerror = () => finish(false);
      img.src = next.url;
    }
  }

  function cancelRun(run: typeof activeRun): void {
    if (!run) return;
    run.cancelled = true;
    run.queue.length = 0;
    run.abort.abort();
    for (const [url, img] of run.inflight) {
      img.onload = null;
      img.onerror = null;
      if (typeof img.removeAttribute === "function") img.removeAttribute("src");
      else img.src = "";
      inflightUrls.delete(url);
    }
    run.inflight.clear();
    run.active = 0;
    if (activeRun === run) activeRun = null;
  }

  function prefetchDeck(deckId: WarmDeck, revision?: number): () => void {
    // Keep an already-active run for the same deck & revision intact so loading
    // the deck summary list (which supplies `revision`) never aborts an
    // already-started `/play?deck=<id>` prefetch. Never overrides active pauses.
    if (activeRun && !activeRun.cancelled && activeRun.gen === generation && activeRun.deckId === deckId
      && (revision === undefined || activeRun.revision === undefined || activeRun.revision === revision)) {
      if (revision !== undefined) activeRun.revision = revision;
      pump(activeRun);
      const kept = activeRun;
      return () => cancelRun(kept);
    }
    cancelRun(activeRun);
    const run: NonNullable<typeof activeRun> = {
      gen: generation,
      deckId,
      revision,
      queue: [],
      inflight: new Map(),
      abort: new AbortController(),
      active: 0,
      errors: 0,
      cancelled: false,
    };
    activeRun = run;
    const enqueue = (plan: DeckPrefetchPlan) => {
      if (run.cancelled || run.gen !== generation) return;
      for (const url of plan.commanders) run.queue.push({ url, priority: "high" });
      for (const url of plan.cards) run.queue.push({ url, priority: "low" });
      pump(run);
    };
    const cached = deckPlans.get(deckId);
    if (cached && (revision === undefined || cached.revision === revision)) {
      deckPlans.delete(deckId);
      deckPlans.set(deckId, cached);
      run.revision = cached.revision;
      enqueue(cached.plan);
    } else {
      void deps.loadDeck(deckId, run.abort.signal).then(
        deck => {
          if (run.cancelled || run.gen !== generation) return;
          const resolvedRevision = deck.deck?.revision ?? revision ?? 0;
          const plan = selectDeckPrefetchUrls(deck.cards);
          run.revision = resolvedRevision;
          deckPlans.delete(deckId);
          deckPlans.set(deckId, { revision: resolvedRevision, plan });
          while (deckPlans.size > MAX_DECK_URL_ENTRIES) {
            const oldest = deckPlans.keys().next().value;
            if (oldest === undefined) break;
            deckPlans.delete(oldest);
          }
          enqueue(plan);
        },
        () => { /* deck prefetch is best-effort */ },
      );
    }
    return () => cancelRun(run);
  }

  function cancel(): void { cancelRun(activeRun); }

  function pause(): () => void {
    pauseCount++;
    let released = false;
    return () => {
      if (released) return;
      released = true;
      pauseCount = Math.max(0, pauseCount - 1);
      if (pauseCount === 0 && activeRun) pump(activeRun);
    };
  }

  function clear(): void {
    generation++;
    cancelRun(activeRun);
    images.clear();
    deckPlans.clear();
    inflightUrls.clear();
  }

  return {
    prefetchDeck,
    cancel,
    pause,
    clear,
    hasCachedImage: (url: string) => images.has(url),
    cachedCount: () => images.size,
  };
}

const defaultCache = createDeckImageCache({
  loadDeck: (id, signal) => typeof id === "number" ? api.getDeck(id, signal).then(res => res.state) : api.preconPictures(Number(id.slice(7)), signal),
  createImage: () => typeof Image === "undefined" ? null : new Image() as unknown as PrefetchImageHandle,
});

export const prefetchDeckImages = defaultCache.prefetchDeck;
export const cancelDeckImagePrefetch = defaultCache.cancel;
export const pauseDeckImagePrefetch = defaultCache.pause;
export const clearDeckImageCache = defaultCache.clear;
