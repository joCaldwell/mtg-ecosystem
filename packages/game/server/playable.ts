import { createHash } from "node:crypto";
import { gzipSync } from "node:zlib";
import type { Actor, ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import { commandersFit, deckProblems, formatOf, sizeFits } from "@mtg-ecosystem/deck-builder/formats";
import type { BlockedDeck } from "../shared/contracts.ts";

/** The cards the offered server release plays: `playable.json`, a release
 * asset that `server/release.json` names by URL, size and SHA-256
 * (`scripts/server-release.mjs`). It is `{oracle_ids: string[]}`. */
export interface PlayableAsset { url: string; sha256: string; bytes: number }
export interface PlayableList {
  sha256: string;
  ids: ReadonlySet<string>;
  /** `{sha256, oracle_ids}` for the browser, gzipped once. */
  body: Buffer;
}

const PLAYABLE_URL = /^https:\/\/github\.com\/joCaldwell\/mtg-ecosystem\/releases\/download\/server-([a-f0-9]{12})\/playable\.json$/;
/** The most cards one player can own in a game: the engine's `OWNED_LIMIT` (capacities.rs). */
const OWNED_LIMIT = 100;
const RETRY_MS = 60_000;

/** `release.json`'s playable asset; null when it names none. */
export function parsePlayableAsset(release: unknown): PlayableAsset | null {
  const r = release as { build?: unknown; playable?: PlayableAsset } | null;
  const p = r?.playable;
  if (!p || typeof p !== "object" || !/^[a-f0-9]{64}$/.test(String(p.sha256)) || !Number.isSafeInteger(p.bytes) || p.bytes <= 0 || p.bytes > 16 << 20) return null;
  const tag = PLAYABLE_URL.exec(String(p.url));
  return tag && tag[1] === String(r!.build).slice(0, 12) ? { url: p.url, sha256: p.sha256, bytes: p.bytes } : null;
}

/** The list, fetched once and checked against its pin. A failed fetch is
 * retried by a read a minute later; until then reads see null. */
export function playableList(asset: PlayableAsset | null, fetchBytes: (url: string) => Promise<Uint8Array> = async url => {
  const reply = await fetch(url, { redirect: "follow", signal: AbortSignal.timeout(30_000) });
  if (!reply.ok) throw new Error(`playable list: HTTP ${reply.status}`);
  return new Uint8Array(await reply.arrayBuffer());
}): () => Promise<PlayableList | null> {
  let loading: Promise<PlayableList> | undefined, failedAt = 0;
  const load = async (pin: PlayableAsset): Promise<PlayableList> => {
    const bytes = await fetchBytes(pin.url);
    if (bytes.length !== pin.bytes || createHash("sha256").update(bytes).digest("hex") !== pin.sha256) throw new Error("playable list does not match release.json");
    const ids = (JSON.parse(new TextDecoder().decode(bytes)) as { oracle_ids?: unknown }).oracle_ids;
    if (!Array.isArray(ids) || !ids.every(id => typeof id === "string" && id.length > 0 && id.length <= 64)) throw new Error("playable list is not {oracle_ids}");
    return { sha256: pin.sha256, ids: new Set(ids), body: gzipSync(JSON.stringify({ sha256: pin.sha256, oracle_ids: ids }), { level: 6 }) };
  };
  return async () => {
    if (!asset || (!loading && Date.now() - failedAt < RETRY_MS)) return null;
    const attempt = loading ??= load(asset);
    try { return await attempt; }
    catch (error) {
      // Concurrent readers share one failure: the first logs it and arms the retry.
      if (loading === attempt) {
        console.error(JSON.stringify({ event: "playable_list_failed", reason: String((error as Error).message).slice(0, 200) }));
        loading = undefined; failedAt = Date.now();
      }
      return null;
    }
  };
}

/** The actor's decks that live games admit now, by the list: legal in their
 * format (admission checks a pair of commanders), no larger than a game
 * holds, no companion, every card playable; and why each other deck is held
 * back (an empty deck is in neither). Launch admission decides. */
export async function playableDecks(ports: ApplicationPorts, actor: Actor, list: PlayableList): Promise<{ deck_ids: number[]; blocked: BlockedDeck[] }> {
  const decks = new Map<number, ReturnType<ApplicationPorts["ownedDeckCards"]>>();
  for (const card of await ports.sql(() => ports.ownedDeckCards(actor))) decks.set(card.deck_id, [...decks.get(card.deck_id) ?? [], card]);
  const deck_ids: number[] = [], blocked: BlockedDeck[] = [];
  for (const [deck_id, cards] of [...decks].sort(([a], [b]) => a - b)) {
    const format = formatOf(cards[0]!.format), commanders = cards.filter(card => card.role === "commander");
    const size = cards.reduce((n, card) => card.role === "companion" ? n : n + card.quantity, 0);
    const illegal = new Set(deckProblems(format, cards).flatMap(problem => "oracle_id" in problem ? [problem.oracle_id] : []));
    for (const card of cards) if (card.legality === null) illegal.add(card.oracle_id);
    const counts: Record<BlockedDeck["reason"], number> = { commanders: commanders.length, copies: Math.max(0, ...commanders.map(card => card.quantity)),
      companion: cards.filter(card => card.role === "companion").length, size, legality: illegal.size, cards: cards.filter(card => !list.ids.has(card.oracle_id)).length };
    const reason = !commandersFit(format, counts.commanders) ? "commanders" : counts.copies > 1 ? "copies" : counts.companion ? "companion"
      : !sizeFits(format, size) || size > OWNED_LIMIT ? "size" : counts.legality ? "legality" : counts.cards ? "cards" : null;
    if (reason) blocked.push({ deck_id, reason, count: counts[reason] }); else deck_ids.push(deck_id);
  }
  return { deck_ids, blocked };
}
