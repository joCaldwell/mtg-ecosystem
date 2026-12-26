// Card, table object, counter and log data shapes, constants and stored schemas.
import { z } from "zod";

export const ZONES = [
  "library",
  "hand",
  "battlefield",
  "command",
  "companion",
  "graveyard",
  "exile",
  "stack",
] as const;
export type Zone = (typeof ZONES)[number];
export const ROWS = ["creatures", "permanents", "lands"] as const;
export type Row = (typeof ROWS)[number];
export type Mode = "commander" | "practice";
export interface CardFace {
  name: string;
  mana_cost?: string | null;
  type_line?: string;
  oracle_text?: string;
  power?: string | null;
  toughness?: string | null;
  loyalty?: string | null;
}
export interface TableCard extends CardFace {
  /** A manual marker from the token catalog, displayed in its owner's command zone. */
  emblem?: boolean;
  image_small?: string | null;
  image_normal?: string | null;
  image_art_crop?: string | null;
  /** The printed back of a two-sided card; null when every face shares the
   * front image; absent when unknown (the table then shows the face's text). */
  image_back?: string | null;
  oracle_id: string;
  faces: CardFace[];
  /** A token a rules game made that no catalog token matches (`playtest:token:…`):
   * what a card alone doesn't say. `text` marks rules text the game couldn't
   * give. */
  made?: { colors: ManaColor[]; keywords: string[] | null; makers: string[]; text_unknown?: true };
}
/** One table object. The fields an engine import would need (zone, owner,
 * controller, tapped, face, face-down, when it entered, counter kinds,
 * attachments, commander identity) are kept even where the manual table has
 * no behaviour for them yet. */
