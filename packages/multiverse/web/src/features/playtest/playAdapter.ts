// Composes the playtest PlayAdapter: card toggles, seat menu, counters/player panels and library actions.
import type { PlayAdapter, PlayManaChoice, PlayMenuItem } from "@multiverse/game-ui";
import { playedCard } from "@mtg-ecosystem/deck-builder/playtest";
import { damageBadge } from "@multiverse/game-ui/badges";
import type { PlaytestAction, PlaytestView } from "../../api/client.ts";
import type { LibraryAction } from "./LibraryPanel.tsx";
import { createPlayDrag } from "./playDrag.ts";
import { createPlayMenu } from "./playMenu.ts";
import {
  COUNTER_LABELS, DAMAGE_KEY, counterBadge, counterLabel, isPlaneswalker, openingOf, opponentsOf,
  playerState, seatId, seatOf, type CounterKind, type PlayerCounterKey,
} from "./playModel.ts";
import { createPlayContext, type DayNight, type Frame, type LateAction, type TableHost } from "./playPicks.ts";
import { manaChoices as buildManaChoices, recordMana as sendMana } from "./playPrinted.ts";

/** Counter rows every card's panel offers; other known kinds are suggested by name. */
const COMMON_COUNTERS: readonly string[] = ["p1p1", "m1m1", "loyalty", "generic"];
/** The counter panel's marked-damage row: counter names are trimmed, so no counter has this key. */
const MARKED_DAMAGE = " damage";

/** `shown` is the seat whose board the table shows (0, yours): its seat menu
 * attacks with that player's creatures. `side` is the seat whose hand, piles
 * and panel the table shows: its library, opening and player edits. */
export function playtestActions(view: PlaytestView, act: (action: PlaytestAction | LateAction) => void, host: TableHost, shown = 0, side = 0) {
  const ctx = createPlayContext(view, act, host, shown, side);
  const { s, f, later, own, mine, exists, zoneOf, seats, inGame, onBattlefield, batch, moveTo, cast, resolve, giveControl } = ctx;
  const bottomOf = (latest: PlaytestView) => openingOf(latest, side)?.bottom ?? [];

  /** Always sent: the same count seats no one but is still the choice the
   * next game starts with. */
  function setOpponents(count: number) {
    later(() => ({ type: "opponents", count }));
  }
  /** The seat a panel acts on: the side's own, or another seat's handle. */
  const seatNumber = (handle?: string) => handle === undefined ? side : seatOf(handle);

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
    return !obj.face_down && isPlaneswalker(playedCard(s.cards, obj), obj.face) ? "loyalty" : "p1p1";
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

  const drag = createPlayDrag(ctx, { toggleTap, toggleBottom });
  const menu = createPlayMenu(ctx, drag, { toggleTap, flip, faceDown, toggleBottom, taxStep, tokenCopy });
  const { canAttackSeat, looksCreature, attacksAt, attack } = drag;

  const adapter: PlayAdapter = {
    door: menu.door,
    openDoor: menu.openDoor,
    candidate: ctx.candidate,
    choose: ctx.choose,
    activate: drag.activate,
    menu: menu.menu,
    cardDrops: true,
    canDrag: () => true,
    intoHand: drag.intoHand,
    canDrop: drag.canDrop,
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
    move(ids, place) { drag.move(ids, place); return host.settled?.(); },
    ordersRows: true,
    openPile: drag.openPile,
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
  const manaChoices = (id: string, done: () => void, combine: (total: number, cost: string) => void): PlayManaChoice[] =>
    buildManaChoices(ctx, id, done, combine);
  const recordMana = (id: string, delta: Partial<Record<PlayManaChoice["mana"][number], number>>, cost: string) =>
    sendMana(ctx, id, delta, cost);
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
