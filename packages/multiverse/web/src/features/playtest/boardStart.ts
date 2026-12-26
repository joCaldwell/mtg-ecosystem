import { FACE_DOWN_COPY, heldSinceTurnBegan, playedCard } from "@mtg-ecosystem/deck-builder/playtest";
import type { BoardStart, KnownToken, Opponents, PlaytestView, TableCard, TableObject, Zone } from "../../api/client.ts";
import { faceOf } from "../../domain/table.ts";

// The playtest's table as the board a rules game starts from (the engine's
// `BoardStart`). Every field is what the playtest recorded; a fact with no
// field goes in `unexplained`, and one the table doesn't know is sent as
// unknown, so the engine refuses it and the player settles it.
export type Session = Pick<PlaytestView["session"], "frame" | "cards" | "starting_life">;
export type Frame = Session["frame"];
export type Playing = BoardStart["seats"][number];
export type Card = Playing["hand"][number];
export type Permanent = BoardStart["battlefield"][number];
export type Token = Extract<Permanent["kind"], { token: unknown }>["token"];
type Fact = BoardStart["unexplained"][number];
export type FaceDownKind = Exclude<NonNullable<Permanent["face_down"]>, "unknown">;
/** One answer to a choice made as a card entered; the engine never asks for a player or a hidden one. */
export type Chosen = Exclude<NonNullable<Permanent["remembered"]>[number], { chosen: "player" | "hidden" }>;
/** What a card remembers being chosen as it entered, a choice at a time, or that nothing was. */
export type Remembered = Chosen[] | "nothing";

/** A deck dealt to a seat in the panel: its cards, the library shuffled. */
export interface Deal {
  deck: { id: number; name: string };
  commanders: DealtCard[];
  /** Its companion's name: the game can't use one yet, so it is left out. */
  companion?: string | undefined;
  hand: DealtCard[];
  library: DealtCard[];
}
export interface DealtCard { printing?: string; handle: string; oracle_id: string; name: string }
export const dealtCards = ({ commanders, hand, library }: Deal): DealtCard[] => [...commanders, ...hand, ...library];
/** What the player settled in the panel. None of it changes the playtest. */
export interface BoardChoices {
  /** Cards left out of this game, by object id or handle; one in a pile takes the pile along. */
  removed: ReadonlySet<string>;
  /** Whether an Adventure card in exile is on an adventure. */
  adventure: Readonly<Record<string, boolean>>;
  /** What a permanent remembers, and what it showed (`shownBy`) when the engine asked. */
  remembered: Readonly<Record<string, { answer: Remembered; shown: string }>>;
  /** The cards a permanent exiled, and what it showed when the engine asked. */
  exiledWith: Readonly<Record<string, { cards: string[]; shown: string }>>;
  /** The permanents with no effect of theirs still going on, by what they showed
   * (`effectAsked`) when the player said so. Never saved. */
  noEffect: Readonly<Record<string, string>>;
  lands?: number;
  modes: Readonly<Record<number, Opponents[number]>>;
  deals: Readonly<Record<number, Deal>>;
}
export const NO_CHOICES: BoardChoices = { removed: new Set(), adventure: {}, remembered: {}, exiledWith: {}, noEffect: {}, modes: {}, deals: {} };

/** Wastes (Scryfall oracle id): a basic land with no colour identity, so any
 * deck may hold it. */
const WASTES = "05d24b0c-904a-46b6-b42a-96a4d91a0dd4";
/** Handles of the Wastes added to a seat with no library; the board carries
 * the mark, so the game's end can take them out again. */
export const ADDED_WASTES = "added-wastes:";
/** Handles of a dealt deck's cards; the deck's id comes back with them, so a
 * seat keeps the deck it played. `round` tells two deals of one deck apart. */
export const dealtHandle = (seat: number, deck: number, round: number, n: number) => `dealt:${seat}:${deck}:${round}:${n}`;
export const dealtDeck = (handle: string) => Number(/^dealt:\d+:(\d+):/.exec(handle)?.[1] ?? 0);
/** The engine's most makers, and keywords, a token may send. */
const TOKEN_LIST = 16;
/** The engine's most cards one player owns (`OWNED_LIMIT`). */
const OWNED_LIMIT = 100;

export const STEPS: Record<Frame["phase"], BoardStart["step"]> = {
  untap: "untap", upkeep: "upkeep", draw: "draw", main: "precombat_main", combat: "beginning_combat", main2: "postcombat_main", end: "end",
};
/** The engine's counter names (`CounterKind::printed`) for the table's keys. */
export const COUNTERS: Record<string, string> = { p1p1: "+1/+1", m1m1: "-1/-1" };
export const engineCounter = (key: string) => Object.hasOwn(COUNTERS, key) ? COUNTERS[key]! : key;
const TYPES: readonly string[] = ["land", "creature", "instant", "sorcery", "enchantment", "artifact", "planeswalker", "kindred"] satisfies Token["types"];