export interface TableObject {
  /** The physical copy's two sides. Its Oracle facts remain shared. */
  printing?: { image_normal: string; image_back: string | null; image_art_crop: string | null };
  id: string;
  oracle_id: string;
  token: boolean;
  role: "card" | "commander" | "companion";
  /** Seat index; the solo table has one seat, 0. */
  owner: number;
  controller: number;
  tapped: boolean;
  face: number;
  face_down: boolean;
  /** How the player or a rules game said it was turned face down (CR 708), so
   * the next rules game isn't asked. Only on a face-down permanent's cards. */
  face_down_kind?: FaceDownKind;
  row: Row;
  /** Known kinds use COUNTER_KINDS keys; any other name is free text. */
  counters: Record<string, number>;
  power: string | null;
  toughness: string | null;
  attached_to: string | null;
  /** The player it is attached to, as an Aura enchants a player (CR 303.4):
   * a seat, on the battlefield only. Absent is none; never with
   * `attached_to`. */
  attached_player?: number;
  /** The cards under this one in a merged pile, topmost first (CR 731.2).
   * They are in no zone of their own: this object is the whole permanent and
   * holds all its state. Absent unless it is a pile. */
  covered?: string[];
  cast_count: number;
  /** Seat marked as attacked, or the seat of the targeted permanent. */
  attacking: number | null;
  /** Keep the public label when a target leaves, even if it was face down. */
  attacking_permanent?: { id?: string; name: string };
  /** The seats that control effects still in force gave this permanent,
   * oldest first, each seat once at its latest timestamp (CR 613.7). The
   * controller is the last, or the owner when none is left; a seat leaving
   * the game takes only its own effects with it. */
  control: number[];
  /** The turn this card was foretold, as your turn count and the active seat:
   * exiled face down from the hand, to be cast on a later turn (CR 702.143a).
   * Absent unless it is in exile so. */
  foretold?: { turn: number; seat: number };
  /** Its Adventure resolved and exiled it, so its other half may be played
   * from there (CR 716.3d). Absent unless it is in exile, face up, so. */
  on_adventure?: true;
  /** Phased out by hand: treated as though it does not exist until phased
   * back in (CR 702.26b). Absent unless phased out. */
  phased_out?: true;
  /** Marked prepared by hand (CR 723.3a); recorded, never enforced. Absent
   * unless prepared, and only on the battlefield. */
  prepared?: true;
  /** A Class's level set by hand (CR 717.2b); absent is level 1. Recorded,
   * never enforced; only on the battlefield. */
  class_level?: 2 | 3;
  /** A Room's doors locked by hand (CR 709.5): left, right or both. Recorded,
   * never enforced; absent is none, and only on the battlefield. */
  locked?: ("left" | "right")[];
  /** When it last entered the battlefield, as your turn count and the active
   * seat: shown as "Entered this turn", never enforced (CR 302.6). Absent
   * off the battlefield. */
  entered?: { turn: number; seat: number };
  /** When its controller last changed since it entered, as your turn count and
   * the active seat; absent if it never did. */
  control_changed?: { turn: number; seat: number };
  /** Its place in timestamp order among the permanents, higher is newer (CR
   * 613.7d-g). Absent off the battlefield, and on a permanent saved before
   * these marks: those are older than every marked one, in battlefield order. */
  timestamp?: number;
  /** An ability the player put on the stack, with its source's card and
   * face: only ever on the stack, and gone once it leaves (CR 113.7, 405.1). */
  /** `copy`: put on the stack as a copy of another ability (CR 707.10). */
  ability?: { kind: "activated" | "triggered"; text: string; copy?: true };
  /** A copy of a spell put on the stack (CR 707.10): a token, so it is gone
   * once it leaves the stack, or becomes a token permanent (CR 111.1). */
  copy?: true;
  /** The attackers this permanent is marked blocking (CR 509.1a); absent
   * unless it blocks. Gone once it or every attacker leaves combat. */
  blocking?: string[];
  /** Damage marked on it (CR 120.6), until the player clears it; absent is none. */
  damage?: number;
  /** What the player says it targets, in the order picked: objects in public
   * zones by id, players by seat. Recorded, never checked; only on the stack. */
  targets?: StackTarget[];
  /** The modes the player says were chosen (CR 700.2), as printed, one entry
   * per choice. Recorded, never checked; only on the stack. */
  modes?: string[];
  /** The value the player says X has (CR 601.2b). Recorded, never checked;
   * only on the stack. */
  x?: number;
  /** The additional costs the player says were paid (CR 601.2b, 118.8), as
   * printed or in the player's words, one entry per payment. Recorded, never
   * checked; only on the stack. */
  costs?: string[];
  /** Both halves of a split card with fuse were cast (CR 702.102). Recorded,
   * never checked; only on the stack. */
  fused?: true;
  /** The seats that goaded it, in seat order, each until its next turn starts
   * (CR 701.15). Recorded, never enforced; only on the battlefield. */
  goaded?: number[];
  /** Marked monstrous by hand (CR 701.37b). Absent unless monstrous, and only
   * on the battlefield. */
  monstrous?: true;
  /** What a rules game knew was chosen as it entered, and what the permanent
   * showed then (CR 614.12a), so the next one isn't told again. Recorded, never enforced;
   * only on the battlefield. */
  remembered?: { answer: RememberedChoice; shown: string };
  /** The cards a rules game knew it exiled, those still in exile, and what the
   * permanent showed then (CR 607.2a, 610.3). Recorded, never enforced; only on
   * the battlefield. */
  links?: { rows: { kind: "paired" | "exiled" | "encoded"; other: string }[]; shown: string; controller: number; known: boolean };
  /** The oracle id of what this card is a copy of, `face` then being that card's
   * (CR 707.2). The table shows the card itself. Only on the battlefield. */
  copied?: string;
}
/** What a permanent's choices were answered as it entered, in the rules
 * engine's own words and order, or that none was made. */
