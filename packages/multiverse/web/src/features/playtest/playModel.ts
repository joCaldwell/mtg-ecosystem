import type { PlayBadge, PlayCard, PlayFace, PlayIconName, PlayLane, PlaySeat, PlayTableModel } from "@multiverse/game-ui";
import type { PlaytestView, TableCard, TableObject, TableRow, Zone } from "../../api/client.ts";
import { ROW_LABELS, ZONE_LABELS, faceOf } from "../../domain/table.ts";

/** Counter kinds with canonical keys, as the playtest model stores them
 * (packages/deck-builder/src/playtest/model.ts COUNTER_KINDS). */
export const COUNTER_LABELS = {
  p1p1: "+1/+1",
  m1m1: "−1/−1",
  loyalty: "Loyalty",
  charge: "Charge",
  shield: "Shield",
  stun: "Stun",
  oil: "Oil",
} as const;
export type CounterKind = keyof typeof COUNTER_LABELS;
/** A counter's display name; any name that is not a known kind shows as typed
 * (own keys only, so "constructor" is just a name). */
export function counterLabel(key: string): string {
  return Object.hasOwn(COUNTER_LABELS, key) ? COUNTER_LABELS[key as CounterKind] : key;
}
export const PLAYER_COUNTERS = [
  { key: "poison", label: "Poison", icon: "poison" },
  { key: "energy", label: "Energy", icon: "energy" },
  { key: "experience", label: "Experience", icon: "experience" },
  { key: "rad", label: "Rad", icon: "rad" },
] as const;
export type PlayerCounterKey = (typeof PLAYER_COUNTERS)[number]["key"];

/** Where each battlefield row sits: creatures in front, lands at the back with
 * other permanents beside them. */
export const LANES: TableRow[][] = [["creatures"], ["permanents"], ["lands"]];

export function isPlaneswalker(card: TableCard, face = 0): boolean {
  return /\bPlaneswalker\b/.test(faceOf(card, face).type_line ?? "");
}

/** Front and back images: a two-sided card has its own back image; other
 * multi-face cards (split, adventure, flip) record `image_back: null` and share
 * one printed image. A later face with no recorded back (sessions saved before
 * back images, or a back the server could not verify) shows its text. */
function faceImage(card: TableCard, face: number): string | null {
  if (face > 0) return card.image_back ?? (card.image_back === null ? card.image_normal ?? card.image_small ?? null : null);
  return card.image_normal ?? card.image_small ?? null;
}

/** What every player sees of a face-down permanent: a 2/2 creature with no
 * name, text or mana cost (CR 708.2a). */
export const FACE_DOWN: PlayFace = { name: "Face-down", image: null, typeLine: "Creature", stats: "2/2" };
const FACE_DOWN_STATS = { power: "2", toughness: "2" };
/** A copy of a face-down permanent copies only its 2/2 values (CR 707.2,
 * 708.2a), so it has no name. */
const NAMELESS = "Nameless 2/2";

/** The name other players can use for each battlefield object: a face-down
 * permanent is "Face-down 1", "Face-down 2"… in battlefield order, so two can
 * be told apart without revealing either (CR 708.5–6). */
export function publicNames(view: PlaytestView): (id: string) => string {
  const s = view.session, f = s.frame;
  const down = new Map<string, number>();
  for (const id of f.zones.battlefield) if (f.objects[id]?.face_down) down.set(id, down.size + 1);
  return (id) => {
    const o = f.objects[id];
    if (!o) return "a card";
    const n = down.get(id);
    if (n) return `Face-down ${n}`;
    return faceOf(s.cards[o.oracle_id], o.face).name || NAMELESS;
  };
}

/** A card as printed, outside any zone: what a log line's card name shows. */
export function printedCard(view: PlaytestView, oracleId: string): PlayCard | null {
  const card = view.session.cards[oracleId];
  if (!card) return null;
  return { id: `printed:${oracleId}`, face: playFace(card, 0), otherFace: card.faces.length > 1 ? playFace(card, 1) : null };
}

