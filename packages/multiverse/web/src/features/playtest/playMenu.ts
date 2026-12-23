// Card context menu and Room door actions for the playtest table.
import type { PlayMenuItem, PlayMenuTarget } from "@multiverse/game-ui";
import { playedCard } from "@mtg-ecosystem/deck-builder/playtest";
import type { TableRow, Zone } from "../../api/client.ts";
import { ROW_LABELS, faceOf } from "../../domain/table.ts";
import type { PlayDrag } from "./playDrag.ts";
import { commanderIn, commanderTax, playedFace, playerState, seatName } from "./playModel.ts";
import { resolvesInto, type Destination, type PlayContext } from "./playPicks.ts";
import { choiceItems, printedAbilities, printedMana } from "./playPrinted.ts";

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

interface MenuToggles {
  toggleTap(ids: readonly string[]): void;
  flip(ids: readonly string[]): void;
  faceDown(ids: readonly string[]): void;
  toggleBottom(id: string): void;
  taxStep(id: string, delta: number): void;
  tokenCopy(ids: readonly string[]): void;
}

export function createPlayMenu(ctx: PlayContext, drag: PlayDrag, toggles: MenuToggles) {
  const { view, s, f, act, later, host, shown, side, opening, mine, zoneOf, exists, name, kindOf,
    inTableOrder, reachable, players, inGame, onBattlefield, giveControl, moveTo, pick, picking,
    cast, resolve, targetItems } = ctx;
  const { canBlock, block, looksCreature, attacksAt, attack } = drag;

  function actionsFor(ids: string[], zone: Zone | undefined): PlayMenuItem[] {
    const objs = ids.map((id) => f.objects[id]);
    const single = ids.length === 1 ? objs[0] : null;
    const card = single ? playedCard(s.cards, single) : null;
    const items: PlayMenuItem[] = [];
    // Relevance, not rules: a row the card's printed data makes unlikely
    // (Foretell without foretell, Ring-bearer on a noncreature, mana from a
    // nonland without a mana ability) waits under More.
    const more: PlayMenuItem[] = [];
    const printedText = (id: string) => { const c = playedCard(s.cards, f.objects[id]); return [c?.oracle_text, ...(c?.faces ?? []).map((x) => x.oracle_text)].join("\n"); };
    const flipItem = (): PlayMenuItem | null => single && card && card.faces.length > 1 && !single.fused && !(single.face_down && zone === "battlefield")
      ? { id: "flip", label: `Turn to ${faceOf(card, (single.face + 1) % card.faces.length).name}`, hint: "F", onSelect: () => toggles.flip([single.id]) }
      : null;
    if (single && zone === "hand" && opening?.stage === "choosing") {
      items.push({ id: "bottom", label: opening.bottom.includes(single.id) ? "Keep in hand" : "Put on the bottom",
        onSelect: () => toggles.toggleBottom(single.id) });
    }
    if (card?.emblem && zone === "command")
      return [{ id: "remove-token", label: "Remove emblem", tone: "cut", onSelect: () => act({ type: "remove-token", ids }) }];
    // An ability on the stack resolves, is copied or leaves; it is no card.
    const ability = single?.ability;
    if (single && ability) return [
      { id: "resolve", label: "Resolve", onSelect: () => resolve(ids) },
      ...targetItems(single.id), ...choiceItems(ctx, single),
      { id: "copy-ability", label: "Copy", onSelect: () => act({ type: "ability", source: single.id, kind: ability.kind, text: ability.text }) },
      { id: "remove-ability", label: "Remove from the stack", tone: "cut", separated: true, onSelect: () => moveTo(ids, "graveyard") },
    ];
    const zones = new Set(ids.map(zoneOf));
    const onField = zones.size === 1 && zones.has("battlefield");
    if (onField) {
      const tapped = objs.every((o) => o.tapped);
      items.push({ id: "tap", label: tapped ? "Untap" : "Tap", hint: "T", onSelect: () => toggles.toggleTap(ids) });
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
    if (single && zone === "stack") items.push(...targetItems(single.id), ...choiceItems(ctx, single),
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
        (level > 1 || /\bClass\b/.test(playedFace(s.cards, single).type_line ?? "") ? items : more).push({ id: "class-level", label: "Class level",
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
    if (onField && objs.every((o) => o.monstrous || (!o.face_down && /\b(monstrosity|monstrous)\b/i.test(playedFace(s.cards, o).oracle_text ?? ""))))
      items.push({ id: "monstrous", label: monstrous ? "Clear Monstrous" : "Monstrous", onSelect: () => act({ type: "monstrous", ids, monstrous: !monstrous }) });
    const flipping = flipItem();
    if (flipping) items.push(flipping);
    if (onField) items.push({ id: "face-down", label: objs.every((o) => o.face_down) ? "Turn face up" : "Turn face down", hint: "Shift+F",
      onSelect: () => toggles.faceDown(ids) });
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
      const is = (id: string, type: RegExp) => !f.objects[id].face_down && type.test(playedFace(s.cards, f.objects[id]).type_line ?? "");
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
      { id: "tax-add", label: "Add a cast", keepOpen: true, onSelect: () => toggles.taxStep(commander.id, 1) },
      { id: "tax-remove", label: "Remove a cast", keepOpen: true, disabled: commander.cast_count === 0, onSelect: () => toggles.taxStep(commander.id, -1) },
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
    if (single && onField) items.push({ id: "copy", label: "Create token copy", hint: "X", separated: true, onSelect: () => toggles.tokenCopy([single.id]) });
    // The tokens its card makes, for the player who has it (CR 111.2): a
    // face-down permanent's are its controller's secret.
    const made = single && !single.token && !(onField && single.face_down) ? host.tokensOf?.(single.copied ?? single.oracle_id) ?? [] : [];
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

  return {
    // A locked door's half unlocks it, as its menu item does.
    door(id: string, half: 0 | 1) {
      const obj = f.objects[id], name = obj && playedCard(s.cards, obj)?.faces[half]?.name;
      return name && onBattlefield(id) && !pick && !picking && obj.locked?.includes(half ? "right" : "left") ? `Unlock ${name}` : null;
    },
    openDoor(id: string, half: 0 | 1) { act({ type: "door", id, half: half ? "right" : "left", locked: false }); },
    menu(target: PlayMenuTarget) {
      const ids = target.ids.filter(exists);
      if (!ids.length) return [];
      const zone = zoneOf(target.id);
      const items = actionsFor(ids, zone);
      const group = target.group.filter(exists);
      if (ids.length === 1 && group.length > 1) items.push({ id: "all", label: `All ${group.length}`, separated: true, items: actionsFor(group, zone) });
      return items;
    },
  };
}