const rememberedChoice = z.union([
  z.literal("nothing"),
  z.array(z.discriminatedUnion("chosen", [
    z.object({ chosen: z.literal("color"), color: z.enum(["W", "U", "B", "R", "G", "C"]) }).strict(),
    z.object({ chosen: z.enum(["creature_type", "card_type", "land_type"]), kind: z.string().min(1).max(60) }).strict(),
    z.object({ chosen: z.literal("number"), number: z.string().regex(/^-?\d{1,60}$/) }).strict(),
    z.object({ chosen: z.literal("parity"), odd: z.boolean() }).strict(),
    z.object({ chosen: z.literal("card_name"), name: z.string().min(1).max(200) }).strict(),
    z.object({ chosen: z.literal("word"), word: z.string().min(1).max(60) }).strict(),
  ])).min(1).max(4),
]);
export type RememberedChoice = z.infer<typeof rememberedChoice>;
export const rememberedMark = z.object({ answer: rememberedChoice, shown: z.string().max(100_000) });
export const exiledMark = z.object({ cards: z.array(z.string()).max(1000), shown: z.string().max(100_000) });
export const faceDownKind = z.enum(["morph", "manifest", "disguise", "cloak"]);
export type FaceDownKind = z.infer<typeof faceDownKind>;
export type StackTarget = { id: string } | { seat: number };
/** The most opponents a table seats. */
export const MAX_OPPONENTS = 5;
/** Counter kinds with canonical keys. Their labels are what a player types. */
export const COUNTER_KINDS = {
  p1p1: "+1/+1",
  m1m1: "-1/-1",
  loyalty: "Loyalty",
  generic: "Generic",
  charge: "Charge",
  shield: "Shield",
  stun: "Stun",
  oil: "Oil",
  level: "Level",
  lore: "Lore",
} as const;
export type CounterKind = keyof typeof COUNTER_KINDS;
/** Player counters and designations shown on the player panel. */
export const PLAYER_COUNTERS = ["poison", "energy", "experience", "rad"] as const;
export type PlayerCounter = (typeof PLAYER_COUNTERS)[number];
/** The mana a player has floating, kept by hand: the five colours and
 * colourless (CR 106.1b, 106.4). The table never empties it. */
export const MANA_COLORS = ["W", "U", "B", "R", "G", "C"] as const;
export type ManaColor = (typeof MANA_COLORS)[number];
export const playerKeyword = z.enum(["hexproof", "shroud"]);
/** The game's day/night designation (CR 732.1). */
export const DAY_NIGHT = ["neither", "day", "night"] as const;
export type DayNight = (typeof DAY_NIGHT)[number];
/** The steps of a turn the table tracks, as a record and a convenience: the
 * playtester enforces none of them (CR 500.1). */
export const PHASES = ["untap", "upkeep", "draw", "main", "combat", "main2", "end"] as const;
export type Phase = (typeof PHASES)[number];
/** Why a card moves. A land is played (CR 305.1); a spell is cast; a spell
 * resolves off the stack; a card is foretold, exiled face down from the
 * hand (CR 702.143a); anything else is put there. */
export const MOVE_INTENTS = ["land", "cast", "resolve", "foretell", "place"] as const;
export type MoveIntent = (typeof MOVE_INTENTS)[number];
/** The card a copy of a face-down permanent becomes: a face-up 2/2 creature
 * with no name, text, subtypes or mana cost (CR 707.2 example, 708.2a). */
export const FACE_DOWN_COPY: TableCard = {
  oracle_id: "playtest:face-down-copy",
  name: "",
  mana_cost: null,
  type_line: "Creature",
  oracle_text: "",
  power: "2",
  toughness: "2",
  image_small: null,
  image_normal: null,
  image_art_crop: null,
  image_back: null,
  faces: [],
};
/** The ids of tokens a rules game made that no catalog has (`TableCard.made`). */
export const MADE_TOKEN = /^playtest:token:[0-9a-f-]{36}$/;
/** A counter's value, reading only the map's own keys, so names such as
 * "constructor" are ordinary counters. */
