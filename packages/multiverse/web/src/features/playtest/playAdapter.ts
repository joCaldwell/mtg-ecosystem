import type { PlayAdapter, PlayManaChoice, PlayMenuItem, PlayPlace } from "@multiverse/game-ui";
import type { PlaytestAction, PlaytestView, TableRow, TokenPrinting, Zone } from "../../api/client.ts";
import type { LibraryAction } from "./LibraryPanel.tsx";
import { playedCard } from "@mtg-ecosystem/deck-builder/playtest";
import { damageBadge } from "@multiverse/game-ui/badges";
import { ROW_LABELS, TABLE_ZONES, faceOf } from "../../domain/table.ts";
import {
  COUNTER_LABELS, DAMAGE_KEY, SHARED_ZONES, commanderIn, commanderTax, counterBadge, counterLabel, hasCompanion, isPlaneswalker, openingOf, opponentsOf,
  playerState, publicNames, seatId, seatName, seatOf, shownFaces,
  type CounterKind, type PlayerCounterKey,
} from "./playModel.ts";

/** Counter rows every card's panel offers; other known kinds are suggested by name. */
const COMMON_COUNTERS: readonly string[] = ["p1p1", "m1m1", "loyalty", "generic"];
/** The counter panel's marked-damage row: counter names are trimmed, so no counter has this key. */
const MARKED_DAMAGE = " damage";
/** A text's lines without their reminder text. */
const plainLines = (text: string | null | undefined) => (text ?? "").split("\n").map((line) => line.replace(/\s*\([^)]*\)/g, "").trim()).filter(Boolean);
/** A face's printed abilities by kind: a line with a cost and colon is
 * activated (CR 602.1), one starting When, Whenever or At is triggered
 * (CR 603.1). Reminder text and an ability word (CR 207.2c) are dropped. */
