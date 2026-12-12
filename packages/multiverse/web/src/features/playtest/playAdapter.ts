import type { PlayAdapter, PlayMenuItem, PlayPlace } from "@multiverse/game-ui";
import type { PlaytestAction, PlaytestView, TableCard, TableRow, TokenPrinting, Zone } from "../../api/client.ts";
import type { LibraryAction } from "./LibraryPanel.tsx";
import { damageBadge } from "@multiverse/game-ui/badges";
import { ROW_LABELS, TABLE_ZONES, faceOf } from "../../domain/table.ts";
import {
  COUNTER_LABELS, DAMAGE_KEY, SHARED_ZONES, allKept, counterBadge, counterLabel, hasCompanion, isPlaneswalker, openingOf, openingStateOf, opponentsOf,
  playerState, publicNames, seatId, seatName, seatOf,
  type CounterKind, type PlayerCounterKey,
} from "./playModel.ts";

/** Counter rows every card's panel offers; other known kinds are suggested by name. */
const COMMON_COUNTERS: readonly string[] = ["p1p1", "m1m1", "loyalty", "generic"];
/** The counter panel's marked-damage row: counter names are trimmed, so no counter has this key. */
const MARKED_DAMAGE = " damage";
/** A printed foretell keyword line (CR 702.143a), on the card or any face. */
const FORETELL = /^Foretell\b/m;
/** A face's printed abilities by kind: a line with a cost and colon is
 * activated (CR 602.1), one starting When, Whenever or At is triggered
 * (CR 603.1). Reminder text and an ability word (CR 207.2c) are dropped. */