function playFace(card: TableCard, face: number): PlayFace {
  const f = faceOf(card, face);
  const stats = f.power != null && f.toughness != null ? `${f.power}/${f.toughness}` : f.loyalty ?? null;
  return { name: f.name || NAMELESS, image: faceImage(card, face), manaCost: f.mana_cost ?? null, typeLine: f.type_line ?? null, text: f.oracle_text ?? null, stats };
}

export function counterBadge(key: string, value: number, adjustable: boolean): PlayBadge {
  const label = counterLabel(key);
  const base = { key, value, adjustable, label: `${label} counters` };
  if (key === "p1p1") return { ...base, short: label, tone: "good" };
  if (key === "m1m1") return { ...base, short: label, tone: "bad" };
  if (key === "loyalty") return { ...base, short: "", icon: "loyalty", tone: "loyalty" };
  if (key === "shield") return { ...base, short: label, icon: "shield" };
  return { ...base, short: label };
}

/** A permanent's current power/toughness when a set value or +1/+1 and
 * -1/-1 counters change the printed one (CR 122.1a); null when unchanged or
 * when a printed value is not a number, such as "*". */
export function liveStats(
  printed: { power?: string | null; toughness?: string | null },
  obj: Pick<TableObject, "power" | "toughness" | "counters">,
): string | null {
  if (printed.power == null || printed.toughness == null) return null;
  const net = (obj.counters.p1p1 ?? 0) - (obj.counters.m1m1 ?? 0);
  if (!net && obj.power == null && obj.toughness == null) return null;
  const side = (set: string | null | undefined, base: string) => {
    if (set != null) return set;
    if (!/^-?\d+$/.test(base)) return null;
    return String(Number(base) + net);
  };
  const power = side(obj.power, printed.power), toughness = side(obj.toughness, printed.toughness);
  if (power === null || toughness === null) return null;
  const stats = `${power}/${toughness}`;
  return stats === `${printed.power}/${printed.toughness}` ? null : stats;
}

export function taxMark(obj: TableObject): PlayBadge | null {
  // CR 903.8 (2026-09-25): {2} more for each previous cast from the command zone.
  // Shown from the first cast on; until then there is no tax to pay.
  return obj.role === "commander" && obj.cast_count > 0
    ? { key: "tax", short: "Tax", label: "Commander tax", value: obj.cast_count * 2, icon: "tax", tone: "accent" }
    : null;
}

export function hasCompanion(view: PlaytestView): boolean {
  return Object.values(view.session.frame.objects).some((obj) => obj.role === "companion");
}

export interface ModelOptions {
  playing: boolean;
  /** Recently drawn cards, marked briefly. */
  drawn: readonly string[];
  bottomRequired: number;
  /** The top cards are out for a look: the library pile shows its back. */
  looking?: boolean;
}