export function printedAbilities(text: string | null | undefined): { activated: string[]; triggered: string[] } {
  const lines = plainLines(text);
  const body = (line: string) => line.replace(/^[A-Z][\w' ,-]* — /, "");
  return {
    activated: lines.filter((line) => /^[^"]*?:/.test(body(line))),
    triggered: lines.filter((line) => /^(When|Whenever|At)\b/.test(body(line))),
  };
}
/** The modes printed under a spell's own "Choose …" line, or under an ability's
 * (`ability`, one of `printedAbilities`): the bulleted lines, a Spree card's +
 * lines or a Season's {P} lines (CR 700.2), and whether one may be chosen
 * again (CR 700.2d). A display hint only: nothing counts them. */
export function printedModes(text: string | null | undefined, ability?: string): { modes: string[]; again: boolean } {
  const lines = plainLines(text), { activated, triggered } = printedAbilities(text);
  const mode = /^([•+] |(\{P\})+ — )/;
  // A mode or a Saga's chapter that itself says "choose" is not the spell's line.
  const at = lines.findIndex((line, i) => mode.test(lines[i + 1] ?? "") && (ability === undefined
    ? /\bchooses?\b|^(Spree|Tiered)\b/i.test(line) && !mode.test(line) && !/^(As\b|[IVX, ]+ — )/.test(line) && !activated.includes(line) && !triggered.includes(line)
    : line === ability));
  if (at < 0) return { modes: [], again: false };
  const under = lines.slice(at + 1), end = under.findIndex((line) => !mode.test(line));
  return { modes: (end < 0 ? under : under.slice(0, end)).map((line) => line.replace(/^[•+] /, "").replace(/\.$/, "")), again: /same mode more than once/.test(lines[at]!) };
}
/** Keywords that add a cost to a spell: Buyback, Kicker, Multikicker, Entwine,
 * Offering, Replicate, Conspire, Retrace, Escalate, Jump-start, Casualty,
 * Squad, Bargain, Gift, Offspring and Teamwork (CR 702.27a, 702.33, 702.42a,
 * 702.48a, 702.56a, 702.78a, 702.81a, 702.120a, 702.133a, 702.153a, 702.157a,
 * 702.166a, 702.174a, 702.175a, 702.194a). Spree's and Tiered's go with their modes. */
const COST_KEYWORD = /^((?:Sticker k|K)icker|Multikicker|Buyback|Entwine|Replicate|Conspire|Retrace|Escalate|Jump-start|Casualty|Squad|Bargain|Gift an?|Offspring|Teamwork|[A-Z]\w+ offering)\b(?! costs\b| — Whenever\b)/;
const ADDITIONAL = /^(?:[^—]+ — )?As an additional cost to cast this spell, (?:you may )?/;
/** The additional costs printed on a face (CR 118.8), as printed, and which
 * may be paid several times. A display hint only: any other is the player's
 * own words. */
export function printedCosts(text: string | null | undefined): { cost: string; again: boolean }[] {
  const costs = plainLines(text).flatMap((line) => {
    if (ADDITIONAL.test(line)) {
      const cost = line.replace(ADDITIONAL, "").split(/\.(?: |$)/)[0]!;
      return [{ cost: cost[0]!.toUpperCase() + cost.slice(1), again: /any number of times/.test(cost) }];
    }
    if (!COST_KEYWORD.test(line)) return [];
    // "Kicker {A} and/or {B}" is two kickers (CR 702.33b).
    const [first, second] = line.replace(/\.$/, "").split(" and/or ");
    return [first!, ...(second ? [`Kicker ${second}`] : [])].map((cost) => ({ cost, again: /^(Multikicker|Replicate|Squad|Escalate)\b/.test(cost) }));
  });
  return costs.filter(({ cost }, i) => costs.findIndex((other) => other.cost === cost) === i);
}
type ManaColor = PlayManaChoice["mana"][number];
const MANA: readonly ManaColor[] = ["W", "U", "B", "R", "G", "C"];
const COUNTS = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
/** A face's printed mana productions, reminder text included (a basic land's
 * only text): each "Add" option of an activated ability (CR 605.1a), with its
 * cost, and a written count "in any combination of colors" (CR 106.1a) as
 * `combination`. A display hint only; the chooser offers every colour as well. */
export function printedMana(text: string | null | undefined): { mana: ManaColor[]; cost: string; combination?: number }[] {
  return (text ?? "").split("\n").flatMap((raw) => {
    const line = raw.trim().replace(/^\((.*)\)$/, "$1"), colon = line.indexOf(":");
    const cost = line.slice(0, colon).replace(/^[A-Z][\w' ,-]* — /, "").trim(), effect = line.slice(colon + 1);
    // A quoted ability is granted to other permanents, not this one's.
    if (colon < 0 || line.slice(0, colon).includes("\"") || !/\bAdd\b/.test(effect)) return [];
    const combination = COUNTS.indexOf(/\bAdd (\w+) mana in any combination of colors/.exec(effect)?.[1] ?? "") + 1;
    if (combination) return [{ mana: [], cost, combination }];
    const any = /any (color|type)/.test(effect) ? MANA.filter((c) => c !== "C" || /any type/.test(effect)).map((c) => [c]) : [];
    const parts = any.length ? any : effect.split(/,? or |, /).map((part) => [...part.matchAll(/\{([WUBRGC])\}/g)].map((m) => m[1] as ManaColor));
    return parts.filter((mana) => mana.length).map((mana) => ({ mana, cost }));
  });
}
export type Destination = Zone | "library-bottom";
type Move = Extract<PlaytestAction, { type: "move" }>;
export type MoveIntent = NonNullable<Move["intent"]>;
type Route = Omit<Move, "type" | "ids">;
/** How a card enters play: a land is played; an instant or sorcery is cast
 * onto the stack and later resolves off it; any other
 * card is a permanent spell. Read from the face it shows. */
type CardKind = "land" | "spell" | "permanent";
export type DayNight = "neither" | "day" | "night";

const DESTINATIONS: { to: Destination; label: string; hint?: string }[] = [
  { to: "hand", label: "Hand", hint: "H" },
  { to: "battlefield", label: "Battlefield", hint: "B" },
  { to: "graveyard", label: "Graveyard", hint: "G" },
  { to: "exile", label: "Exile", hint: "E" },
  { to: "library", label: "Library top", hint: "L" },
  { to: "library-bottom", label: "Library bottom", hint: "Shift+L" },
  { to: "command", label: "Command zone", hint: "C" },
  { to: "companion", label: "Companion" },
  { to: "stack", label: "Stack" },
];

/** The manual table's meaning for each gesture: every result is an existing
 * playtest action, and the server stays the judge of what is allowed. */
type Frame = PlaytestView["session"]["frame"];
/** An edit computed from the table it lands on: edits queue behind saves in
 * flight, so toggles and absolute values read the latest frame. */
export type LateAction = (latest: PlaytestView) => PlaytestAction | null;

/** Table panels the adapter opens in the host. */
export interface TableHost {
  tapAttackers: boolean;
  /** The pile browsed in the Gallery: a zone, or another seat's `zone:seat`. */
  browsing?: string | null;
  /** Opens a pile's Gallery, or closes it while it shows. */
  openGallery(pile: string): void;
  /** Opens or closes the library panel. */
  openLibrary(): void;
  /** Opens the token search for a seat (0 is you). */
  openToken?(seat: number): void;
  /** The seat whose token search is open. */
  tokenFor?: number | null;
  /** Asks how many of a dropped stack attack a seat; the host declares that
   * many of `ids`, from the end, through `attack`. */
  askAttack?(ids: readonly string[], seat: number): void;
  /** Opens the choice of deck a seat plays. */
  chooseDeck?(seat: number): void;
  /** The tokens a card makes, by its oracle id, once read (Scryfall's
   * related cards, deck-builder `tokenPrintings`). */
  tokensOf?(oracleId: string): readonly TokenPrinting[] | undefined;
  /** Opens the dialog that records an effect on these permanents and players. */
  addEffect?(cards: readonly string[], seats: readonly number[]): void;
  /** What the player is picking on the table: a stack object's targets, a
   * host for a permanent, or a seat to give permanents to. */
  picking?: PlaytestPick | null;
  /** Starts a pick, or ends it with null. */
  pick?(next: PlaytestPick | null): void;
  /** Opens the stage that puts these hand cards back on the library. */
  putBack?(ids: readonly string[]): void;
  /** Opens the mana chooser on a permanent. */
  addMana?(id: string): void;
  /** Asks whether a permanent merges over or under another. */
  askMerge?(id: string, into: string): void;
}

/** A pick on the table, started from a menu, or by an Aura `arriving` from
 * that zone (resolving off the stack, or cast from another): it arrives on
 * its host in one step. */
export type PlaytestPick = { readonly kind: "targets" | "merge"; readonly id: string } | { readonly kind: "attach"; readonly id: string; readonly arriving?: Zone } | { readonly kind: "control"; readonly ids: readonly string[] };

/** A pick whose source is still where it started: a stack object's targets
 * while on the stack, an arriving Aura in the zone it comes from, the rest
 * while a source is on the battlefield. */
export function livePick(view: PlaytestView, pick: PlaytestPick | null | undefined): PlaytestPick | null {
  const { zones } = view.session.frame;
  if (!pick) return null;
  if (pick.kind === "control") return pick.ids.some((id) => zones.battlefield.includes(id)) ? pick : null;
  const from = pick.kind === "targets" ? "stack" : pick.kind === "attach" && pick.arriving || "battlefield";
  return zones[from].includes(pick.id) ? pick : null;
}

type Session = PlaytestView["session"];
function cardKind(s: Session, id: string): CardKind {
  const obj = s.frame.objects[id], type = faceOf(s.cards[obj.oracle_id], obj.face).type_line ?? "";
  return /\bLand\b/.test(type) ? "land" : /\b(Instant|Sorcery)\b/.test(type) ? "spell" : "permanent";
}
/** Where a stack object goes as it resolves (deck-builder `resolvesTo`): an
 * ability is only gone; the face a spell shows sends an Adventure into exile
 * (CR 716.3d), any other instant or sorcery into its owner's graveyard (CR
 * 608.2n), the rest onto the battlefield (CR 608.3). */
export function resolvesInto(s: Session, id: string): "graveyard" | "exile" | "battlefield" {
  const obj = s.frame.objects[id];
  if (obj.ability) return "graveyard";
  return cardKind(s, id) !== "spell" ? "battlefield"
    : /\bAdventure\b/.test(faceOf(s.cards[obj.oracle_id], obj.face).type_line ?? "") ? "exile" : "graveyard";
}

/** `shown` is the seat whose board the table shows (0, yours): its seat menu
 * attacks with that player's creatures. `side` is the seat whose hand, piles
 * and panel the table shows: its library, opening and player edits. */
export function playtestActions(view: PlaytestView, act: (action: PlaytestAction | LateAction) => void, host: TableHost, shown = 0, side = 0) {
  const s = view.session, f = s.frame;
  const later = (build: (frame: Frame, latest: PlaytestView) => PlaytestAction | null) => act((latest) => build(latest.session.frame, latest));
  const opening = openingOf(view, side);
  const bottomOf = (latest: PlaytestView) => openingOf(latest, side)?.bottom ?? [];
  /** The side's part of a zone: the cards it owns, or all of a shared zone. */
  const own = (zone: Zone, frame = f) => SHARED_ZONES.has(zone) ? frame.zones[zone] : frame.zones[zone].filter((id) => frame.objects[id]?.owner === side);
  const mine = side ? { seat: side } : {};
  const zoneOf = (id: string) => TABLE_ZONES.find((zone) => f.zones[zone].includes(id));
  const exists = (id: string) => !!f.objects[id];
  // Names other players may see: face-down permanents are numbered, not named.
  const name = publicNames(view);
  const kindOf = (id: string) => cardKind(s, id);
  const order = TABLE_ZONES.flatMap((zone) => f.zones[zone]);
  const inTableOrder = (ids: readonly string[]) => ids.filter(exists).sort((a, b) => order.indexOf(a) - order.indexOf(b));
  const companion = hasCompanion(view, side);
  const reachable = (to: Destination) => to !== "companion" || companion;
  // Seats still in the game, numbered from 1; you are seat 0.
  const seats = opponentsOf(view).flatMap((o, i) => o.defeated_turn === null ? [{ seat: i + 1, name: o.name }] : []);
  const live = (seat: number) => seats.some((x) => x.seat === seat);
  /** Every player still in the game, you first: whom a creature may attack. */
  const players = [{ seat: 0, name: seatName(view, 0) }, ...seats];
  const inGame = (seat: number) => seat === 0 || live(seat);
  const onBattlefield = (id: string) => f.zones.battlefield.includes(id);
  /** A block mark is the player's to place, like an attack mark: permanents
   * not attacking, on an attacker another player controls. */
  const canBlock = (ids: readonly string[], attacker: string) => onBattlefield(attacker) && f.objects[attacker].attacking !== null
    && ids.every((id) => onBattlefield(id) && f.objects[id].attacking === null && f.objects[id].controller !== f.objects[attacker].controller);
  const block = (ids: readonly string[], attackers: readonly string[] | null) =>
    act({ type: "block", ids: inTableOrder(ids), attackers: attackers?.length ? inTableOrder(attackers) : null });
  /** An attack mark is the player's to place: any permanent on the
   * battlefield, whoever controls it (the playtest plays every seat). Which
   * may really attack is the engine's to judge. */
  const canAttack = (id: string) => !!f.objects[id] && onBattlefield(id);
  /** Whether it may be marked attacking this player: never its own controller. */
  const canAttackSeat = (id: string, seat: number) => inGame(seat) && canAttack(id) && f.objects[id].controller !== seat;
  /** Only for the bulk shortcut. Individual marks ignore type and lane. */
  const looksCreature = (id: string) => {
    const obj = f.objects[id]!;
    return obj.face_down || obj.row === "creatures" || /\bCreature\b/.test(faceOf(s.cards[obj.oracle_id], obj.face).type_line ?? "");
  };
  /** Distinguish a seat from a permanent on its board. */
  const attacksAt = (id: string, seat: number, permanent?: string) => {
    const obj = f.objects[id]!;
    return obj.attacking === seat && (permanent === undefined ? !obj.attacking_permanent : obj.attacking_permanent?.id === permanent);
  };
  function attack(ids: readonly string[], seat: number | null, permanent?: string) {
    const field = inTableOrder(ids).filter((id) => seat === null ? f.objects[id].attacking !== null
      : (permanent ? canAttack(id) && id !== permanent : canAttackSeat(id, seat)) && !attacksAt(id, seat, permanent));
    if (field.length) act({ type: "attack", ids: field, defender: seat, ...(permanent ? { permanent } : {}),
      ...(seat !== null && host.tapAttackers ? { tap: true } : {}) });
  }
  /** Gives control of permanents to a seat, or takes it for the side. */
  function giveControl(ids: readonly string[], seat: number) {
    if (!inGame(seat)) return;
    const field = inTableOrder(ids).filter((id) => onBattlefield(id) && f.objects[id].controller !== seat);
    if (field.length) act({ type: "control", ids: field, seat });
  }
  /** Always sent: the same count seats no one but is still the choice the
   * next game starts with. */
  function setOpponents(count: number) {
    later(() => ({ type: "opponents", count }));
  }
  /** The seat a panel acts on: the side's own, or another seat's handle. */
  const seatNumber = (handle?: string) => handle === undefined ? side : seatOf(handle);

  /** Puts cards somewhere. Without an intent it is only a move: nothing is
   * cast or played, so no total or commander tax counts it. */
  function moveTo(ids: readonly string[], to: Destination, row?: TableRow, index?: number, intent?: MoveIntent, faceDown?: boolean) {
    const live = inTableOrder(ids);
    if (!live.length || !reachable(to)) return;
    if (to === "library-bottom") act({ type: "move", ids: live, zone: "library" });
    else act({ type: "move", ids: live, zone: to, row, index: to === "library" && index === undefined ? 0 : index,
      ...(intent ? { intent } : {}), ...(faceDown ? { face_down: true } : {}) });
  }
  /** Moves each card by its own route, as one undo step: one move when they
   * all share it, otherwise a batch of moves. */
  function routed(ids: readonly string[], route: (id: string) => Route | null) {
    const groups = routes(ids, route);
    if (groups.length === 1) act(groups[0]!);
    else if (groups.length) act({ type: "batch", actions: groups });
  }
  function routes(ids: readonly string[], route: (id: string) => Route | null): Move[] {
    const groups: Move[] = [];
    for (const id of inTableOrder(ids)) {
      const r = route(id);
      if (!r) continue;
      const same = groups.find((m) => JSON.stringify({ ...m, type: undefined, ids: undefined }) === JSON.stringify({ ...r, type: undefined, ids: undefined }));
      if (same) same.ids.push(id);
      else groups.push({ type: "move", ids: [id], ...r });
    }
    return groups;
  }
  /** Double-click or Play/Cast: a land from the hand is played; an instant or
   * sorcery goes onto the stack; another card is cast onto the battlefield.
   * One Aura cast that way asks what it goes on; cast again while it asks, it
   * attaches to nothing. */
  function cast(ids: readonly string[]) {
    const [id] = ids, from = id && ids.length === 1 ? zoneOf(id) : undefined;
    if (id && from && from !== "stack" && from !== "battlefield") {
      if (asksHost(id, from)) return;
      if (pick?.kind === "attach" && pick.id === id) host.pick?.(null);
    }
    routed(ids, (id) => {
      const kind = kindOf(id), from = zoneOf(id);
      if (from === "stack" || from === "battlefield") return null;
      if (kind === "land") return from === "hand" ? { zone: "battlefield", intent: "land" } : { zone: "battlefield" };
      return kind === "spell" ? { zone: "stack", intent: "cast" } : { zone: "battlefield", intent: "cast" };
    });
  }
  /** Whether the face it shows is an Aura's (CR 303.4) or an Equipment's or
   * Fortification's (CR 301.5, 301.6): what a drag attaches. */
  function attachment(id: string): "aura" | "gear" | null {
    const obj = f.objects[id];
    // Exile turns its face-down card up as it leaves, so that one still shows what it is.
    if (!obj || (obj.face_down && zoneOf(id) !== "exile") || obj.ability) return null;
    const type = faceOf(s.cards[obj.oracle_id], obj.face).type_line ?? "";
    return /\bAura\b/.test(type) ? "aura" : /\b(Equipment|Fortification)\b/.test(type) ? "gear" : null;
  }
  /** Whether an attachment is also a creature, by the face it shows. */
  const fights = (id: string) => /\bCreature\b/.test(faceOf(s.cards[f.objects[id].oracle_id], f.objects[id].face).type_line ?? "");
  /** A handle `id` could be attached to: another permanent or a seat in the
   * game, not where it is already nor one that hangs from it (a cycle). */
  function hostFor(id: string, handle: string): Target | null {
    const source = f.objects[id]!, seat = seatOf(handle);
    if (seat !== null) return inGame(seat) && source.attached_player !== seat ? { seat } : null;
    if (zoneOf(handle) !== "battlefield" || handle === source.attached_to) return null;
    for (let at: string | null | undefined = handle; at; at = f.objects[at]?.attached_to) if (at === id) return null;
    return { id: handle };
  }
  /** What dropping these on a card or seat attaches, and to what: one Aura
   * from anywhere, or one Equipment on the battlefield, on a permanent; an
   * Aura on a seat. An Equipment that is also a creature still attacks and
   * blocks, so it attaches only on its controller's side. */
  function attaching(ids: readonly string[], place: PlayPlace): { id: string; to: Target } | null {
    const [id] = ids, kind = ids.length === 1 && id ? attachment(id) : null, handle = place.card ?? place.zone;
    if (!id || !kind || (!place.card && (kind !== "aura" || seatOf(handle) === null))) return null;
    if (kind === "gear" && (!onBattlefield(id) || (fights(id) && f.objects[place.card!]?.controller !== f.objects[id].controller))) return null;
    const to = hostFor(id, handle);
    return to && { id, to };
  }
  /** Attaches a card, as one step with its arrival when it is not on the battlefield yet. */
  function attach(id: string, to: Target, intent = dragIntent(id, "battlefield")) {
    batch([...(onBattlefield(id) ? [] : [{ type: "move" as const, ids: [id], zone: "battlefield" as const, ...(intent ? { intent } : {}) }]),
      "seat" in to ? { type: "attach", id, host: null, player: to.seat } : { type: "attach", id, host: to.id }]);
  }
  /** Asks what an arriving Aura goes on; false when it isn't one, is already
   * asking or the table has nothing to choose. */
  function asksHost(id: string, arriving: Zone): boolean {
    if (attachment(id) !== "aura" || (pick?.kind === "attach" && pick.id === id)) return false;
    if (!host.pick || !(f.zones.battlefield.length || players.length > 1)) return false;
    host.pick({ kind: "attach", id, arriving });
    return true;
  }
  /** A spell on the stack resolves where the face it shows sends it; an
   * ability is only gone. An Aura goes on the one target recorded for it, or
   * asks what it goes on; resolved again while it asks, it attaches to nothing. */
  function resolve(ids: readonly string[]) {
    const [id] = ids;
    if (id && ids.length === 1 && zoneOf(id) === "stack") {
      const targets = f.objects[id].targets ?? [];
      const told = attachment(id) === "aura" && targets.length === 1 && !(pick?.kind === "attach" && pick.id === id)
        ? hostFor(id, "id" in targets[0]! ? targets[0].id : seatId(targets[0]!.seat)) : null;
      if (told) return attach(id, told);
      if (asksHost(id, "stack")) return;
    }
    if (pick?.kind === "attach" && pick.arriving === "stack") host.pick?.(null);
    routed(ids, (id) => zoneOf(id) !== "stack" ? null
      : { zone: resolvesInto(s, id), intent: "resolve" });
  }
  /** What a drag means: a permanent spell off the stack onto the
   * battlefield is a resolve (one dragged to the graveyard may have been
   * countered, so it only moves; the menu says which); onto the stack a
   * cast; a land or permanent from the hand onto the battlefield is played
   * or cast. Any other drag only moves the card. */
  function dragIntent(id: string, to: Zone): MoveIntent | undefined {
    const from = zoneOf(id), kind = kindOf(id);
    if (from === to) return undefined;
    if (from === "stack") return to === "battlefield" && kind !== "spell" ? "resolve" : undefined;
    // A land is played, never cast (CR 305.9): onto the stack it is only put.
    if (to === "stack") return kind === "land" ? undefined : "cast";
    if (from === "hand" && to === "battlefield") return kind === "land" ? "land" : kind === "permanent" ? "cast" : undefined;
    return undefined;
  }
  /** One undo step for any number of per-object edits. */
  function batch(actions: Extract<PlaytestAction, { type: "batch" }>["actions"]) {
    if (actions.length === 1) act(actions[0]);
    else if (actions.length) act({ type: "batch", actions });
  }
  function toggleTap(ids: readonly string[]) {
    later((lf) => {
      const field = ids.filter((id) => lf.zones.battlefield.includes(id));
      return field.length ? { type: "tap", ids: field, tapped: !field.every((id) => lf.objects[id].tapped) } : null;
    });
  }
  /** Turns every multi-face target to its next face, as one step. A fused
   * spell shows both halves already; a face-down permanent has no face to turn to until it is turned up. */
  function flip(ids: readonly string[]) {
    later((lf, latest) => {
      const edits = ids.filter((id) => lf.objects[id] && !lf.objects[id].fused && !(lf.objects[id].face_down && lf.zones.battlefield.includes(id))).flatMap((id) => {
        const obj = lf.objects[id], faces = playedCard(latest.session.cards, obj).faces.length;
        return faces > 1 ? [{ type: "edit" as const, id, face: (obj.face + 1) % faces }] : [];
      });
      return edits.length > 1 ? { type: "batch", actions: edits } : edits[0] ?? null;
    });
  }
  /** Turns battlefield targets face down, or face up when all already are. */
  function faceDown(ids: readonly string[]) {
    later((lf) => {
      const field = ids.filter((id) => lf.zones.battlefield.includes(id));
      return field.length ? { type: "face-down", ids: field, face_down: !field.every((id) => lf.objects[id].face_down) } : null;
    });
  }
  function toggleBottom(id: string) {
    act((latest) => {
      const bottom = bottomOf(latest);
      return { type: "bottom", ids: bottom.includes(id) ? bottom.filter((x) => x !== id) : [...bottom, id], ...mine };
    });
  }
  // A face-down permanent is a 2/2 creature whatever its real face (CR 708.2a).
  const primaryCounter = (id: string): CounterKind => {
    const obj = f.objects[id];
    return !obj.face_down && isPlaneswalker(s.cards[obj.oracle_id], obj.face) ? "loyalty" : "p1p1";
  };
  /** +/- on cards: loyalty on each face-up planeswalker, otherwise +1/+1, as
   * one step. Removing skips cards without that counter. */
  function stepCounter(ids: readonly string[], delta: number) {
    const field = ids.filter((id) => exists(id) && f.zones.battlefield.includes(id));
    const byKind = new Map<CounterKind, string[]>();
    for (const id of field) {
      const kind = primaryCounter(id);
      if (delta < 0 && !Object.hasOwn(f.objects[id].counters, kind)) continue;
      byKind.set(kind, [...(byKind.get(kind) ?? []), id]);
    }
    batch([...byKind].map(([name, group]) => ({ type: "counter" as const, ids: group, name, delta })));
  }
  function taxStep(id: string, delta: number) {
    later((lf) => {
      const obj = lf.objects[id];
      return obj && obj.cast_count + delta >= 0 ? { type: "edit", id, cast_count: obj.cast_count + delta } : null;
    });
  }
  function tokenCopy(ids: readonly string[]) {
    // The copy is the shown player's: the seat whose board or side is shown.
    batch(ids.filter((id) => exists(id) && f.zones.battlefield.includes(id))
      .map((id) => ({ type: "token" as const, copy_id: id, ...(shown ? { for: shown } : {}) })));
  }
  /** The position before `before` once the moving cards are lifted out. */
  function indexBefore(zone: Zone, before: string | null | undefined, moving: readonly string[]): number | undefined | "same" {
    if (!before) return undefined;
    if (moving.includes(before)) return "same";
    // Outside a shared zone a position counts the owner's cards (the side's).
    const index = own(zone).filter((id) => !moving.includes(id)).indexOf(before);
    return index < 0 ? undefined : index;
  }

  /** The cards a drop moves. A drag onto the hand that holds hand cards is a
   * reorder of those cards; other selected cards stay where they are. */
  function dropping(ids: readonly string[], place: PlayPlace): string[] {
    const moving = inTableOrder(ids);
    if (place.zone !== "hand") return moving;
    const inHand = moving.filter((id) => own("hand").includes(id));
    return inHand.length ? inHand : moving;
  }

  function actionsFor(ids: string[], zone: Zone | undefined): PlayMenuItem[] {
    const objs = ids.map((id) => f.objects[id]);
    const single = ids.length === 1 ? objs[0] : null;
    const card = single ? s.cards[single.oracle_id] : null;
    const items: PlayMenuItem[] = [];
    // Relevance, not rules: a row the card's printed data makes unlikely
    // (Foretell without foretell, Ring-bearer on a noncreature, mana from a
    // nonland without a mana ability) waits under More.
    const more: PlayMenuItem[] = [];
    const printedText = (id: string) => { const c = s.cards[f.objects[id].oracle_id]; return [c?.oracle_text, ...(c?.faces ?? []).map((x) => x.oracle_text)].join("\n"); };
    const turns = single && playedCard(s.cards, single);
    const flipItem = (): PlayMenuItem | null => single && turns && turns.faces.length > 1 && !single.fused && !(single.face_down && zone === "battlefield")
      ? { id: "flip", label: `Turn to ${faceOf(turns, (single.face + 1) % turns.faces.length).name}`, hint: "F", onSelect: () => flip([single.id]) }
      : null;
    if (single && zone === "hand" && opening?.stage === "choosing") {
      items.push({ id: "bottom", label: opening.bottom.includes(single.id) ? "Keep in hand" : "Put on the bottom",
        onSelect: () => toggleBottom(single.id) });
    }
    if (card?.emblem && zone === "command")
      return [{ id: "remove-token", label: "Remove emblem", tone: "cut", onSelect: () => act({ type: "remove-token", ids }) }];
    // An ability on the stack resolves, is copied or leaves; it is no card.
    const ability = single?.ability;
    if (single && ability) return [
      { id: "resolve", label: "Resolve", onSelect: () => resolve(ids) },
      ...targetItems(single.id), ...choiceItems(single),
      { id: "copy-ability", label: "Copy", onSelect: () => act({ type: "ability", source: single.id, kind: ability.kind, text: ability.text }) },
      { id: "remove-ability", label: "Remove from the stack", tone: "cut", separated: true, onSelect: () => moveTo(ids, "graveyard") },
    ];
    const zones = new Set(ids.map(zoneOf));
    const onField = zones.size === 1 && zones.has("battlefield");
    if (onField) {
      const tapped = objs.every((o) => o.tapped);
      items.push({ id: "tap", label: tapped ? "Untap" : "Tap", hint: "T", onSelect: () => toggleTap(ids) });
      if (single && host.addMana) (single.face_down || kindOf(single.id) === "land" || (card && printedMana(faceOf(card, single.face).oracle_text).length) ? items : more)
        .push({ id: "mana", label: "Add mana", onSelect: () => host.addMana!(single.id) });
    }
    const kinds = new Set(ids.map(kindOf));
    const castLabel = kinds.size === 1 && kinds.has("land") ? (zone === "hand" ? "Play land" : "Put onto battlefield")
      : kinds.has("land") ? "Play and cast" : "Cast";
    // Only a cast counts toward commander tax (CR 903.8) and the spells total.
    if (zone === "hand" || zone === "command" || zone === "graveyard" || zone === "exile") {
      items.push({ id: "cast", label: castLabel, onSelect: () => cast(ids) });
      if (kinds.has("permanent") && !kinds.has("land")) items.push({ id: "cast-stack", label: "Cast onto the stack", onSelect: () => moveTo(ids, "stack", undefined, undefined, "cast") });
      if (zone === "hand" || zone === "command") items.push({ id: "put", label: "Put onto battlefield", hint: "B", onSelect: () => moveTo(ids, "battlefield") });
      if (zone === "hand") items.push({ id: "put-down", label: "Put onto battlefield face down", onSelect: () => moveTo(ids, "battlefield", undefined, undefined, undefined, true) });
      if (zone === "hand" && host.putBack) items.push({ id: "put-back", label: "Put back on library", onSelect: () => host.putBack!(inTableOrder(ids)) });
      if (zone === "hand") items.push({ id: "reveal", label: "Reveal", onSelect: () => act({ type: "reveal", ids: inTableOrder(ids), ...mine }) });
      if (zone === "hand") (ids.every((id) => /\bForetell\b/.test(printedText(id))) ? items : more).push({ id: "foretell", label: "Foretell",
        onSelect: () => moveTo(ids, "exile", undefined, undefined, "foretell") });
    }
    const into = new Set(zone === "stack" ? ids.map((id) => resolvesInto(s, id)) : []);
    if (zone === "stack") items.push({ id: "resolve", label: into.size === 1 ? `Resolve to ${[...into][0]}` : "Resolve",
      onSelect: () => resolve(ids) });
    if (zone === "stack") items.push({ id: "counter", label: "Counter to graveyard", onSelect: () => moveTo(ids, "graveyard") });
    if (single && zone === "stack") items.push(...targetItems(single.id), ...choiceItems(single),
      { id: "copy-spell", label: "Copy", onSelect: () => act({ type: "copy", id: single.id }) });
    if (onField) {
      // One home for counter editing: the table's stepper panel.
      items.push({ id: "counters", label: "Counters…", opens: "counters", ids });
      if (objs.some((o) => Object.keys(o.counters).length)) items.push({ id: "proliferate", label: "Proliferate",
        onSelect: () => act({ type: "proliferate", ids: ids.filter((id) => Object.keys(f.objects[id].counters).length), player: false }) });
      if (single) {
        const bearer = players.find(({ seat }) => playerState(view, seat).ring_bearer === single.id);
        (bearer || looksCreature(single.id) ? items : more).push({ id: "ring-bearer", label: bearer ? "Clear Ring-bearer" : "Ring-bearer",
          onSelect: () => act({ type: "ring-bearer", seat: bearer?.seat ?? shown, id: bearer ? null : single.id }) });
        // CR 717.2b: recorded by hand; level 1 is the printed card.
        const level = single.class_level ?? 1;
        (level > 1 || /\bClass\b/.test(faceOf(s.cards[single.oracle_id], single.face).type_line ?? "") ? items : more).push({ id: "class-level", label: "Class level",
          detail: String(level), items: [1, 2, 3].map((n) => ({ id: `class-level-${n}`, label: `Level ${n}`, disabled: n === level,
            onSelect: () => act({ type: "class-level", id: single.id, level: n }) })) });
        const manual = single.power != null || single.toughness != null;
        items.push({ id: "pt", label: "Set power/toughness", input: {
          placeholder: "Power/toughness, such as 4/5", initial: manual ? `${single.power ?? ""}/${single.toughness ?? ""}` : "", submitLabel: "Set",
          onSubmit: (value) => {
            const [power = "", toughness = ""] = value.split("/").map((x) => x.trim());
            act({ type: "edit", id: single.id, power: power || null, toughness: toughness || null });
          },
        } });
        if (manual) items.push({ id: "pt-clear", label: "Clear power/toughness", onSelect: () => act({ type: "edit", id: single.id, power: null, toughness: null }) });
      }
    }
    // CR 709.5: a Room's doors, locked and unlocked by hand, never enforced.
    if (onField && single && card?.faces.length === 2 && !single.face_down && /\bRoom\b/.test(faceOf(card, 0).type_line ?? ""))
      card.faces.forEach((face, i) => {
        const half = i ? "right" as const : "left" as const, locked = !!single.locked?.includes(half);
        items.push({ id: `door-${half}`, label: `${locked ? "Unlock" : "Lock"} ${face.name}`, onSelect: () => act({ type: "door", id: single.id, half, locked: !locked }) });
      });
    // CR 723.3a: recorded by hand, never enforced.
    if (onField) {
      const prepared = objs.every((o) => o.prepared);
      (prepared || ids.some((id) => /\bprepared?\b/i.test(printedText(id))) ? items : more).push({ id: "prepared", label: prepared ? "Clear Prepared" : "Prepared",
        onSelect: () => act({ type: "prepared", ids, prepared: !prepared }) });
    }
    // CR 701.15, 701.37: recorded by hand, never enforced.
    if (onField && (players.length > 1 || objs.some((o) => o.goaded))) (ids.some(looksCreature) ? items : more).push({ id: "goaded", label: "Goaded by",
      items: players.map(({ seat, name: who }) => ({ id: `goaded-${seat}`, label: who, keepOpen: true, detail: objs.every((o) => o.goaded?.includes(seat)) ? "Goaded" : undefined,
        onSelect: () => later((lf) => {
          const field = ids.filter((id) => lf.zones.battlefield.includes(id));
          return field.length ? { type: "goad", ids: field, by: seat, goaded: !field.every((id) => lf.objects[id]!.goaded?.includes(seat)) } : null;
        }) })) });
    const monstrous = objs.every((o) => o.monstrous);
    if (onField && objs.every((o) => o.monstrous || (!o.face_down && /\b(monstrosity|monstrous)\b/i.test(faceOf(s.cards[o.oracle_id], o.face).oracle_text ?? ""))))
      items.push({ id: "monstrous", label: monstrous ? "Clear Monstrous" : "Monstrous", onSelect: () => act({ type: "monstrous", ids, monstrous: !monstrous }) });
    const flipping = flipItem();
    if (flipping) items.push(flipping);
    if (onField) items.push({ id: "face-down", label: objs.every((o) => o.face_down) ? "Turn face up" : "Turn face down", hint: "Shift+F",
      onSelect: () => faceDown(ids) });
    // CR 702.26: by hand only; nothing phases a permanent in on its own.
    if (onField) {
      const out = objs.every((o) => o.phased_out);
      items.push({ id: "phasing", label: out ? "Phase in" : "Phase out", onSelect: () => act({ type: "phasing", ids, phased_out: !out }) });
    }
    if (onField) {
      const attacking = objs.some((o) => o.attacking !== null);
      const targets = players.filter(({ seat }) => objs.every((o) => o.controller !== seat));
      // Ordering only, no restriction: players, then what a creature may
      // attack by its shown face (CR 508.1b): opponents' planeswalkers and every
      // battle, whose protector the table does not know (CR 310.9b). Any other
      // permanent waits under its side's submenu.
      const permanents = f.zones.battlefield.filter((id) => !ids.includes(id));
      const own = (id: string) => objs.some((o) => o.controller === f.objects[id].controller);
      const at = (id: string, i: number, bare = false): PlayMenuItem => {
        const seat = f.objects[id].controller;
        const marked = ids.every((a) => attacksAt(a, seat, id));
        return { id: `attack-${id}`, separated: i === 0 && !bare, label: bare ? name(id) : `${name(id)} (${seatName(view, seat)})`,
          detail: marked ? "Attacking" : undefined, disabled: marked, onSelect: () => attack(ids, seat, id) };
      };
      const is = (id: string, type: RegExp) => !f.objects[id].face_down && type.test(faceOf(s.cards[f.objects[id].oracle_id], f.objects[id].face).type_line ?? "");
      const bySeat = players.flatMap(({ seat }) => permanents.filter((id) => f.objects[id].controller === seat));
      const battles = bySeat.filter((id) => is(id, /\bBattle\b/)), rest = bySeat.filter((id) => !battles.includes(id));
      const walkers = rest.filter((id) => !own(id) && is(id, /\bPlaneswalker\b/));
      const others = rest.filter((id) => !own(id) && !walkers.includes(id)), mine = rest.filter(own);
      if (targets.length || permanents.length || attacking) items.push({ id: "attack", label: "Attack", items: [
        ...targets.map(({ seat, name: who }): PlayMenuItem => ({ id: `attack-${seat}`, label: who,
          detail: ids.every((id) => attacksAt(id, seat)) ? "Attacking" : undefined,
          disabled: ids.every((id) => attacksAt(id, seat)), onSelect: () => attack(ids, seat) })),
        ...[...walkers, ...battles].map((id, i) => at(id, i)),
        ...(others.length ? [{ id: "attack-others", label: "Other permanents", separated: true, items: others.map((id) => at(id, 1)) }] : []),
        ...(mine.length ? [{ id: "attack-own", label: "Your permanents", separated: !others.length, items: mine.map((id) => at(id, 1, true)) }] : []),
        ...(attacking ? [{ id: "attack-none", label: "Remove from combat", separated: true, onSelect: () => attack(ids, null) }] : []),
      ] });
      // Blocks are marked per attacker: each toggles in or out of the first card's blocks.
      const attackers = f.zones.battlefield.filter((id) => canBlock(ids, id));
      const blocks = objs[0]!.blocking ?? [];
      if (attackers.length) items.push({ id: "block", label: "Block", items: [
        ...attackers.map((id): PlayMenuItem => ({ id: `block-${id}`, label: name(id), detail: blocks.includes(id) ? "Blocking" : undefined,
          onSelect: () => block(ids, blocks.includes(id) ? blocks.filter((a) => a !== id) : [...blocks, id]) })),
        ...(objs.some((o) => o.blocking) ? [{ id: "block-none", label: "Stop blocking", separated: true, onSelect: () => block(ids, null) }] : []),
      ] });
      const takers = players.filter(({ seat }) => seat !== side && objs.some((o) => o.controller !== seat));
      if (takers.length && host.pick) items.push({ id: "control", label: "Give control to…", onSelect: () => host.pick!({ kind: "control", ids }) });
      if (objs.some((o) => o.controller !== side)) items.push({ id: "take-control", label: "Take control", onSelect: () => giveControl(ids, side) });
    }
    if (onField && single) {
      if (host.pick) items.push({ id: "attach", label: "Attach to…", onSelect: () => host.pick!({ kind: "attach", id: single.id }) });
      if (host.pick && host.askMerge) items.push({ id: "merge", label: "Merge with…", onSelect: () => host.pick!({ kind: "merge", id: single.id }) });
      if (single.covered) items.push({ id: "split", label: "Split pile", onSelect: () => act({ type: "split", id: single.id }) });
      if (single.attached_to || single.attached_player !== undefined)
        items.push({ id: "detach", label: "Detach", onSelect: () => act({ type: "attach", id: single.id, host: null }) });
    }
    const commander = single && commanderIn(f, single);
    if (commander) items.push({ id: "tax", label: "Commander tax", detail: `+${commanderTax(commander)}`, items: [
      { id: "tax-add", label: "Add a cast", keepOpen: true, onSelect: () => taxStep(commander.id, 1) },
      { id: "tax-remove", label: "Remove a cast", keepOpen: true, disabled: commander.cast_count === 0, onSelect: () => taxStep(commander.id, -1) },
    ] });
    // The common moves lead; face down is a way of exiling, so it follows Exile.
    const faceDownExile: PlayMenuItem[] = objs.some((o) => o.token || o.ability) ? []
      : [{ id: "exile-down", label: "Exile face down", onSelect: () => moveTo(ids, "exile", undefined, undefined, undefined, true) }];
    items.push({ id: "move", label: "Move to", separated: true, items: DESTINATIONS
      .filter(({ to }) => reachable(to) && (to === "library" || to === "library-bottom" || zones.size !== 1 || !zones.has(to)))
      .flatMap(({ to, label, hint }): PlayMenuItem[] => [{ id: `move-${to}`, label, hint, onSelect: () => moveTo(ids, to) },
        ...(to === "exile" ? faceDownExile : [])])
      .concat({ id: "move-library-nth", label: "Library, from the top", input: {
        placeholder: "Position from the top, such as 3", submitLabel: "Move",
        onSubmit: (value) => {
          const n = Number(value);
          if (Number.isInteger(n) && n >= 1) moveTo(ids, "library", undefined, Math.min(n, 10000) - 1);
        },
      } }) });
    if (onField) {
      const rows = new Set(objs.map((o) => o.row));
      items.push({ id: "lane", label: "Lane", items: (Object.keys(ROW_LABELS) as TableRow[])
        .filter((row) => rows.size !== 1 || !rows.has(row))
        .map((row) => ({ id: `lane-${row}`, label: ROW_LABELS[row], onSelect: () => moveTo(ids, "battlefield", row) })) });
      if (host.addEffect) items.push({ id: "effect", label: "Add effect…", onSelect: () => host.addEffect!(ids, []) });
    }
    // Any ability onto the stack: its printed lines, or the player's own words.
    if (single && card && zone !== "library" && !single.face_down) {
      const printed = printedAbilities(faceOf(card, single.face).oracle_text);
      for (const kind of ["activated", "triggered"] as const) items.push({ id: kind, label: kind === "activated" ? "Activate" : "Trigger",
        separated: kind === "activated", items: [
          ...printed[kind].map((text, i) => ({ id: `${kind}-${i}`, label: text,
            onSelect: () => act({ type: "ability", source: single.id, kind, text }) })),
          { id: `${kind}-other`, label: printed[kind].length ? "Other" : "Ability", separated: printed[kind].length > 0,
            input: { placeholder: "Its text", submitLabel: "Put on stack", onSubmit: (value) => {
              if (value.trim()) act({ type: "ability", source: single.id, kind, text: value.trim().slice(0, 500) });
            } } },
        ] });
    }
    if (single && onField) items.push({ id: "copy", label: "Create token copy", hint: "X", separated: true, onSelect: () => tokenCopy([single.id]) });
    // The tokens its card makes, for the player who has it (CR 111.2): a
    // face-down permanent's are its controller's secret.
    const made = single && !single.token && !(onField && single.face_down) ? host.tokensOf?.(single.oracle_id) ?? [] : [];
    const maker = single ? (onField || zone === "stack" ? single.controller : single.owner) : 0;
    if (made.length && inGame(maker)) items.push({ id: "tokens", label: "Create token", separated: !(single && onField),
      items: made.map((t) => ({ id: `token-${t.oracle_id}`,
        label: t.keywords?.length && made.some((other) => other !== t && other.name === t.name && other.power === t.power && other.toughness === t.toughness)
          ? `${t.name} (${t.keywords.join(", ")})` : t.name,
        detail: t.power != null && t.toughness != null ? `${t.power}/${t.toughness}` : undefined,
        onSelect: () => act({ type: "token", oracle_id: t.oracle_id, ...(maker ? { for: maker } : {}) }) })) });
    if (more.length) items.push({ id: "more", label: "More", separated: true, items: more });
    if (objs.every((o) => o.token)) items.push({ id: "remove-token", label: "Remove token", tone: "cut", separated: !(single && onField) && !made.length,
      onSelect: () => act({ type: "remove-token", ids }) });
    return items;
  }

  /** Picks happen on the table, recorded as picked, never checked. A stack
   * object's targets: the menu starts it, a click on a permanent, another
   * stack object, a seat or a card in an open graveyard or exile panel
   * toggles one in. A host: one click on any other permanent (not one
   * attached to the source) or a seat attaches. Control: one click on a seat
   * gives it the permanents. Esc or a click on the source ends a pick. */
  const pick = livePick(view, host.picking);
  const picking = pick?.kind === "targets" ? pick.id : null;
  const sources = !pick ? [] : pick.kind === "control" ? pick.ids : [pick.id];
  function targetItems(id: string): PlayMenuItem[] {
    if (!host.pick) return [];
    return [
      picking === id ? { id: "target-done", label: "Done targeting", onSelect: () => host.pick!(null) }
        : { id: "target", label: "Target…", onSelect: () => host.pick!({ kind: "targets", id }) },
      ...(f.objects[id].targets ? [{ id: "target-clear", label: "Clear targets", onSelect: () => {
        if (picking === id) host.pick!(null);
        act({ type: "targets", id, targets: [] });
      } }] : []),
    ];
  }
  /** The printed modes of a stack object, each click choosing one or taking it
   * back; one that may repeat is added again, and Clear starts over. */
  function modeItems(obj: Frame["objects"][string]): PlayMenuItem[] {
    const { modes, again } = printedModes(shownFaces(s.cards[obj.oracle_id], obj).face.text, obj.ability?.text), chosen = obj.modes ?? [];
    if (!modes.length) return [];
    // As printed, however they were picked (CR 700.2, 608.2c).
    const choose = (next: (now: readonly string[]) => string[]) => later((frame) => frame.zones.stack.includes(obj.id)
      ? { type: "modes", id: obj.id, modes: next(frame.objects[obj.id]!.modes ?? []).sort((a, b) => modes.indexOf(a) - modes.indexOf(b)) } : null);
    return [{ id: "modes", label: "Mode", items: [
      ...modes.map((mode, i): PlayMenuItem => {
        const times = chosen.filter((m) => m === mode).length;
        return { id: `mode-${i}`, label: mode, keepOpen: true, detail: times > 1 ? `Chosen ×${times}` : times ? "Chosen" : undefined,
          onSelect: () => choose((now) => !again && now.includes(mode) ? now.filter((m) => m !== mode) : [...now, mode]) };
      }),
      ...(chosen.length ? [{ id: "mode-clear", label: "Clear modes", separated: true, onSelect: () => choose(() => []) }] : []),
    ] }];
  }
  /** What the player records as chosen while casting or activating (CR
   * 601.2b): modes, X, additional costs and both halves of a split card with
   * fuse (CR 702.102). Printed text decides which rows show, nothing more. */
  function choiceItems(obj: Frame["objects"][string]): PlayMenuItem[] {
    if (obj.face_down) return [];
    const { face } = shownFaces(s.cards[obj.oracle_id], obj), text = plainLines(obj.ability?.text ?? face.text).join("\n");
    const { id, ability } = obj, halves = s.cards[obj.oracle_id]!.faces;
    const items = modeItems(obj);
    if (obj.x !== undefined || /\bX\b/.test(`${ability ? "" : face.manaCost ?? ""}\n${text}`)) items.push({ id: "x", label: "X", detail: obj.x === undefined ? undefined : String(obj.x),
      input: { placeholder: "Value of X", initial: obj.x === undefined ? "" : String(obj.x), submitLabel: "Set", number: true, clears: true,
        onSubmit: (value) => {
          const x = value ? Math.min(Number(value), 1000000) : null;
          if (x !== (obj.x ?? null) && (x === null || (Number.isInteger(x) && x >= 0))) act({ type: "x", id, x });
        } } });
    if (ability?.kind !== "triggered") items.push(costItems(obj, ability ? [] : printedCosts(face.text)));
    if (obj.fused || (!ability && halves.length === 2 && halves.some((half) => /^Fuse\b/m.test(half.oracle_text ?? ""))))
      items.push({ id: "fused", label: obj.fused ? `Cast only ${faceOf(s.cards[obj.oracle_id], obj.face).name}` : "Cast both halves", onSelect: () => act({ type: "fused", id, fused: !obj.fused }) });
    return items;
  }
  /** The printed additional costs, then any other recorded: a click pays one
   * or takes it back, one payable several times is paid again. */
  function costItems({ id, costs: paid = [] }: Frame["objects"][string], printed: { cost: string; again: boolean }[]): PlayMenuItem {
    const rank = (cost: string) => { const at = printed.findIndex((p) => p.cost === cost); return at < 0 ? printed.length : at; };
    const pay = (next: (now: readonly string[]) => string[]) => later((frame) => frame.zones.stack.includes(id)
      ? { type: "costs", id, costs: next(frame.objects[id]!.costs ?? []).sort((a, b) => rank(a) - rank(b)).slice(0, 100) } : null);
    const own = [...new Set(paid)].filter((cost) => rank(cost) === printed.length).map((cost) => ({ cost, again: false }));
    return { id: "costs", label: "Extra costs", items: [
      ...[...printed, ...own].map(({ cost, again }, i): PlayMenuItem => {
        const times = paid.filter((c) => c === cost).length;
        // Taking back a typed cost removes its row, and with it the focus.
        return { id: `cost-${i}`, label: cost, keepOpen: i < printed.length, detail: times > 1 ? `Paid ×${times}` : times ? "Paid" : undefined,
          onSelect: () => pay((now) => !again && now.includes(cost) ? now.filter((c) => c !== cost) : [...now, cost]) };
      }),
      ...(paid.length ? [{ id: "cost-clear", label: "Clear extra costs", separated: true, onSelect: () => pay(() => []) }] : []),
      { id: "cost-other", label: "Other", separated: printed.length + paid.length > 0, input: { placeholder: "What was paid", submitLabel: "Add",
        onSubmit: (value) => pay((now) => [...now, value.slice(0, 500)]) } },
    ] };
  }
  type Target = NonNullable<Frame["objects"][string]["targets"]>[number];
  /** A table handle as a target: a seat in the game, a permanent, another
   * stack object, or a card in a graveyard or face up in exile (a face-down
   * exiled card keeps its name to itself, CR 406.3). */
  const targetOf = (handle: string): Target | null => {
    const seat = seatOf(handle);
    if (seat !== null) return inGame(seat) ? { seat } : null;
    const zone = zoneOf(handle);
    return handle !== picking && (zone === "battlefield" || zone === "stack" || zone === "graveyard" || (zone === "exile" && !f.objects[handle]!.face_down))
      ? { id: handle } : null;
  };
  /** A table handle as a place that changes something for an attach, merge or
   * control pick: not where the source already is, and no host that hangs
   * from the source (a cycle). */
  const placeOf = (handle: string): Target | null => {
    if (!pick || pick.kind === "targets") return null;
    const seat = seatOf(handle);
    if (pick.kind === "control") return seat !== null && inGame(seat) && pick.ids.some((id) => onBattlefield(id) && f.objects[id].controller !== seat) ? { seat } : null;
    if (pick.kind === "merge") return handle !== pick.id && zoneOf(handle) === "battlefield" ? { id: handle } : null;
    return hostFor(pick.id, handle);
  };
  const same = (a: Target, b: Target) => "id" in a ? "id" in b && a.id === b.id : "seat" in b && a.seat === b.seat;

  const adapter: PlayAdapter = {
    // A locked door's half unlocks it, as its menu item does.
    door(id, half) {
      const obj = f.objects[id], name = obj && s.cards[obj.oracle_id]?.faces[half]?.name;
      return name && onBattlefield(id) && !pick && !picking && obj.locked?.includes(half ? "right" : "left") ? `Unlock ${name}` : null;
    },
    openDoor(id, half) { act({ type: "door", id, half: half ? "right" : "left", locked: false }); },
    candidate(handle) {
      if (pick && pick.kind !== "targets") return placeOf(handle) ? { label: { attach: "Attach", merge: "Merge", control: "Give control" }[pick.kind], picked: false } : null;
      const t = picking ? targetOf(handle) : null;
      if (!t) return null;
      const picked = (f.objects[picking!].targets ?? []).some((x) => same(x, t));
      return { label: picked ? "Untarget" : "Target", picked };
    },
    choose(handle) {
      if (pick && pick.kind !== "targets") {
        const place = placeOf(handle);
        if (!place) return;
        host.pick!(null);
        if (pick.kind === "control") { if ("seat" in place) giveControl(pick.ids, place.seat); }
        else if (pick.kind === "merge") { if ("id" in place) host.askMerge?.(pick.id, place.id); }
        // Asked as it was cast, its arrival is a cast from any zone.
        else attach(pick.id, place, pick.kind === "attach" && pick.arriving && pick.arriving !== "stack" ? "cast" : undefined);
        return;
      }
      const t = picking ? targetOf(handle) : null, id = picking;
      if (!t || !id) return;
      later((frame) => {
        const now = frame.objects[id]?.targets ?? [];
        if (!frame.zones.stack.includes(id)) return null;
        return { type: "targets", id, targets: now.some((x) => same(x, t)) ? now.filter((x) => !same(x, t)) : [...now, t] };
      });
    },
    activate(id, zone, gesture, primary) {
      if (!exists(id)) return true;
      // A click on a pick's source ends the pick.
      if (sources.includes(id)) { host.pick?.(null); return true; }
      // The single/double setting is the battlefield's tap gesture only.
      if (zone === "battlefield") {
        if (primary) { toggleTap([id]); return true; }
        return gesture === "double";
      }
      if (zone === "hand") {
        if (opening?.stage === "choosing" && gesture === "click") { toggleBottom(id); return true; }
        if (gesture === "double") { cast([id]); return true; }
        return false;
      }
      if (gesture !== "double") return false;
      if (zone === "stack") resolve([id]);
      else if (zone === "command") cast([id]);
      else moveTo([id], zone === "companion" ? "battlefield" : "hand");
      return true;
    },
    menu(target) {
      const ids = target.ids.filter(exists);
      if (!ids.length) return [];
      const zone = zoneOf(target.id);
      const items = actionsFor(ids, zone);
      const group = target.group.filter(exists);
      if (ids.length === 1 && group.length > 1) items.push({ id: "all", label: `All ${group.length}`, separated: true, items: actionsFor(group, zone) });
      return items;
    },
    cardDrops: true,
    canDrag: () => true,
    // A token or ability leaving for a hand is gone, a card goes to its owner's (CR 111.7, 400.3),
    // and a merged pile leaves as every card in it (CR 731.3).
    intoHand: (ids) => dropping(ids, { zone: "hand", before: null }).flatMap((id) => [id, ...f.objects[id].covered ?? []]).filter((id) => {
      const object = f.objects[id];
      return object.owner === side && !object.token && !object.ability;
    }),
    canDrop(ids, place) {
      const moving = dropping(ids, place);
      if (!moving.length) return false;
      // On a card's middle an attachment attaches; at its edge, as between
      // cards, the lane beneath takes it and only puts it there: dropped on
      // a card, one that is no creature neither attacks nor blocks.
      if (attaching(moving, place)) return !place.edge;
      if (moving.length === 1 && attachment(moving[0]!) && !fights(moving[0]!) && (place.card || (seatOf(place.zone) !== null && attachment(moving[0]!) === "aura"))) return false;
      // Preserve reordering on the same board and blocking on attackers.
      // The Attack menu can target either directly.
      if (place.card) {
        const target = place.card;
        return canBlock(moving, target) || (onBattlefield(target) && moving.every((id) => canAttackSeat(id, f.objects[target].controller))
          && moving.some((id) => !attacksAt(id, f.objects[target].controller, target)));
      }
      // A drag onto a player's seat declares those creatures as its attackers.
      const seat = seatOf(place.zone);
      if (seat !== null) return moving.every((id) => canAttackSeat(id, seat)) && moving.some((id) => !attacksAt(id, seat));
      // Another player's board takes cards only while they are in the game.
      const board = place.seat === undefined ? side : seatOf(place.seat);
      if (place.zone === "battlefield" && (board === null || !inGame(board))) return false;
      if (!TABLE_ZONES.includes(place.zone as Zone) || !reachable(place.zone as Zone)) return false;
      // A pile or zone without an order is no destination for cards already
      // in it; in the Gallery a drag reorders its zone.
      const zone = place.zone as Zone;
      return zone === "battlefield" || zone === "hand" || !!place.ordered || !moving.every((id) => f.zones[zone].includes(id));
    },
    seatMenu(handle: string): PlayMenuItem[] {
      const seat = seatOf(handle);
      if (seat === null || !inGame(seat)) return [];
      const items: PlayMenuItem[] = [];
      // The bulk shortcut uses the creatures on the board being shown.
      if (seat !== shown) {
        const ready = f.zones.battlefield.filter((id) => f.objects[id].controller === shown && canAttackSeat(id, seat)
          && !f.objects[id].tapped && looksCreature(id) && !attacksAt(id, seat));
        items.push({ id: "attack-all", label: "Attack with all untapped creatures", disabled: !ready.length, onSelect: () => attack(ready, seat) });
      }
      const on = f.zones.battlefield.filter((id) => f.objects[id].attacking === seat);
      if (on.length) items.push({ id: "attack-clear", label: "Remove its attackers from combat", onSelect: () => attack(on, null) });
      if (seats.length && host.addEffect) items.push({ id: "effect", label: "Add effect…", onSelect: () => host.addEffect!([], [seat]) });
      const held = playerState(view, seat).keywords;
      for (const name of ["hexproof", "shroud"] as const) {
        items.push({ id: name, label: `${held.includes(name) ? "Remove" : "Give"} ${name}`, keepOpen: true,
          separated: name === "hexproof" && items.length > 0, onSelect: () => act({ type: "toggle-keyword", seat, name }) });
      }
      // Any opponent may play one of the player's decks, or go back to a board.
      const deck = seat ? opponentsOf(view)[seat - 1]?.deck ?? null : null;
      if (seat && host.chooseDeck) items.push({ id: "deck", label: "Play a deck…", detail: deck?.name, separated: items.length > 0,
        onSelect: () => host.chooseDeck!(seat) });
      if (seat && deck) items.push({ id: "board-only", label: "Board only", onSelect: () => act({ type: "seat-deck", seat, deck_id: null }) });
      // The table enforces no losses: the player marks a seat out.
      if (seat) items.push({ id: "out", label: "Mark out of the game", separated: true, onSelect: () => act({ type: "out", seat }) });
      return items;
    },
    ...(seats.length && host.openToken ? {
      addingTo: host.tokenFor == null ? null : seatId(host.tokenFor),
      addToSeat(handle: string) {
        const seat = seatOf(handle);
        if (seat !== null && inGame(seat)) host.openToken!(seat);
      },
    } : {}),
    move(ids, place: PlayPlace) {
      if (!adapter.canDrop!(ids, place)) return;
      const moving = dropping(ids, place), on = attaching(moving, place);
      if (on) return attach(on.id, on.to);
      if (place.card) {
        if (!canBlock(moving, place.card)) attack(moving, f.objects[place.card].controller, place.card);
        else if (moving.some((id) => (f.objects[id].blocking ?? []).join() !== place.card)) block(moving, [place.card]);
        return;
      }
      const seat = seatOf(place.zone);
      if (seat !== null) {
        // A whole stack may split between seats: the host asks how many.
        const ready = inTableOrder(moving).filter((id) => canAttackSeat(id, seat) && !attacksAt(id, seat));
        if (place.stack && ready.length > 1 && host.askAttack) host.askAttack(ready, seat);
        else attack(moving, seat);
        return;
      }
      const zone = place.zone as Zone;
      const row = zone === "battlefield" && place.lane ? place.lane as TableRow : undefined;
      if (zone === "battlefield") {
        // Onto a board, yours or the shown seat's, every card goes in one
        // undoable step, so the server applies all of it or refuses all of it
        // with its reason: another player's permanent comes under this
        // board's player's control; any other card is put there (played or
        // cast only onto your own) and, onto another player's board, comes
        // under their control too.
        const board = place.seat === undefined ? side : seatOf(place.seat) ?? side;
        const taken = moving.filter((id) => onBattlefield(id) && f.objects[id].controller !== board);
        const placed = moving.filter((id) => !taken.includes(id));
        const index = indexBefore(zone, place.before, placed);
        const moves = index === "same" ? [] : routes(placed, (id) => {
          const intent = board === side ? dragIntent(id, zone) : undefined;
          return { zone, ...(row ? { row } : {}), ...(index !== undefined ? { index } : {}), ...(intent ? { intent } : {}) };
        });
        // A card enters under its owner's control; onto another board it changes hands.
        const controlled = [...taken, ...placed.filter((id) => !onBattlefield(id) && f.objects[id].owner !== board)];
        batch([...moves, ...(controlled.length ? [{ type: "control" as const, ids: inTableOrder(controlled), seat: board }] : [])]);
        return;
      }
      const index = indexBefore(zone, place.before, moving);
      if (index === "same") return;
      // Onto the library pile a card goes on top; in the Gallery it lands where dropped.
      const at = zone === "library" && !place.ordered ? 0 : index;
      routed(moving, (id) => {
        const intent = dragIntent(id, zone);
        return { zone, ...(row ? { row } : {}), ...(at !== undefined ? { index: at } : {}), ...(intent ? { intent } : {}) };
      });
    },
    openPile(id) {
      // The library opens its panel (a click or a right-click);
      // its Gallery closes like any other.
      if (id === "library" && host.browsing !== "library") host.openLibrary();
      else host.openGallery(id);
    },
    // The card's own counters first, then the common kinds; the rest are
    // suggested under "Other counter".
    counterKinds(id: string) {
      const counters = f.objects[id]?.counters ?? {};
      const own = Object.keys(counters).filter((key) => counters[key] !== 0);
      const keys = [...own, ...COMMON_COUNTERS.filter((key) => !own.includes(key))];
      // Marked damage steps beside the counters, on the battlefield only.
      return [...(onBattlefield(id) ? [{ ...damageBadge(f.objects[id].damage ?? 0, true), key: MARKED_DAMAGE }] : []),
        ...keys.map((key) => ({ ...counterBadge(key, counters[key] ?? 0, true), short: counterLabel(key) }))];
    },
    otherCounters: (Object.keys(COUNTER_LABELS) as CounterKind[]).filter((key) => !COMMON_COUNTERS.includes(key))
      .map((key) => ({ key, label: COUNTER_LABELS[key] })),
    adjustCounter(ids: readonly string[], key: string, delta: number) {
      if (key === MARKED_DAMAGE) {
        const marked = ids.filter((id) => exists(id) && onBattlefield(id) && (delta > 0 || f.objects[id].damage));
        if (marked.length) act({ type: "damage", ids: marked, delta });
        return;
      }
      const live = ids.filter((id) => exists(id) && (delta > 0 || Object.hasOwn(f.objects[id].counters, key)));
      if (live.length) act({ type: "counter", ids: live, name: key, delta });
    },
    adjustPlayer(key: string, delta: number, handle?: string) {
      const seat = seatNumber(handle);
      if (seat === null) return;
      // Commander damage is a tally of its own, apart from life (CR 903.10a).
      if (key.startsWith(DAMAGE_KEY)) act({ type: "commander-damage", seat, id: key.slice(DAMAGE_KEY.length), delta });
      else if (key === "temptations") act({ type: "temptations", seat, delta });
      else act({ type: "player-counter", name: key as PlayerCounterKey, delta, ...(seat ? { seat } : {}) });
    },
    adjustMana(delta, handle?: string) {
      const seat = seatNumber(handle);
      if (seat !== null) act({ type: "mana", delta, ...(seat ? { seat } : {}) });
    },
    toggleDesignation(key: string, handle?: string) {
      const seat = seatNumber(handle);
      if (seat === null || (key !== "monarch" && key !== "citys_blessing" && key !== "initiative")) return;
      later((lf) => ({ type: "designation", name: key, value: !(seat ? lf.opponents?.[seat - 1]?.[key] : lf.player?.[key]), ...(seat ? { seat } : {}) }));
    },
    // The panel asks for an absolute total; repeated steps add up.
    setLife(value: number, handle?: string) {
      const seat = seatNumber(handle);
      if (seat === null) return;
      const lifeOf = (frame: Frame) => seat ? frame.opponents?.[seat - 1]?.life : frame.life;
      const delta = value - (lifeOf(f) ?? 0);
      later((lf) => {
        const now = lifeOf(lf);
        return now === undefined ? null : { type: "life", value: now + delta, ...(seat ? { seat } : {}) };
      });
    },
  };
  /** Day and night belong to the game, not a player (CR 732.1). */
  function setDayNight(value: DayNight) {
    later((lf) => (lf.day_night ?? "neither") === value ? null : { type: "day-night", value });
  }
  /** A permanent's mana options: its printed productions, then every other
   * colour, since the table records any mana. One with {T} in its cost also
   * taps the permanent, in the same step. A combination opens `combine` with
   * its count; `recordMana` then records the split. */
  function manaChoices(id: string, done: () => void, combine: (total: number, cost: string) => void): PlayManaChoice[] {
    const obj = f.objects[id];
    if (!obj) return [];
    const printed = obj.face_down ? [] : printedMana(faceOf(s.cards[obj.oracle_id], obj.face).oracle_text);
    const plain = new Set(printed.flatMap((p) => p.mana.length === 1 && p.cost === "{T}" ? p.mana : []));
    return [...printed, ...MANA.filter((c) => !plain.has(c)).map((c): ReturnType<typeof printedMana>[number] => ({ mana: [c], cost: "" }))].map(({ mana, cost, combination }) => ({
      mana, label: [cost !== "{T}" && cost, combination && `Any combination · ${combination}`].filter(Boolean).join(" · "),
      choose: () => {
        if (combination) { combine(combination, cost); return; }
        const delta: Partial<Record<ManaColor, number>> = {};
        for (const c of mana) delta[c] = (delta[c] ?? 0) + 1;
        recordMana(id, delta, cost);
        done();
      },
    }));
  }
  /** Records mana a permanent adds, tapping it when its cost has {T}. */
  function recordMana(id: string, delta: Partial<Record<ManaColor, number>>, cost: string) {
    const obj = f.objects[id];
    if (!obj) return;
    batch([{ type: "mana", delta, ...(obj.controller ? { seat: obj.controller } : {}) },
      ...(cost.includes("{T}") && !obj.tapped ? [{ type: "tap" as const, ids: [id], tapped: true }] : [])]);
  }
  /** The library panel's one-click actions. */
  function libraryActions(): LibraryAction[] {
    const empty = !own("library").length;
    const revealing = (frame: Frame) => !!(side ? frame.opponents?.[side - 1]?.top_revealed : frame.player?.top_revealed);
    return [
      { id: "search", label: "Search the library", onSelect: () => host.openGallery("library") },
      { id: "shuffle", label: "Shuffle", hint: "Ctrl+S", onSelect: () => act({ type: "shuffle", ...mine }) },
      { id: "draw-bottom", label: "Draw from the bottom", disabled: empty, onSelect: () => act({ type: "draw", count: 1, bottom: true, ...mine }) },
      { id: "reveal", label: "Reveal the top card", disabled: empty, onSelect: () => act({ type: "reveal", ...mine }) },
      { id: "top-revealed", label: "Play with the top card revealed", checked: revealing(f),
        onSelect: () => later((lf) => ({ type: "top-revealed", value: !revealing(lf), ...mine })) },
    ];
  }
  return { adapter, moveTo, libraryActions, manaChoices, recordMana, cast, resolve, toggleTap, flip, faceDown, stepCounter, tokenCopy, setDayNight, attack, giveControl,
    setOpponents, exists, zoneOf };
}