export function counterValue(counters: Record<string, number>, key: string): number {
  return Object.hasOwn(counters, key) ? counters[key]! : 0;
}
/** A typed counter name becomes its canonical key when it names a known kind. */
export function counterKey(name: string): string {
  const typed = name.trim().replace(/[\u2212\u2013]/g, "-").toLowerCase();
  for (const [key, label] of Object.entries(COUNTER_KINDS))
    if (typed === key || typed === label.toLowerCase()) return key;
  return name.trim();
}
/** Zones whose cards every player sees. Library and hand are hidden. */
export const PUBLIC_ZONES: ReadonlySet<Zone> = new Set(["battlefield", "command", "companion", "graveyard", "exile", "stack"]);
/** Zones whose order is the whole table's. Each player has their own library,
 * hand and graveyard (CR 400.1); exile and the command zone are shared but
 * shown as each owner's pile, so their order is per owner too. */
export const SHARED_ZONES: ReadonlySet<Zone> = new Set(["battlefield", "stack"]);
export const LOG_KINDS = [
  "draw", "mill", "reveal", "look", "land", "cast", "resolve", "move", "token", "shuffle", "face-down", "face-up", "foretell", "phase-out", "phase-in",
  "counter", "proliferate", "player-counter", "life", "designation", "day-night", "top-revealed", "mulligan", "keep",
  "opponents", "attack", "commander-damage", "control", "defeat", "deck", "effect", "ability", "copy", "roll",
  "block", "damage", "ring-bearer", "target", "prepared", "class-level", "door", "mode",
  "x", "cost", "fuse", "goad", "monstrous", "attach", "transform", "merge", "split", "board", "copied",
] as const;
export type PlaytestLogKind = (typeof LOG_KINDS)[number];
/** One thing that happened, as data; the client words it. Cards are oracle
 * ids. `private` means the named cards are known only to `seat`, such as a
 * drawn card or a face-down permanent: the public view of the entry keeps the
 * kind, `count` and `labels` and drops `cards`. A face-down entry is always
 * private. In a solo session every entry is the player's own. */
export interface PlaytestLogEntry {
  /** The frame step this entry produced. */
  step: number;
  turn: number;
  seat: number;
  kind: PlaytestLogKind;
  cards?: string[];
  count?: number;
  from?: Zone;
  to?: Zone;
  /** A library destination: 1 is the top. */
  position?: number | "bottom";
  /** A counter kind or designation. */
  name?: string;
  delta?: number;
  /** A life total or a hand size. */
  value?: number;
  on?: boolean;
  state?: DayNight;
  private?: boolean;
  /** What every player calls private face-down permanents at that moment,
   * such as "Face-down 1" (CR 708.5–6), in `cards` order; on a `target`
   * entry, what its one card targets, as named then; on a `mode` or `cost`
   * entry, its chosen modes or paid costs. */
  labels?: string[];
  /** The other seat the entry acted on: a defender, a new controller, the
   * player whose life or counters changed. Absent means seat 0, you. */
  target?: number;
  roll?: PlaytestRoll;
}
/** A coin flip, dice roll or random number from the tray, as it fell
 * (CR 705, 706). */
export type PlaytestRoll =
  | { kind: "coin"; coins: { heads: boolean; won?: boolean }[] }
  | { kind: "dice"; dice: { sides: number; value: number }[] }
  | { kind: "number"; min: number; max: number; value: number };
/** An entry is the acting seat's: you (0) unless it names another. */
export type LogDraft = Omit<PlaytestLogEntry, "step" | "turn" | "seat"> & { seat?: number; turn?: number };
/** The longest log a session keeps; the oldest entries go first. */
export const LOG_LIMIT = 10000;

export const ids = z
  .array(z.string().min(1))
  .min(1)
  .max(1000)
  .refine((a) => new Set(a).size === a.length, "Select each object once");