/** Builds the display card for any table object, with its tucked attachments. */
export function cardMaker(view: PlaytestView, options: ModelOptions): (id: string) => PlayCard {
  const s = view.session, f = s.frame;
  const zoneOf = new Map<string, Zone>();
  for (const [zone, ids] of Object.entries(f.zones) as [Zone, string[]][]) for (const id of ids) zoneOf.set(id, zone);
  const nameOf = publicNames(view);
  const attachments = new Map<string, string[]>();
  for (const id of f.zones.battlefield) {
    const host = f.objects[id].attached_to;
    if (host && zoneOf.get(host) === "battlefield") attachments.set(host, [...(attachments.get(host) ?? []), id]);
  }

  function card(id: string): PlayCard {
    const obj = f.objects[id], tc = s.cards[obj.oracle_id], zone = zoneOf.get(id)!;
    const onField = zone === "battlefield";
    const counters = Object.entries(obj.counters).map(([key, value]) => counterBadge(key, value, options.playing && onField));
    const marks: PlayBadge[] = [];
    const tax = taxMark(obj);
    if (tax) marks.push(tax);
    const bottom = f.opening.bottom.indexOf(id);
    if (bottom >= 0) marks.push({ key: "bottom", short: `Bottom ${bottom + 1}`, label: `Bottom, position ${bottom + 1}`, tone: "bad" });
    if (options.drawn.includes(id)) marks.push({ key: "new", short: "New", label: "Just drawn", tone: "good" });
    const down = onField && obj.face_down;
    const otherIndex = !down && tc.faces.length > 1 ? (obj.face === 0 ? 1 : 0) : null;
    const host = obj.attached_to && zoneOf.get(obj.attached_to) === "battlefield" ? obj.attached_to : null;
    const tucked = onField ? attachments.get(id) ?? [] : [];
    const facts = [
      host ? `Attached to ${nameOf(host)}` : null,
      tucked.length ? `Equipped or enchanted by ${tucked.map(nameOf).join(", ")}` : null,
      obj.role === "commander" ? `Cast ${obj.cast_count} ${obj.cast_count === 1 ? "time" : "times"} from the command zone` : null,
      obj.role === "companion" ? "Companion" : null,
      zone !== "battlefield" && zone !== "hand" ? ZONE_LABELS[zone] : null,
    ].filter((x): x is string => !!x);
    const manual = obj.power != null || obj.toughness != null ? `${obj.power ?? "—"}/${obj.toughness ?? "—"}` : null;
    // A face-down permanent reads as a 2/2 with no name; its real face is the
    // owner's, shown only in the preview.
    const stats = down ? liveStats(FACE_DOWN_STATS, obj) ?? "2/2" : onField ? liveStats(faceOf(tc, obj.face), obj) : null;
    return {
      id,
      face: down ? { ...FACE_DOWN, name: nameOf(id) } : playFace(tc, obj.face),
      hiddenFace: down ? playFace(tc, obj.face) : null,
      otherFace: otherIndex === null ? null : playFace(tc, otherIndex),
      tapped: onField && obj.tapped,
      token: obj.token,
      // Each seat has its colour; an attacker wears its seat's number in it.
      attack: onField && obj.attacking ? { seat: seatId(obj.attacking), short: `→ ${obj.attacking}`,
        label: `Attacking ${seatName(view, obj.attacking)}`, tone: obj.attacking } : null,
      counters,
      marks,
      manualStats: manual,
      liveStats: stats,
      facts,
      faceDown: down,
      // Identical permanents group; anything attached, a commander, a card
      // with set power/toughness or a face-down card (a group would tell the
      // cards are the same) stays on its own. The key is a structured tuple,
      // so no free-text name can collide with another field.
      stackKey: onField && !host && !tucked.length && obj.role === "card" && !manual && !down
        ?JSON.stringify([obj.oracle_id, obj.token, obj.face, obj.face_down, obj.tapped, obj.controller, obj.owner, obj.summoning_sick, obj.attacking,
          Object.entries(obj.counters).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))])
        : null,
      attachments: tucked.map(card),
    };
  }
  return card;
}

/** The players other than you, in seat order: seat N is `opponents[N - 1]`.
 * Sessions saved before opponents have none. */
export function opponentsOf(view: PlaytestView): PlaytestView["session"]["frame"]["opponents"] {
  return view.session.frame.opponents ?? [];
}
/** A seat's name: you are seat 0. A seat removed since keeps its number. */
export function seatName(view: PlaytestView, seat: number): string {
  return seat === 0 ? "You" : opponentsOf(view)[seat - 1]?.name ?? `Opponent ${seat}`;
}
/** The seat handle the table uses for an opponent: drops arrive as this zone. */
export const seatId = (seat: number) => `opponent:${seat}`;
export function seatOf(id: string): number | null {
  const match = /^opponent:([1-9]\d*)$/.exec(id);
  return match ? Number(match[1]) : null;
}
/** Your commanders, by object id: the sources of commander damage (CR 903.10a). */
export function commandersOf(view: PlaytestView): string[] {
  const f = view.session.frame;
  return Object.keys(f.objects).filter((id) => f.objects[id].role === "commander" && f.objects[id].owner === 0);
}
/** An attacker's power as combat damage would use it: a set value, or the
 * printed one with +1/+1 and -1/-1 counters (CR 122.1a); a face-down
 * creature is a 2/2 (CR 708.2a). Null when it is not a number, such as "*". */