export function printedAbilities(text: string | null | undefined): { activated: string[]; triggered: string[] } {
  const lines = (text ?? "").split("\n").map((line) => line.replace(/\s*\([^)]*\)/g, "").trim()).filter(Boolean);
  const body = (line: string) => line.replace(/^[A-Z][\w' ,-]* — /, "");
  return {
    activated: lines.filter((line) => /^[^"]*?:/.test(body(line))),
    triggered: lines.filter((line) => /^(When|Whenever|At)\b/.test(body(line))),
  };
}
const oracleText = (card: TableCard | undefined) => [card?.oracle_text, ...(card?.faces ?? []).map((face) => face.oracle_text)].join("\n");

export type Destination = Zone | "library-bottom";
type Move = Extract<PlaytestAction, { type: "move" }>;
export type MoveIntent = NonNullable<Move["intent"]>;
type Route = Omit<Move, "type" | "ids">;
/** How a card enters play: a land is played; an instant or sorcery is cast
 * onto the stack and later resolves to the graveyard (CR 608.2n); any other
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
  /** The zone whose viewer is open. */
  viewing?: Zone | null;
  /** Opens or closes a zone's viewer; `search` opens the library's. */
  openViewer(zone: Zone, search?: boolean): void;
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
}

/** `shown` is the seat whose board the table shows (0, yours): its seat menu
 * attacks with that player's creatures. `side` is the seat whose hand, piles
 * and panel the table shows: its library, opening and player edits. */
export function playtestActions(view: PlaytestView, act: (action: PlaytestAction | LateAction) => void, host: TableHost, shown = 0, side = 0) {
  const s = view.session, f = s.frame;
  const later = (build: (frame: Frame, latest: PlaytestView) => PlaytestAction | null) => act((latest) => build(latest.session.frame, latest));
  // The table is played once every deck has kept its opening hand.
  const playing = openingOf(view, side)?.stage === "playing" && allKept(view);
  const required = openingStateOf(view, side)?.bottom_required ?? 0;
  const opening = openingOf(view, side);
  const bottomOf = (latest: PlaytestView) => openingOf(latest, side)?.bottom ?? [];
  /** The side's part of a zone: the cards it owns, or all of a shared zone. */
  const own = (zone: Zone, frame = f) => SHARED_ZONES.has(zone) ? frame.zones[zone] : frame.zones[zone].filter((id) => frame.objects[id]?.owner === side);
  const mine = side ? { seat: side } : {};
  const zoneOf = (id: string) => TABLE_ZONES.find((zone) => f.zones[zone].includes(id));
  const exists = (id: string) => !!f.objects[id];
  // Names other players may see: face-down permanents are numbered, not named.
  const name = publicNames(view);
  const kindOf = (id: string): CardKind => {
    const obj = f.objects[id], type = faceOf(s.cards[obj.oracle_id], obj.face).type_line ?? "";
    return /\bLand\b/.test(type) ? "land" : /\b(Instant|Sorcery)\b/.test(type) ? "spell" : "permanent";
  };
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
  const canBlock = (ids: readonly string[], attacker: string) => playing && onBattlefield(attacker) && f.objects[attacker].attacking !== null
    && ids.every((id) => onBattlefield(id) && f.objects[id].attacking === null && f.objects[id].controller !== f.objects[attacker].controller);
  const block = (ids: readonly string[], attackers: readonly string[] | null) =>
    act({ type: "block", ids: inTableOrder(ids), attackers: attackers?.length ? inTableOrder(attackers) : null });
  /** An attack mark is the player's to place: any permanent on the
   * battlefield, whoever controls it (the playtest plays every seat). Which
   * may really attack is the engine's to judge. */
  const canAttack = (id: string) => !!f.objects[id] && onBattlefield(id);
  /** Whether it may be marked attacking this player: never its own controller. */
  const canAttackSeat = (id: string, seat: number) => inGame(seat) && canAttack(id) && f.objects[id].controller !== seat;
  /** The creatures lane also lets the player mark an animated permanent. */
  const looksCreature = (id: string) => {
    const obj = f.objects[id]!;
    return obj.face_down || obj.row === "creatures" || /\bCreature\b/.test(faceOf(s.cards[obj.oracle_id], obj.face).type_line ?? "");
  };
  /** Whether it attacks this seat, or that seat's planeswalker or battle. */
  const attacksAt = (id: string, seat: number, permanent?: string) => {
    const obj = f.objects[id]!;
    return obj.attacking === seat && (permanent === undefined ? !obj.attacking_permanent : obj.attacking_permanent?.id === permanent);
  };
  /** The planeswalkers and battles a stack may attack, each with the seat it
   * defends for: a planeswalker's controller, and for a battle each player but
   * the attackers' controller, since the player picks its protector (CR 310.8). */
  const defended = (ids: readonly string[]) => f.zones.battlefield.flatMap((id) => {
    const obj = f.objects[id]!, type = faceOf(s.cards[obj.oracle_id], obj.face).type_line ?? "";
    if (obj.face_down || ids.includes(id)) return [];
    if (isPlaneswalker(s.cards[obj.oracle_id], obj.face)) return ids.every((a) => canAttackSeat(a, obj.controller)) ? [{ id, seat: obj.controller, battle: false }] : [];
    if (!/\bBattle\b/.test(type)) return [];
    return players.filter(({ seat }) => ids.every((a) => canAttackSeat(a, seat))).map(({ seat }) => ({ id, seat, battle: true }));
  });
  /** The planeswalker a drop on `card` attacks, if the stack may attack it. */
  const walkerAt = (ids: readonly string[], card: string) => {
    const at = defended(ids).find((d) => d.id === card && !d.battle);
    return at && ids.some((id) => !attacksAt(id, at.seat, at.id)) ? at : null;
  };
  /** Declares attackers against a seat or one of its planeswalkers or
   * battles, or removes them from combat (null). */
  function attack(ids: readonly string[], seat: number | null, permanent?: string) {
    if (!playing) return;
    const field = inTableOrder(ids).filter((id) => seat === null ? f.objects[id].attacking !== null : canAttackSeat(id, seat) && !attacksAt(id, seat, permanent));
    if (field.length) act({ type: "attack", ids: field, defender: seat, ...(permanent ? { permanent } : {}) });
  }
  /** Each attacker deals its current power to the player it attacks. */
  function combatDamage() {
    if (playing) later((lf) => lf.zones.battlefield.some((id) => lf.objects[id].attacking !== null) ? { type: "combat-damage" } : null);
  }
  /** Gives control of permanents to a seat, or takes it for the side. */
  function giveControl(ids: readonly string[], seat: number) {
    if (!playing || !inGame(seat)) return;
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
    if (!live.length || !playing || !reachable(to)) return;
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
   * sorcery goes onto the stack; another card is cast onto the battlefield. */
  function cast(ids: readonly string[]) {
    if (!playing) return;
    routed(ids, (id) => {
      const kind = kindOf(id), from = zoneOf(id);
      if (from === "stack" || from === "battlefield") return null;
      if (kind === "land") return from === "hand" ? { zone: "battlefield", intent: "land" } : { zone: "battlefield" };
      return kind === "spell" ? { zone: "stack", intent: "cast" } : { zone: "battlefield", intent: "cast" };
    });
  }
  /** A spell on the stack resolves: an instant or sorcery to its owner's
   * graveyard (CR 608.2n), a permanent spell onto the battlefield (CR 608.3). */
  function resolve(ids: readonly string[]) {
    if (!playing) return;
    routed(ids, (id) => zoneOf(id) !== "stack" ? null
      : { zone: f.objects[id].ability || kindOf(id) === "spell" ? "graveyard" : "battlefield", intent: "resolve" });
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
    if (!playing) return;
    later((lf) => {
      const field = ids.filter((id) => lf.zones.battlefield.includes(id));
      return field.length ? { type: "tap", ids: field, tapped: !field.every((id) => lf.objects[id].tapped) } : null;
    });
  }
  /** Turns every multi-face target to its next face, as one step. A
   * face-down permanent has no face to turn to until it is turned up. */
  function flip(ids: readonly string[]) {
    later((lf, latest) => {
      const edits = ids.filter((id) => lf.objects[id] && !(lf.objects[id].face_down && lf.zones.battlefield.includes(id))).flatMap((id) => {
        const obj = lf.objects[id], faces = latest.session.cards[obj.oracle_id].faces.length;
        return faces > 1 ? [{ type: "edit" as const, id, face: (obj.face + 1) % faces }] : [];
      });
      return edits.length > 1 ? { type: "batch", actions: edits } : edits[0] ?? null;
    });
  }
  /** Turns battlefield targets face down, or face up when all already are. */
  function faceDown(ids: readonly string[]) {
    if (!playing) return;
    later((lf) => {
      const field = ids.filter((id) => lf.zones.battlefield.includes(id));
      return field.length ? { type: "face-down", ids: field, face_down: !field.every((id) => lf.objects[id].face_down) } : null;
    });
  }
  function toggleBottom(id: string) {
    later((lf, latest) => {
      const bottom = bottomOf(latest);
      if (bottom.includes(id)) return { type: "bottom", ids: bottom.filter((x) => x !== id), ...mine };
      return bottom.length < (openingStateOf(latest, side)?.bottom_required ?? 0) ? { type: "bottom", ids: [...bottom, id], ...mine } : null;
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
    if (!playing) return;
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
    if (playing) batch(ids.filter((id) => exists(id) && f.zones.battlefield.includes(id))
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
    const flipItem = (): PlayMenuItem | null => single && card && card.faces.length > 1 && !(single.face_down && zone === "battlefield")
      ? { id: "flip", label: `Turn to ${faceOf(card, (single.face + 1) % card.faces.length).name}`, hint: "F", onSelect: () => flip([single.id]) }
      : null;
    if (!playing) {
      if (single && zone === "hand" && required > 0) {
        const chosen = !!opening?.bottom.includes(single.id);
        items.push({ id: "bottom", label: chosen ? "Keep in hand" : "Put on the bottom", disabled: !chosen && (opening?.bottom.length ?? 0) >= required,
          onSelect: () => toggleBottom(single.id) });
      }
      const flipping = flipItem();
      if (flipping) items.push(flipping);
      return items;
    }
    if (card?.emblem && zone === "command")
      return [{ id: "remove-token", label: "Remove emblem", tone: "cut", onSelect: () => act({ type: "remove-token", ids }) }];
    // An ability on the stack resolves, is copied or leaves; it is no card.
    const ability = single?.ability;
    if (single && ability) return [
      { id: "resolve", label: "Resolve", onSelect: () => resolve(ids) },
      { id: "copy-ability", label: "Copy", onSelect: () => act({ type: "ability", source: single.id, ...ability }) },
      { id: "remove-ability", label: "Remove from the stack", tone: "cut", separated: true, onSelect: () => moveTo(ids, "graveyard") },
    ];
    const zones = new Set(ids.map(zoneOf));
    const onField = zones.size === 1 && zones.has("battlefield");
    if (onField) {
      const tapped = objs.every((o) => o.tapped);
      items.push({ id: "tap", label: tapped ? "Untap" : "Tap", hint: "T", onSelect: () => toggleTap(ids) });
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
      // Printed foretell (CR 702.143a): into exile face down, to cast on a later turn.
      if (zone === "hand" && objs.every((o) => FORETELL.test(oracleText(s.cards[o.oracle_id])))) items.push({ id: "foretell", label: "Foretell",
        onSelect: () => moveTo(ids, "exile", undefined, undefined, "foretell") });
    }
    if (zone === "stack") items.push({ id: "resolve", label: kinds.size === 1 && kinds.has("spell") ? "Resolve to graveyard" : kinds.has("spell") ? "Resolve" : "Resolve to battlefield",
      onSelect: () => resolve(ids) });
    if (zone === "stack") items.push({ id: "counter", label: "Counter to graveyard", onSelect: () => moveTo(ids, "graveyard") });
    if (onField) {
      // One home for counter editing: the table's stepper panel.
      items.push({ id: "counters", label: "Counters…", opens: "counters" });
      if (objs.some((o) => Object.keys(o.counters).length)) items.push({ id: "proliferate", label: "Proliferate",
        onSelect: () => act({ type: "proliferate", ids: ids.filter((id) => Object.keys(f.objects[id].counters).length), player: false }) });
      if (single) {
        const bearer = playerState(view, shown).ring_bearer === single.id;
        if (single.controller === shown && (bearer || looksCreature(single.id)))
          items.push({ id: "ring-bearer", label: bearer ? "Clear Ring-bearer" : "Ring-bearer",
            onSelect: () => act({ type: "ring-bearer", seat: shown, id: bearer ? null : single.id }) });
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
    const flipping = flipItem();
    if (flipping) items.push(flipping);
    if (onField) items.push({ id: "face-down", label: objs.every((o) => o.face_down) ? "Turn face up" : "Turn face down", hint: "Shift+F",
      onSelect: () => faceDown(ids) });
    // CR 702.26: by hand only; nothing phases a permanent in on its own.
    if (onField && playing) {
      const out = objs.every((o) => o.phased_out);
      items.push({ id: "phasing", label: out ? "Phase in" : "Phase out", onSelect: () => act({ type: "phasing", ids, phased_out: !out }) });
    }
    if (onField && seats.length) {
      const attacking = objs.some((o) => o.attacking !== null);
      // Any player but a creature's own controller (CR 508.1b).
      const targets = players.filter(({ seat }) => objs.some((o) => o.controller !== seat));
      if (ids.every(canAttack) || attacking) items.push({ id: "attack", label: "Attack", items: [
        ...targets.map(({ seat, name: who }): PlayMenuItem => ({ id: `attack-${seat}`, label: who,
          detail: ids.every((id) => attacksAt(id, seat)) ? "Attacking" : undefined,
          disabled: !ids.every((id) => canAttackSeat(id, seat)) || ids.every((id) => attacksAt(id, seat)), onSelect: () => attack(ids, seat) })),
        ...defended(ids).map(({ id, seat, battle }, i): PlayMenuItem => ({ id: `attack-${id}-${seat}`, separated: i === 0,
          label: battle ? `${name(id)} — ${seatName(view, seat)} protects` : `${name(id)} (${seatName(view, seat)})`,
          detail: ids.every((a) => attacksAt(a, seat, id)) ? "Attacking" : undefined,
          disabled: ids.every((a) => attacksAt(a, seat, id)), onSelect: () => attack(ids, seat, id) })),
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
      const others = players.filter(({ seat }) => seat !== side && objs.some((o) => o.controller !== seat));
      if (others.length) items.push({ id: "control", label: "Give control to", items: others.map(({ seat, name: who }) => ({
        id: `control-${seat}`, label: who, onSelect: () => giveControl(ids, seat) })) });
      if (objs.some((o) => o.controller !== side)) items.push({ id: "take-control", label: "Take control", onSelect: () => giveControl(ids, side) });
    }
    if (onField && single) {
      const hosts = f.zones.battlefield.filter((id) => id !== single.id && f.objects[id].attached_to !== single.id);
      const seen = new Map<string, number>();
      items.push({ id: "attach", label: "Attach to", disabled: !hosts.length, items: hosts.map((id) => {
        const label = name(id), n = (seen.get(label) ?? 0) + 1;
        seen.set(label, n);
        return { id: `host-${id}`, label: n > 1 ? `${label} (${n})` : label, detail: single.attached_to === id ? "Attached" : undefined,
          disabled: single.attached_to === id, onSelect: () => act({ type: "attach", id: single.id, host: id }) };
      }) });
      items.push({ id: "attach-player", label: "Attach to player", items: players.map(({ seat, name: who }) => ({
        id: `attach-player-${seat}`, label: who, detail: single.attached_player === seat ? "Attached" : undefined,
        disabled: single.attached_player === seat, onSelect: () => act({ type: "attach", id: single.id, host: null, player: seat }) })) });
      if (single.attached_to || single.attached_player !== undefined)
        items.push({ id: "detach", label: "Detach", onSelect: () => act({ type: "attach", id: single.id, host: null }) });
    }
    if (single?.role === "commander") items.push({ id: "tax", label: "Commander tax", detail: `+${single.cast_count * 2}`, items: [
      { id: "tax-add", label: "Add a cast", keepOpen: true, onSelect: () => taxStep(single.id, 1) },
      { id: "tax-remove", label: "Remove a cast", keepOpen: true, disabled: single.cast_count === 0, onSelect: () => taxStep(single.id, -1) },
    ] });
    items.push({ id: "move", label: "Move to", separated: true, items: DESTINATIONS
      .filter(({ to }) => reachable(to) && (to === "library" || to === "library-bottom" || zones.size !== 1 || !zones.has(to)))
      .map(({ to, label, hint }): PlayMenuItem => ({ id: `move-${to}`, label, hint, onSelect: () => moveTo(ids, to) }))
      .concat({ id: "move-library-nth", label: "Library, from the top…", input: {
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
      if (playing && host.addEffect) items.push({ id: "effect", label: "Add effect…", onSelect: () => host.addEffect!(ids, []) });
    }
    // Any ability onto the stack: its printed lines, or the player's own words.
    if (single && card && zone !== "library" && !single.face_down) {
      const printed = printedAbilities(faceOf(card, single.face).oracle_text);
      for (const kind of ["activated", "triggered"] as const) items.push({ id: kind, label: kind === "activated" ? "Activate" : "Trigger",
        separated: kind === "activated", items: [
          ...printed[kind].map((text, i) => ({ id: `${kind}-${i}`, label: text.length > 60 ? `${text.slice(0, 59)}…` : text,
            onSelect: () => act({ type: "ability", source: single.id, kind, text }) })),
          { id: `${kind}-other`, label: printed[kind].length ? "Other…" : "Ability…", separated: printed[kind].length > 0,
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
      items: made.map((t) => ({ id: `token-${t.oracle_id}`, label: t.name,
        detail: t.power != null && t.toughness != null ? `${t.power}/${t.toughness}` : undefined,
        onSelect: () => act({ type: "token", oracle_id: t.oracle_id, ...(maker ? { for: maker } : {}) }) })) });
    if (objs.every((o) => o.token)) items.push({ id: "remove-token", label: "Remove token", tone: "cut", separated: !(single && onField) && !made.length,
      onSelect: () => act({ type: "remove-token", ids }) });
    return items;
  }

  const adapter: PlayAdapter = {
    activate(id, zone, gesture, primary) {
      if (!exists(id)) return true;
      // The single/double setting is the battlefield's tap gesture only.
      if (zone === "battlefield") {
        if (primary) { toggleTap([id]); return true; }
        return gesture === "double";
      }
      if (zone === "hand") {
        if (!playing) {
          // Choosing bottom cards is always a single click.
          const bottom = opening?.bottom ?? [];
          if (gesture === "click" && required > 0 && (bottom.includes(id) || bottom.length < required)) {
            toggleBottom(id);
            return true;
          }
          return gesture === "double";
        }
        if (gesture === "double") { cast([id]); return true; }
        return false;
      }
      if (gesture !== "double" || !playing) return false;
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
    cardDrops: playing,
    canDrag(id, zone) {
      return playing || (zone === "hand" && own("hand").includes(id));
    },
    canDrop(ids, place) {
      const moving = dropping(ids, place);
      if (!moving.length) return false;
      // A drop on an attacker blocks it; one on a planeswalker otherwise attacks it.
      if (place.card) return canBlock(moving, place.card) || walkerAt(moving, place.card) !== null;
      if (!playing) return place.zone === "hand" && moving.every((id) => own("hand").includes(id));
      // A drag onto a player's seat declares those creatures as its attackers.
      const seat = seatOf(place.zone);
      if (seat !== null) return moving.every((id) => canAttackSeat(id, seat)) && moving.some((id) => !attacksAt(id, seat));
      // Another player's board takes cards only while they are in the game.
      const board = place.seat === undefined ? side : seatOf(place.seat);
      if (place.zone === "battlefield" && (board === null || !inGame(board))) return false;
      if (!TABLE_ZONES.includes(place.zone as Zone) || !reachable(place.zone as Zone)) return false;
      // A pile or zone without an order is no destination for cards already in it.
      const zone = place.zone as Zone;
      return zone === "battlefield" || zone === "hand" || !moving.every((id) => f.zones[zone].includes(id));
    },
    seatMenu(handle: string): PlayMenuItem[] {
      const seat = seatOf(handle);
      if (seat === null || !inGame(seat)) return [];
      const items: PlayMenuItem[] = [];
      if (playing) {
        // The creatures of the player whose board is shown attack; never that player.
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
      }
      // Any opponent may play one of the player's decks, or go back to a board.
      const deck = seat ? opponentsOf(view)[seat - 1]?.deck ?? null : null;
      if (seat && host.chooseDeck) items.push({ id: "deck", label: "Play a deck…", detail: deck?.name, separated: items.length > 0,
        onSelect: () => host.chooseDeck!(seat) });
      if (seat && deck) items.push({ id: "board-only", label: "Board only", onSelect: () => act({ type: "seat-deck", seat, deck_id: null }) });
      // The table enforces no losses: the player marks a seat out.
      if (seat && playing) items.push({ id: "out", label: "Mark out of the game", separated: true, onSelect: () => act({ type: "out", seat }) });
      return items;
    },
    ...(playing && seats.length && host.openToken ? {
      addingTo: host.tokenFor == null ? null : seatId(host.tokenFor),
      addToSeat(handle: string) {
        const seat = seatOf(handle);
        if (seat !== null && inGame(seat)) host.openToken!(seat);
      },
    } : {}),
    move(ids, place: PlayPlace) {
      if (!adapter.canDrop!(ids, place)) return;
      const moving = dropping(ids, place);
      if (place.card) {
        const walker = !canBlock(moving, place.card) && walkerAt(moving, place.card);
        if (walker) attack(moving, walker.seat, walker.id);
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
      if (!playing) {
        const index = indexBefore("hand", place.before, moving);
        if (index !== "same") act({ type: "move", ids: moving, zone: "hand", index });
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
      const at = zone === "library" ? 0 : index;
      routed(moving, (id) => {
        const intent = dragIntent(id, zone);
        return { zone, ...(row ? { row } : {}), ...(at !== undefined ? { index: at } : {}), ...(intent ? { intent } : {}) };
      });
    },
    openPile(id) {
      // While playing, the library opens its panel (a click or a right-click);
      // its search viewer closes like any other.
      if (id === "library" && playing && host.viewing !== "library") host.openLibrary();
      else host.openViewer(id as Zone);
    },
    // Before keep the server accepts only opening choices, so the counter,
    // life and designation controls are offered only while playing.
    ...(playing ? {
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
        if (seat === null || (key !== "monarch" && key !== "initiative")) return;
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
    } : {}),
  };
  /** Day and night belong to the game, not a player (CR 732.1). */
  function setDayNight(value: DayNight) {
    if (playing) later((lf) => (lf.day_night ?? "neither") === value ? null : { type: "day-night", value });
  }
  /** The library panel's one-click actions, while the side plays. */
  function libraryActions(): LibraryAction[] {
    if (!playing) return [];
    const empty = !own("library").length;
    const revealing = (frame: Frame) => !!(side ? frame.opponents?.[side - 1]?.top_revealed : frame.player?.top_revealed);
    return [
      { id: "search", label: "Search the library", onSelect: () => host.openViewer("library", true) },
      { id: "shuffle", label: "Shuffle", hint: "Ctrl+S", onSelect: () => act({ type: "shuffle", ...mine }) },
      { id: "draw-bottom", label: "Draw from the bottom", disabled: empty, onSelect: () => act({ type: "draw", count: 1, bottom: true, ...mine }) },
      { id: "reveal", label: "Reveal the top card", disabled: empty, onSelect: () => act({ type: "reveal", ...mine }) },
      { id: "top-revealed", label: "Play with the top card revealed", checked: revealing(f),
        onSelect: () => later((lf) => ({ type: "top-revealed", value: !revealing(lf), ...mine })) },
    ];
  }
  return { adapter, moveTo, libraryActions, cast, resolve, toggleTap, flip, faceDown, stepCounter, tokenCopy, setDayNight, attack, combatDamage, giveControl,
    setOpponents, exists, zoneOf };
}