export const integer = z.number().int().min(-1000000).max(1000000);
/** A player: 0 is you, 1 to MAX_OPPONENTS a dummy opponent. */
export const seat = z.number().int().min(0).max(MAX_OPPONENTS);
const bound = z.number().int().min(-1e9).max(1e9);
export const rollSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("coin"), coins: z.array(z.object({ heads: z.boolean(), won: z.boolean().optional() })).min(1).max(100) }),
  z.object({ kind: z.literal("dice"), dice: z.array(z.object({ sides: z.number().int().min(2).max(1000), value: z.number().int().min(1).max(1000) })).min(1).max(100) }),
  z.object({ kind: z.literal("number"), min: bound, max: bound, value: bound }),
]).refine((r) => r.kind === "coin" || (r.kind === "dice" ? r.dice.every((d) => d.value <= d.sides) : r.min <= r.value && r.value <= r.max),
  "A roll lands within its range");
export const opponentSeat = seat.min(1);
export const COUNTER_LIMIT = 1000000;
export const PAST_BOUND = "That would take a value past what the table can track";
// "__proto__" is the one name a JSON object cannot keep as a plain key.
export const counterName = z.string().trim().min(1).max(60).refine((name) => name !== "__proto__", "Choose another counter name");
export const stackTarget = z.union([z.object({ id: z.string().min(1) }).strict(), z.object({ seat }).strict()]);
export const modeList = z.array(z.string().trim().min(1).max(500)).max(20);
/** One entry per payment, so a cost paid many times is as many entries. */
export const costList = z.array(z.string().trim().min(1).max(500)).max(100);
export const xValue = z.number().int().min(0).max(COUNTER_LIMIT);
/** A Room's door locked or unlocked by hand (CR 709.5), recorded only. */
export const DOORS = ["left", "right"] as const;

export function defaultRow(card: CardFace): Row {
  return /\bLand\b/.test(card.type_line ?? "")
    ? "lands"
    : /\bCreature\b/.test(card.type_line ?? "")
      ? "creatures"
      : "permanents";
}
/** The side of itself a card shows: `face` is of what it copies, while it does. */
export const ownFace = (obj: Pick<TableObject, "copied" | "face">): number => obj.copied === undefined ? obj.face : 0;
/** The card an object plays as: the one it copies (CR 707.2), or its own. */
export const playedCard = (cards: Readonly<Record<string, TableCard>>, obj: Pick<TableObject, "copied" | "oracle_id">): TableCard => cards[obj.copied ?? obj.oracle_id]!;

