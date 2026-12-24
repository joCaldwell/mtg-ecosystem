import { FACE_DOWN_COPY, heldSinceTurnBegan, makeOpponent, playedCard } from "@mtg-ecosystem/deck-builder/playtest";
import type { BoardExport, BoardStart, DropKind, NoBoard, PlaytestAction, TableCard, TableObject, TokenPrinting, Zone } from "../../api/client.ts";
import { ADDED_WASTES, COUNTERS, dealtDeck, engineSeats, hasType, shownBy, STEPS, tokenFacts, type Chosen, type Frame, type Session, type Token } from "./boardStart.ts";

// A rules game's board as the playtest's own, the inverse of `boardStart`.
// Every field the engine sends is read here or named in a row: the typecheck
// fails on a new one.
type Board = BoardExport["board"];
type Playing = Exclude<Board["seats"][number], string>["playing"];
type OutCard = Playing["hand"][number];
type Permanent = Board["battlefield"][number];
type Component = NonNullable<Permanent["merged"]>[number];
type OutToken = Extract<Permanent["kind"], { token: unknown }>["token"];
type BoardAction = Extract<PlaytestAction, { type: "board" }>;
type At = BoardExport["dropped"][number]["at"];
type PlayZone = "library" | "hand" | "graveyard" | "exile" | "command";

/** What the playtest can't hold, in the player's words. */
const DROPPED: Readonly<Record<DropKind, string>> = {
  temporary_effect: "An effect that would end later is lost.",
  lasting_effect: "An effect that was still going on is lost.",
  delayed_trigger: "Something due to happen later won't.",
  play_permission: "Permission to play it is lost.",
  linked_exile: "The playtest won't remember what exiled it.",
  remembered_choice: "The choice made for it is lost.",
  remembered_payment: "What was paid for it is lost.",
  face_down_exile: "The playtest won't remember why it is face down.",
  face_down_kind: "The playtest won't remember how it was turned face down.",
  copied_values: "How it differs from the card it copies, or when it stops being a copy, is lost.",
  emblem: "The emblem is lost.",
  added_phase: "An extra phase this turn is lost.",
  turn_order: "Extra turns, and turns and steps still to be skipped, are lost.",
  mana_rule: "Floating mana loses its special rules.",
  ability_order: "The order its abilities apply in is lost.",
  phase_in: "It won't phase in on its own.",
  used_this_turn: "An ability used this turn counts as unused.",
};
/** Why the board can't be kept at this moment. A game a rules error didn't stop stands at a limit when it kept nothing. */
export const notNowWords = (reason: NoBoard, fault: boolean): string => reason !== "nothing_kept" ? NOT_NOW[reason]
  : `There is no board from before the ${fault ? "error" : "pause"} to keep.`;
const NOT_NOW: Readonly<Record<Exclude<NoBoard, "nothing_kept">, string>> = {
  not_main_phase: "Only in a main phase.",
  stack_not_empty: "Wait until the stack is empty.",
  deciding: "Finish the current decision first.",
  active_player_left: "The player whose turn it is has left. Wait for the next turn.",
  game_over: "The game is already over.",
};
/** One thing the playtest can't hold; `count` cards of that name share it. */
export interface LostRow { title: string; reason: string; source: string | null; count: number }

export interface KeptGame {
  /** The playtest as it is saved now. */
  session: Session;
  started: BoardStart;
  kept: BoardExport;
  /** The live game's round, which counts on from the turn it began on; null when it isn't known. */
  round: number | null;
  /** Cards the playtest doesn't know, by oracle id (`keepNeeds`). */
  cards: Readonly<Record<string, TableCard>>;
  /** The catalog's tokens, by the card that makes them. */
  printings: Readonly<Record<string, readonly TokenPrinting[]>>;
  /** Names of the decks dealt to seats, by deck id. */
  decks: Readonly<Record<number, string>>;
  /** The game's id: what it made keeps its name when the board is kept twice. */
  game: string;
  newId: () => string;
}

