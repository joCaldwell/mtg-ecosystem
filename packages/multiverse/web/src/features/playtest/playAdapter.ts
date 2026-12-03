import type { PlayAdapter, PlayMenuItem, PlayPlace } from "@multiverse/game-ui";
import type { PlaytestAction, PlaytestView, TableRow, Zone } from "../../api/client.ts";
import { ROW_LABELS, TABLE_ZONES, faceOf } from "../../domain/table.ts";
import { COUNTER_LABELS, isPlaneswalker, type CounterKind, type PlayerCounterKey } from "./playModel.ts";

export type Destination = Zone | "library-bottom";

const DESTINATIONS: { to: Destination; label: string; hint?: string }[] = [
  { to: "hand", label: "Hand", hint: "H" },
  { to: "battlefield", label: "Battlefield", hint: "B" },
  { to: "graveyard", label: "Graveyard", hint: "G" },
  { to: "exile", label: "Exile", hint: "E" },
  { to: "library", label: "Library top", hint: "L" },
  { to: "library-bottom", label: "Library bottom", hint: "Shift+L" },
  { to: "command", label: "Command zone", hint: "C" },
  { to: "stack", label: "Stack" },
];

/** The manual table's meaning for each gesture: every result is an existing
 * playtest action, and the server stays the judge of what is allowed. */
