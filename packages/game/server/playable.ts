import { createHash } from "node:crypto";
import { gzipSync } from "node:zlib";
import { ServiceError, type Actor, type ApplicationPorts, type BasicLand, type DeckCheck, type DeckChoice, type LobbyDeck, type Replacement } from "@mtg-ecosystem/deck-builder/application";
import { commandersFit, DEFAULT_FORMAT, deckProblems, formatOf, isLegal, sizeFits } from "@mtg-ecosystem/deck-builder/formats";
import type { BlockedDeck, GameCards } from "../shared/contracts.ts";
import { precon } from "./bot-decks.ts";
import { commanderFacts, openPrecon } from "./game-view.ts";
import { hash } from "./games-admission.ts";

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
export const OWNED_LIMIT = 100;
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
    const why = heldBack(cards, list.ids);
    if (why) blocked.push({ deck_id, reason: why.reason, count: why.count }); else deck_ids.push(deck_id);
  }
  return { deck_ids, blocked };
}

type OwnedCards = ReturnType<ApplicationPorts["ownedDeckCards"]>;
/** What holds a deck back, `cards` the ones at fault: unplayable ones only where nothing else is. */
function heldBack(cards: OwnedCards, playable: ReadonlySet<string>): { reason: BlockedDeck["reason"]; count: number; cards: OwnedCards } | null {
  const format = formatOf(cards[0]!.format), commanders = cards.filter(card => card.role === "commander"), companions = cards.filter(card => card.role === "companion");
  const size = cards.reduce((n, card) => card.role === "companion" ? n : n + card.quantity, 0);
  const beside = cards.reduce((n, card) => n + (card.side ?? 0), 0);
  const illegal = new Set(deckProblems(format, cards).flatMap(problem => "oracle_id" in problem ? [problem.oracle_id] : []));
  for (const card of cards) if (card.legality === null) illegal.add(card.oracle_id);
  const copies = Math.max(0, ...commanders.map(card => card.quantity));
  if (!commandersFit(format, commanders.length)) return { reason: "commanders", count: commanders.length, cards: [] };
  if (copies > 1) return { reason: "copies", count: copies, cards: commanders };
  if (companions.length) return { reason: "companion", count: companions.length, cards: companions };
  if (!sizeFits(format, size) || size > OWNED_LIMIT) return { reason: "size", count: size, cards: [] };
  if (beside > format.sideboard) return { reason: "sideboard", count: beside, cards: [] };
  if (illegal.size) return { reason: "legality", count: illegal.size, cards: cards.filter(card => illegal.has(card.oracle_id)) };
  const unplayable = cards.filter(card => !playable.has(card.oracle_id));
  return unplayable.length ? { reason: "cards", count: unplayable.length, cards: unplayable } : null;
}

/** By Scryfall Oracle ID, in WUBRG order (https://scryfall.com/docs/api/cards). */
const BASICS: readonly { land: BasicLand; color: string; oracle_id: string }[] = [
  { land: "Plains", color: "W", oracle_id: "bc71ebf6-2056-41f7-be35-b2e5c34afa99" },
  { land: "Island", color: "U", oracle_id: "b2c6aa39-2d2a-459c-a555-fb48ba993373" },
  { land: "Swamp", color: "B", oracle_id: "56719f6a-1a6c-4c0a-8d21-18f7d7350b68" },
  { land: "Mountain", color: "R", oracle_id: "a3fb7228-e76b-4e96-a40e-20b5fed75685" },
  { land: "Forest", color: "G", oracle_id: "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6" },
];
const WASTES = { land: "Wastes", color: "", oracle_id: "05d24b0c-904a-46b6-b42a-96a4d91a0dd4" } as const;
export const replacementKey = (replacements: readonly Replacement[]): string =>
  hash(replacements.map(({ oracle_id, quantity, land }) => [oracle_id, quantity, land]).sort());

