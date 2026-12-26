// Shared playtest context, card routing, attachments, cast/resolve and interactive table picks.
import type { PlayMenuItem, PlayPlace } from "@multiverse/game-ui";
import type { PlaytestAction, PlaytestView, TableRow, TokenPrinting, Zone } from "../../api/client.ts";
import { TABLE_ZONES } from "../../domain/table.ts";
import {
  SHARED_ZONES, hasCompanion, openingOf, opponentsOf, playedFace, publicNames, seatId, seatName, seatOf,
} from "./playModel.ts";

export type Destination = Zone | "library-bottom";
type Move = Extract<PlaytestAction, { type: "move" }>;
export type MoveIntent = NonNullable<Move["intent"]>;
type Route = Omit<Move, "type" | "ids">;
/** How a card enters play: a land is played; an instant or sorcery is cast
 * onto the stack and later resolves off it; any other
 * card is a permanent spell. Read from the face it shows. */
type CardKind = "land" | "spell" | "permanent";
export type DayNight = "neither" | "day" | "night";

/** The manual table's meaning for each gesture: every result is an existing
 * playtest action, and the server stays the judge of what is allowed. */
export type Frame = PlaytestView["session"]["frame"];
/** An edit computed from the table it lands on: edits queue behind saves in
 * flight, so toggles and absolute values read the latest frame. */
export type LateAction = (latest: PlaytestView) => PlaytestAction | null;

/** Table panels the adapter opens in the host. */
export interface TableHost {
  tapAttackers: boolean;
  /** The pile browsed in the Gallery: a zone, or another seat's `zone:seat`. */
  browsing?: string | null;
  /** Resolves once the table shows every edit made, or has dropped it; undefined when it already does. */
  settled?(): Promise<void> | undefined;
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
  const obj = s.frame.objects[id], type = playedFace(s.cards, obj).type_line ?? "";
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
    : /\bAdventure\b/.test(playedFace(s.cards, obj).type_line ?? "") ? "exile" : "graveyard";
}

export function createPlayContext(view: PlaytestView, act: (action: PlaytestAction | LateAction) => void, host: TableHost, shown = 0, side = 0) {
  const s = view.session, f = s.frame;
  const later = (build: (frame: Frame, latest: PlaytestView) => PlaytestAction | null) => act((latest) => build(latest.session.frame, latest));
  const opening = openingOf(view, side);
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

  /** One undo step for any number of per-object edits. */
  function batch(actions: Extract<PlaytestAction, { type: "batch" }>["actions"]) {
    if (actions.length === 1) act(actions[0]);
    else if (actions.length) act({ type: "batch", actions });
  }
  /** Gives control of permanents to a seat, or takes it for the side. */
  function giveControl(ids: readonly string[], seat: number) {
    if (!inGame(seat)) return;
    const field = inTableOrder(ids).filter((id) => onBattlefield(id) && f.objects[id].controller !== seat);
    if (field.length) act({ type: "control", ids: field, seat });
  }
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

  /** Picks happen on the table, recorded as picked, never checked. A stack
   * object's targets: the menu starts it, a click on a permanent, another
   * stack object, a seat or a card in an open graveyard or exile panel
   * toggles one in. A host: one click on any other permanent (not one
   * attached to the source) or a seat attaches. Control: one click on a seat
   * gives it the permanents. Esc or a click on the source ends a pick. */
  const pick = livePick(view, host.picking);
  const picking = pick?.kind === "targets" ? pick.id : null;
  const sources = !pick ? [] : pick.kind === "control" ? pick.ids : [pick.id];
  type Target = NonNullable<Frame["objects"][string]["targets"]>[number];

  /** Whether the face it shows is an Aura's (CR 303.4) or an Equipment's or
   * Fortification's (CR 301.5, 301.6): what a drag attaches. */
  function attachment(id: string): "aura" | "gear" | null {
    const obj = f.objects[id];
    // Exile turns its face-down card up as it leaves, so that one still shows what it is.
    if (!obj || (obj.face_down && zoneOf(id) !== "exile") || obj.ability) return null;
    const type = playedFace(s.cards, obj).type_line ?? "";
    return /\bAura\b/.test(type) ? "aura" : /\b(Equipment|Fortification)\b/.test(type) ? "gear" : null;
  }
  /** Whether an attachment is also a creature, by the face it shows. */
  const fights = (id: string) => /\bCreature\b/.test(playedFace(s.cards, f.objects[id]).type_line ?? "");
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

  function candidate(handle: string) {
    if (pick && pick.kind !== "targets") return placeOf(handle) ? { label: { attach: "Attach", merge: "Merge", control: "Give control" }[pick.kind], picked: false } : null;
    const t = picking ? targetOf(handle) : null;
    if (!t) return null;
    const picked = (f.objects[picking!].targets ?? []).some((x) => same(x, t));
    // A second click takes it back, so a player's whole card takes it.
    return { label: picked ? "Untarget" : "Target", picked, surface: true };
  }
  function choose(handle: string) {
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
  }

  return {
    view, s, f, act, later, host, shown, side, opening, own, mine, zoneOf, exists, name, kindOf,
    inTableOrder, reachable, seats, players, inGame, onBattlefield, batch, giveControl, moveTo,
    routes, routed, dragIntent, pick, picking, sources, attachment, fights, attaching, attach,
    cast, resolve, targetItems, candidate, choose,
  };
}
export type PlayContext = ReturnType<typeof createPlayContext>;