/** The cards a permanent is, topmost first (CR 731.2). */
export const pileCards = (f: Pick<Frame, "objects">, id: string): string[] => [id, ...(f.objects[id]?.covered ?? [])];
/** The permanent a merged card is under; any other card is its own. */
export const permanentOf = (f: Frame, id: string): string => f.zones.battlefield.find((top) => f.objects[top]!.covered?.includes(id)) ?? id;
export const leftOut = (f: Frame, { removed }: BoardChoices, id: string): boolean => pileCards(f, permanentOf(f, id)).some((card) => removed.has(card));
/** Each card of a permanent as it lies: what an answer about it was given for. */
export const shownBy = (f: Pick<Frame, "objects">, id: string): string => JSON.stringify(pileCards(f, id).map((card) => {
  const { face, face_down, copied } = f.objects[card]!;
  return [card, face, face_down, ...(copied === undefined ? [] : [copied])];
}));

/** The playtest seats still in the game, you first: the game's own seats, in order. */
export const liveSeats = (f: Frame): number[] => [0, ...f.opponents.flatMap((o, i) => o.defeated_turn === null ? [i + 1] : [])];
/** The round a game opens on: the playtest's turn, which counts yours. */
const roundOf = (f: Frame) => Math.max(1, f.turn);
export const seatMode = (f: Frame, seat: number, choices: BoardChoices): Opponents[number] =>
  choices.modes[seat] ?? (f.opponents[seat - 1]?.deck ? "bot" : "passive");
/** How each opponent in the game plays. */
export const opponentModes = (f: Frame, choices: BoardChoices): Opponents =>
  liveSeats(f).slice(1).map((seat) => seatMode(f, seat, choices));
const dealFor = (f: Frame, seat: number, choices: BoardChoices) =>
  seatMode(f, seat, choices) === "bot" && !f.opponents[seat - 1]?.deck ? choices.deals[seat] : undefined;

const amount = (n: number | undefined) => String(n ?? 0);
const counters = (obj: TableObject): Card["counters"] =>
  Object.entries(obj.counters).map(([key, n]) => [engineCounter(key), amount(n)]);
export const hasType = (card: TableCard, type: string) => [card, ...card.faces].some((face) => new RegExp(`\\b${type}\\b`).test(face.type_line ?? ""));

/** A catalog token's facts. `keywords` are absent for a two-faced token, whose
 * front they can't vouch for; the engine then reads the text, which is always
 * known and so never null. */
export function tokenFacts(token: KnownToken): Token {
  const front = (text: string) => text.split(" // ")[0]!;
  const [types = "", subtypes = ""] = front(token.type_line).split(" — ");
  const words = types.split(" "), twoFaced = token.oracle_text.includes("\n//\n");
  const size = (value: string | null) => value !== null && /^-?\d+$/.test(value) ? value : null;
  return {
    name: front(token.name), legendary: words.includes("Legendary"), snow: words.includes("Snow"),
    types: words.map((word) => word.toLowerCase()).filter((word) => TYPES.includes(word)) as Token["types"],
    // CR 205.3m: the one creature type of two words.
    subtypes: subtypes.match(/Time Lord|\S+/g) ?? [],
    colors: [...token.colors] as Token["colors"], power: size(token.power), toughness: size(token.toughness),
    keywords: token.keywords && token.keywords.length <= TOKEN_LIST ? token.keywords : null,
    // The catalog joins two faces as each one's name, then its text.
    text: twoFaced ? token.oracle_text.split("\n//\n")[0]!.split("\n").slice(1).join("\n") : token.oracle_text,
    makers: token.makers.slice(0, TOKEN_LIST),
  };
}
/** A token kept from a rules game that no catalog has, with the facts that game gave. */
function madeFacts(card: TableCard): Token | null {
  if (!card.made) return null;
  const { colors, keywords, makers, text_unknown } = card.made, { oracle_id, name, type_line = "", oracle_text = "", power = null, toughness = null, image_normal = null } = card;
  const facts = tokenFacts({ oracle_id, name, type_line, oracle_text, power, toughness, colors: colors.join(""), keywords: keywords as string[], image_normal, makers });
  return text_unknown ? { ...facts, text: null } : facts;
}
/** A copy of a face-down permanent: a nameless 2/2 (CR 707.2, 708.2a). */
const NAMELESS: Token = { name: "", legendary: false, snow: false, types: ["creature"], subtypes: [], colors: [], power: "2", toughness: "2", keywords: [], text: "", makers: [] };
/** An effect no permanent or player in this game carries: it named none, or
 * those it named left. One on cards left out of this game goes with them. */