function attackPower(view: PlaytestView, id: string): number | null {
  const obj = view.session.frame.objects[id];
  const base = obj.power ?? (obj.face_down ? "2" : faceOf(view.session.cards[obj.oracle_id], obj.face).power ?? null);
  if (base == null || !/^-?\d+$/.test(base.trim())) return null;
  return Number(base) + (obj.power == null ? (obj.counters.p1p1 ?? 0) - (obj.counters.m1m1 ?? 0) : 0);
}
/** What dealing combat damage now would leave a seat: its life and the
 * commander damage added, as the server deals it (power 0 or less deals
 * none, CR 510.1a). Null with no attackers, or when one's power is unknown. */
export function combatPreview(view: PlaytestView, seat: number): { life: number; damage: { id: string; value: number }[] } | null {
  const f = view.session.frame, o = opponentsOf(view)[seat - 1];
  const attackers = f.zones.battlefield.filter((id) => f.objects[id].attacking === seat);
  if (!o || !attackers.length) return null;
  const powers = attackers.map((id) => attackPower(view, id));
  if (powers.some((p) => p === null)) return null;
  const dealt = powers.map((p) => Math.max(0, p!));
  const damage = attackers.flatMap((id, i) => f.objects[id].role === "commander" && f.objects[id].owner === 0 && dealt[i]! > 0
    ? [{ id, value: dealt[i]! }] : []);
  return { life: o.life - dealt.reduce((a, b) => a + b, 0), damage };
}
/** A seat's name in a pill: "Opponent 3" reads "Opp 3". */
const pillName = (name: string) => name.replace(/^Opponent\b/, "Opp");
/** A commander's name for a narrow badge: the part before a comma. */
const shortName = (name: string) => name.split(",")[0]!.trim();
export const DAMAGE_KEY = "damage:";