/** Takes the rest of a destructured value: a field nobody read doesn't fit. */
const nothingLeft = (_rest: Record<string, never>) => {};
/** The table's largest value (`COUNTER_LIMIT`). */
const LIMIT = 1_000_000;
const PLAY_ZONES: readonly PlayZone[] = ["library", "hand", "graveyard", "exile", "command"];
const ENGINE_COUNTERS = new Map(Object.entries(COUNTERS).map(([key, name]) => [name, key]));
/** Card types as a type line orders them. */
const TYPE_ORDER = ["kindred", "enchantment", "artifact", "land", "planeswalker", "creature"];
const playingAt = (board: { seats: readonly (string | { playing: unknown })[] }, seat: number) => typeof board.seats[seat] === "object";
const playersOf = (board: Board) => board.seats.flatMap((seat, at) => typeof seat === "object" ? [{ at, player: seat.playing }] : []);
/** The token a permanent is, or copies. */
const tokenOf = <T,>(kind: { card: unknown } | { token: T } | { copy: { of: { card: unknown } | { token: T } } }): T | null =>
  "token" in kind ? kind.token : "copy" in kind && "token" in kind.copy.of ? kind.copy.of.token : null;
/** The card a permanent is, then the one it copies, by oracle id. */
const cardIds = (kind: Permanent["kind"]): string[] =>
  "card" in kind ? [kind.card.oracle_id] : "copy" in kind ? [...(kind.copy.card ? [kind.copy.card] : []), ...("card" in kind.copy.of ? [kind.copy.of.card.oracle_id] : [])] : [];
const parts = <P extends { merged?: readonly unknown[] | undefined }>(p: P): (P | NonNullable<P["merged"]>[number])[] => [p, ...(p.merged ?? [])];

/** What must be read before a board can be kept: the cards to show or name
 * that the playtest doesn't know, the makers of its tokens, and whether a
 * dealt deck needs its name. */
export function keepNeeds({ cards }: Session, { board, dropped }: BoardExport): { cards: string[]; makers: string[]; decks: boolean } {
  const field = board.battlefield.flatMap(parts), loose = playersOf(board).flatMap(({ player }) => PLAY_ZONES.flatMap((zone) => player[zone]));
  const named = new Set(dropped.flatMap(({ at }) => typeof at === "object" && "card" in at ? [at.card] : []));
  const ids = [...field.flatMap((p) => cardIds(p.kind)), ...dropped.flatMap(({ source }) => source ?? []),
    ...loose.flatMap((card) => named.has(card.handle) || card.exiled ? [card.oracle_id] : [])];
  return {
    cards: [...new Set(ids)].filter((id) => !Object.hasOwn(cards, id)).sort(),
    makers: [...new Set(field.flatMap((p) => tokenOf(p.kind)?.makers ?? []))].sort(),
    decks: [...field, ...loose].some(({ handle }) => dealtDeck(handle) > 0),
  };
}

const sameSet = (a: readonly string[], b: readonly string[]) => [...a].sort().join("\n") === [...b].sort().join("\n");
/** A token's name as the catalog prints it: the game adds "Token" to one named by its subtypes (CR 111.4). */
const printedName = ({ name }: OutToken) => name?.replace(/ Token$/, "");
/** Whether a catalog token is the one the game made, its size aside. */
const sameToken = (a: Token, b: OutToken) => a.name === printedName(b) && a.legendary === b.legendary && a.snow === b.snow &&
  sameSet(a.types, b.types) && sameSet(a.subtypes, b.subtypes) && sameSet(a.colors, b.colors);