export function looseEffect(f: Frame, choices: BoardChoices, { cards, seats }: NonNullable<Frame["effects"]>[number]): boolean {
  if (seats.some((seat) => liveSeats(f).includes(seat)) || cards.some((id) => f.zones.battlefield.includes(id) && !leftOut(f, choices, id))) return false;
  return !cards.length || !cards.every((id) => leftOut(f, choices, id));
}
/** The answer picked for a permanent, or else kept from the last rules game,
 * while it still fits: the engine refuses one on a card that asks nothing, as a
 * face-down or turned one may not. */
export function rememberedBy(f: Frame, { remembered }: BoardChoices, id: string): Remembered | null {
  const pick = remembered[id] ?? f.objects[id]?.remembered;
  return pick && f.zones.battlefield.includes(id) && shownBy(f, id) === pick.shown ? pick.answer : null;
}
/** The cards a permanent exiled, picked or kept as `rememberedBy` does: those a
 * game can still be told of. Null when nobody said. */
export function exiledBy(f: Frame, choices: BoardChoices, id: string): string[] | null {
  const held = f.objects[id]?.links;
  const pick = choices.exiledWith[id] ?? (held?.known ? { shown: held.shown, cards: held.rows.filter(l => l.kind === "exiled").map(l => l.other) } : null);
  if (!pick || !f.zones.battlefield.includes(id) || shownBy(f, id) !== pick.shown) return null;
  return pick.cards.filter((card) => f.zones.exile.includes(card) && !leftOut(f, choices, card) &&
    !f.objects[card]!.face_down && !f.objects[card]!.on_adventure && !choices.adventure[card]);
}
/** What "No" to a running effect was said of: a card that shows the same may start
 * one later, so it holds for that turn only. The newest permanent may leave and
 * return with the same timestamp, and is not asked again that turn. */
export const effectAsked = (f: Frame, id: string): string => JSON.stringify([f.turn, f.active, f.objects[id]!.timestamp ?? 0, shownBy(f, id)]);
export const saidNoEffect = (f: Frame, { noEffect }: BoardChoices, id: string): boolean =>
  noEffect[id] !== undefined && f.zones.battlefield.includes(id) && noEffect[id] === effectAsked(f, id);
/** The tokens, and what cards copy, whose facts a board needs: any it does not name is a card. */
export const tokenIds = ({ frame: f, cards }: Session): string[] =>
  [...new Set(f.zones.battlefield.flatMap((id) => pileCards(f, id)).flatMap((id) => {
    const { token, oracle_id, copied = token ? oracle_id : null } = f.objects[id]!;
    return copied !== null && copied !== FACE_DOWN_COPY.oracle_id && !cards[copied]?.made ? [copied] : [];
  }))].sort();