export function buildModel(view: PlaytestView, options: ModelOptions): PlayTableModel {
  const f = view.session.frame, card = cardMaker(view, options);
  const attachedOnField = (id: string) => {
    const host = f.objects[id].attached_to;
    return !!host && f.zones.battlefield.includes(host);
  };
  // Each player's lanes hold what they control; an attachment rides with its host.
  const roots = f.zones.battlefield.filter((id) => !attachedOnField(id));
  const fieldIds = roots.filter((id) => f.objects[id].controller === 0);
  const commanders = commandersOf(view);
  const opponents: PlaySeat[] = opponentsOf(view).map((o, i) => {
    const seat = i + 1, live = options.playing && o.defeated_turn === null;
    const preview = options.playing ? combatPreview(view, seat) : null;
    const commanderName = (id: string) => faceOf(view.session.cards[f.objects[id].oracle_id], 0).name;
    return {
      id: seatId(seat),
      name: o.name,
      tone: seat,
      life: o.life,
      counters: PLAYER_COUNTERS.map(({ key, label, icon }) => ({
        key, label: `${label} counters`, short: label, icon: icon as PlayIconName, value: o.counters[key] ?? 0, adjustable: live,
        tone: key === "poison" && (o.counters[key] ?? 0) > 0 ? "bad" as const : "neutral" as const,
      })),
      // Each of your commanders counts on its own: partners never add up (CR 903.10a, 702.124).
      damage: commanders.map((id) => {
        const name = commanderName(id), value = o.commander_damage[id] ?? 0;
        return { key: `${DAMAGE_KEY}${id}`, short: shortName(name), label: `Commander damage from ${name}`, value, adjustable: live,
          tone: value >= 15 ? "bad" as const : "accent" as const };
      }),
      designations: [
        { key: "monarch", short: "Monarch", label: `${o.name} is the monarch`, icon: "monarch", active: o.monarch },
        { key: "initiative", short: "Initiative", label: `${o.name} has the initiative`, icon: "initiative", active: o.initiative },
      ],
      cards: options.playing ? roots.filter((id) => f.objects[id].controller === seat).map(card) : [],
      attackers: f.zones.battlefield.filter((id) => f.objects[id].attacking === seat).length,
      incoming: preview && {
        life: preview.life,
        damage: preview.damage.map(({ id, value }) => ({ key: `${DAMAGE_KEY}${id}`, short: shortName(commanderName(id)), value,
          label: `${value} commander damage from ${commanderName(id)} on combat damage`, tone: "bad" as const })),
      },
      out: o.defeated_turn === null ? null
        : { label: `${o.name}, defeated turn ${o.defeated_turn}`, short: `${pillName(o.name)} · T${o.defeated_turn}` },
    };
  });
  const battlefield: PlayLane[][] = options.playing
    ? LANES.map((rows) => rows.map((row) => ({
      id: row,
      label: ROW_LABELS[row],
      // A face-down permanent is a 2/2 creature (CR 708.2a), whatever lane it was saved in.
      cards: fieldIds.filter((id) => (f.objects[id].face_down ? "creatures" : f.objects[id].row) === row).map(card),
    })))
    : [];
  const top = (zone: Zone) => {
    const ids = f.zones[zone];
    return ids.length ? card(ids[ids.length - 1]) : null;
  };
  const player = f.player ?? { counters: {}, monarch: false, initiative: false, top_revealed: false };
  const library = f.zones.library;
  // The top card is public while played revealed or just revealed (the
  // server retires a one-off reveal on the next action); a look in progress
  // shows the back, since those cards are out in the strip.
  const revealed = options.playing && !options.looking && !!library.length &&
    (player.top_revealed || f.revealed === library[0]);
  return {
    player: {
      name: "You",
      life: f.life,
      counters: PLAYER_COUNTERS.map(({ key, label, icon }) => ({
        key, label: `${label} counters`, short: label, icon: icon as PlayIconName,
        value: player.counters[key] ?? 0, adjustable: options.playing, tone: key === "poison" && (player.counters[key] ?? 0) > 0 ? "bad" as const : "neutral" as const,
      })),
      designations: [
        { key: "monarch", short: "Monarch", label: "You are the monarch", icon: "monarch", active: player.monarch },
        { key: "initiative", short: "Initiative", label: "You have the initiative", icon: "initiative", active: player.initiative },
      ],
      // The companion zone stays a destination once the session has a companion.
      zones: (["command", "companion"] as const)
        .filter((zone) => zone === "command" || hasCompanion(view))
        .map((zone) => ({ id: zone, label: zone === "command" ? "Command" : "Companion", cards: f.zones[zone].map(card) })),
    },
    opponents,
    battlefield,
    hand: { id: "hand", label: "Hand", cards: f.zones.hand.map(card) },
    piles: [
      // Graveyard and exile above the library, which sits nearest the hand.
      { id: "graveyard", label: "Graveyard", count: f.zones.graveyard.length, top: top("graveyard") },
      { id: "exile", label: "Exile", count: f.zones.exile.length, top: top("exile") },
      { id: "library", label: "Library", count: library.length,
        top: revealed ? card(library[0]!) : null, revealed,
        dragId: options.playing && !options.looking ? library[0] ?? null : null },
    ],
    stack: options.playing ? { id: "stack", label: "Stack", cards: f.zones.stack.map(card) } : null,
    handReveal: options.playing ? "peek" : "full",
  };
}