const faceSchema = z.object({
  name: z.string(),
  mana_cost: z.string().nullable().optional(),
  type_line: z.string().optional(),
  oracle_text: z.string().optional(),
  power: z.string().nullable().optional(),
  toughness: z.string().nullable().optional(),
  loyalty: z.string().nullable().optional(),
});
export const objectSchema = z.object({
  printing: z.object({ image_normal: z.string(), image_back: z.string().nullable(), image_art_crop: z.string().nullable() }).optional(),
  id: z.string(),
  oracle_id: z.string(),
  token: z.boolean(),
  role: z.enum(["card", "commander", "companion"]),
  owner: z.number().int().min(0),
  controller: z.number().int().min(0),
  tapped: z.boolean(),
  face: z.number().int().min(0),
  face_down: z.boolean(),
  face_down_kind: faceDownKind.optional(),
  foretold: z.object({ turn: z.number().int().min(0), seat: z.number().int().min(0) }).optional(),
  on_adventure: z.literal(true).optional(),
  phased_out: z.literal(true).optional(),
  prepared: z.literal(true).optional(),
  class_level: z.union([z.literal(2), z.literal(3)]).optional(),
  locked: z.array(z.enum(DOORS)).min(1).max(2).optional(),
  ability: z.object({ kind: z.enum(["activated", "triggered"]), text: z.string().min(1).max(500), copy: z.literal(true).optional() }).optional(),
  copy: z.literal(true).optional(),
  entered: z.object({ turn: z.number().int().min(0), seat: z.number().int().min(0).max(MAX_OPPONENTS) }).optional(),
  control_changed: z.object({ turn: z.number().int().min(0), seat }).optional(),
  timestamp: z.number().int().min(1).optional(),
  blocking: z.array(z.string()).min(1).max(1000).optional(),
  damage: z.number().int().min(1).max(COUNTER_LIMIT).optional(),
  targets: z.array(stackTarget).min(1).max(100).optional(),
  modes: modeList.min(1).optional(),
  x: xValue.optional(),
  costs: costList.min(1).optional(),
  fused: z.literal(true).optional(),
  goaded: z.array(seat).min(1).max(MAX_OPPONENTS + 1).refine((a) => new Set(a).size === a.length).optional(),
  monstrous: z.literal(true).optional(),
  remembered: rememberedMark.optional(),
  links: z.object({ rows: z.array(z.object({ kind: z.enum(["paired", "exiled", "encoded"]), other: z.string() })).max(1000), shown: z.string(), controller: z.number(), known: z.boolean() }).optional(),
  copied: z.string().optional(),
  row: z.enum(ROWS),
  // Names that differ only by case or spelling merge into one kind. A merged
  // value the table cannot store fails the parse, which takes the explicit
  // "start a new session" path instead of saving an unloadable session.
  counters: z.record(z.string(), integer).transform((counters, ctx) => {
    const out: Record<string, number> = {};
    for (const [name, n] of Object.entries(counters)) {
      const key = counterKey(name);
      const merged = counterValue(out, key) + n;
      if (Math.abs(merged) > COUNTER_LIMIT) {
        ctx.issues.push({ code: "custom", message: "Merged counter is too large", input: counters });
        return z.NEVER;
      }
      if (merged) out[key] = merged;
      else delete out[key];
    }
    return out;
  }),
  power: z.string().nullable(),
  toughness: z.string().nullable(),
  attached_to: z.string().nullable(),
  attached_player: z.number().int().min(0).max(MAX_OPPONENTS).optional(),
  covered: z.array(z.string()).min(1).max(1000).optional(),
  cast_count: z.number().int().min(0),
  attacking: z.number().int().min(0).max(MAX_OPPONENTS).nullable(),
  attacking_permanent: z.object({ id: z.string().optional(), name: z.string() }).optional(),
  control: z.array(z.number().int().min(0).max(MAX_OPPONENTS)).max(MAX_OPPONENTS + 1),
});
export const cardSchema = faceSchema.extend({
  oracle_id: z.string(),
  emblem: z.boolean().optional(),
  faces: z.array(faceSchema),
  image_small: z.string().nullable().optional(),
  image_normal: z.string().nullable().optional(),
  image_art_crop: z.string().nullable().optional(),
  image_back: z.string().nullable().optional(),
  made: z.object({ colors: z.array(z.enum(MANA_COLORS)).max(6), keywords: z.array(z.string()).max(100).nullable(), makers: z.array(z.string()).max(100), text_unknown: z.literal(true).optional() }).optional(),
});
export const logSchema = z.object({
  step: z.number().int().min(1),
  turn: z.number().int().min(0),
  seat: z.number().int().min(0),
  kind: z.enum(LOG_KINDS),
  cards: z.array(z.string()).max(1000).optional(),
  count: z.number().int().min(0).optional(),
  from: z.enum(ZONES).optional(),
  to: z.enum(ZONES).optional(),
  position: z.union([z.number().int().min(1), z.literal("bottom")]).optional(),
  name: z.string().max(60).optional(),
  // A difference between two valid values, such as life going from the
  // highest total to the lowest.
  delta: z.number().int().min(-2 * 1000000).max(2 * 1000000).optional(),
  value: integer.optional(),
  on: z.boolean().optional(),
  state: z.enum(DAY_NIGHT).optional(),
  private: z.boolean().optional(),
  labels: z.array(z.string().max(500)).max(1000).optional(),
  target: z.number().int().min(1).max(MAX_OPPONENTS).optional(),
  roll: rollSchema.optional(),
});