/** `tokens`: the catalog's facts for `tokenIds`, their best makers first. */
export function boardStart({ frame: f, cards, starting_life }: Session, tokens: Readonly<Record<string, KnownToken>>, choices: BoardChoices = NO_CHOICES): BoardStart {
  const seats = liveSeats(f);
  const at = (seat: number) => seats.indexOf(seat);
  const held = (zone: Zone) => f.zones[zone].filter((id) => !leftOut(f, choices, id));
  const onField = held("battlefield").flatMap((id) => pileCards(f, id));
  const stateOf = (seat: number) => seat ? f.opponents[seat - 1]! : f.player;
  const bearers = new Set(seats.map((seat) => stateOf(seat).ring_bearer));
  const thisTurn = (mark: { turn: number; seat: number } | undefined) => mark?.turn === f.turn && mark.seat === f.active;
  const noted = (names: (effect: NonNullable<Frame["effects"]>[number]) => boolean): Fact[] => f.effects?.some(names) ? ["note"] : [];
  const sizeSet = (obj: TableObject): Fact[] => obj.power !== null || obj.toughness !== null ? ["power_toughness_set"] : [];

  function card(id: string, zone: Zone): Card {
    const obj = f.objects[id]!;
    const exiled = (): Card["exiled"] => obj.foretold ? { foretold: { this_turn: thisTurn(obj.foretold) } }
      : obj.face_down ? "face_down"
      : obj.on_adventure || choices.adventure[id] ? { on_adventure: {} }
      : hasType(cards[obj.oracle_id]!, "Adventure") && choices.adventure[id] === undefined ? null : "face_up";
    return { handle: id, oracle_id: obj.oracle_id, counters: counters(obj), exiled: zone === "exile" ? exiled() : null, unexplained: sizeSet(obj) };
  }
  /** The permanent that is a dealt deck's commander, already on its seat's
   * board as a token copy: a seat without a deck can own nothing else. */
  const commanderOut = (seat: number, oracleId: string) => onField.find((id) => {
    const obj = f.objects[id]!;
    return obj.token && obj.owner === seat && obj.oracle_id === oracleId;
  });
  const dealtOut = new Set(seats.flatMap((seat) => dealFor(f, seat, choices)?.commanders.map((c) => commanderOut(seat, c.oracle_id)) ?? []));

  const isCard = (obj: TableObject) => !obj.token || dealtOut.has(obj.id);
  function kind(obj: TableObject): Permanent["kind"] {
    const own = isCard(obj) ? obj.oracle_id : null, { oracle_id } = playedCard(cards, obj);
    if (own && obj.copied === undefined) return { card: { oracle_id } };
    const token = oracle_id === FACE_DOWN_COPY.oracle_id ? NAMELESS
      : Object.hasOwn(tokens, oracle_id) ? tokenFacts(tokens[oracle_id]!) : madeFacts(cards[oracle_id]!);
    return token && !own ? { token } : { copy: { of: token ? { token } : { card: { oracle_id } }, card: own } };
  }
  /** What one card of a permanent is; the rest is the permanent's (CR 731.2). */
  function component(id: string): NonNullable<Permanent["merged"]>[number] {
    const obj = f.objects[id]!;
    return { handle: id, kind: kind(obj), owner: at(obj.owner), back_face: obj.face > 0, face_down: obj.face_down ? obj.face_down_kind ?? "unknown" : null };
  }
  function marks(id: string): Permanent["marks"] {
    const obj = f.objects[id]!;
    const room = pileCards(f, id).some((card) => !f.objects[card]!.face_down && hasType(playedCard(cards, f.objects[card]!), "Room"));
    return [
      ...(obj.monstrous ? [{ name: "monstrous" as const }] : []), ...(obj.prepared ? [{ name: "prepared" as const }] : []),
      ...(bearers.has(id) ? [{ name: "ring_bearer" as const }] : []), ...(obj.goaded ?? []).map((seat) => ({ name: "goaded" as const, by: at(seat) })),
      ...(obj.class_level ? [{ name: "level" as const, number: obj.class_level }] : []),
      ...(room ? (["left", "right"] as const).filter((half) => !obj.locked?.includes(half)).map((half) => ({ name: "unlocked" as const, half })) : []),
    ];
  }
  function permanent(id: string): Permanent {
    const obj = f.objects[id]!, answer = rememberedBy(f, choices, id), exiled = exiledBy(f, choices, id);
    const links = obj.links?.rows.filter(l => l.kind !== "exiled" && !leftOut(f, choices, l.other)) ?? [];
    for (const other of exiled ?? []) links.push({ kind: "exiled", other });
    const host = obj.attached_to && !leftOut(f, choices, obj.attached_to) ? { permanent: obj.attached_to } : null;
    return {
      ...component(id), controller: at(obj.controller),
      entered_this_turn: thisTurn(obj.entered), ready: heldSinceTurnBegan(f, id), tapped: obj.tapped, damage: amount(obj.damage), counters: counters(obj),
      attached_to: obj.attached_player === undefined ? host : { player: at(obj.attached_player) },
      marks: marks(id),
      phased_out: !!obj.phased_out, ...(answer === "nothing" ? { nothing_chosen: true } : { remembered: answer ?? [] }),
      ...(links.length ? { links } : {}), ...(exiled?.length === 0 ? { nothing_exiled: true } : {}), ...(saidNoEffect(f, choices, id) ? { no_effect_running: true } : {}),
      ...(obj.covered?.length ? { merged: obj.covered.map(component) } : {}),
      unexplained: [...sizeSet(obj), ...noted((effect) => effect.cards.includes(id)),
        ...(obj.attacking !== null ? ["attacking" as const] : []), ...(obj.blocking ? ["blocking" as const] : [])],
    };
  }
  function player(seat: number): Playing {
    const state = stateOf(seat), opponent = seat ? f.opponents[seat - 1]! : null, deal = dealFor(f, seat, choices);
    const own = (zone: Zone) => held(zone).filter((id) => f.objects[id]!.owner === seat);
    const emblems = own("command").filter((id) => cards[f.objects[id]!.oracle_id]!.emblem);
    // The Ring's emblem says its owner was tempted at least once (CR 701.54c).
    const ring = emblems.filter((id) => /^The Ring\b/.test(cards[f.objects[id]!.oracle_id]!.name));
    const list = (zone: Zone) => own(zone).filter((id) => !emblems.includes(id)).map((id) => card(id, zone));
    const inGame = (c: DealtCard) => !choices.removed.has(c.handle);
    const dealt = (cards: readonly DealtCard[]): Card[] => cards.map(({ handle, oracle_id }) => ({ handle, oracle_id, counters: [], exiled: null, unexplained: [] }));
    // A card left out of a dealt hand is replaced from the top of its library.
    const drawn = deal ? [...deal.hand, ...deal.library].filter(inGame) : [], size = deal?.hand.length ?? 0;
    const took = (id: string) => Object.fromEntries(seats.flatMap((other, i) => {
      const damage = stateOf(other).commander_damage[id];
      return damage ? [[i, amount(damage)]] : [];
    }));
    // One on the stack is in no list a commander could be found in.
    const commanders: Playing["commanders"] = Object.values(f.objects)
      .filter((obj) => obj.role === "commander" && obj.owner === seat && (onField.includes(obj.id) || (["hand", "library", "graveyard", "exile", "command"] as const).some((zone) => held(zone).includes(obj.id))))
      .map((obj) => ({ card: obj.id, casts: amount(obj.cast_count), damage: took(obj.id) }));
    const inCommand = (deal?.commanders ?? []).filter((c) => inGame(c) && !commanderOut(seat, c.oracle_id));
    for (const c of deal?.commanders ?? []) {
      const out = commanderOut(seat, c.oracle_id);
      if (out || inCommand.includes(c)) commanders.push({ card: out ?? c.handle, casts: "0", damage: {} });
    }
    const zones = { hand: [...list("hand"), ...dealt(drawn.slice(0, size))], library: [...list("library"), ...dealt(drawn.slice(size))],
      graveyard: list("graveyard"), exile: list("exile"), command: [...list("command"), ...dealt(inCommand)] };
    if (seat && !zones.library.length && seatMode(f, seat, choices) === "passive") {
      // A player who can't draw loses (CR 104.3c), so a seat that does nothing gets lands to draw.
      const owned = Object.values(zones).flat().length + onField.filter((id) => f.objects[id]!.owner === seat && isCard(f.objects[id]!)).length;
      zones.library = Array.from({ length: Math.max(0, OWNED_LIMIT - owned) }, (_, n) => ({ handle: `${ADDED_WASTES}${seat}:${n}`, oracle_id: WASTES, counters: [], exiled: null, unexplained: [] }));
    }
    const unexplained: Fact[] = [...noted((effect) => effect.seats.includes(seat))];
    const say = (when: unknown, fact: Fact) => { if (when) unexplained.push(fact); };
    say(state.keywords?.length, "keyword_given");
    say(state.top_revealed, "top_card_revealed");
    say((opponent ? opponent.opening : f.opening)?.stage === "choosing", "opening_hand");
    say(emblems.length > ring.length, "emblem");
    say(own("companion").length, "companion");
    return {
      life: amount(opponent ? opponent.life : f.life), starting_life: amount(starting_life), counters: Object.fromEntries(Object.entries(state.counters).flatMap(([name, n]) => (n ? [[name, amount(n)]] : []))),
      mana: Object.fromEntries(Object.entries(state.mana ?? {}).map(([color, n]) => [color, amount(n)])),
      marks: [...(state.initiative ? [{ name: "initiative" as const }] : []), ...(state.citys_blessing ? [{ name: "citys_blessing" as const }] : []), ...(state.monarch ? [{ name: "monarch" as const }] : [])], ring_temptations: amount(Math.max(state.temptations ?? 0, ring.length ? 1 : 0)),
      commanders, ...zones, unexplained,
    };
  }
  return {
    seats: seats.map(player),
    active: at(f.active), round: roundOf(f), turn: (roundOf(f) - 1) * seats.length + at(f.active) + 1, step: STEPS[f.phase], lands_played: choices.lands ?? f.lands_played ?? 0,
    day_night: f.day_night === "neither" ? null : f.day_night,
    // Timestamp order (CR 613.7); a permanent without one is older than any with.
    battlefield: held("battlefield").sort((a, b) => (f.objects[a]!.timestamp ?? 0) - (f.objects[b]!.timestamp ?? 0)).map(permanent),
    unexplained: [...noted((effect) => looseEffect(f, choices, effect)),
      ...(f.zones.stack.length ? ["on_stack" as const] : [])],
  };
}