export function keepBoard({ session, started, kept: { board, dropped }, round, cards: read, printings, decks, game, newId }: KeptGame): { action: BoardAction; rows: LostRow[]; moment: { turn: string; phase: string } } {
  const f = session.frame;
  const { seats: outSeats, active, battlefield, day_night, lands_played, monarch, step, turn: engineTurn, unexplained: _told, ...restOfBoard } = board;
  nothingLeft(restOfBoard);
  const rows: LostRow[] = [], made = new Map<string, TableCard>(), cards: Record<string, TableCard> = { ...read, ...session.cards };

  // The playtest seat of each of the engine's four: as the game began, unless
  // the playtest's players have changed since.
  const asBegun = engineSeats(f);
  const seats = asBegun.every((seat, at) => (seat !== null) === playingAt(started, at)) ? asBegun : asBegun.map((_, at) => playingAt(started, at) ? at : null);
  const seatOf = (at: number) => seats[at] ?? 0;
  const turn = round ?? turnsPlayed(started, active, engineTurn);
  const now = { turn, seat: seatOf(active) };

  const inGame = new Set([...started.battlefield.flatMap(parts).map((p) => p.handle),
    ...started.seats.flatMap((seat) => typeof seat === "object" ? PLAY_ZONES.flatMap((zone) => seat.playing[zone].map((card) => card.handle)) : [])]);
  const sentTokens = new Map(started.battlefield.flatMap(parts).flatMap((p) => { const token = tokenOf(p.kind); return token ? [[p.handle, token] as const] : []; }));
  const commanders = new Map(playersOf(board).flatMap(({ player }) => player.commanders.map((c) => [c.card, c] as const)));
  /** A handle the game began with is the playtest's own object; any other is
   * one the game made or a deck dealt. An id is a handle too, of 64 bytes. */
  const prefix = `${game.slice(0, 16)}:`;
  const idOf = (handle: string) => inGame.has(handle) && !dealtDeck(handle) ? handle : prefix + handle;
  /** Whether the playtest's object was in the game, or came from keeping it before. */
  const played = (id: string) => inGame.has(id) || id.startsWith(prefix);
  const added = (handle: string) => handle.startsWith(ADDED_WASTES);
  const wasOf = (handle: string): TableObject | undefined => f.objects[idOf(handle)];

  /** The game keeps no order in these: cards still there stay as the player arranged them, and new ones follow. */
  const arranged = (zone: Zone) => zone === "hand" || zone === "exile" || zone === "command";
  const place = (zone: Zone, id: string) => { const at = f.zones[zone].indexOf(id); return at < 0 ? f.zones[zone].length : at; };

  // ---------- what is lost ----------
  const seatNames = (seat: number) => seat ? f.opponents[seat - 1]?.name ?? makeOpponent(seat).name : "You";
  const whose = (seat: number) => seat ? `${seatNames(seat)}'s` : "your";
  const nameOf = (kind: Permanent["kind"]) => {
    const token = tokenOf(kind), id = cardIds(kind)[0];
    return token ? printedName(token) || "Nameless 2/2" : cards[id!]?.name ?? "A card";
  };
  const subjects = new Map<string, { title: string; hidden?: boolean; stolenBy?: number }>();
  for (const p of battlefield) for (const part of parts(p)) {
    const seat = seatOf(p.controller), hidden = part.face_down !== null && seat > 0;
    subjects.set(part.handle, { title: hidden ? `${whose(seat)} face-down card` : nameOf(part.kind), hidden, ...(p.controller !== p.owner ? { stolenBy: seat } : {}) });
  }
  for (const { at, player } of playersOf(board)) for (const zone of PLAY_ZONES) for (const card of player[zone]) {
    const seat = seatOf(at), foretold = typeof card.exiled === "object" && card.exiled !== null && "foretold" in card.exiled;
    const hidden = zone === "library" || (zone === "hand" && seat > 0) || card.exiled === "face_down" || (foretold && seat > 0);
    const where = zone === "exile" ? "face-down card in exile" : `card in ${whose(seat)} ${zone}`;
    subjects.set(card.handle, hidden ? { title: `A ${where}`, hidden } : { title: cards[card.oracle_id]?.name ?? "A card" });
  }
  const told = new Map<LostRow, Set<string>>();
  function lose(at: At, reason: string, source: string | null = null) {
    const subject = typeof at === "object" && "card" in at ? subjects.get(at.card) ?? { title: "A card" } : null;
    const text = subject?.title ?? (typeof at === "object" && "player" in at ? seatNames(seatOf(at.player)) : "The table");
    const title = text[0]!.toUpperCase() + text.slice(1);
    // Before the player agrees, a card they can't see stays unnamed, and so does what named it.
    const named = source && !subject?.hidden ? cards[source]?.name ?? null : null, from = named === title ? null : named;
    const same = rows.find((row) => row.title === title && row.reason === reason && row.source === from);
    const row = same ?? { title, reason, source: from, count: 0 }, about = told.get(row) ?? new Set();
    if (!same) rows.push(row);
    // Two effects lost on one card are one row of one card.
    row.count = told.set(row, about.add(JSON.stringify(at))).get(row)!.size;
  }
  for (const { at, kind, source, ...rest } of dropped) {
    nothingLeft(rest);
    const by = typeof at === "object" && "card" in at ? subjects.get(at.card)?.stolenBy : undefined;
    const stays = by !== undefined && (kind === "temporary_effect" || kind === "lasting_effect") ? ` It stays under ${whose(by)} control.` : "";
    lose(at, DROPPED[kind] + stays, source);
  }
  function amount(value: string, at: At): number {
    const n = Number(value);
    if (Math.abs(n) <= LIMIT) return n;
    lose(at, "A number too big for the playtest is lowered to 1,000,000.");
    return Math.sign(n) * LIMIT;
  }
  const countersOf = (list: OutCard["counters"], at: At) =>
    Object.fromEntries(list.flatMap(([name, value]) => { const n = amount(value, at); return n ? [[ENGINE_COUNTERS.get(name) ?? name, n]] : []; }));

  // ---------- cards ----------
  /** The playtest's card for a token the game made: the catalog's, found
   * through the card that made it, or one made from the game's own facts. */
  function tokenCard(token: OutToken): string {
    const { name: _name, legendary, snow, types, subtypes, colors, power, toughness, keywords, text, makers, ...rest } = token;
    nothingLeft(rest);
    const name = printedName(token);
    if (!name) return FACE_DOWN_COPY.oracle_id;
    const known = new Map(makers.flatMap((maker) => (printings[maker] ?? []).map((p) => [p.oracle_id, p] as const)));
    const alike = [...known.values()].map((p) => ({ p, facts: tokenFacts({ ...p, makers: [] }) })).filter(({ facts }) => sameToken(facts, token));
    const exact = alike.filter(({ facts }) => facts.power === power && facts.toughness === toughness);
    const found = exact.find(({ facts }) => facts.text === text) ?? (exact.length === 1 ? exact[0] : undefined);
    if (found) return found.p.oracle_id;
    const words = [...(legendary ? ["Legendary"] : []), ...(snow ? ["Snow"] : []), "Token",
      ...[...types].sort((a, b) => TYPE_ORDER.indexOf(a) - TYPE_ORDER.indexOf(b)).map((type) => type[0]!.toUpperCase() + type.slice(1))].join(" ");
    const facts = { name, type_line: subtypes.length ? `${words} — ${subtypes.join(" ")}` : words, oracle_text: text ?? "", power, toughness, faces: [],
      // The catalog prints no size for one that varies, so its picture still fits.
      image_normal: alike.find(({ facts }) => facts.power === null)?.p.image_normal ?? null,
      made: { colors, keywords, makers, ...(text === null ? { text_unknown: true as const } : {}) } };
    const like = JSON.stringify(facts);
    const again = [...made.values(), ...Object.values(cards)].find((card) => {
      const { name, type_line, oracle_text, power, toughness, faces, image_normal, made } = card;
      return made && JSON.stringify({ name, type_line, oracle_text, power, toughness, faces, image_normal, made }) === like;
    });
    const id = again?.oracle_id ?? `playtest:token:${newId()}`;
    if (!again) made.set(id, { oracle_id: id, ...facts });
    return id;
  }
  function cardOf({ handle, kind }: Permanent | Component): Pick<TableObject, "oracle_id" | "token" | "copied"> {
    // A dealt deck's commander, once a token copy here, is that card for good.
    if ("card" in kind) return { oracle_id: kind.card.oracle_id, token: false };
    const token = tokenOf(kind), sent = sentTokens.get(handle), was = wasOf(handle), had = was?.token ? was.oracle_id : was?.copied;
    // The playtest's own token, unless it has become another.
    const same = token && sent && sameToken(sent, token) && (sent.power ?? token.power) === token.power && (sent.toughness ?? token.toughness) === token.toughness;
    const shown = !token ? cardIds(kind).at(-1)! : same && had ? had : tokenCard(token);
    return "copy" in kind && kind.copy.card ? { oracle_id: kind.copy.card, token: false, copied: shown } : { oracle_id: shown, token: true };
  }
  const objects: Record<string, TableObject> = {};
  function put(handle: string, owner: number, card: Pick<TableObject, "oracle_id" | "token" | "copied">, more: Partial<TableObject>): string {
    const id = idOf(handle), was = f.objects[id], commander = commanders.get(handle);
    // The table gives a card new to it the row its type has.
    objects[id] = { id, ...card,
      ...(was?.printing && !card.token && was.oracle_id === card.oracle_id && { printing: was.printing }),
      role: commander ? "commander" : was?.role ?? "card", owner, controller: owner, tapped: false, face: 0, face_down: false, row: was?.row ?? "permanents",
      counters: {}, power: null, toughness: null, attached_to: null, cast_count: commander ? amount(commander.casts, { card: handle }) : 0, attacking: null, control: [], ...more };
    return id;
  }
  const faceNow = (handle: string, back: boolean) => back ? wasOf(handle)?.face || 1 : 0;
  const faceDown = ({ face_down }: Permanent | Component) => ({ face_down: face_down !== null,
    ...(face_down !== null && face_down !== "unknown" ? { face_down_kind: face_down } : {}) });
  /** When it entered and changed hands: as the playtest had it while that
   * still says what the game does, or else the latest that does. */
  function since(id: string, controller: number, p: Permanent): Pick<TableObject, "entered" | "control_changed"> {
    const was = f.objects[id], old = { ...(was?.entered ? { entered: was.entered } : {}), ...(was?.control_changed ? { control_changed: was.control_changed } : {}) };
    const held = heldSinceTurnBegan({ ...f, turn, active: now.seat, objects: { [id]: { controller, ...old } as TableObject } }, id);
    const thisTurn = old.entered?.turn === turn && old.entered.seat === now.seat;
    if (was && held === p.ready && thisTurn === p.entered_this_turn) return old;
    if (p.entered_this_turn) return { entered: now };
    if (p.ready) return {};
    return controller === now.seat ? { control_changed: now } : { entered: { turn: now.seat >= controller ? turn : turn - 1, seat: controller } };
  }

  // ---------- the battlefield ----------
  // Cards left out of the game stay where the playtest has them, unless it is another game by now.
  const sameTable = Object.keys(f.objects).some(played);
  const gone = new Set(seats.flatMap((seat, at) => seat !== null && !playingAt(board, at) ? [seat] : []));
  const stays = (id: string) => sameTable && !played(id) && !gone.has(f.objects[id]!.owner);
  const tops = (Object.keys(f.zones) as Zone[]).filter((zone) => zone !== "stack").flatMap((zone) => f.zones[zone].filter(stays).map((id) => ({ id, zone })));
  const oldest = f.zones.battlefield.filter(stays).sort((a, b) => (f.objects[a]!.timestamp ?? 0) - (f.objects[b]!.timestamp ?? 0));

  const unlinked = new Set(dropped.flatMap(({ kind, source }) => kind === "linked_exile" && source ? [source] : []));
  const leftInExile = tops.some(({ id, zone }) => zone === "exile" && !f.objects[id]!.foretold && !f.objects[id]!.on_adventure);
  const inPlay = battlefield.filter((p) => !added(p.handle));
  const onField = new Set([...oldest, ...inPlay.map((p) => idOf(p.handle))]);
  const bearers = new Map<number, string>();
  for (const [n, p] of inPlay.entries()) {
    const { handle, kind, owner: outOwner, controller: outController, entered_this_turn: _entered, ready: _ready, tapped, damage, counters, attached_to, class_level, prepared, monstrous,
      goaded_by, unlocked, back_face, face_down: _down, phased_out, ring_bearer, remembered, nothing_chosen, no_effect_running: _quiet, exiled_with, merged, unexplained: _none, ...rest } = p;
    nothingLeft(rest);
    const at = { card: handle }, id = idOf(handle), owner = seatOf(outOwner), controller = seatOf(outController), was = f.objects[id];
    const card = cardOf(p), down = faceDown(p), face = faceNow(handle, back_face), hurt = amount(damage, at);
    const under = (merged ?? []).map((part) => {
      const { handle: _handle, kind: _kind, owner: _owner, back_face: _back, face_down: _down, ...rest } = part;
      nothingLeft(rest);
      return { part, card: cardOf(part), down: faceDown(part) };
    });
    const answer = nothing_chosen ? "nothing" as const : remembered?.some((one) => one.chosen === "player" || one.chosen === "hidden") ? lose(at, DROPPED.remembered_choice)
      : remembered?.length ? remembered as Chosen[] : undefined;
    const isRoom = (one: typeof card) => { const played = playedCard(cards, one) as TableCard | undefined; return !!played && hasType(played, "Room"); };
    const locked = [{ card, down }, ...under].some((part) => !part.down.face_down && isRoom(part.card)) ? (["left", "right"] as const).filter((half) => !unlocked.includes(half)) : [];
    const goaded = [...new Set(goaded_by.map(seatOf))].sort((a, b) => a - b);
    const chain = was?.control.filter((seat) => !gone.has(seat)) ?? [];
    const covered = under.map(({ part, card, down }) => put(part.handle, seatOf(part.owner), card, { face: faceNow(part.handle, part.back_face), ...down }));
    const host = attached_to && "permanent" in attached_to ? idOf(attached_to.permanent) : null;
    put(handle, owner, card, {
      controller, control: was && (chain.at(-1) ?? owner) === controller ? chain : controller === owner ? [] : [controller],
      tapped, face, ...down, ...(down.face_down ? { row: "creatures" as const } : {}), counters: countersOf(counters, at),
      attached_to: host && onField.has(host) ? host : null, ...(attached_to && "player" in attached_to ? { attached_player: seatOf(attached_to.player) } : {}),
      timestamp: oldest.length + n + 1, ...since(id, controller, p), ...(covered.length ? { covered } : {}),
      ...(hurt ? { damage: hurt } : {}), ...(class_level === 2 || class_level === 3 ? { class_level } : {}), ...(locked.length ? { locked } : {}),
      ...(prepared ? { prepared } : {}), ...(monstrous ? { monstrous } : {}), ...(phased_out ? { phased_out } : {}), ...(goaded.length ? { goaded } : {}),
    });
    if (answer) objects[id]!.remembered = { answer, shown: shownBy({ objects }, id) };
    // One that also exiled a card the board can't link, or may have exiled one left out, is asked about again.
    if (exiled_with && !leftInExile && !unlinked.has(cardIds(kind)[0] ?? "")) objects[id]!.exiled_with = { cards: exiled_with.filter((card) => !added(card)).map(idOf), shown: shownBy({ objects }, id) };
    if (ring_bearer) bearers.set(controller, id);
  }

  // ---------- the players ----------
  const lists = new Map<string, string[]>();
  const listOf = (zone: Zone, seat: number) => lists.get(`${zone}:${seat}`) ?? lists.set(`${zone}:${seat}`, []).get(`${zone}:${seat}`)!;
  function putCard(card: OutCard, zone: PlayZone, owner: number) {
    const { handle, oracle_id, counters, exiled, unexplained: _none, ...rest } = card, at = { card: handle }, id = idOf(handle), was = f.objects[id];
    nothingLeft(rest);
    if (added(handle)) return;
    const more: Partial<TableObject> = { counters: countersOf(counters, at) };
    if (was && f.zones[zone].includes(id)) more.face = was.face;
    if (exiled === "face_down") more.face_down = true;
    else if (exiled && exiled !== "face_up") {
      if ("foretold" in exiled) Object.assign(more, { face_down: true, foretold: exiled.foretold.this_turn ? now
        : was?.foretold && (was.foretold.turn !== turn || was.foretold.seat !== now.seat) ? was.foretold : { turn: turn - 1, seat: owner } });
      // The playtest has no mark for a card cast from exile on a later turn (CR 702.170d, 702.185b).
      else if ("plotted" in exiled || "warped" in exiled) lose(at, DROPPED.play_permission);
      else {
        more.on_adventure = true;
        if (exiled.on_adventure.by != null && seatOf(exiled.on_adventure.by) !== owner) lose(at, DROPPED.play_permission);
      }
    }
    listOf(zone, owner).push(put(handle, owner, { oracle_id, token: false }, more));
  }
  const dealt = new Map<number, number>();
  for (const { handle, owner } of battlefield.flatMap(parts)) if (dealtDeck(handle)) dealt.set(seatOf(owner), dealtDeck(handle));
  function playerOf(at: number, player: Playing): Frame["player"] & { life: number } {
    const { life, starting_life: _forty, counters, mana, citys_blessing, ring_temptations, commanders: _read, library, hand, graveyard, exile, command, unexplained: _none, ...rest } = player;
    nothingLeft(rest);
    const seat = seatOf(at), zones = { library, hand, graveyard, exile, command }, on = { player: at };
    for (const zone of PLAY_ZONES) for (const card of arranged(zone) ? [...zones[zone]].sort((a, b) => place(zone, idOf(a.handle)) - place(zone, idOf(b.handle))) : zones[zone]) {
      if (dealtDeck(card.handle)) dealt.set(seat, dealtDeck(card.handle));
      putCard(card, zone, seat);
    }
    const some = <K extends string>(values: Readonly<Partial<Record<K, string>>>) =>
      Object.fromEntries(Object.entries<string | undefined>(values).flatMap(([key, value]) => { const n = value === undefined ? 0 : amount(value, on); return n ? [[key, n]] : []; })) as Partial<Record<K, number>>;
    const was = seat ? f.opponents[seat - 1] : f.player, floating = some(mana), temptations = amount(ring_temptations, on);
    const damage = [...commanders.values()].flatMap((c) => { const n = amount(c.damage[at] ?? "0", on); return n && !added(c.card) ? [[idOf(c.card), n]] : []; });
    const bearer = bearers.get(seat) ?? (was?.ring_bearer && oldest.includes(was.ring_bearer) ? was.ring_bearer : undefined);
    return {
      life: amount(life, on), counters: some(counters), monarch: monarch === at, initiative: false, top_revealed: false,
      ...(Object.keys(floating).length ? { mana: floating } : {}), ...(citys_blessing ? { citys_blessing } : {}), ...(temptations ? { temptations } : {}), ...(bearer ? { ring_bearer: bearer } : {}),
      commander_damage: { ...Object.fromEntries(Object.entries(was?.commander_damage ?? {}).filter(([id]) => sameTable && !played(id) && tops.some((top) => top.id === id))), ...Object.fromEntries(damage) },
    };
  }
  const states = new Map(playersOf(board).filter(({ at }) => seats[at] !== null).map(({ at, player }) => [seatOf(at), playerOf(at, player)] as const));
  const opponents: Frame["opponents"] = Array.from({ length: Math.max(f.opponents.length, ...states.keys(), ...gone) }, (_, n) => {
    const seat = n + 1, was = f.opponents[n] ?? makeOpponent(seat), state = states.get(seat), deckId = dealt.get(seat);
    // Whoever left the game is out of the playtest too, with all they own.
    if (!state) return { ...was, monarch: false, commander_damage: {}, ring_bearer: undefined, ...(gone.has(seat) ? { defeated_turn: turn } : {}) };
    const deck = was.deck ?? (deckId ? { id: deckId, name: decks[deckId] ?? "A deck" } : null);
    return { name: was.name, defeated_turn: null, deck, opening: deck ? { mulligans: 0, ...was.opening, stage: "playing" as const, bottom: [] } : null, ...state };
  });
  const { life, ...player } = states.get(0) ?? { ...f.player, life: f.life };

  // ---------- cards left out of the game ----------
  const live = (seat: number) => seat === 0 || opponents[seat - 1]?.defeated_turn === null;
  const present = new Set([...Object.keys(objects), ...tops.map(({ id }) => id)]);
  for (const { id, zone } of tops) {
    const { attacking_permanent: _target, blocking: _blocks, covered: pile, attached_player, goaded: goads, ...obj } = f.objects[id]!;
    const control = obj.control.filter(live), covered = pile?.filter(stays), goaded = goads?.filter(live);
    for (const under of covered ?? []) { objects[under] = f.objects[under]!; present.add(under); }
    objects[id] = { ...obj, attacking: null, control, controller: control.at(-1) ?? obj.owner,
      attached_to: obj.attached_to && onField.has(obj.attached_to) ? obj.attached_to : null, ...(attached_player !== undefined && live(attached_player) ? { attached_player } : {}),
      ...(covered?.length ? { covered } : {}), ...(goaded?.length ? { goaded } : {}), ...(zone === "battlefield" ? { timestamp: oldest.indexOf(id) + 1 } : {}) };
    if (zone === "battlefield") continue;
    const list = listOf(zone, obj.owner), next = list.findIndex((other) => place(zone, other) > place(zone, id));
    list.splice(!arranged(zone) ? f.zones[zone].filter((other) => f.objects[other]!.owner === obj.owner).indexOf(id) : next < 0 ? list.length : next, 0, id);
  }
  const effects = f.effects?.filter((e) => sameTable && e.cards.length && !e.seats.length && e.cards.every((id) => present.has(id) && !played(id)))
    .map((e) => e.source?.id && !present.has(e.source.id) ? { ...e, source: { ...e.source, id: null } } : e);
  const zone = (name: Zone) => Array.from({ length: opponents.length + 1 }, (_, seat) => listOf(name, seat)).flat(), exile = zone("exile");
  for (const { id } of tops) {
    const link = objects[id]!.exiled_with;
    if (link) objects[id]!.exiled_with = { ...link, cards: link.cards.filter((card) => exile.includes(card)) };
  }

  const numbered = round !== null || turnsKnown(started, board);
  if (!numbered) rows.push({ title: "Turn number", reason: "A player left, or a turn was added or skipped, so it may be off.", source: null, count: 1 });
  const phase = step === "postcombat_main" ? "second main phase" : "first main phase";
  return {
    moment: { turn: `${board.active ? `Seat ${board.active + 1}'s` : "your"} turn${numbered ? ` ${turn}` : ""}`, phase },
    rows,
    action: { type: "board", made: [...made.values()], frame: {
      objects, life, player, opponents, turn, active: now.seat, day_night: day_night ?? "neither",
      phase: (Object.keys(STEPS) as Frame["phase"][]).find((phase) => STEPS[phase] === step) ?? "main",
      zones: { library: zone("library"), hand: zone("hand"), command: zone("command"), companion: zone("companion"), graveyard: zone("graveyard"), exile, stack: [],
        battlefield: [...f.zones.battlefield.filter((id) => onField.has(id)), ...[...onField].filter((id) => !f.zones.battlefield.includes(id))] },
      ...(lands_played ? { lands_played } : {}), ...(effects?.length ? { effects } : {}),
    } },
  };
}
/** Whether `turnsPlayed` can say: nobody has left, and no turn was added or skipped. */
function turnsKnown(started: BoardStart, board: Board): boolean {
  const live = started.seats.flatMap((_, at) => playingAt(started, at) ? [at] : []);
  return live.every((at) => playingAt(board, at)) && live[(live.indexOf(started.active) + board.turn - started.turn) % live.length] === board.active;
}
/** Your turn count by the turns taken since the game began, for a round
 * that isn't known. */
function turnsPlayed(started: BoardStart, active: number, engineTurn: number): number {
  const live = started.seats.flatMap((_, at) => playingAt(started, at) ? [at] : []);
  const begun = Math.floor((started.turn - 1) / 4) + 1, passed = live.indexOf(started.active) + engineTurn - started.turn;
  return begun + Math.max(0, Math.floor(passed / live.length));
}
