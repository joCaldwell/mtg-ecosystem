// Combat declarations and drag, drop, click-activation and pile gestures for the playtest table.
import type { PlayPlace } from "@multiverse/game-ui";
import type { TableRow, Zone } from "../../api/client.ts";
import { TABLE_ZONES } from "../../domain/table.ts";
import { playedFace, seatOf } from "./playModel.ts";
import type { PlayContext } from "./playPicks.ts";

interface DragToggles {
  toggleTap(ids: readonly string[]): void;
  toggleBottom(id: string): void;
}

export function createPlayDrag(ctx: PlayContext, toggles: DragToggles) {
  const { s, f, act, host, side, opening, own, exists, inTableOrder, reachable, inGame, onBattlefield,
    batch, moveTo, routes, routed, dragIntent, sources, attachment, fights, attaching, attach, cast, resolve } = ctx;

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
    return obj.face_down || obj.row === "creatures" || /\bCreature\b/.test(playedFace(s.cards, obj).type_line ?? "");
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

  function activate(id: string, zone: string, gesture: "click" | "double", primary: boolean): boolean {
    if (!exists(id)) return true;
    // A click on a pick's source ends the pick.
    if (sources.includes(id)) { host.pick?.(null); return true; }
    // The single/double setting is the battlefield's tap gesture only.
    if (zone === "battlefield") {
      if (primary) { toggles.toggleTap([id]); return true; }
      return gesture === "double";
    }
    if (zone === "hand") {
      if (opening?.stage === "choosing" && gesture === "click") { toggles.toggleBottom(id); return true; }
      if (gesture === "double") { cast([id]); return true; }
      return false;
    }
    if (gesture !== "double") return false;
    if (zone === "stack") resolve([id]);
    else if (zone === "command") cast([id]);
    else moveTo([id], zone === "companion" ? "battlefield" : "hand");
    return true;
  }
  // A token or ability leaving for a hand is gone, a card goes to its owner's (CR 111.7, 400.3),
  // and a merged pile leaves as every card in it (CR 731.3).
  const intoHand = (ids: readonly string[]) => dropping(ids, { zone: "hand", before: null }).flatMap((id) => [id, ...f.objects[id].covered ?? []]).filter((id) => {
    const object = f.objects[id];
    return object.owner === side && !object.token && !object.ability;
  });
  function canDrop(ids: readonly string[], place: PlayPlace): boolean {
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
  }
  function move(ids: readonly string[], place: PlayPlace) {
    if (!canDrop(ids, place)) return;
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
  }
  function openPile(id: string) {
    // The library opens its panel (a click or a right-click);
    // its Gallery closes like any other.
    if (id === "library" && host.browsing !== "library") host.openLibrary();
    else host.openGallery(id);
  }

  return { canBlock, block, canAttackSeat, looksCreature, attacksAt, attack, activate, intoHand, canDrop, move, openPile };
}
export type PlayDrag = ReturnType<typeof createPlayDrag>;