/** Basic lands of the commanders' colours in turn, for these cards in the order of their names. */
function lands(cards: readonly { oracle_id: string; name: string; quantity: number }[], identity: ReadonlySet<string>): DeckCheck {
  const colors = BASICS.filter(({ color }) => identity.has(color)), basics = colors.length ? colors : [WASTES];
  const replacements: Replacement[] = [];
  let slot = 0;
  for (const { oracle_id, name, quantity } of [...cards].sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : a.oracle_id < b.oracle_id ? -1 : 1)) {
    const by = new Map<BasicLand, number>();
    for (let n = 0; n < quantity; n++) { const { land } = basics[slot++ % basics.length]!; by.set(land, (by.get(land) ?? 0) + 1); }
    for (const [land, quantity] of by) replacements.push({ oracle_id, name, quantity, land });
  }
  return { state: "lands", replacements, key: replacementKey(replacements) };
}
/** The deck with the agreed lands in it. */
export function withLands<D extends { cards: GameCards; deck_looks?: Record<string, (string | null)[]> }>(deck: D, replacements: readonly Replacement[]): D {
  const cards = new Map(deck.cards.map(card => [card.oracle_id, { ...card }]));
  for (const { oracle_id, quantity, land } of replacements) {
    const { oracle_id: basic } = [...BASICS, WASTES].find(row => row.land === land)!, there = cards.get(basic), gone = cards.get(oracle_id);
    if (!gone || gone.quantity < quantity) throw new ServiceError("The deck changed.", 409);
    if (gone.quantity === quantity) cards.delete(oracle_id); else gone.quantity -= quantity;
    if (there) there.quantity += quantity; else cards.set(basic, { oracle_id: basic, role: "card", quantity });
  }
  const looks = deck.deck_looks && Object.fromEntries(Object.entries(deck.deck_looks).filter(([id]) => cards.has(id)));
  return { ...deck, cards: [...cards.values()], ...(looks && { deck_looks: looks }) };
}

/** What an account chose for a lobby, for them and for the others. `list` is null
 * while it isn't known. Undefined: no such deck for them. Callers hold `sql`. */
export function lobbyDeck(ports: ApplicationPorts, list: PlayableList | null, user_id: number, choice: DeckChoice): LobbyDeck | undefined {
  const blank = (cards: readonly { oracle_id: string; name: string }[]) => cards.map(({ oracle_id, name }) => ({ oracle_id, name }));
  const answer = (shown: LobbyDeck["shown"], name: string, check: DeckCheck): LobbyDeck =>
    ({ shown, name, check, ...(check.state !== "checking" && check.state !== "changed" && { works: check.state !== "blocked" }) });
  if ("precon" in choice) {
    const shown = openPrecon(ports, choice.precon), cards = precon(choice.precon, DEFAULT_FORMAT)?.cards;
    if (shown?.kind !== "precon" || !cards) return undefined;
    if (!list) return answer(shown, shown.name, { state: "checking" });
    // A card since banned is replaced like one the game can't play.
    const legal = ports.legalities(DEFAULT_FORMAT, cards.map(card => card.oracle_id));
    const out = cards.filter(({ oracle_id }) => !list.ids.has(oracle_id) || !isLegal(legal.get(oracle_id) ?? null)).map(card => ({ ...card, name: ports.cardName(card.oracle_id) ?? card.oracle_id }));
    const commanders = out.filter(card => card.role === "commander");
    if (commanders.length) return answer(shown, shown.name, { state: "blocked", reason: "cards", cards: blank(commanders) });
    const identity = new Set([...ports.commanderDisplay(cards.filter(card => card.role === "commander").map(card => card.oracle_id)).values()].flatMap(({ colors }) => [...colors]));
    return answer(shown, shown.name, out.length ? lands(out, identity) : { state: "playable" });
  }
  const owner: Actor = { user_id, via: "ui", label: "ui" };
  let deck: ReturnType<ApplicationPorts["captureOwnedDeck"]>;
  try {
    deck = ports.captureOwnedDeck(owner, choice.deck_id, choice.revision);
    if ("state" in deck) {
      const now = ports.captureOwnedDeck(owner, choice.deck_id, deck.current_revision);
      if ("state" in now || now.format !== DEFAULT_FORMAT.id) return undefined;
      return answer({ kind: "own", ...commanderFacts(ports, now) }, now.name, { state: "changed" });
    }
  } catch (error) { if (error instanceof ServiceError) return undefined; throw error; }
  if (deck.format !== DEFAULT_FORMAT.id) return undefined;
  const shown = { kind: "own" as const, ...commanderFacts(ports, deck) };
  if (!list) return answer(shown, deck.name, { state: "checking" });
  const cards = ports.ownedDeckCards(owner, choice.deck_id);
  if (!cards.length) return answer(shown, deck.name, { state: "blocked", reason: "size", cards: [] });
  const why = heldBack(cards, list.ids);
  if (!why) return answer(shown, deck.name, { state: "playable" });
  const commanders = why.cards.filter(card => card.role === "commander");
  if (why.reason !== "cards" || commanders.length) return answer(shown, deck.name, { state: "blocked", reason: why.reason, cards: blank(commanders.length ? commanders : why.cards) });
  return answer(shown, deck.name, lands(why.cards, new Set(cards.filter(card => card.role === "commander").flatMap(card => [...card.color_identity]))));
}