export function playtestActions(view: PlaytestView, act: (action: PlaytestAction) => void, openViewer: (zone: Zone) => void) {
  const s = view.session, f = s.frame;
  const playing = f.opening.stage === "playing";
  const required = view.computed.bottom_required;
  const zoneOf = (id: string) => TABLE_ZONES.find((zone) => f.zones[zone].includes(id));
  const exists = (id: string) => !!f.objects[id];
  const name = (id: string) => faceOf(s.cards[f.objects[id].oracle_id], f.objects[id].face).name;
  const order = TABLE_ZONES.flatMap((zone) => f.zones[zone]);
  const inTableOrder = (ids: readonly string[]) => ids.filter(exists).sort((a, b) => order.indexOf(a) - order.indexOf(b));

  function moveTo(ids: readonly string[], to: Destination, row?: TableRow, index?: number) {
    const live = inTableOrder(ids);
    if (!live.length || !playing) return;
    if (to === "library-bottom") act({ type: "move", ids: live, zone: "library" });
    else act({ type: "move", ids: live, zone: to, row, index: to === "library" && index === undefined ? 0 : index });
  }
  function toggleTap(ids: readonly string[]) {
    const field = ids.filter((id) => exists(id) && f.zones.battlefield.includes(id));
    if (playing && field.length) act({ type: "tap", ids: field, tapped: !field.every((id) => f.objects[id].tapped) });
  }
  function flip(id: string) {
    const obj = f.objects[id], faces = obj ? s.cards[obj.oracle_id].faces.length : 0;
    if (faces > 1) act({ type: "edit", id, face: (obj.face + 1) % faces });
  }
  function toggleBottom(id: string) {
    const bottom = f.opening.bottom;
    if (bottom.includes(id)) act({ type: "bottom", ids: bottom.filter((x) => x !== id) });
    else if (bottom.length < required) act({ type: "bottom", ids: [...bottom, id] });
  }
  /** +/- on a card: loyalty on a planeswalker, otherwise +1/+1. */
  function stepCounter(ids: readonly string[], delta: number) {
    const field = ids.filter((id) => exists(id) && f.zones.battlefield.includes(id));
    if (!playing || !field.length) return;
    const first = f.objects[field[0]];
    const kind: CounterKind = isPlaneswalker(s.cards[first.oracle_id], first.face) ? "loyalty" : "p1p1";
    act({ type: "counter", ids: field, name: kind, delta });
  }
  function tokenCopy(id: string) {
    if (playing && exists(id)) act({ type: "token", copy_id: id });
  }
  /** The position before `before` once the moving cards are lifted out. */
  function indexBefore(zone: Zone, before: string | null | undefined, moving: readonly string[]): number | undefined | "same" {
    if (!before) return undefined;
    if (moving.includes(before)) return "same";
    const index = f.zones[zone].filter((id) => !moving.includes(id)).indexOf(before);
    return index < 0 ? undefined : index;
  }

  function counterItems(ids: string[]): PlayMenuItem[] {
    const single = ids.length === 1 ? f.objects[ids[0]] : null;
    const walker = single ? isPlaneswalker(s.cards[single.oracle_id], single.face) : false;
    const primary: CounterKind = walker ? "loyalty" : "p1p1";
    const present = [...new Set(ids.flatMap((id) => Object.keys(f.objects[id].counters)))];
    const items: PlayMenuItem[] = (Object.keys(COUNTER_LABELS) as CounterKind[]).map((kind) => ({
      id: `add-${kind}`, label: COUNTER_LABELS[kind], keepOpen: true,
      hint: kind === primary ? "+" : undefined,
      detail: single ? String(single.counters[kind] ?? 0) : undefined,
      onSelect: () => act({ type: "counter", ids, name: kind, delta: 1 }),
    }));
    present.forEach((key, i) => items.push({
      id: `remove-${key}`, label: `Remove ${COUNTER_LABELS[key as CounterKind] ?? key}`, keepOpen: true, separated: i === 0,
      hint: key === primary ? "−" : undefined,
      detail: single ? String(single.counters[key] ?? 0) : undefined,
      onSelect: () => act({ type: "counter", ids: ids.filter((id) => f.objects[id].counters[key]), name: key, delta: -1 }),
    }));
    items.push(
      { id: "custom", label: "Other counter", separated: true,
        input: { placeholder: "Counter name", submitLabel: "Add", onSubmit: (value) => act({ type: "counter", ids, name: value, delta: 1 }) } },
      { id: "proliferate", label: "Proliferate", disabled: !present.length,
        onSelect: () => act({ type: "proliferate", ids: ids.filter((id) => Object.keys(f.objects[id].counters).length), player: [] }) },
    );
    return items;
  }

  function actionsFor(ids: string[], zone: Zone | undefined): PlayMenuItem[] {
    const objs = ids.map((id) => f.objects[id]);
    const single = ids.length === 1 ? objs[0] : null;
    const card = single ? s.cards[single.oracle_id] : null;
    const items: PlayMenuItem[] = [];
    const flipItem = (): PlayMenuItem | null => single && card && card.faces.length > 1
      ? { id: "flip", label: `Turn to ${faceOf(card, (single.face + 1) % card.faces.length).name}`, hint: "F", onSelect: () => flip(single.id) }
      : null;
    if (!playing) {
      if (single && zone === "hand" && required > 0) {
        const chosen = f.opening.bottom.includes(single.id);
        items.push({ id: "bottom", label: chosen ? "Keep in hand" : "Put on the bottom", disabled: !chosen && f.opening.bottom.length >= required,
          onSelect: () => toggleBottom(single.id) });
      }
      const flipping = flipItem();
      if (flipping) items.push(flipping);
      return items;
    }
    const zones = new Set(ids.map(zoneOf));
    const onField = zones.size === 1 && zones.has("battlefield");
    if (onField) {
      const tapped = objs.every((o) => o.tapped);
      items.push({ id: "tap", label: tapped ? "Untap" : "Tap", hint: "T", onSelect: () => toggleTap(ids) });
    }
    if (zone === "hand") items.push(
      { id: "play", label: "Play to battlefield", hint: "B", onSelect: () => moveTo(ids, "battlefield") },
      { id: "cast", label: "Cast to stack", onSelect: () => moveTo(ids, "stack") },
    );
    if (zone === "command") items.push(
      { id: "cast", label: "Cast to stack", onSelect: () => moveTo(ids, "stack") },
      { id: "play", label: "Put onto battlefield", hint: "B", onSelect: () => moveTo(ids, "battlefield") },
    );
    if (zone === "stack") items.push({ id: "resolve", label: "Resolve to battlefield", hint: "B", onSelect: () => moveTo(ids, "battlefield") });
    if (onField) {
      items.push({ id: "counters", label: "Counters", items: counterItems(ids) });
      if (single) {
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
    if (onField && single) {
      const hosts = f.zones.battlefield.filter((id) => id !== single.id && f.objects[id].attached_to !== single.id);
      const seen = new Map<string, number>();
      items.push({ id: "attach", label: "Attach to", disabled: !hosts.length, items: hosts.map((id) => {
        const n = (seen.get(name(id)) ?? 0) + 1;
        seen.set(name(id), n);
        return { id: `host-${id}`, label: n > 1 ? `${name(id)} (${n})` : name(id), detail: single.attached_to === id ? "Attached" : undefined,
          disabled: single.attached_to === id, onSelect: () => act({ type: "attach", id: single.id, host: id }) };
      }) });
      if (single.attached_to) items.push({ id: "detach", label: "Detach", onSelect: () => act({ type: "attach", id: single.id, host: null }) });
    }
    if (single?.role === "commander") items.push({ id: "tax", label: "Commander tax", detail: `+${single.cast_count * 2}`, items: [
      { id: "tax-add", label: "Add a cast", keepOpen: true, onSelect: () => act({ type: "edit", id: single.id, cast_count: single.cast_count + 1 }) },
      { id: "tax-remove", label: "Remove a cast", keepOpen: true, disabled: single.cast_count === 0,
        onSelect: () => act({ type: "edit", id: single.id, cast_count: single.cast_count - 1 }) },
    ] });
    items.push({ id: "move", label: "Move to", separated: true, items: DESTINATIONS
      .filter(({ to }) => to === "library" || to === "library-bottom" || zones.size !== 1 || !zones.has(to))
      .map(({ to, label, hint }) => ({ id: `move-${to}`, label, hint, onSelect: () => moveTo(ids, to) })) });
    if (onField) {
      const rows = new Set(objs.map((o) => o.row));
      items.push({ id: "lane", label: "Lane", items: (Object.keys(ROW_LABELS) as TableRow[])
        .filter((row) => rows.size !== 1 || !rows.has(row))
        .map((row) => ({ id: `lane-${row}`, label: ROW_LABELS[row], onSelect: () => moveTo(ids, "battlefield", row) })) });
    }
    if (single && onField) items.push({ id: "copy", label: "Create token copy", hint: "X", separated: true, onSelect: () => tokenCopy(single.id) });
    if (objs.every((o) => o.token)) items.push({ id: "remove-token", label: "Remove token", tone: "cut", separated: !(single && onField),
      onSelect: () => act({ type: "remove-token", ids }) });
    return items;
  }

  const adapter: PlayAdapter = {
    activate(id, zone, gesture, primary) {
      if (!exists(id)) return true;
      if (zone === "battlefield") {
        if (primary) toggleTap([id]);
        return true;
      }
      if (zone === "hand") {
        if (!playing) {
          if (primary && required > 0 && (f.opening.bottom.includes(id) || f.opening.bottom.length < required)) {
            toggleBottom(id);
            return true;
          }
          return false;
        }
        if (gesture === "double") { moveTo([id], "battlefield"); return true; }
        return false;
      }
      if (gesture !== "double" || !playing) return false;
      moveTo([id], zone === "command" || zone === "companion" || zone === "stack" ? "battlefield" : "hand");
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
    canDrag(id, zone) {
      return playing || (zone === "hand" && f.zones.hand.includes(id));
    },
    move(ids, place: PlayPlace) {
      const moving = inTableOrder(ids);
      if (!moving.length) return;
      if (!playing) {
        if (place.zone !== "hand" || !moving.every((id) => f.zones.hand.includes(id))) return;
        const index = indexBefore("hand", place.before, moving);
        if (index !== "same") act({ type: "move", ids: moving, zone: "hand", index });
        return;
      }
      const zone = place.zone as Zone;
      if (!TABLE_ZONES.includes(zone)) return;
      const index = indexBefore(zone, place.before, moving);
      if (index === "same") return;
      const row = zone === "battlefield" && place.lane ? place.lane as TableRow : undefined;
      moveTo(moving, zone, row, zone === "library" ? 0 : index);
    },
    adjustCounter(id, key, delta) {
      if (playing && exists(id)) act({ type: "counter", ids: [id], name: key, delta });
    },
    adjustPlayer(key, delta) {
      if (playing) act({ type: "player-counter", name: key as PlayerCounterKey, delta });
    },
    toggleDesignation(key) {
      if (!playing || (key !== "monarch" && key !== "initiative")) return;
      act({ type: "designation", name: key, value: !f.player?.[key] });
    },
    setLife(value) {
      if (playing) act({ type: "life", value });
    },
    openPile(id) {
      openViewer(id as Zone);
    },
  };
  return { adapter, moveTo, toggleTap, flip, stepCounter, tokenCopy, exists, zoneOf };
}
