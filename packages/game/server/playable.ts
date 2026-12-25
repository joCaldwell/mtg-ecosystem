import { createHash } from "node:crypto";
import { gzipSync } from "node:zlib";
import type { Actor, ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import { commandersFit, formatOf, isLegal, sizeFits } from "@mtg-ecosystem/deck-builder/formats";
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

/** The actor's decks that live games admit now, by the list: its
 * format's commanders (admission checks the pair) and size, one copy of each
 * commander, no companion, every card legal and playable; and why each other
 * deck is held back (an empty deck is in neither). Launch admission decides. */
export async function playableDecks(ports: ApplicationPorts, actor: Actor, list: PlayableList): Promise<{ deck_ids: number[]; blocked: BlockedDeck[] }> {
  const rows = await ports.sql(() => ports.ownedDeckCards(actor));
  const decks = new Map<number, Record<BlockedDeck["reason"], number> & { format: string }>();
  for (const row of rows) {
    const deck = decks.get(row.deck_id) ?? { format: row.format, commanders: 0, copies: 0, companion: 0, size: 0, legality: 0, cards: 0 };
    if (row.role === "commander") { deck.commanders += 1; deck.copies = Math.max(deck.copies, row.quantity); }
    if (row.role === "companion") deck.companion += 1;
    else deck.size += row.quantity;
    if (!isLegal(row.legality) || row.legality === "restricted" && row.quantity > 1) deck.legality += 1;
    if (!list.ids.has(row.oracle_id)) deck.cards += 1;
    decks.set(row.deck_id, deck);
  }
  const deck_ids: number[] = [], blocked: BlockedDeck[] = [];
  for (const [deck_id, deck] of [...decks].sort(([a], [b]) => a - b)) {
    const format = formatOf(deck.format);
    const reason = !commandersFit(format, deck.commanders) ? "commanders" : deck.copies > 1 ? "copies" : deck.companion ? "companion" : !sizeFits(format, deck.size) ? "size" : deck.legality ? "legality" : deck.cards ? "cards" : null;
    if (reason) blocked.push({ deck_id, reason, count: deck[reason] }); else deck_ids.push(deck_id);
  }
  return { deck_ids, blocked };
}
