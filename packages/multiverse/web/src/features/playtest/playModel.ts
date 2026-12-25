import { EXILED_FACE_DOWN, attachedKind, attackedShort, blockedBadge, blockingBadge, citysBlessingBadge, commanderDamageBadge, commanderTaxMark, damageBadge, exiledMark, handBadge, linesCrowded, playerKeywordBadge, counterBadge as sharedCounterBadge, exiledFaceDown, facePair, fusedHalves, goadedBadge, MONSTROUS, PREPARED, printedStats, RING_BEARER, classLevelMark, temptationsBadge, withPlayerAttachments } from "@multiverse/game-ui/badges";
import type { PlayBadge, PlayCard, PlayCovered, PlayDoor, PlayEffect, PlayEffectMark, PlayFace, PlayIconName, PlayLane, PlayPile, PlaySeat, PlayStackTarget, PlayTableModel, PlayZone } from "@multiverse/game-ui";
import { ownFace, playedCard } from "@mtg-ecosystem/deck-builder/playtest";
import type { PlaytestView, TableCard, TableObject, TableRow, Zone } from "../../api/client.ts";
import { ROW_LABELS, ZONE_LABELS, faceOf } from "../../domain/table.ts";

/** Counter kinds with canonical keys, as the playtest model stores them
 * (packages/deck-builder/src/playtest/model.ts COUNTER_KINDS). */
export const COUNTER_LABELS = {
  p1p1: "+1/+1",
  m1m1: "−1/−1",
  loyalty: "Loyalty",
  generic: "Generic",
  charge: "Charge",
  shield: "Shield",
  stun: "Stun",
  oil: "Oil",
  level: "Level",
  lore: "Lore",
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

/** A face's art crop, beside its image as faceImage reads it. */
function faceArt(card: TableCard, face: number): string | null {
  const crop = card.image_art_crop ?? null;
  if (face === 0 || card.image_back === null) return crop;
  return card.image_back && crop?.includes("/front/") ? crop.replace("/front/", "/back/") : null;
}

/** What every player sees of a face-down permanent: a 2/2 creature with no
 * name, text or mana cost (CR 708.2a). */
export const FACE_DOWN: PlayFace = { name: "Face-down", image: null, typeLine: "Creature", stats: "2/2" };
const FACE_DOWN_STATS = { power: "2", toughness: "2" };
/** A copy of a face-down permanent copies only its 2/2 values (CR 707.2,
 * 708.2a), so it has no name. */
const NAMELESS = "Nameless 2/2";
/** The face and name of what a permanent plays as: the card it copies (CR 707.2), or its own. */
export const playedFace = (cards: PlaytestView["session"]["cards"], obj: TableObject) => faceOf(playedCard(cards, obj), obj.face);
export const playedName = (cards: PlaytestView["session"]["cards"], obj: TableObject): string => playedFace(cards, obj).name || NAMELESS;
const copyOf = (cards: PlaytestView["session"]["cards"], obj: TableObject): PlayBadge | null => {
  if (obj.copied === undefined) return null;
  const named = playedName(cards, obj);
  return { key: "copy", short: "Copy", named: `of ${named}`, label: `Copy of ${named}` };
};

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
    return o.fused ? shownFaces(s.cards[o.oracle_id], o).face.name : faceOf(s.cards[o.oracle_id], ownFace(o)).name || NAMELESS;
  };
}

/** A card as printed, outside any zone: what a log line's card name shows. */
export function printedCard(view: PlaytestView, oracleId: string): PlayCard | null {
  const card = view.session.cards[oracleId];
  if (!card) return null;
  return { id: `printed:${oracleId}`, ...facePair(playFaces(card), 0) };
}

function physical(card: TableCard, obj: TableObject) {
  return obj.printing ? { ...card, ...obj.printing } : card;
}
function playFace(card: TableCard, face: number): PlayFace {
  const f = faceOf(card, face);
  return { name: f.name || NAMELESS, image: faceImage(card, face), manaCost: f.mana_cost ?? null, typeLine: f.type_line ?? null, text: f.oracle_text ?? null, stats: printedStats(f) };
}
/** Every printed face of a card; a one-faced card has just the card. */
const playFaces = (card: TableCard): PlayFace[] => (card.faces.length ? card.faces : [card]).map((_, i) => playFace(card, i));
/** The face an object shows and the one its preview turns to: a fused spell
 * shows both halves (CR 702.102b) and has none left to turn to. */
export function shownFaces(card: TableCard, obj: Pick<TableObject, "copied" | "face" | "fused">): ReturnType<typeof facePair> {
  const faces = playFaces(card), pair = facePair(faces, ownFace(obj));
  return obj.fused ? { face: { ...pair.face, ...fusedHalves(faces) }, otherFace: null } : pair;
}
/** Repeated lines once each, counted: "Multikicker {1} ×2". */
export const counted = (lines: readonly string[]): string[] => [...new Set(lines)].map((line) => {
  const n = lines.filter((other) => other === line).length;
  return n > 1 ? `${line} ×${n}` : line;
});

/** The shared counter badge, named as the playtest model names its kinds. */
export function counterBadge(key: string, value: number, adjustable: boolean): PlayBadge {
  return sharedCounterBadge(key, counterLabel(key), value, adjustable);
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

/** The playtester's own tally of casts from the command zone, {2} each (CR 903.8). */
export function commanderTax(obj: TableObject): number {
  return obj.cast_count * 2;
}

/** Whether a seat's deck has a companion: its companion zone stays a
 * destination once it does. */
export function hasCompanion(view: PlaytestView, seat = 0): boolean {
  return Object.values(view.session.frame.objects).some((obj) => obj.role === "companion" && obj.owner === seat);
}

type Frame = PlaytestView["session"]["frame"];
/** Zones every player shares; every other zone is each player's own. */
export const SHARED_ZONES: ReadonlySet<Zone> = new Set<Zone>(["battlefield", "stack"]);
/** A seat's part of a zone, in table order: all of a shared zone, otherwise
 * the cards the seat owns (packages/deck-builder/src/playtest/model.ts `owned`). */
export function ownedIds(view: PlaytestView, zone: Zone, seat: number): string[] {
  const f = view.session.frame;
  return SHARED_ZONES.has(zone) ? f.zones[zone] : f.zones[zone].filter((id) => f.objects[id]?.owner === seat);
}
/** A seat's opening hand state; null for a board-only seat. */
export function openingOf(view: PlaytestView, seat: number): Frame["opening"] | Opening | null {
  return seat === 0 ? view.session.frame.opening : opponentsOf(view)[seat - 1]?.opening ?? null;
}
type Opening = NonNullable<Frame["opponents"][number]["opening"]>;
/** Whether a seat plays a deck of its own: you always do; an opponent once a
 * deck is chosen for it and while it is in the game. */
export function playsDeck(view: PlaytestView, seat: number): boolean {
  if (seat === 0) return true;
  const o = opponentsOf(view)[seat - 1];
  return !!o?.deck && o.defeated_turn === null;
}
/** The seat whose turn it is as table focus: null for you, or for a board-only seat. */
export function activeSide(view: PlaytestView): string | null {
  const active = view.session.frame.active ?? 0;
  return active && playsDeck(view, active) ? seatId(active) : null;
}
/** A player's own state, the same shape for you and for an opponent. */
export function playerState(view: PlaytestView, seat: number) {
  const f = view.session.frame;
  if (seat === 0) {
    const p = f.player ?? { counters: {}, monarch: false, initiative: false, top_revealed: false, commander_damage: {} };
    return { name: "You", life: f.life, counters: p.counters, keywords: p.keywords ?? [], mana: p.mana ?? {}, monarch: p.monarch, citys_blessing: !!p.citys_blessing, initiative: p.initiative,
      ring_bearer: p.ring_bearer, temptations: p.temptations ?? 0,
      top_revealed: p.top_revealed, commander_damage: p.commander_damage ?? {}, defeated_turn: null as number | null };
  }
  const o = opponentsOf(view)[seat - 1]!;
  return { name: o.name, life: o.life, counters: o.counters, keywords: o.keywords ?? [], mana: o.mana ?? {}, monarch: o.monarch, citys_blessing: !!o.citys_blessing, initiative: o.initiative,
    ring_bearer: o.ring_bearer, temptations: o.temptations ?? 0,
    top_revealed: o.top_revealed, commander_damage: o.commander_damage, defeated_turn: o.defeated_turn };
}

export interface ModelOptions {
  /** Recently drawn cards, marked briefly. */
  drawn: readonly string[];
  /** The top cards are out for a look: the library pile shows its back. */
  looking?: boolean;
  /** The seat whose side the table shows: its hand, piles and panel. You
   * (0) by default; a seat playing a deck when it has the focus. */
  side?: number;
  /** The seat whose board the battlefield shows, where not the side's. */
  board?: number;
  /** The battlefield is needed, so an opening hand keeps its usual place. */
  tableShown?: boolean;
}

/** Who blocks whom, as the table has it. */
const blocksOf = (f: Frame) => f.zones.battlefield.flatMap((id) => (f.objects[id].blocking ?? []).map((attacker) => ({ blocker: id, attacker })));

/** Builds the display card for any table object, with its tucked attachments. */
export function cardMaker(view: PlaytestView, options: ModelOptions): (id: string) => PlayCard {
  const s = view.session, f = s.frame;
  const zoneOf = new Map<string, Zone>();
  for (const [zone, ids] of Object.entries(f.zones) as [Zone, string[]][]) for (const id of ids) zoneOf.set(id, zone);
  const nameOf = publicNames(view);
  const blocks = blocksOf(f), crowded = linesCrowded(blocks.map((pair) => pair.attacker)), board = options.board ?? options.side ?? 0;
  const bearers = new Set([f.player, ...opponentsOf(view)].map((seat) => seat.ring_bearer));
  const attackLabel = (seat: number, at?: TableObject["attacking_permanent"]) => {
    const who = seat ? seatName(view, seat) : "you";
    if (!at) return `Attacking ${who}`;
    return at.id ? `Attacking ${nameOf(at.id)} (${who})` : `Attacking ${at.name} (${who}), which has left`;
  };
  const attachments = new Map<string, string[]>();
  for (const id of f.zones.battlefield) {
    const host = f.objects[id].attached_to;
    if (host && zoneOf.get(host) === "battlefield") attachments.set(host, [...(attachments.get(host) ?? []), id]);
  }

  /** A recorded target as the stack's arrows draw it: a stack object, a card
   * on its controller's board, in its owner's graveyard or exile pile while
   * the rail shows it (else under its owner's chip), or a player. */
  function stackTarget(t: NonNullable<TableObject["targets"]>[number]): PlayStackTarget {
    if ("seat" in t) return { label: seatName(view, t.seat), seat: seatId(t.seat) };
    const zone = zoneOf.get(t.id), obj = f.objects[t.id]!;
    if (zone === "stack") return { label: nameOf(t.id), stack: t.id };
    const piled = zone === "graveyard" || zone === "exile";
    const pile = obj.owner === (options.side ?? 0) ? zone : `${zone}:${seatId(obj.owner)}`;
    return { label: nameOf(t.id), card: t.id, seat: seatId(zone === "battlefield" ? obj.controller : obj.owner), ...(piled ? { pile } : {}) };
  }
  /** A card merged under a permanent (CR 731.2): what everyone sees of it, and
   * its real face if face down. A face-down permanent has no text (CR 708.2). */
  function covered(id: string, bare: boolean): PlayCovered {
    const o = f.objects[id]!, face = playFace(physical(s.cards[o.oracle_id]!, o), ownFace(o));
    const tags = [o.role === "commander" ? "Commander" : null, o.face_down ? null : copyOf(s.cards, o)?.label].filter((x) => !!x), tag = tags.length ? { tag: tags.join(" · ") } : {};
    return o.face_down ? { face: EXILED_FACE_DOWN, faceDown: true, sleeved: o.owner === 0, hiddenFace: face, ...tag }
      : { face, ...tag, ...(bare || !face.text ? {} : { rules: face.text.split("\n") }) };
  }
  function card(id: string): PlayCard {
    const obj = f.objects[id], tc = physical(s.cards[obj.oracle_id], obj), zone = zoneOf.get(id)!;
    const onField = zone === "battlefield";
    const counters = Object.entries(obj.counters).map(([key, value]) => counterBadge(key, value, onField));
    const marks: PlayBadge[] = [];
    const bottom = openingOf(view, obj.owner)?.bottom.indexOf(id) ?? -1;
    if (bottom >= 0) marks.push({ key: "bottom", short: `Bottom ${bottom + 1}`, label: `Bottom, position ${bottom + 1}`, tone: "bad" });
    if (zone === "hand" && options.drawn.includes(id)) marks.push({ key: "new", short: "New", label: "Just drawn", tone: "good" });
    // A foretold card may be cast from the next turn on, any seat's (CR 702.143a).
    if (obj.foretold) marks.push(exiledMark("foretold", obj.foretold.turn, f.turn !== obj.foretold.turn || f.active !== obj.foretold.seat));
    if (onField && obj.damage) marks.push(damageBadge(obj.damage));
    // A block whose line can't show, as at the live table (withAway), names its attacker.
    const away = (ids: readonly string[]) => crowded || [id, ...ids].some((x) => f.objects[x]?.controller !== board);
    if (onField && obj.blocking) marks.push(blockingBadge(obj.blocking.map(nameOf), away(obj.blocking)));
    const blockers = blocks.filter((pair) => pair.attacker === id).map((pair) => pair.blocker);
    const blocked = onField && blockers.length ? blockedBadge(blockers.map(nameOf)) : null;
    if (blocked) marks.push(blocked);
    // Recorded by hand, never enforced (CR 701.15, 701.37b, 717.2b, 723.3a).
    if (onField && obj.monstrous) marks.push(MONSTROUS);
    const bearer = onField && bearers.has(id);
    if (bearer) marks.push(RING_BEARER);
    if (onField && obj.class_level) marks.push(classLevelMark(obj.class_level));
    if (onField && obj.prepared) marks.push(PREPARED);
    const goaded = onField && obj.goaded ? goadedBadge(obj.goaded.map((seat) => seatName(view, seat))) : null;
    if (goaded) marks.push(goaded);
    const copy = onField && !obj.face_down ? copyOf(s.cards, obj) : null;
    if (copy) marks.push(copy);
    // Last, so it folds first.
    const commander = commanderIn(f, obj);
    const tax = commander ? commanderTaxMark(commanderTax(commander)) : null;
    if (tax) marks.push(tax);
    const down = onField && obj.face_down;
    const faces = down ? null : shownFaces(tc, obj);
    // A Room's doors locked by hand (CR 709.5), the same mark as live.
    const plays = playedCard(s.cards, obj), doors = onField && !down && obj.locked && plays?.faces.length === 2
      ? plays.faces.map((face, i): PlayDoor => ({ name: face.name, locked: obj.locked!.includes(i ? "right" : "left"), ...(face.mana_cost ? { cost: face.mana_cost } : {}) })) as [PlayDoor, PlayDoor]
      : null;
    const host = obj.attached_to && zoneOf.get(obj.attached_to) === "battlefield" ? obj.attached_to : null;
    const tucked = onField ? attachments.get(id) ?? [] : [];
    const enchants = onField ? obj.attached_player : undefined;
    const entered = onField && obj.entered?.turn === f.turn && obj.entered.seat === f.active;
    // Another seat's card this seat controls, as recorded (CR 108.3).
    const owned = onField && obj.owner !== obj.controller;
    // Modes, X and costs, in the live client's order and words.
    const chosen = zone !== "stack" ? [] : [...(obj.ability?.copy || obj.copy ? ["Copy"] : []), ...(obj.modes ?? []).map((mode) => `Mode: ${mode}`)];
    const extra = zone !== "stack" ? [] : [...(obj.x === undefined ? [] : [`X = ${obj.x}`]), ...counted(obj.costs ?? [])];
    const lines = [...chosen, ...extra], paid = extra.map((_, i) => chosen.length + i);
    const facts = [
      obj.fused ? "Both halves cast" : null,
      ...lines,
      // Shown, never enforced (CR 302.6).
      entered ? "Entered this turn" : null,
      onField && obj.monstrous ? MONSTROUS.label : null,
      bearer ? RING_BEARER.label : null,
      goaded ? goaded.label : null,
      blocked ? blocked.label : null,
      copy ? copy.label : null,
      owned ? `Owned by ${obj.owner ? seatName(view, obj.owner) : "you"}` : null,
      host ? `Attached to ${nameOf(host)}` : null,
      enchants !== undefined ? `Attached to ${seatName(view, enchants)}` : null,
      tucked.length ? `Equipped or enchanted by ${tucked.map(nameOf).join(", ")}` : null,
      commander ? `Cast ${commander.cast_count} ${commander.cast_count === 1 ? "time" : "times"} from the command zone` : null,
      obj.role === "companion" ? "Companion" : null,
      zone !== "battlefield" && zone !== "hand" ? ZONE_LABELS[zone] : null,
    ].filter((x): x is string => !!x);
    const manual = obj.power != null || obj.toughness != null ? `${obj.power ?? "—"}/${obj.toughness ?? "—"}` : null;
    // A copy's picture prints its own size, so what it copies is said.
    const { power, toughness } = playedFace(s.cards, obj), copiedStats = copy && power != null && toughness != null ? `${power}/${toughness}` : null;
    // A face-down permanent reads as a 2/2 with no name; its real face shows
    // in the preview, its name on the back only for the side you play.
    const stats = down ? liveStats(FACE_DOWN_STATS, obj) ?? "2/2" : onField ? liveStats(playedFace(s.cards, obj), obj) ?? copiedStats : null;
    // The planeswalker it attacks, named on its mark.
    const at = obj.attacking_permanent?.id ? f.objects[obj.attacking_permanent.id] : undefined;
    const walker = at && !at.face_down ? attackedShort(playFace(playedCard(s.cards, at), at.face).typeLine) : undefined;
    const shown: PlayCard = {
      id,
      face: faces?.face ?? { ...FACE_DOWN, name: nameOf(id) },
      hiddenFace: down ? playFace(tc, ownFace(obj)) : null,
      otherFace: faces?.otherFace ?? null,
      tapped: onField && obj.tapped,
      token: obj.token,
      // Who may see and act on it is its own controller's, wherever it sits
      // or whatever it is attached to.
      ...(onField ? { seat: seatId(obj.controller) } : {}),
      ...(owned ? { owner: { seat: seatId(obj.owner), tone: obj.owner } } : {}),
      // Each seat has its colour; an attacker wears its seat's number in it.
      attack: onField && obj.attacking !== null ? { seat: seatId(obj.attacking), short: `→ ${walker ?? (obj.attacking || "You")}`,
        label: attackLabel(obj.attacking, obj.attacking_permanent), tone: obj.attacking, rivals: opponentsOf(view).filter((o) => o.defeated_turn === null).length, ...(walker ? { planeswalker: true } : {}) } : null,
      ...(enchants !== undefined ? { enchanting: { seat: seatId(enchants), short: enchants ? String(enchants) : "You",
        label: `Attached to ${seatName(view, enchants)}`, tone: enchants, ...attachedKind(faces?.face.typeLine?.split(" — ")[1]?.split(" ") ?? []) } } : {}),
      counters,
      marks,
      ...(bottom >= 0 ? { setAside: true } : {}),
      manualStats: manual,
      liveStats: stats,
      facts,
      faceDown: down,
      ...(down && { sleeved: obj.owner === 0 }),
      ...(onField && obj.phased_out ? { phasedOut: true } : {}),
      ...(doors ? { doors } : {}),
      // Identical permanents group, tapped or not (the tapped ones lie turned
      // over the rest, game-ui tappedParts), attackers apart from the rest whichever
      // seat each attacks (the stack's badge counts each) but apart by targeted permanent; anything attached, a commander, a card
      // with set power/toughness or a face-down card (a group would tell the
      // cards are the same) stays on its own. The key is a structured tuple,
      // so no free-text name can collide with another field.
      stackKey: onField && !obj.covered && !bearer && !host && enchants === undefined && !tucked.length && obj.role === "card" && !manual && !down
        ?JSON.stringify([obj.oracle_id, obj.printing?.image_normal, obj.token, obj.face, obj.face_down, !!obj.phased_out, obj.controller, obj.owner, entered, obj.attacking !== null,
          obj.attacking_permanent?.id ?? !!obj.attacking_permanent, obj.damage ?? 0, obj.blocking ?? null, !!obj.prepared, obj.class_level ?? 1, obj.locked ?? [], obj.goaded ?? [], !!obj.monstrous, obj.copied ?? null,
          // Permanents holding different cards stay apart; the same names may pile, as live.
          obj.exiled_with?.cards.map((held) => f.objects[held]?.oracle_id).sort() ?? [], Object.entries(obj.counters).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))])
        : null,
      // A blocked attacker stands beside its like, as its blockers are its own.
      ...(blockers.length ? { stackPart: blockers.join(" ") } : {}),
      attachments: tucked.map(card),
      ...(onField && obj.covered ? { covered: obj.covered.map((under) => covered(under, down)) } : {}),
      // On the stack it wears its controller's colour; you are seat 0.
      ...(zone === "stack" ? { onStack: { tone: obj.controller, controller: seatName(view, obj.controller), ...(obj.ability ? { ability: true } : {}),
        // A copied ability says so, as a live spell copy does (CR 707.10).
        ...(obj.ability?.copy || obj.copy ? { copy: true } : {}),
        lines, ...(paid.length ? { paid } : {}),
        ...(obj.ability ? { kind: obj.ability.kind === "activated" ? "ability" as const : "trigger" as const } : {}),
        ...(obj.targets ? { targets: obj.targets.map(stackTarget) } : {}) } } : {}),
    };
    // On the stack, its face's art crop is its banner: a two-sided card's back
    // has its own, other faces share the front's.
    const art = zone === "stack" && !obj.face_down ? faceArt(tc, obj.face) : null;
    // An ability on the stack shows its source's art and name, as live does.
    if (obj.ability) {
      const source = playFace(tc, obj.face), activated = obj.ability.kind === "activated";
      return { ...shown, face: { name: `${source.name}: ${activated ? "ability" : "trigger"}`, image: source.image, art, manaCost: null,
        typeLine: activated ? "Activated ability" : "Triggered ability", text: obj.ability.text, stats: null }, otherFace: null, facts: lines,
        ...(shown.onStack ? { onStack: { ...shown.onStack, name: source.name } } : {}) };
    }
    if (art) return { ...shown, face: { ...shown.face, art } };
    // Exiled face down, it has no characteristics; its owner may look at it.
    return zone === "exile" && obj.face_down ? exiledFaceDown(shown, true) : shown;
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
/** Your seat handle: drops on your strip (another player's creature
 * attacking you) arrive as this zone. */
export const PLAYER_SEAT = "player";
/** The seat handle the table uses for a player: drops arrive as this zone. */
export const seatId = (seat: number) => seat === 0 ? PLAYER_SEAT : `opponent:${seat}`;
/** A seat's number from its handle: 0 is you; null when it is no seat. */
export function seatOf(id: string): number | null {
  if (id === PLAYER_SEAT) return 0;
  const match = /^opponent:([1-9]\d*)$/.exec(id);
  return match ? Number(match[1]) : null;
}
/** The commander a permanent is, its top card or one merged under it (CR 903.3c). */
export const commanderIn = (f: PlaytestView["session"]["frame"], obj: TableObject): TableObject | undefined =>
  [obj, ...(obj.covered ?? []).map((id) => f.objects[id]!)].find((o) => o.role === "commander");
/** Every player's commanders, by object id: the sources of commander damage (CR 903.10a). */
export function commandersOf(view: PlaytestView): string[] {
  const f = view.session.frame;
  return Object.keys(f.objects).filter((id) => f.objects[id].role === "commander");
}
/** A seat's name in a pill: "Opponent 3" reads "Opp 3". */
const pillName = (name: string) => name.replace(/^Opponent\b/, "Opp");
export const DAMAGE_KEY = "damage:";

const EFFECT_MARKS: Record<"good" | "bad" | "neutral", PlayEffectMark> = {
  good: { icon: "up", tone: "good" }, bad: { icon: "down", tone: "bad" }, neutral: { icon: "shift", tone: "neutral" } };
const CLOSED_PUBLIC = ["graveyard", "exile", "command", "companion"] as const satisfies readonly Zone[];
/** The effects the player recorded, as the shared Effects panel and marks
 * show them. Marks sit only on cards still on the battlefield. */
export function effectsOf(view: PlaytestView): PlayEffect[] {
  const f = view.session.frame, shown = publicNames(view);
  const onField = (id: string) => f.zones.battlefield.includes(id);
  return (f.effects ?? []).map((e) => {
    const cards = e.cards.filter(onField);
    const held = e.source?.id ? f.objects[e.source.id] : undefined, printed = e.source ? view.session.cards[e.source.oracle_id] : undefined;
    // A source on the table lights with it; gone, it keeps its card's name,
    // and lights the public pile or command zone holding it face up. Without one the controller is named.
    const there = held && (onField(held.id) || f.zones.stack.includes(held.id)) ? held : undefined;
    const kept = held && !there && !held.face_down && CLOSED_PUBLIC.some((zone) => f.zones[zone].includes(held.id)) ? held.id : null;
    const source = !printed ? { name: seatName(view, e.controller), image: null }
      // A source still face down elsewhere keeps its secret (CR 708.5).
      : held?.face_down && !there ? { name: "Face-down", image: null }
        : { name: there ? shown(there.id) : faceOf(printed, 0).name, image: there?.face_down ? null : faceImage(there ? physical(printed, there) : printed, there?.face ?? 0), id: there?.id ?? kept };
    const affects = [...cards.map(shown), ...e.seats.map((seat) => seatName(view, seat))];
    return {
      id: e.id, text: e.text, source, affects: affects.join(", ") || null,
      by: e.controller !== 0 ? seatName(view, e.controller) : null,
      ends: e.ends, endsLabel: e.ends === "turn" ? "This turn" : "Ongoing", duration: e.ends === "turn" ? "this turn" : "ongoing",
      cards, seats: e.seats.map(seatId), ...(!e.cards.length && !e.seats.length ? { table: true } : {}), mark: EFFECT_MARKS[e.tone],
    };
  });
}

export function buildModel(view: PlaytestView, options: ModelOptions): PlayTableModel {
  const f = view.session.frame, card = cardMaker(view, options);
  const attachedOnField = (id: string) => {
    const host = f.objects[id].attached_to;
    return !!host && f.zones.battlefield.includes(host);
  };
  // Each player's lanes hold what they control; an attachment rides with its host.
  const roots = f.zones.battlefield.filter((id) => !attachedOnField(id));
  /** A player's permanents in battlefield rows. A face-down permanent is a
   * 2/2 creature (CR 708.2a), whatever lane it was saved in. */
  const lanes = (seat: number): PlayLane[][] => LANES.map((rows) => rows.map((row) => ({
    id: row,
    label: ROW_LABELS[row],
    cards: roots.filter((id) => f.objects[id].controller === seat && (f.objects[id].face_down ? "creatures" : f.objects[id].row) === row).map(card),
  })));
  const side = options.side ?? 0;
  const commanders = commandersOf(view);
  // A face-down commander is still that commander for its damage tally, but
  // other players see only its public label until it turns face up (CR 708.5).
  const shown = publicNames(view);
  const commanderName = (id: string) => f.objects[id].face_down
    ? (f.zones.battlefield.includes(id) ? shown(id) : "Face-down commander")
    : faceOf(view.session.cards[f.objects[id].oracle_id], 0).name;
  /** Commander damage on a player, each commander on its own: partners never
   * add up (CR 903.10a, 702.124). The side's commanders always show on other
   * players; any other shows once it has dealt some, or on its owner while
   * another player controls it. */
  const damageOn = (seat: number, live: boolean): PlayBadge[] => {
    const taken = playerState(view, seat).commander_damage;
    return commanders.filter((id) => {
      const o = f.objects[id];
      return (o.owner === side && o.owner !== seat) || (taken[id] ?? 0) > 0 || (o.owner === seat && o.controller !== seat);
    }).map((id) => commanderDamageBadge(`${DAMAGE_KEY}${id}`, commanderName(id), taken[id] ?? 0, live));
  };
  const counters = (seat: number, live: boolean): PlayBadge[] => {
    const { counters: held, temptations } = playerState(view, seat);
    return [...PLAYER_COUNTERS.map(({ key, label, icon }) => ({
      key, label: `${label} counters`, short: label, icon: icon as PlayIconName, value: held[key] ?? 0, adjustable: live,
      tone: key === "poison" && (held[key] ?? 0) > 0 ? "bad" as const : "neutral" as const,
    })),
    temptationsBadge(temptations, live),
    // A seat playing a deck holds a hand; a board-only seat has none.
    ...(playsDeck(view, seat) ? [handBadge(ownedIds(view, "hand", seat).length)] : [])];
  };
  // Each seat's commanders by their printed front face, partners together;
  // its deck's name where it has none. Life reads low at a quarter of the start.
  const commanderOf = (seat: number): { commander?: string; low: number } => {
    const names = commanders.filter((id) => f.objects[id].owner === seat).map((id) => faceOf(view.session.cards[f.objects[id].oracle_id], 0).name);
    const shown = names.join(" & ") || (seat ? opponentsOf(view)[seat - 1]?.deck?.name : view.session.deck_name);
    return { ...(shown ? { commander: shown } : {}), low: Math.floor(view.session.starting_life / 4) };
  };
  const designations = (seat: number) => {
    const p = playerState(view, seat);
    return [
      { key: "monarch", short: "Monarch", label: seat ? `${p.name} is the monarch` : "You are the monarch", icon: "monarch" as const, active: p.monarch },
      citysBlessingBadge(p.citys_blessing),
      { key: "initiative", short: "Initiative", label: seat ? `${p.name} has the initiative` : "You have the initiative", icon: "initiative" as const, active: p.initiative },
    ];
  };
  // The command zone shows while a deck has a commander or something is in it.
  // The companion zone stays a destination once the deck has a companion.
  const smallZones = (seat: number, suffix: string): PlayZone[] => (["command", "companion"] as const)
    .filter((zone) => zone === "command" ? commanders.length > 0 || ownedIds(view, zone, seat).length > 0 : hasCompanion(view, seat))
    .map((zone) => {
      const cards: PlayCard[] = [], emblems = [];
      for (const id of ownedIds(view, zone, seat)) {
        const printed = view.session.cards[f.objects[id].oracle_id];
        if (printed.emblem) emblems.push({ id, name: printed.name, text: printed.oracle_text ?? "" });
        else cards.push(card(id));
      }
      return { id: `${zone}${suffix}`, label: zone === "command" ? "Command" : "Companion", cards, ...(emblems.length ? { emblems } : {}) };
    });
  const attackersOn = (seat: number) => f.zones.battlefield.filter((id) => f.objects[id].attacking === seat).length;
  // A seat's graveyard, exile and library. The library's top card is public
  // while played revealed or just revealed (the server retires a one-off
  // reveal on the next action); a look in progress at the shown side's shows
  // the back, since those cards are out in the strip. Another seat's pile ids
  // carry its seat, as its command zone's do.
  const pilesOf = (seat: number, suffix: string): PlayPile[] => {
    const owned = (zone: Zone) => ownedIds(view, zone, seat);
    const top = (zone: Zone) => { const ids = owned(zone); return ids.length ? card(ids[ids.length - 1]!) : null; };
    const library = owned("library"), looking = seat === side && options.looking;
    const revealed = !looking && !!library.length && (playerState(view, seat).top_revealed || f.revealed === library[0]);
    return ([
      // Graveyard and exile above the library, which sits nearest the hand.
      { id: `graveyard${suffix}`, label: "Graveyard", count: owned("graveyard").length, top: top("graveyard"), ids: owned("graveyard"), topMenu: true },
      { id: `exile${suffix}`, label: "Exile", count: owned("exile").length, top: top("exile"), ids: owned("exile"), topMenu: true },
      { id: `library${suffix}`, label: "Library", sleeved: seat === 0, count: library.length,
        top: revealed ? card(library[0]!) : null, revealed,
        dragId: !looking ? library[0] ?? null : null },
    ] satisfies PlayPile[]).map((pile) => (seat ? { ...pile, seat: seatId(seat) } : pile));
  };
  // Every other player, you among them while another seat's side shows.
  const others = [0, ...opponentsOf(view).map((_, i) => i + 1)].filter((seat) => seat !== side);
  const opponents: PlaySeat[] = others.map((seat) => {
    const p = playerState(view, seat), live = p.defeated_turn === null;
    return {
      id: seatId(seat),
      name: p.name,
      ...commanderOf(seat),
      tone: seat,
      life: p.life,
      counters: counters(seat, live),
      keywords: p.keywords.map(playerKeywordBadge),
      pool: { mana: p.mana },
      damage: damageOn(seat, live),
      designations: designations(seat),
      cards: roots.filter((id) => f.objects[id].controller === seat).map(card),
      // Another board can be shown at full size: its battlefield, and its own
      // command zones in the rail (public, CR 408.2; ids no drop accepts).
      battlefield: lanes(seat), zones: smallZones(seat, `:${seatId(seat)}`), piles: pilesOf(seat, `:${seatId(seat)}`),
      hint: String(seat),
      attackers: attackersOn(seat),
      out: p.defeated_turn === null ? null
        : { label: `${p.name}, out on turn ${p.defeated_turn}`, short: `${pillName(p.name)}, out` },
      ...(f.active === seat ? { active: true } : {}),
    };
  });
  const battlefield = lanes(side);
  const mine = (zone: Zone) => ownedIds(view, zone, side);
  const me = playerState(view, side);
  // An opening hand is chosen large, in the middle, until a permanent needs
  // the battlefield or your first turn starts.
  const choosing = !options.tableShown && (side > 0 || !f.turn) && openingOf(view, side)?.stage === "choosing" && battlefield.flat().every((lane) => !lane.cards.length);
  return withPlayerAttachments({
    ...(choosing ? { handReveal: "full" as const, openingSeats: true } : {}),
    player: {
      id: seatId(side),
      hint: String(side),
      name: me.name,
      ...commanderOf(side),
      life: me.life,
      counters: counters(side, true),
      keywords: me.keywords.map(playerKeywordBadge),
      // Kept by hand: the playtester never empties a pool (CR 106.4 is the player's to apply).
      pool: { mana: me.mana },
      designations: designations(side),
      zones: smallZones(side, ""),
      damage: damageOn(side, true),
      attackers: attackersOn(side),
      ...(side ? { tone: side } : {}),
      ...(f.active === side ? { active: true } : {}),
    },
    opponents,
    // Playing another seat's side, the band keeps every chip where it was:
    // yours first, still yours, and the side's in its seat.
    ...(side ? { viewer: PLAYER_SEAT, seatOrder: [0, ...opponentsOf(view).map((_, i) => i + 1)].map(seatId) } : {}),
    battlefield,
    // Another seat's hand names its seat: a viewer who may not act for it sees backs.
    hand: { id: "hand", label: "Hand", cards: mine("hand").map(card), ...(side ? { seat: seatId(side) } : {}) },
    piles: pilesOf(side, ""),
    stack: { id: "stack", label: "Stack", cards: f.zones.stack.map(card) },
    ...(f.effects?.length ? { effects: effectsOf(view) } : {}),
    blocks: blocksOf(f),
  });
}
