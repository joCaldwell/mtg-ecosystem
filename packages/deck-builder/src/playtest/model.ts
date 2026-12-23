import { randomInt, randomUUID } from "./chance.ts";
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import { historyStepSchema, framesOf, restoreFrame, stepsOf, stepTo, type HistoryStep } from "./history.ts";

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
 * no behaviour for them yet (docs/play-table.md, phase 4). */
export interface TableObject {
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
  exiled_with?: { cards: string[]; shown: string };
  /** The oracle id of what this card is a copy of, `face` then being that card's
   * (CR 707.2). The table shows the card itself. Only on the battlefield. */
  copied?: string;
}
/** A choice made as a permanent entered, in the rules engine's own words. */
const rememberedChoice = z.union([
  z.literal("nothing"),
  z.object({ chosen: z.literal("color"), color: z.enum(["W", "U", "B", "R", "G", "C"]) }).strict(),
  z.object({ chosen: z.literal("creature_type"), kind: z.string().min(1).max(60) }).strict(),
  z.object({ chosen: z.literal("anchor"), word: z.string().min(1).max(60) }).strict(),
]);
export type RememberedChoice = z.infer<typeof rememberedChoice>;
const rememberedMark = z.object({ answer: rememberedChoice, shown: z.string().max(100_000) });
const exiledMark = z.object({ cards: z.array(z.string()).max(1000), shown: z.string().max(100_000) });
const faceDownKind = z.enum(["morph", "manifest", "disguise", "cloak"]);
export type FaceDownKind = z.infer<typeof faceDownKind>;
export type StackTarget = { id: string } | { seat: number };
/** The most opponents a table seats. */
export const MAX_OPPONENTS = 5;
/** A player's opening hand, while it is chosen and once it is kept. */
export interface Opening {
  stage: "choosing" | "playing";
  mulligans: number;
  bottom: string[];
}
/** An opponent. Board-only, it is a target to attack, damage and hand
 * permanents to, owning only the tokens created for it. Given a deck, it is
 * a full player the one person at the table also plays: it owns that deck's
 * cards, which share the table's zone lists and are told apart by owner. Its
 * seat is its index + 1; seat 0 is you. */
export interface Opponent extends PlayerState {
  name: string;
  life: number;
  /** The turn this player was marked out of the game, or null while playing. */
  defeated_turn: number | null;
  /** The deck this seat plays, or null for a board-only seat. */
  deck: { id: number; name: string } | null;
  /** Null for a board-only seat. */
  opening: Opening | null;
}
/** A deck dealt to a seat: its cards with roles and quantities. */
export interface SeatDeck {
  id: number;
  name: string;
  cards: { card: TableCard; role: TableObject["role"]; quantity: number }[];
}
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
const playerKeyword = z.enum(["hexproof", "shroud"]);
export interface PlayerState {
  /** Manually granted abilities. Absent when none are marked. */
  keywords?: z.infer<typeof playerKeyword>[];
  /** One permanent by object id. The tally is independent of it
   * and stays outside counters so proliferate leaves it alone. */
  ring_bearer?: string;
  temptations?: number;
  counters: Partial<Record<PlayerCounter, number>>;
  /** Absent is an empty pool. */
  mana?: Partial<Record<ManaColor, number>>;
  monarch: boolean;
  citys_blessing?: true;
  initiative: boolean;
  /** Playing with the top card of the library revealed. */
  top_revealed: boolean;
  /** Combat damage taken from each commander, by object id (CR 903.10a). */
  commander_damage: Record<string, number>;
}
/** The game's day/night designation (CR 732.1). */
export const DAY_NIGHT = ["neither", "day", "night"] as const;
export type DayNight = (typeof DAY_NIGHT)[number];
/** The steps of a turn the table tracks, as a record and a convenience: the
 * playtester enforces none of them (CR 500.1). */
export const PHASES = ["untap", "upkeep", "draw", "main", "combat", "main2", "end"] as const;
export type Phase = (typeof PHASES)[number];
export interface GameStats {
  drawn: number;
  lands: number;
  spells: number;
  /** The turn a session saved before these totals began counting them;
   * null when they cover the whole game. */
  since_turn: number | null;
}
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
export interface Frame {
  /** How many actions this timeline has applied; the log shows entries up to it. */
  step: number;
  objects: Record<string, TableObject>;
  zones: Record<Zone, string[]>;
  life: number;
  player: PlayerState;
  opponents: Opponent[];
  day_night: DayNight;
  /** The library card a one-off reveal showed (CR 701.20a). The next action
   * retires it, so undo, redo and later moves never show another card. */
  revealed: string | null;
  /** Running game totals, kept in each frame so undo and redo restore them
   * and trimming the log never changes them. */
  stats: GameStats;
  /** Your turns; another seat's turns do not count. */
  turn: number;
  /** The seat whose turn it is: you, or an opponent playing a deck. */
  active: number;
  /** The step of the active seat's turn. */
  phase: Phase;
  /** The step automation that has already run this turn, so stepping back
   * and forward again never untaps or draws twice. */
  fired: { untap: boolean; draw: boolean };
  /** Lands the active seat has played this turn (CR 305.2a); absent is none. */
  lands_played?: number;
  /** Your opening hand; the mode is the table's. */
  opening: Opening & { mode: Mode };
  /** The game this frame belongs to, once the session has started another:
   * the step it began at, where its log starts, and the deck revision it was
   * dealt from, which undo and redo restore. Absent while the session holds
   * one game. */
  game?: GameStart;
  /** Recorded effects, oldest first. Absent while there are none. */
  effects?: ManualEffect[];
}
export interface GameStart { step: number; deck_revision: number }
/** An effect the player records by hand: what it does, tersely, its source
 * card if any, the cards and players it applies to, and whether it lasts the
 * turn: such an effect ends with the turn, or when the player clears the
 * turn's effects; any effect ends when the player removes it. A source keeps its card's name after the card is gone. */
export interface ManualEffect {
  id: string;
  text: string;
  source: { oracle_id: string; id: string | null } | null;
  controller: number;
  cards: string[];
  seats: number[];
  ends: "turn" | "ongoing";
  tone: "good" | "bad" | "neutral";
}
export interface PlaytestUi {
  selected: string[];
  pinned: string | null;
  viewer: Zone | null;
  draft: {
    text: string;
    oracle_id: string | null;
    request_id: string;
    deck_revision?: number;
  };
  /** What the player settled for rules games started from this table, until the
   * next game on it. Absent when nothing is. */
  rules?: RulesChoices;
}
/** Zones whose cards every player sees. Library and hand are hidden. */
const PUBLIC_ZONES: ReadonlySet<Zone> = new Set(["battlefield", "command", "companion", "graveyard", "exile", "stack"]);
/** Zones whose order is the whole table's. Each player has their own library,
 * hand and graveyard (CR 400.1); exile and the command zone are shared but
 * shown as each owner's pile, so their order is per owner too. */
const SHARED_ZONES: ReadonlySet<Zone> = new Set(["battlefield", "stack"]);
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
type LogDraft = Omit<PlaytestLogEntry, "step" | "turn" | "seat"> & { seat?: number; turn?: number };
/** The longest log a session keeps; the oldest entries go first. */
const LOG_LIMIT = 10000;
export interface PlaytestSession {
  format: 1;
  id: string;
  deck_id: number;
  deck_name: string;
  deck_revision: number;
  version: number;
  updated_at: string;
  cards: Record<string, TableCard>;
  frame: Frame;
  /** The frames undo returns to, oldest first, and those redo returns to,
   * the nearest last, each kept as a step from its neighbour toward `frame`
   * (history.ts). */
  past: HistoryStep[];
  future: HistoryStep[];
  /** Every logged step of this timeline, including undone steps that redo can
   * restore: the current log is the entries up to `frame.step`. */
  log: PlaytestLogEntry[];
  ui: PlaytestUi;
}
export interface PlaytestView {
  session: PlaytestSession;
  computed: {
    counts: Record<Zone, number>;
    can_undo: boolean;
    can_redo: boolean;
  };
}
const ids = z
  .array(z.string().min(1))
  .min(1)
  .max(1000)
  .refine((a) => new Set(a).size === a.length, "Select each object once");
const integer = z.number().int().min(-1000000).max(1000000);
/** A player: 0 is you, 1 to MAX_OPPONENTS a dummy opponent. */
const seat = z.number().int().min(0).max(MAX_OPPONENTS);
const bound = z.number().int().min(-1e9).max(1e9);
const rollSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("coin"), coins: z.array(z.object({ heads: z.boolean(), won: z.boolean().optional() })).min(1).max(100) }),
  z.object({ kind: z.literal("dice"), dice: z.array(z.object({ sides: z.number().int().min(2).max(1000), value: z.number().int().min(1).max(1000) })).min(1).max(100) }),
  z.object({ kind: z.literal("number"), min: bound, max: bound, value: bound }),
]).refine((r) => r.kind === "coin" || (r.kind === "dice" ? r.dice.every((d) => d.value <= d.sides) : r.min <= r.value && r.value <= r.max),
  "A roll lands within its range");
const opponentSeat = seat.min(1);
const COUNTER_LIMIT = 1000000;
const PAST_BOUND = "That would take a value past what the table can track";
export const UNREADABLE = "The saved playtest cannot be read. It was preserved; explicitly start a new session to replace it.";
// "__proto__" is the one name a JSON object cannot keep as a plain key.
const counterName = z.string().trim().min(1).max(60).refine((name) => name !== "__proto__", "Choose another counter name");
const stackTarget = z.union([z.object({ id: z.string().min(1) }).strict(), z.object({ seat }).strict()]);
const moveObject = z.object({
  type: z.literal("move"),
  ids,
  zone: z.enum(ZONES),
  row: z.enum(ROWS).optional(),
  index: z.number().int().min(0).max(10000).optional(),
  /** Omitted, the cards are put there. Only a cast counts toward commander
   * tax (CR 903.8) and the spells total. */
  intent: z.enum(MOVE_INTENTS).optional(),
  /** Place face down on the battlefield or in exile. */
  face_down: z.boolean().optional(),
});
const faceDownDestination = (a: { zone: string; face_down?: boolean }) => !a.face_down || a.zone === "battlefield" || a.zone === "exile";
const moveAction = moveObject.refine(faceDownDestination, "Place cards face down on the battlefield or in exile");
const tapAction = z.object({ type: z.literal("tap"), ids, tapped: z.boolean() });
/** Morph/manifest style: a battlefield permanent turned face down or up (CR 708).
 * `kind` says how, also for a card already face down, one in a pile included. */
const faceDownAction = z.object({ type: z.literal("face-down"), ids, face_down: z.boolean(), kind: faceDownKind.optional() })
  .refine((a) => a.face_down || !a.kind, "A card turned face up has no kind");
/** Battlefield permanents phase out or in by hand (CR 702.26); nothing phases
 * them in on its own. */
const phasingAction = z.object({ type: z.literal("phasing"), ids, phased_out: z.boolean() });
/** Record-only battlefield marks: prepared (CR 723.3a) and a Class's level (CR 717.2b). */
const preparedAction = z.object({ type: z.literal("prepared"), ids, prepared: z.boolean() });
const modeList = z.array(z.string().trim().min(1).max(500)).max(20);
/** One entry per payment, so a cost paid many times is as many entries. */
const costList = z.array(z.string().trim().min(1).max(500)).max(100);
const xValue = z.number().int().min(0).max(COUNTER_LIMIT);
const classLevelAction = z.object({ type: z.literal("class-level"), id: z.string().min(1), level: z.number().int().min(1).max(3) });
/** A Room's door locked or unlocked by hand (CR 709.5), recorded only. */
const DOORS = ["left", "right"] as const;
const doorAction = z.object({ type: z.literal("door"), id: z.string().min(1), half: z.enum(DOORS), locked: z.boolean() });
const lookIds = z.array(z.string().min(1)).max(1000);
/** The result of looking at the top cards of the library: every looked-at
 * card once, in the order it lands. `top` stays on top in that order; `bottom`
 * goes under the rest, its last card lowest (CR 701.22a scry, 701.25a surveil). */
const arrangeAction = z
  .object({
    type: z.literal("arrange-top"),
    /** The looked-at cards in library order when the look began; a library
     * whose top no longer matches exactly refuses the arrangement. */
    looked: lookIds.min(1),
    top: lookIds,
    bottom: lookIds,
    hand: lookIds,
    graveyard: lookIds,
    exile: lookIds,
    seat: seat.optional(),
  })
  .refine((a) => {
    const all = [...a.top, ...a.bottom, ...a.hand, ...a.graveyard, ...a.exile];
    const looked = new Set(a.looked);
    return all.length === looked.size && new Set(all).size === all.length && all.every((id) => looked.has(id));
  }, "Place each looked-at card once");
const counterAction = z
  .object({
    type: z.literal("counter"),
    id: z.string().optional(),
    ids: ids.optional(),
    name: counterName,
    delta: integer,
  })
  .refine((a) => !!a.id !== !!a.ids, "Choose the objects for this counter");
const editAction = z.object({
  type: z.literal("edit"),
  id: z.string(),
  power: z.string().max(20).nullable().optional(),
  toughness: z.string().max(20).nullable().optional(),
  face: z.number().int().min(0).max(20).optional(),
  cast_count: z.number().int().min(0).max(10000).optional(),
});
const attachAction = z.object({
  type: z.literal("attach"),
  id: z.string(),
  host: z.string().nullable(),
  /** A player to attach to instead of a host. */
  player: z.number().int().min(0).max(MAX_OPPONENTS).optional(),
});
/** Merges a permanent with another, over or under it (CR 731.2); a pile
 * comes apart again with `split`. */
const mergeAction = z.object({ type: z.literal("merge"), id: z.string().min(1), into: z.string().min(1), over: z.boolean() });
const tokenAction = z
  .object({
    type: z.literal("token"),
    oracle_id: z.string().optional(),
    copy_id: z.string().optional(),
    /** The player who creates the token: its owner and controller (CR 111.2). */
    for: seat.optional(),
    /** How many to create in one step; 1 when omitted. */
    count: z.number().int().min(1).max(20).optional(),
  })
  .refine(
    (a) => !!a.oracle_id !== !!a.copy_id,
    "Choose a card or an object to copy",
  );
/** Records which card on the table a permanent is a copy of, and that card's
 * face; null: none, and it shows its own front. */
const copiedAction = z.object({ type: z.literal("copied"), id: z.string().min(1), oracle_id: z.string().min(1).nullable(), face: z.number().int().min(0).optional() });
/** Control of battlefield permanents passes to a player (CR 108.4). */
const controlAction = z.object({ type: z.literal("control"), ids, seat });
// Steps a seat's floating mana per colour, never below zero.
const manaAction = z.object({ type: z.literal("mana"), delta: z.partialRecord(z.enum(MANA_COLORS), integer), seat: seat.optional() });
const topRevealedAction = z.object({ type: z.literal("top-revealed"), value: z.boolean(), seat: seat.optional() });
const dayNightAction = z.object({ type: z.literal("day-night"), value: z.enum(DAY_NIGHT) });
const playerCounterAction = z.object({ type: z.literal("player-counter"), name: z.enum(PLAYER_COUNTERS), delta: integer, seat: seat.optional() });
const toggleKeywordAction = z.object({ type: z.literal("toggle-keyword"), name: playerKeyword, seat });
const designationAction = z.object({ type: z.literal("designation"), name: z.enum(["monarch", "citys_blessing", "initiative"]), value: z.boolean(), seat: seat.optional() });
const lifeAction = z.object({ type: z.literal("life"), value: integer, seat: seat.optional() });
/** A mark, optionally paired with a tap at the player's request. */
const attackAction = z.object({ type: z.literal("attack"), ids, defender: seat.nullable(), permanent: z.string().optional(), tap: z.boolean().optional() });
const blockAction = z.object({ type: z.literal("block"), ids, attackers: ids.nullable() });
const damageAction = z.object({ type: z.literal("damage"), ids, delta: integer });
const commanderDamageAction = z.object({ type: z.literal("commander-damage"), seat, id: z.string().min(1), delta: integer });
const removeTokenAction = z.object({ type: z.literal("remove-token"), ids });
const removeEffectAction = z.object({ type: z.literal("effect-remove"), ids });
const monstrousAction = z.object({ type: z.literal("monstrous"), ids, monstrous: z.boolean() });
/** A step by itself: a batch neither untaps nor draws. */
const stepAction = z.object({ type: z.literal("phase"), phase: z.enum(PHASES) }).strict();
/** Several table edits as one undo step, such as a hotkey over a mixed
 * selection, a double-click over cards that go to different zones, or every
 * fix a rules game asks for. None may draw on chance or load a card or deck. */
const batchAction = z.object({
  type: z.literal("batch"),
  actions: z
    // A card put onto another player's board is a move, then control.
    .array(z.discriminatedUnion("type", [tapAction, counterAction, editAction, attachAction, tokenAction, moveObject, controlAction, manaAction,
      removeTokenAction, attackAction, blockAction, damageAction, monstrousAction, preparedAction, classLevelAction, phasingAction,
      removeEffectAction, stepAction, dayNightAction, topRevealedAction, playerCounterAction, toggleKeywordAction,
      designationAction, lifeAction, commanderDamageAction, copiedAction]))
    .min(1)
    .max(1000)
    .refine((a) => a.every((x) => x.type !== "token" || !!x.copy_id), "A batch copies objects; it cannot add cards")
    .refine((a) => a.every((x) => x.type !== "move" || faceDownDestination(x)), "Place cards face down on the battlefield or in exile"),
});
export const actionSchema = z.discriminatedUnion("type", [
  z.object({
    type: z.literal("draw"),
    count: z.number().int().min(1).max(1000),
    /** Draw from the bottom of the library instead of the top. */
    bottom: z.boolean().optional(),
    seat: seat.optional(),
  }),
  // CR 701.17a: mill N puts the top N cards into the graveyard.
  z.object({ type: z.literal("mill"), count: z.number().int().min(1).max(1000), seat: seat.optional() }),
  // CR 701.20a: reveal shows the top card without moving it.
  // `ids`: cards revealed from the hand; without them, the library's top.
  z.object({ type: z.literal("reveal"), seat: seat.optional(), ids: ids.optional() }),
  topRevealedAction,
  arrangeAction,
  faceDownAction,
  phasingAction,
  preparedAction,
  doorAction,
  classLevelAction,
  dayNightAction,
  z.object({ type: z.literal("shuffle"), seat: seat.optional() }),
  z.object({ type: z.literal("roll"), roll: rollSchema, seat: seat.optional() }),
  /** Untaps the new active seat's permanents unless `untap` is false. */
  z.object({ type: z.literal("next-turn"), untap: z.boolean().optional() }),
  /** Moves the turn to a step; `untap` also untaps the active seat's
   * permanents and `draw` draws it one card, as one undo step, each at most
   * once a turn. */
  z.object({ type: z.literal("phase"), phase: z.enum(PHASES), untap: z.boolean().optional(), draw: z.boolean().optional() }),
  z.object({ type: z.literal("untap-all"), seat: seat.optional() }),
  z.object({ type: z.literal("undo") }),
  z.object({ type: z.literal("redo") }),
  z.object({ type: z.literal("mulligan"), seat: seat.optional() }),
  z.object({ type: z.literal("keep"), seat: seat.optional() }),
  z.object({
    type: z.literal("mode"),
    mode: z.enum(["commander", "practice"]),
  }),
  z.object({
    type: z.literal("bottom"),
    ids: z
      .array(z.string())
      .max(1000)
      .refine((a) => new Set(a).size === a.length),
    seat: seat.optional(),
  }),
  /** An opponent plays one of your decks, or, with null, goes back to the
   * board alone. */
  z.object({ type: z.literal("seat-deck"), seat: opponentSeat, deck_id: z.number().int().min(1).nullable() }),
  /** Deals the saved deck afresh in the chosen opening mode, as one
   * undo step: undo returns to the game it replaced. It writes no log entry,
   * so clients that predate it still read the log; the frame's `game` marks
   * where the new game begins. */
  z.object({ type: z.literal("new-game") }),
  moveAction,
  tapAction,
  counterAction,
  // CR 701.34a: choose permanents and/or players: you (`player`) and any
  // opponents by seat.
  z.object({
    type: z.literal("proliferate"),
    ids: z.array(z.string()).max(1000).refine((a) => new Set(a).size === a.length, "Choose each permanent once"),
    player: z.boolean(),
    seats: z.array(z.number().int().min(1).max(MAX_OPPONENTS)).max(MAX_OPPONENTS).refine((a) => new Set(a).size === a.length, "Choose each player once").optional(),
  }),
  playerCounterAction,
  manaAction,
  toggleKeywordAction,
  z.object({ type: z.literal("ring-bearer"), seat, id: z.string().min(1).nullable() }),
  z.object({ type: z.literal("temptations"), seat, delta: integer }),
  designationAction,
  lifeAction,
  z.object({ type: z.literal("opponents"), count: z.number().int().min(0).max(MAX_OPPONENTS) }),
  attackAction,
  blockAction,
  damageAction,
  z.object({ type: z.literal("clear-damage") }),
  commanderDamageAction,
  // Marks a seat out of the game by hand: the table enforces no losses.
  z.object({ type: z.literal("out"), seat: opponentSeat }),
  controlAction,
  editAction,
  attachAction,
  mergeAction,
  z.object({ type: z.literal("split"), id: z.string().min(1) }),
  tokenAction,
  copiedAction,
  removeTokenAction,
  z.object({
    type: z.literal("effect-add"),
    text: z.string().trim().min(1).max(60),
    source: z.string().min(1).nullable(),
    cards: z.array(z.string().min(1)).max(1000).refine((a) => new Set(a).size === a.length, "Select each object once"),
    seats: z.array(seat).max(MAX_OPPONENTS + 1).refine((a) => new Set(a).size === a.length, "Select each player once"),
    ends: z.enum(["turn", "ongoing"]),
    tone: z.enum(["good", "bad", "neutral"]),
    seat: seat.optional(),
  }),
  removeEffectAction,
  z.object({ type: z.literal("ability"), source: z.string().min(1), kind: z.enum(["activated", "triggered"]), text: z.string().trim().min(1).max(500) }),
  /** A copy of a spell on the stack, with its targets (CR 707.10). */
  z.object({ type: z.literal("copy"), id: z.string().min(1) }),
  z.object({ type: z.literal("effect-clear") }),
  z.object({ type: z.literal("targets"), id: z.string().min(1), targets: z.array(stackTarget).max(100) }),
  z.object({ type: z.literal("modes"), id: z.string().min(1), modes: modeList }),
  z.object({ type: z.literal("x"), id: z.string().min(1), x: xValue.nullable() }),
  z.object({ type: z.literal("costs"), id: z.string().min(1), costs: costList }),
  z.object({ type: z.literal("fused"), id: z.string().min(1), fused: z.boolean() }),
  /** `by`: the player who goaded them. */
  z.object({ type: z.literal("goad"), ids, by: seat, goaded: z.boolean() }),
  monstrousAction,
  /** The board a rules game ended on, in place of this one. The service checks
   * it and loads the cards it names; `made` are tokens no catalog has. */
  z.object({ type: z.literal("board"), frame: z.lazy(() => boardSchema), made: z.array(z.lazy(() => cardSchema.extend({ oracle_id: z.string().regex(MADE_TOKEN) }))).max(300) }),
  batchAction,
]);
export type PlaytestAction = z.infer<typeof actionSchema>;
const rulesSchema = z.object({
  /** The step the game it is about began at (`GameStart`), 0 for the first. */
  game: z.number().int().min(0),
  /** The cards left out, by object. */
  removed: z.array(z.string()).max(1000),
  /** Whether an Adventure card in exile is on an adventure. */
  adventure: z.record(z.string(), z.boolean()),
  remembered: z.record(z.string(), rememberedMark),
  exiled_with: z.record(z.string(), exiledMark),
  /** The cards in exile, foretold ones aside, when that was said. */
  exile: z.array(z.string()).max(1000),
  /** Who plays each opponent's seat: the deck given to it, shuffled anew for
   * each game, and that deck's cards left out, by Oracle id, one entry a copy. */
  seats: z.record(z.string(), z.object({ mode: z.enum(["bot", "passive"]),
    deck: z.object({ id: z.number().int(), name: z.string().max(500) }).optional(), out: z.array(z.string()).max(1000) })),
});
export type RulesChoices = z.infer<typeof rulesSchema>;
/** The settled choices that still hold: none of an earlier game's, nor those
 * about a card that has since left the playtest or the zone they are about. */
export function currentRules(rules: RulesChoices | undefined, f: Frame): RulesChoices | undefined {
  if (!rules || rules.game !== (f.game?.step ?? 0)) return undefined;
  const within = <T>(from: Record<string, T>, zone: Zone) => Object.fromEntries(Object.entries(from).filter(([id]) => f.zones[zone].includes(id)));
  // As `move` keeps the table's own links: one more card in exile may be anyone's, and one that left is a new object there (CR 400.7).
  const exile = rules.exile.filter((id) => f.zones.exile.includes(id)), whole = f.zones.exile.every((id) => f.objects[id]!.foretold || exile.includes(id));
  const links = Object.entries(whole ? within(rules.exiled_with, "battlefield") : {}).map(([id, mark]) => [id, { ...mark, cards: mark.cards.filter((card) => exile.includes(card)) }]);
  return { ...rules, removed: rules.removed.filter((id) => !!f.objects[id]), adventure: within(rules.adventure, "exile"),
    remembered: within(rules.remembered, "battlefield"), exiled_with: Object.fromEntries(links), exile };
}
export const uiSchema = z.object({
  selected: z.array(z.string()).max(1000).optional(),
  pinned: z.string().nullable().optional(),
  viewer: z.enum(ZONES).nullable().optional(),
  draft: z
    .object({
      text: z.string().max(10000),
      oracle_id: z.string().nullable(),
      request_id: z.string().uuid(),
      deck_revision: z.number().int().min(0).optional(),
    })
    .optional(),
  rules: rulesSchema.optional(),
});
export type PlaytestUiPatch = z.infer<typeof uiSchema>;

export function shuffle<T>(items: T[]): T[] {
  const out = [...items];
  for (let i = out.length - 1; i > 0; i--) {
    const j = randomInt(i + 1);
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}
export function defaultRow(card: CardFace): Row {
  return /\bLand\b/.test(card.type_line ?? "")
    ? "lands"
    : /\bCreature\b/.test(card.type_line ?? "")
      ? "creatures"
      : "permanents";
}
export function makeObject(
  card: TableCard,
  role: TableObject["role"] = "card",
): TableObject {
  return {
    id: randomUUID(),
    oracle_id: card.oracle_id,
    role,
    token: false,
    owner: 0,
    controller: 0,
    tapped: false,
    face: 0,
    face_down: false,
    row: defaultRow(card.faces[0] ?? card),
    counters: {},
    power: null,
    toughness: null,
    attached_to: null,
    cast_count: 0,
    attacking: null,
    control: [],
  };
}
/** A new board-only opponent: 40 life in Commander (CR 903.7). Each gets its
 * own counter and damage maps. */
export function makeOpponent(seat: number): Opponent {
  return { name: `Opponent ${seat}`, life: 40, counters: {}, monarch: false, initiative: false, commander_damage: {}, defeated_turn: null,
    deck: null, opening: null, top_revealed: false };
}
export function view(session: PlaytestSession): PlaytestView {
  const f = session.frame;
  return {
    session,
    computed: {
      counts: Object.fromEntries(
        ZONES.map((z) => [z, f.zones[z].length]),
      ) as Record<Zone, number>,
      can_undo: session.past.length > 0,
      can_redo: session.future.length > 0,
    },
  };
}
/** The cards a seat owns in one zone, in zone order. The table keeps one list
 * per zone; each player's library, hand, graveyard, exile and command zone are
 * the cards in it they own (CR 400.3). */
export function owned(f: Frame, zone: Zone, seat: number): string[] {
  return f.zones[zone].filter((id) => f.objects[id]!.owner === seat);
}
/** Whether a seat takes turns: you, and each opponent in the game playing a deck. */
function takesTurns(f: Frame, seat: number): boolean {
  const o = f.opponents[seat - 1];
  return seat === 0 || (!!o?.deck && o.defeated_turn === null);
}
/** A seat's opening hand: yours, or a live opponent's playing a deck. */
function openingOf(f: Frame, seat: number): Opening | null {
  if (!seat) return f.opening;
  const o = f.opponents[seat - 1];
  return o && o.defeated_turn === null ? o.opening : null;
}
/** A player with a library: you, or a live opponent playing a deck. */
function playing(f: Frame, seat: number): { holder: { top_revealed: boolean }; opening: Opening } {
  if (!seat) return { holder: f.player, opening: f.opening };
  const o = liveOpponent(f, seat);
  if (!o.opening) throw new ServiceError(`${o.name} plays no deck`);
  return { holder: o, opening: o.opening };
}
function topRevealed(f: Frame, seat: number): boolean {
  return seat ? !!f.opponents[seat - 1]?.top_revealed : f.player.top_revealed;
}
/** Shuffles one seat's library in place among the others'. */
function shuffleLibrary(f: Frame, seat: number) {
  const order = shuffle(owned(f, "library", seat));
  let next = 0;
  f.zones.library = f.zones.library.map((id) => (f.objects[id]!.owner === seat ? order[next++]! : id));
}
/** A deck's cards for a seat, which owns and controls them: commanders in the
 * command zone, the rest shuffled into the library, seven drawn as the
 * opening hand (CR 103.2, 103.5). */
export function dealDeck(f: Frame, cards: SeatDeck["cards"], seat: number) {
  const library: string[] = [];
  for (const { card, role, quantity } of cards)
    for (let i = 0; i < quantity; i++) {
      const obj = { ...makeObject(card, role), owner: seat, controller: seat };
      f.objects[obj.id] = obj;
      if (role === "card") library.push(obj.id);
      else f.zones[role === "commander" ? "command" : "companion"].push(obj.id);
    }
  if (library.length < 7)
    throw new ServiceError("Add at least seven non-commander cards before testing opening hands");
  const shuffled = shuffle(library);
  f.zones.hand.push(...shuffled.splice(0, 7));
  f.zones.library.push(...shuffled);
}
/** A new game's table: the deck dealt to you, board-only opponents. */
export function newGameFrame(mode: Mode, opponents: number, cards: SeatDeck["cards"]): Frame {
  const frame: Frame = {
    step: 0,
    objects: {},
    zones: Object.fromEntries(ZONES.map((z) => [z, [] as string[]])) as Frame["zones"],
    life: 40,
    player: { counters: {}, monarch: false, initiative: false, top_revealed: false, commander_damage: {} },
    opponents: Array.from({ length: opponents }, (_, i) => makeOpponent(i + 1)),
    day_night: "neither",
    revealed: null,
    stats: { drawn: 0, lands: 0, spells: 0, since_turn: null },
    turn: 0,
    active: 0,
    phase: "main",
    fired: { untap: false, draw: false },
    opening: { stage: "choosing", mode, mulligans: 0, bottom: [] },
  };
  dealDeck(frame, cards, 0);
  return frame;
}
/** Turns pass in seat order among the seats that take them. */
function nextSeat(f: Frame): number {
  let next = f.active;
  do next = (next + 1) % (f.opponents.length + 1);
  while (!takesTurns(f, next));
  return next;
}
/** Whether a permanent untaps in this seat's untap step: its controller's
 * (CR 502.3). Board-only seats take no turns, so theirs untap in yours. */
function untapsFor(f: Frame, controller: number, seat: number): boolean {
  return controller === seat || (seat === 0 && !takesTurns(f, controller));
}
/** Whether a permanent's controller has held it since that player's own last
 * turn began (CR 302.6). A seat with no deck takes no turns: its turn counts
 * as passing in seat order. */
export function heldSinceTurnBegan(f: Frame, id: string): boolean {
  const { controller, control_changed, entered } = object(f, id);
  const began = f.active >= controller ? f.turn : f.turn - 1;
  const since = control_changed ?? entered;
  return began > 0 && (!since || since.turn < began || (since.turn === began && since.seat < controller));
}
/** The timestamp of a permanent given a new one by the action in progress,
 * until `stampNew` orders it. */
const NEW_TIMESTAMP = 0;
/** Puts the permanents this action gave a new timestamp after all others: the
 * active player's first, then each other player's in turn order (CR 613.7m). */
function stampNew(f: Frame) {
  const field = f.zones.battlefield.map((id) => f.objects[id]!), seats = f.opponents.length + 1;
  const turnOrder = (obj: TableObject) => (obj.controller - f.active + seats) % seats;
  let last = field.reduce((max, obj) => Math.max(max, obj.timestamp ?? 0), 0);
  for (const obj of field.filter((o) => o.timestamp === NEW_TIMESTAMP).sort((a, b) => turnOrder(a) - turnOrder(b))) obj.timestamp = ++last;
}
/** Refuses a save that would take the session's version past what a stored
 * session reads back (a safe integer). */
export function checkSaveRoom(session: PlaytestSession): void {
  if (session.version >= Number.MAX_SAFE_INTEGER)
    throw new ServiceError("This session has been saved too many times; start a new one");
}
export function zoneOf(frame: Frame, id: string): Zone {
  const zone = ZONES.find((z) => frame.zones[z].includes(id));
  if (!zone)
    throw new ServiceError("This object is no longer on the table", 404);
  return zone;
}
function object(frame: Frame, id: string): TableObject {
  const obj = frame.objects[id];
  if (!obj)
    throw new ServiceError("This object is no longer on the table", 404);
  return obj;
}
/** Whether a card is under another in a merged pile. */
const isCovered = (f: Frame, id: string) => f.zones.battlefield.some((top) => f.objects[top]!.covered?.includes(id));
/** Takes a permanent's state off a card, which is then only a card and keeps
 * the side it shows. */
function unfield(obj: TableObject) {
  Object.assign(obj, { tapped: false, counters: {}, power: null, toughness: null });
  delete obj.phased_out;
  delete obj.prepared;
  delete obj.class_level;
  delete obj.locked;
  delete obj.goaded;
  delete obj.monstrous;
  delete obj.remembered;
  delete obj.exiled_with;
  delete obj.copied;
  obj.attached_to = null;
  delete obj.attached_player;
  // A new object in its owner's zone (CR 400.3, 400.7); its attack mark
  // clears.
  obj.controller = obj.owner;
  obj.control = [];
  obj.attacking = null;
  delete obj.entered;
  delete obj.control_changed;
  delete obj.timestamp;
}
/** What a card brings to a pile; everything else is the permanent's. */
const CARD_FIELDS = ["id", "oracle_id", "token", "copy", "copied", "role", "owner", "face", "face_down", "face_down_kind", "cast_count"] as const;
/** Makes a permanent these cards, top first, keeping its state (CR 731.2).
 * What named the permanent names its new top card. */
function stack(f: Frame, was: TableObject, ids: readonly string[]) {
  const [first, ...covered] = ids, top = f.objects[first!]!;
  const cardOf = (obj: TableObject) => Object.fromEntries(CARD_FIELDS.flatMap((key) => obj[key] === undefined ? [] : [[key, obj[key]]]));
  const { copy: _copy, copied: _copied, covered: _covered, face_down_kind: _kind, ...state } = was;
  const now = { ...state, ...cardOf(top), ...(covered.length ? { covered } : {}) } as TableObject;
  if ((now.control.at(-1) ?? now.owner) !== now.controller) now.control = [...now.control, now.controller];
  if (now.face_down) now.row = "creatures";
  for (const id of [was.id, ...covered]) {
    const obj = f.objects[id];
    if (!obj || id === now.id) continue;
    const { copied } = obj;
    unfield(obj);
    if (copied !== undefined) obj.copied = copied;
    delete obj.covered;
  }
  f.objects[now.id] = now;
  if (now.id === was.id) return;
  const named = (id: string) => (id === was.id ? now.id : id);
  f.zones.battlefield = f.zones.battlefield.map(named);
  for (const obj of Object.values(f.objects)) {
    if (obj.attached_to === was.id) obj.attached_to = now.id;
    if (obj.blocking) obj.blocking = obj.blocking.map(named);
    if (obj.attacking_permanent?.id === was.id) obj.attacking_permanent.id = now.id;
    if (obj.targets) obj.targets = obj.targets.map((t) => ("id" in t ? { id: named(t.id) } : t));
  }
  for (const holder of [f.player, ...f.opponents]) if (holder.ring_bearer === was.id) holder.ring_bearer = now.id;
  for (const e of f.effects ?? []) {
    e.cards = e.cards.map(named);
    if (e.source?.id === was.id) e.source.id = now.id;
  }
}
const isWalker = (face: { type_line?: string | null }) => /\bPlaneswalker\b/.test(face.type_line ?? "");
/** A planeswalker enters with its printed loyalty (CR 306.5b), unless it has
 * some, is face down or prints no plain number. */
function enterLoyal(session: PlaytestSession, obj: TableObject) {
  const face = playedFace(session, obj), printed = face.loyalty ?? playedCard(session.cards, obj).loyalty;
  if (!obj.face_down && !obj.counters.loyalty && isWalker(face) && /^[1-9]\d*$/.test(printed ?? "")) obj.counters.loyalty = Number(printed);
}
/** A permanent that became a planeswalker in place entered as one; one that is
 * a planeswalker no more has no loyalty. */
function turned(session: PlaytestSession, obj: TableObject, walked: boolean) {
  if (isWalker(playedFace(session, obj)) === walked) return;
  if (walked) delete obj.counters.loyalty;
  else enterLoyal(session, obj);
}
/** Takes a pile apart: the top card stays the permanent, and each card under
 * it lies beside it under the same controller, with nothing on it. Returns
 * every card, top first. */
function takeApart(session: PlaytestSession, id: string): string[] {
  const f = session.frame, pile = object(f, id), covered = pile.covered ?? [];
  if (!covered.length) return [id];
  delete pile.covered;
  for (const under of covered) {
    const obj = f.objects[under]!;
    Object.assign(obj, { controller: pile.controller, control: pile.controller === obj.owner ? [] : [pile.controller], timestamp: NEW_TIMESTAMP,
      row: obj.face_down ? "creatures" : defaultRow(playedFace(session, obj)), ...(pile.entered ? { entered: { ...pile.entered } } : {}) });
  }
  f.zones.battlefield.splice(f.zones.battlefield.indexOf(id) + 1, 0, ...covered);
  return [id, ...covered];
}
function move(
  frame: Frame,
  ids: string[],
  zone: Zone,
  index?: number,
  row?: Row,
  cast = false,
  faceDown = false,
  foretold?: { turn: number; seat: number },
) {
  for (const id of ids) {
    const obj = object(frame, id),
      source = zoneOf(frame, id);
    // CR 903.8 (2026-11-06): commander tax counts each cast from the command
    // zone. Putting a commander onto the battlefield is not a cast.
    if (cast && obj.role === "commander" && source === "command" && (zone === "stack" || zone === "battlefield"))
      obj.cast_count++;
    // Exile turns a face-down card up as it leaves; it is foretold and on an
    // adventure no more.
    if (source === "exile" && zone !== "exile") {
      obj.face_down = false;
      delete obj.foretold;
      delete obj.on_adventure;
      // Back in exile it is a new object, which nothing there exiled (CR 400.7).
      for (const { exiled_with } of Object.values(frame.objects)) if (exiled_with) exiled_with.cards = exiled_with.cards.filter((card) => card !== id);
    }
    // Nobody said what exiled it, so no link is known to be whole. A player foretells their own (CR 702.143a).
    if (zone === "exile" && source !== "exile" && foretold === undefined)
      for (const other of Object.values(frame.objects)) delete other.exiled_with;
    // A card shows a chosen side only on the battlefield and the stack: in any
    // other zone it is its front, or both halves (CR 709.4, 712.8a).
    if ((source === "battlefield" || source === "stack") && zone !== "battlefield" && zone !== "stack") obj.face = 0;
    if (source === "battlefield" && zone !== "battlefield") {
      // A face-down permanent leaving the battlefield is revealed (CR 708.9).
      obj.face_down = false;
      delete obj.face_down_kind;
      unfield(obj);
      for (const other of Object.values(frame.objects))
        if (other.attached_to === id) other.attached_to = null;
    }
    if (zone === "battlefield" && source !== "battlefield") obj.entered = { turn: frame.turn, seat: frame.active };
    if (zone === "battlefield" && (source !== "battlefield" || (faceDown && !obj.face_down))) obj.timestamp = NEW_TIMESTAMP;
    if (source === "hand" && zone !== "hand") {
      const opening = openingOf(frame, obj.owner);
      if (opening?.bottom.includes(id)) opening.bottom = opening.bottom.filter((picked) => picked !== id);
    }
    if (faceDown) {
      for (const card of [id, ...(obj.covered ?? [])]) frame.objects[card]!.face_down = true;
      delete obj.on_adventure;
    }
    if (foretold !== undefined) obj.foretold = foretold;
    if (row) obj.row = row;
    // A face-down permanent is a 2/2 creature (CR 708.2a): its lane follows.
    if (obj.face_down && zone === "battlefield") obj.row = "creatures";
  }
  for (const z of ZONES)
    frame.zones[z] = frame.zones[z].filter((id) => !ids.includes(id));
  const list = frame.zones[zone];
  if (index === undefined || SHARED_ZONES.has(zone)) list.splice(index === undefined ? list.length : Math.min(index, list.length), 0, ...ids);
  // Each card goes to its owner's zone (CR 400.3), where the index counts
  // that owner's cards: before the owner's card at that position, or after
  // the owner's last.
  else for (const owner of new Set(ids.map((id) => frame.objects[id]!.owner))) {
    let seen = 0, at = list.length;
    for (const [i, id] of list.entries())
      if (frame.objects[id]!.owner === owner && seen++ === index) { at = i; break; }
    list.splice(at, 0, ...ids.filter((id) => frame.objects[id]!.owner === owner));
  }
  // A token anywhere but the battlefield ceases to exist (CR 111.7, 704.5d);
  // an ability off the stack is gone.
  if (zone !== "battlefield") vanish(frame, ids.filter((id) => frame.objects[id].token));
  if (zone !== "stack") vanish(frame, ids.filter((id) => frame.objects[id]?.ability));
}
/** Lets go of permanents that are gone: nothing stays attached to them and
 * no effect names them. */
function forget(frame: Frame, ids: readonly string[]) {
  for (const other of Object.values(frame.objects))
    if (other.attached_to && ids.includes(other.attached_to)) other.attached_to = null;
  pruneEffects(frame, (e) => { e.cards = e.cards.filter((id) => !ids.includes(id)); });
}
/** Objects that leave the table. A pile keeps its other cards. */
function vanish(frame: Frame, ids: readonly string[]) {
  if (!ids.length) return;
  for (const id of [...frame.zones.battlefield]) {
    const pile = frame.objects[id]!, cards = [id, ...(pile.covered ?? [])], left = cards.filter((card) => !ids.includes(card));
    if (left.length && left.length < cards.length) stack(frame, pile, left);
  }
  for (const z of ZONES) frame.zones[z] = frame.zones[z].filter((id) => !ids.includes(id));
  for (const id of ids) delete frame.objects[id];
  forget(frame, ids);
  // Nothing else names a gone object: a commander's damage tally and a
  // chosen bottom card go with it.
  for (const p of [frame.player, ...frame.opponents])
    for (const id of ids) delete p.commander_damage[id];
  for (const o of [frame.opening, ...frame.opponents.map((p) => p.opening)])
    if (o) o.bottom = o.bottom.filter((id) => !ids.includes(id));
  for (const e of frame.effects ?? []) if (e.source?.id && ids.includes(e.source.id)) e.source.id = null;
}
/** Takes gone cards or seats out of each effect. One left naming nothing
 * ends with them; one that named nothing applies to the table and stays. */
function pruneEffects(frame: Frame, prune: (effect: ManualEffect) => void) {
  if (!frame.effects) return;
  frame.effects = frame.effects.filter((e) => {
    const named = e.cards.length + e.seats.length;
    prune(e);
    return !named || e.cards.length + e.seats.length > 0;
  });
  if (!frame.effects.length) delete frame.effects;
}
/** An opponent still in the game, by seat. */
function liveOpponent(frame: Frame, seat: number): Opponent {
  const o = frame.opponents[seat - 1];
  if (!o) throw new ServiceError("That opponent is not at this table");
  if (o.defeated_turn !== null) throw new ServiceError(`${o.name} has left the game`);
  return o;
}
/** A player still in the game: you (0) or a live opponent. */
function livePlayer(frame: Frame, seat: number): PlayerState | Opponent {
  return seat === 0 ? frame.player : liveOpponent(frame, seat);
}
/** A seat marked out of the game: the objects it owns go,
 * control it took ends, so your permanents come back to you, attack marks
 * by or on it clear, and its goads end. */
function leave(frame: Frame, seat: number) {
  delete frame.opponents[seat - 1]!.ring_bearer;
  vanish(frame, Object.values(frame.objects).filter((obj) => obj.owner === seat).map((obj) => obj.id));
  for (const obj of Object.values(frame.objects)) {
    obj.control = obj.control.filter((s) => s !== seat);
    if (obj.controller === seat) {
      obj.controller = obj.control.at(-1) ?? obj.owner;
      obj.control_changed = { turn: frame.turn, seat: frame.active };
      obj.attacking = null;
    }
    if (obj.attacking === seat) obj.attacking = null;
    if (obj.attached_player === seat) delete obj.attached_player;
    setGoaded(obj, seat, false);
  }
}
/** Adds or ends one player's goad (CR 701.15c-d); whether that changed it. */
function setGoaded(obj: TableObject, by: number, goaded: boolean): boolean {
  if (!!obj.goaded?.includes(by) === goaded) return false;
  const seats = [...(obj.goaded ?? []).filter((s) => s !== by), ...(goaded ? [by] : [])].sort((a, b) => a - b);
  if (seats.length) obj.goaded = seats;
  else delete obj.goaded;
  return true;
}
/** Effects end, each with its own log line. */
function endEffects(f: Frame, ends: (effect: ManualEffect) => boolean): LogDraft[] {
  const gone = (f.effects ?? []).filter(ends);
  if (f.effects) f.effects = f.effects.filter((e) => !gone.includes(e));
  if (!f.effects?.length) delete f.effects;
  return gone.map((e) => ({ kind: "effect", name: e.text, on: false, ...(e.controller ? { seat: e.controller } : {}) }));
}
/** "Until end of turn" and "this turn" effects end with the turn (CR 514.2). */
const endTurnEffects = (f: Frame): LogDraft[] => endEffects(f, (e) => e.ends === "turn");
/** A player's goads end as their next turn starts (CR 701.15a). */
function endGoads(f: Frame, by: number, isPrivate: (id: string) => boolean): LogDraft[] {
  return byVisibility(f, f.zones.battlefield.filter((id) => setGoaded(f.objects[id]!, by, false)), isPrivate, { kind: "goad", on: false, ...(by ? { seat: by } : {}) });
}
/** Whether every player can tell which object a target is: in a public
 * zone, and face up unless it is a face-down permanent (CR 708.5). */
function targetable(f: Frame, id: string): boolean {
  if (isCovered(f, id)) return false;
  const zone = zoneOf(f, id);
  return PUBLIC_ZONES.has(zone) && (!f.objects[id]!.face_down || zone === "battlefield");
}
/** The choices recorded for a stack object besides its targets. */
const CHOICES = ["modes", "x", "costs", "fused"] as const;
/** What a copy of a stack object keeps: its targets, modes, X, additional
 * costs and both halves of a fused spell (CR 707.10). */
const announced = (obj: TableObject): Partial<TableObject> =>
  structuredClone(Object.fromEntries((["targets", ...CHOICES] as const).flatMap((key) => obj[key] === undefined ? [] : [[key, obj[key]]])));
/** Records one choice for a stack object, or none with undefined, and logs a
 * change. How many, and which are legal, is the engine's to judge (CR 601.2b). */
function choose<K extends (typeof CHOICES)[number]>(f: Frame, id: string, key: K, value: TableObject[K] | undefined, log: LogDraft[], entry: LogDraft) {
  const obj = object(f, id);
  if (zoneOf(f, id) !== "stack") throw new ServiceError("Only an object on the stack has modes, X, costs or a second half");
  if (JSON.stringify(obj[key]) === JSON.stringify(value)) return;
  if (value === undefined) delete obj[key];
  else obj[key] = value;
  log.push({ ...entry, cards: [obj.oracle_id], count: 1, ...(obj.ability ? { name: obj.ability.kind } : {}), ...(obj.controller ? { seat: obj.controller } : {}) });
}
/** Whether a card is a split card with fuse printed (CR 702.102a). */
const hasFuse = (card: TableCard | undefined) => card?.faces.length === 2 && card.faces.some((face) => /^Fuse\b/m.test(face.oracle_text ?? ""));
/** Recorded targets and choices live on the stack: an object that leaves it
 * keeps none, and a target that left the table, went out of sight or left the game
 * drops out. */
function tidyTargets(f: Frame) {
  const stack = new Set(f.zones.stack);
  for (const obj of Object.values(f.objects)) {
    if (!stack.has(obj.id)) for (const key of CHOICES) delete obj[key];
    if (!obj.targets) continue;
    if (stack.has(obj.id)) obj.targets = obj.targets.filter((t) => "id" in t
      ? f.objects[t.id] && targetable(f, t.id)
      : t.seat === 0 || (f.opponents[t.seat - 1] && f.opponents[t.seat - 1]!.defeated_turn === null));
    if (!stack.has(obj.id) || !obj.targets.length) delete obj.targets;
  }
}
/** Block marks and marked damage live on the battlefield: a permanent that
 * leaves loses both (CR 400.7), a block on an attacker that left or stopped
 * attacking goes, and an attacker blocks nothing. A permanent no longer
 * attacking has no target either. */
function tidyCombat(f: Frame) {
  const field = new Set(f.zones.battlefield);
  for (const obj of Object.values(f.objects)) {
    if (!field.has(obj.id)) {
      delete obj.damage;
      delete obj.blocking;
    }
    if (obj.attacking === null) delete obj.attacking_permanent;
    else if (obj.attacking_permanent?.id && !field.has(obj.attacking_permanent.id)) delete obj.attacking_permanent.id;
    if (field.has(obj.id) && obj.blocking) {
      const left = obj.attacking === null ? obj.blocking.filter((id) => field.has(id) && f.objects[id]!.attacking !== null) : [];
      if (left.length) obj.blocking = left;
      else delete obj.blocking;
    }
  }
}
/** Counters never go below zero; a kind at zero is gone. */
function addCounter(counters: Record<string, number>, key: string, delta: number) {
  if (key === "__proto__") throw new ServiceError("Choose another counter name");
  const n = Math.max(0, counterValue(counters, key) + delta);
  if (n > COUNTER_LIMIT) throw new ServiceError("Counter value is too large");
  if (n) counters[key] = n;
  else delete counters[key];
}
/** Applies one action. The service loads what an action names from the
 * database: a token's card, a seat's deck. */
export function applyAction(
  session: PlaytestSession,
  action: PlaytestAction,
  tokenCard?: TableCard,
  deck?: SeatDeck,
  next?: NextGame,
): void {
  if (action.type === "undo" || action.type === "redo") {
    const from = action.type === "undo" ? session.past : session.future;
    const to = action.type === "undo" ? session.future : session.past;
    const step = from.at(-1);
    if (!step) throw new ServiceError(`Nothing to ${action.type}`);
    let next: Frame;
    try {
      // Read as a current frame is.
      next = frameSchema.parse(restoreFrame(session.frame, step)) as Frame;
    } catch {
      throw new ServiceError(UNREADABLE, 422);
    }
    from.pop();
    to.push(stepTo(next, session.frame));
    session.frame = next;
    if (next.game) session.deck_revision = next.game.deck_revision;
    return;
  }
  const before = structuredClone(session.frame);
  const entries: LogDraft[] = [];
  if (action.type === "batch")
    for (const one of action.actions) performKept(session, one, undefined, entries);
  else performKept(session, action, tokenCard, entries, deck, next);
  tidyCombat(session.frame);
  tidyTargets(session.frame);
  stampNew(session.frame);
  if (action.type !== "reveal") session.frame.revealed = null;
  const stats = session.frame.stats;
  for (const entry of entries) {
    const n = entry.count ?? entry.cards?.length ?? 0;
    if (entry.kind === "draw") stats.drawn += n;
    else if (entry.kind === "land") {
      stats.lands += n;
      if ((entry.seat ?? 0) === session.frame.active) session.frame.lands_played = (session.frame.lands_played ?? 0) + n;
    }
    else if (entry.kind === "cast") stats.spells += n;
  }
  // Reject the entire action if the resulting session could not be read back.
  // The step is set before the check, so a step past the stored bound is
  // refused like any other value instead of saving a frame that cannot be read.
  session.frame.step = before.step + 1;
  const drafts = entries.map((entry) => ({ step: before.step + 1, turn: before.turn, seat: 0, ...entry }));
  if (!frameSchema.safeParse(session.frame).success || !z.array(logSchema).safeParse(drafts).success) {
    session.frame = before;
    throw new ServiceError(PAST_BOUND);
  }
  if (action.type === "new-game") {
    // The games before it name the revision they were dealt from.
    let past: Frame[];
    try {
      past = framesOf({ frame: before, past: session.past, future: [] }).past;
    } catch {
      throw new ServiceError(UNREADABLE, 422);
    }
    for (const old of [before, ...past]) old.game ??= { step: 0, deck_revision: session.deck_revision };
    session.past = stepsOf(before, past);
    session.deck_revision = next!.deck_revision;
  }
  session.past.push(stepTo(session.frame, before));
  if (session.past.length > 100) session.past.shift();
  session.future = [];
  // The log is keyed to steps instead of stored in each frame or rebuilt from
  // the history: history steps are table changes, not actions, and only the
  // last 100 stay, so a derived log would lose early turns. Undo and redo
  // only swap frames; the current log is the entries up to the frame's step.
  // Totals live in the frame (stats), so trimming the log never changes them.
  // A new action after undo replaces the undone steps, so their
  // entries go exactly as the redo frames do.
  session.log = session.log.filter((entry) => entry.step <= before.step);
  session.log.push(...drafts);
  if (session.log.length > LOG_LIMIT) session.log.splice(0, session.log.length - LOG_LIMIT);
}
/** The seats controlling these objects, you first, then in seat order. */
function controllers(f: Frame, ids: readonly string[]): number[] {
  return [...new Set(ids.map((id) => object(f, id).controller))].sort((a, b) => a - b);
}
function faceOf(session: PlaytestSession, obj: TableObject): CardFace {
  const card = session.cards[obj.oracle_id];
  return card.faces[ownFace(obj)] ?? card;
}
/** The side of itself a card shows: `face` is of what it copies, while it does. */
export const ownFace = (obj: Pick<TableObject, "copied" | "face">): number => obj.copied === undefined ? obj.face : 0;
/** The card an object plays as: the one it copies (CR 707.2), or its own. */
export const playedCard = (cards: Readonly<Record<string, TableCard>>, obj: Pick<TableObject, "copied" | "oracle_id">): TableCard => cards[obj.copied ?? obj.oracle_id]!;
function playedFace(session: PlaytestSession, obj: TableObject): CardFace {
  const card = playedCard(session.cards, obj);
  return card.faces[obj.face] ?? card;
}
/** The name it shows: both halves' for a fused spell (CR 702.102b). */
const shownName = (session: PlaytestSession, obj: TableObject) =>
  obj.fused ? session.cards[obj.oracle_id]!.faces.map((face) => face.name).join(" // ") : faceOf(session, obj).name;
/** A card's name for the log: a face-down permanent goes by its label. */
const publicName = (session: PlaytestSession, obj: TableObject) =>
  obj.face_down && session.frame.zones.battlefield.includes(obj.id) ? faceDownLabels(session.frame, [obj.id])![0]! : shownName(session, obj).slice(0, 60);
/** Whether every player knows which card this is right now: it is in a
 * public zone and face up, or it is the library's revealed top card. */
function known(f: Frame, id: string): boolean {
  if (isCovered(f, id)) return !object(f, id).face_down;
  const zone = zoneOf(f, id);
  if (zone === "library") {
    const owner = object(f, id).owner;
    return id === f.revealed || (topRevealed(f, owner) && owned(f, "library", owner)[0] === id);
  }
  return PUBLIC_ZONES.has(zone) && !object(f, id).face_down;
}
/** A moving card stays private when nobody else knew it before and nobody
 * sees it after: it moves between hidden zones, or onto the battlefield or
 * into exile face down. A face-down permanent leaving the battlefield
 * face up is revealed (CR 708.9). */
function privateMove(f: Frame, id: string, to: Zone, faceDown: boolean): boolean {
  if (zoneOf(f, id) === "battlefield" && to !== "battlefield" && !faceDown) return false;
  return !known(f, id) && (!PUBLIC_ZONES.has(to) || ((to === "battlefield" || to === "exile") && faceDown));
}
const isLand = (face: CardFace) => /\bLand\b/.test(face.type_line ?? "");
const isInstantOrSorcery = (face: CardFace) => /\b(Instant|Sorcery)\b/.test(face.type_line ?? "");
/** Where a spell showing this face goes as it resolves: an Adventure into
 * exile (CR 716.3d), any other instant or sorcery into its owner's graveyard
 * (CR 608.2n), a permanent spell onto the battlefield (CR 608.3). */
function resolvesTo(face: CardFace): "exile" | "graveyard" | "battlefield" {
  if (!isInstantOrSorcery(face)) return "battlefield";
  return /\bAdventure\b/.test(face.type_line ?? "") ? "exile" : "graveyard";
}
/** Log entries for a move, before it happens. Reordering within a zone other
 * than the library and changing battlefield lanes are not logged. The intent
 * names the kind: a land played from the hand (CR 305.1), a spell cast, a
 * spell resolving off the stack; otherwise the cards are put there. */
function moveEntries(
  session: PlaytestSession,
  ids: readonly string[],
  zone: Zone,
  index: number | undefined,
  intent: MoveIntent,
  faceDown: boolean,
): LogDraft[] {
  const f = session.frame, out: LogDraft[] = [];
  // The position the cards actually take: the index is clamped to the
  // library left once they are lifted out of it.
  // Each card's own position: they go in as one run, so the nth card of the
  // run lands n - 1 places below the first.
  // Each owner's cards go into that owner's library as their own run.
  const run = new Map<number, number>();
  const positionOf = (owner: number) => {
    const i = run.get(owner) ?? 0;
    run.set(owner, i + 1);
    if (zone !== "library") return undefined;
    if (index === undefined) return "bottom" as const;
    return Math.min(index, owned(f, "library", owner).filter((id) => !ids.includes(id)).length) + 1 + i;
  };
  const kind: PlaytestLogKind = intent === "place" ? "move" : intent;
  for (const id of ids) {
    const obj = object(f, id), from = zoneOf(f, id), face = faceOf(session, obj);
    // An ability resolves or is removed, whatever the zone named: it leaves the stack and is gone.
    if (obj.ability) {
      if (intent !== "place" && intent !== "resolve") throw new ServiceError("An ability only resolves or leaves the stack");
      if (zone !== "stack")
        out.push({ kind: intent === "resolve" ? "resolve" : "ability", cards: [obj.oracle_id], count: 1, name: obj.ability.kind,
          ...(intent === "resolve" ? {} : { on: false }), ...(obj.controller ? { seat: obj.controller } : {}) });
      continue;
    }
    const position = positionOf(obj.owner);
    if (intent === "land" && (from !== "hand" || zone !== "battlefield" || !isLand(face)))
      throw new ServiceError("Only a land card from the hand is played onto the battlefield");
    if (intent === "cast" && (zone !== "stack" && zone !== "battlefield" || from === zone))
      throw new ServiceError("A spell is cast onto the stack");
    if (intent === "cast" && zone === "battlefield" && !faceDown && (isLand(face) || isInstantOrSorcery(face)))
      throw new ServiceError("Instants and sorceries are cast onto the stack");
    // A land is played, never cast, even with another card type or face down
    // (CR 305.1, 305.9).
    if (intent === "cast" && isLand(face))
      throw new ServiceError("A land is played, not cast");
    if (intent === "foretell" && (from !== "hand" || zone !== "exile"))
      throw new ServiceError("A card is foretold from the hand into exile");
    if (intent === "resolve" && from !== "stack")
      throw new ServiceError("Only a spell on the stack resolves");
    if (intent === "resolve" && zone !== resolvesTo(face))
      throw new ServiceError({
        exile: "An Adventure resolves into exile",
        graveyard: "An instant or sorcery resolves into the graveyard",
        battlefield: "A permanent spell resolves onto the battlefield",
      }[resolvesTo(face)]);
    if (from === zone && zone !== "library") continue;
    const hidden = privateMove(f, id, zone, faceDown);
    // The move is its controller's, who knows a private card: off the
    // battlefield, its owner.
    const by = obj.controller, last = out.at(-1);
    // Consecutive cards with the same route, player and visibility share an
    // entry, unless each takes its own numbered library position.
    if (last && last.from === from && (last.seat ?? 0) === by && !!last.private === hidden && typeof position !== "number") {
      last.cards!.push(obj.oracle_id);
      last.count = last.cards!.length;
      continue;
    }
    out.push({
      kind, cards: [obj.oracle_id], count: 1, from, to: zone,
      ...(by ? { seat: by } : {}),
      ...(position !== undefined ? { position } : {}),
      ...(hidden ? { private: true } : {}),
    });
  }
  return out;
}
/** Entries for the same event over several objects, split so each card is
 * private or public by what other players knew of it at that moment. */
function byVisibility(f: Frame, ids: readonly string[], isPrivate: (id: string) => boolean, entry: LogDraft): LogDraft[] {
  const groups = [ids.filter((id) => !isPrivate(id)), ids.filter(isPrivate)];
  return groups.flatMap((group, hidden) => {
    if (!group.length) return [];
    // Face-down permanents are written by their public labels alone: the
    // entry never holds what they are (CR 708.5).
    const labels = hidden ? faceDownLabels(f, group) : undefined;
    return [{ ...entry, ...(labels ? { labels } : { cards: group.map((id) => object(f, id).oracle_id) }), count: group.length,
      ...(hidden ? { private: true } : {}) }];
  });
}
/** The public names of face-down permanents: "Face-down 1", "Face-down 2"…
 * in battlefield order, as the table shows them (CR 708.5–6). Undefined
 * unless every one of `ids` is a face-down permanent. */
function faceDownLabels(f: Frame, ids: readonly string[]): string[] | undefined {
  const order = f.zones.battlefield.filter((id) => object(f, id).face_down);
  const labels = ids.map((id) => order.indexOf(id));
  return labels.every((n) => n >= 0) ? labels.map((n) => `Face-down ${n + 1}`) : undefined;
}
type SingleAction = Exclude<PlaytestAction, { type: "batch" | "undo" | "redo" }>;
/** Actions on one player's library, hand or opening, for `seat` or you. */
const SEATED: ReadonlySet<string> = new Set(["roll", "draw", "mill", "reveal", "top-revealed", "arrange-top", "shuffle", "untap-all", "mulligan", "keep", "bottom"]);
/** The seats an action shows to have kept their opening hand: one that draws,
 * plays a card or passes its turn (CR 103.5: play starts once hands are kept). */
function keepers(f: Frame, action: SingleAction): number[] {
  const seats = action.type === "draw" ? [action.seat ?? 0]
    : action.type === "next-turn" || (action.type === "phase" && action.draw && !f.fired.draw && takesTurns(f, f.active)) ? [f.active]
    : action.type === "move" && (action.zone === "battlefield" || action.zone === "stack" || action.intent === "foretell")
      ? action.ids.filter((id) => f.zones.hand.includes(id) || f.zones.command.includes(id)).map((id) => object(f, id).owner)
    : [];
  return [...new Set(seats)].filter((seat) => openingOf(f, seat)?.stage === "choosing");
}
/** Performs one action, keeping first each opening hand it plays from. */
function performKept(session: PlaytestSession, action: SingleAction, tokenCard: TableCard | undefined, log: LogDraft[], deck?: SeatDeck, next?: NextGame): void {
  const f = session.frame, keep = () => { for (const seat of seats) perform(session, { type: "keep", seat }, undefined, log); };
  const seats = keepers(f, action), passing = action.type === "next-turn";
  // A card played was not put on the bottom after all.
  if (action.type === "move") for (const seat of seats) openingOf(f, seat)!.bottom = openingOf(f, seat)!.bottom.filter((id) => !action.ids.includes(id));
  if (!passing) keep();
  const from = log.length;
  perform(session, action, tokenCard, log, deck, next);
  // Played from a hand just kept, it is already the first turn's.
  if (seats.length && !passing) for (const entry of log.slice(from)) entry.turn = f.turn;
  // The turn passed first, so the turn count goes up once.
  if (passing) keep();
}
/** What a new game takes from the account, as a fresh start does: the
 * player's chosen opponent count and the saved deck's revision. */
export interface NextGame { opponents: number; deck_revision: number }
function perform(session: PlaytestSession, action: SingleAction, tokenCard: TableCard | undefined, log: LogDraft[], deck?: SeatDeck, next?: NextGame): void {
  const f = session.frame;
  const named = (ids: readonly string[]) => ids.map((id) => object(f, id).oracle_id);
  const unknown = (id: string) => !known(f, id);
  // The seat a library or opening action is for, and its entries' player.
  const seat = "seat" in action && SEATED.has(action.type) ? action.seat ?? 0 : 0;
  const mine = seat ? { seat } : {};
  if (["mode", "mulligan", "bottom", "keep"].includes(action.type) && openingOf(f, seat)?.stage === "playing")
    throw new ServiceError("This opening hand has already been kept");
  // The player's library: refused for a seat without one.
  const library = () => (playing(f, seat), owned(f, "library", seat));
  switch (action.type) {
    case "draw": {
      const lib = library();
      const ids = action.bottom ? lib.slice(Math.max(0, lib.length - action.count)).reverse() : lib.slice(0, action.count);
      // Each card is public when it was known at the moment it was drawn:
      // the revealed card, or the top while the top is played revealed. Drawn
      // from the bottom, a card is the top only once it is the last left.
      const left = [...lib], seen = new Set<string>();
      for (const id of ids) {
        if (id === f.revealed || (topRevealed(f, seat) && left[0] === id)) seen.add(id);
        left.splice(left.indexOf(id), 1);
      }
      log.push(...byVisibility(f, ids, (id) => !seen.has(id),
        { kind: "draw", from: "library", to: "hand", position: action.bottom ? "bottom" : 1, ...mine }));
      move(f, ids, "hand");
      break;
    }
    case "mill": {
      const ids = library().slice(0, action.count);
      if (ids.length) log.push({ kind: "mill", cards: named(ids), count: ids.length, from: "library", to: "graveyard", ...mine });
      move(f, ids, "graveyard");
      break;
    }
    case "reveal": {
      if (action.ids) {
        const hand = owned(f, "hand", seat);
        if (action.ids.some((id) => !hand.includes(id))) throw new ServiceError("Reveal cards from your hand");
        log.push({ kind: "reveal", cards: named(action.ids), count: action.ids.length, from: "hand", ...mine });
        f.revealed = null;
        break;
      }
      const top = library()[0];
      if (!top) throw new ServiceError("The library is empty");
      log.push({ kind: "reveal", cards: named([top]), count: 1, from: "library", ...mine });
      f.revealed = top;
      break;
    }
    case "top-revealed":
      playing(f, seat).holder.top_revealed = action.value;
      log.push({ kind: "top-revealed", on: action.value, ...mine });
      break;
    case "arrange-top": {
      // The exact top cards in the order the look showed them.
      const n = action.looked.length, lib = library();
      if (lib.length < n || action.looked.some((id, i) => lib[i] !== id))
        throw new ServiceError("The top of the library changed; look again");
      log.push({ kind: "look", count: n, from: "library", ...mine });
      log.push(...byVisibility(f, action.bottom, unknown, { kind: "move", from: "library", to: "library", position: "bottom", ...mine }));
      for (const zone of ["hand", "graveyard", "exile"] as const)
        log.push(...byVisibility(f, action[zone], (id) => zone === "hand" && unknown(id), { kind: "move", from: "library", to: zone, ...mine }));
      // The kept cards go back on top of this player's library, the bottom
      // ones under everything.
      const looked = new Set(action.looked), rest = f.zones.library.filter((id) => !looked.has(id));
      const top = rest.findIndex((id) => f.objects[id]!.owner === seat);
      rest.splice(top < 0 ? rest.length : top, 0, ...action.top);
      f.zones.library = [...rest, ...action.bottom];
      for (const zone of ["hand", "graveyard", "exile"] as const) f.zones[zone].push(...action[zone]);
      break;
    }
    case "face-down": {
      for (const id of action.ids)
        if (!(action.kind && isCovered(f, id) && object(f, id).face_down) && zoneOf(f, id) !== "battlefield")
          throw new ServiceError("Only battlefield permanents turn face down");
      const changed = action.ids.filter((id) => object(f, id).face_down !== action.face_down);
      // Turned up, a permanent is public; turned down, the entry names it
      // only for its owner, with the label everyone else now uses.
      // A pile turns over as one (CR 731.2).
      const cards = changed.flatMap((id) => [id, ...(object(f, id).covered ?? [])]).filter((id) => object(f, id).face_down !== action.face_down);
      if (changed.length && !action.face_down)
        log.push({ kind: "face-up", cards: named(cards), count: cards.length });
      for (const id of cards) {
        object(f, id).face_down = action.face_down;
        delete object(f, id).face_down_kind;
      }
      if (action.kind) for (const id of action.ids) object(f, id).face_down_kind = action.kind;
      for (const id of changed) {
        const obj = object(f, id);
        obj.timestamp = NEW_TIMESTAMP;
        // Turned down, a Room forgets which doors were unlocked by hand.
        if (action.face_down) delete obj.locked;
        // A face-down permanent is a 2/2 creature (CR 708.2a) and sits with
        // the creatures; turned up, it takes its face's lane again.
        obj.row = action.face_down ? "creatures" : defaultRow(playedFace(session, obj));
      }
      if (changed.length && action.face_down) {
        const labels = faceDownLabels(f, changed);
        log.push({ kind: "face-down", ...(labels ? { labels } : { cards: named(changed) }), count: changed.length, private: true });
      }
      break;
    }
    case "phasing": {
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield")
          throw new ServiceError("Only battlefield permanents phase out");
      const changed = action.ids.filter((id) => !!object(f, id).phased_out !== action.phased_out);
      for (const id of changed) {
        const obj = object(f, id);
        // CR 506.4: a permanent that phases out is removed from combat.
        if (action.phased_out) Object.assign(obj, { phased_out: true, attacking: null });
        else delete obj.phased_out;
      }
      if (changed.length) log.push(...byVisibility(f, changed, unknown, { kind: action.phased_out ? "phase-out" : "phase-in" }));
      break;
    }
    case "prepared": {
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only battlefield permanents are prepared");
      const changed = action.ids.filter((id) => !!object(f, id).prepared !== action.prepared);
      for (const id of changed) {
        const obj = object(f, id);
        if (action.prepared) obj.prepared = true;
        else delete obj.prepared;
      }
      if (changed.length) log.push(...byVisibility(f, changed, unknown, { kind: "prepared", on: action.prepared }));
      break;
    }
    case "goad": {
      if (action.goaded) livePlayer(f, action.by);
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only battlefield permanents are goaded");
      const changed = action.ids.filter((id) => setGoaded(object(f, id), action.by, action.goaded));
      log.push(...byVisibility(f, changed, unknown, { kind: "goad", on: action.goaded, ...(action.by ? { seat: action.by } : {}) }));
      break;
    }
    case "board": {
      for (const card of action.made) session.cards[card.oracle_id] = card;
      // A card new to the table, or turned over, takes the row its face has.
      for (const obj of Object.values(action.frame.objects)) {
        const was = f.objects[obj.id];
        if (!obj.face_down && (!was || was.face_down || was.face !== obj.face || was.copied !== obj.copied)) obj.row = defaultRow(playedFace(session, obj));
      }
      delete f.lands_played;
      delete f.effects;
      // A game runs from a kept hand, and holds no day or night.
      Object.assign(f, action.frame, { day_night: "neither", fired: { untap: true, draw: true }, opening: { ...f.opening, stage: "playing", bottom: [] } });
      log.push({ kind: "board" });
      break;
    }
    case "monstrous": {
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only battlefield permanents are monstrous");
      const changed = action.ids.filter((id) => !!object(f, id).monstrous !== action.monstrous);
      for (const id of changed) {
        if (action.monstrous) object(f, id).monstrous = true;
        else delete object(f, id).monstrous;
      }
      log.push(...byVisibility(f, changed, unknown, { kind: "monstrous", on: action.monstrous }));
      break;
    }
    case "class-level": {
      if (zoneOf(f, action.id) !== "battlefield") throw new ServiceError("Only battlefield permanents have a level");
      const obj = object(f, action.id);
      if ((obj.class_level ?? 1) === action.level) break;
      if (action.level === 1) delete obj.class_level;
      else obj.class_level = action.level as 2 | 3;
      log.push(...byVisibility(f, [action.id], unknown, { kind: "class-level", value: action.level }));
      break;
    }
    case "door": {
      const obj = object(f, action.id);
      const card = playedCard(session.cards, obj);
      if (zoneOf(f, action.id) !== "battlefield" || obj.face_down || card?.faces.length !== 2 || !/\bRoom\b/.test(card.faces[0]!.type_line ?? ""))
        throw new ServiceError("Only a face-up Room has doors");
      const locked = DOORS.filter((half) => half === action.half ? action.locked : obj.locked?.includes(half));
      if (locked.length === (obj.locked?.length ?? 0)) break;
      if (locked.length) obj.locked = locked;
      else delete obj.locked;
      // The half as its face's index: the client names the door.
      log.push({ kind: "door", cards: [obj.copied ?? obj.oracle_id], count: 1, value: DOORS.indexOf(action.half), on: !action.locked });
      break;
    }
    case "day-night":
      if (f.day_night !== action.value) log.push({ kind: "day-night", state: action.value });
      f.day_night = action.value;
      break;
    case "roll":
      // The tray's result, recorded as the player rolled it (CR 705, 706).
      livePlayer(f, seat);
      log.push({ kind: "roll", roll: action.roll, ...mine });
      break;
    case "shuffle":
      library();
      shuffleLibrary(f, seat);
      log.push({ kind: "shuffle", ...mine });
      break;
    case "next-turn": {
      // The turn passes to the next seat that takes turns; the count is yours.
      const next = nextSeat(f);
      if (next === 0) f.turn++;
      f.active = next;
      f.phase = "untap";
      f.fired = { untap: action.untap !== false, draw: false };
      delete f.lands_played;
      log.push(...endTurnEffects(f), ...endGoads(f, next, unknown));
      // Combat ends with the turn (CR 511.3); the new active player's
      // permanents untap (CR 502.3).
      for (const id of f.zones.battlefield) {
        const obj = f.objects[id]!;
        obj.attacking = null;
        if (action.untap !== false && untapsFor(f, obj.controller, next)) obj.tapped = false;
      }
      break;
    }
    case "phase": {
      f.phase = action.phase;
      // Creatures leave combat as it ends (CR 511.3); tidyCombat drops the blocks.
      if (f.phase === "main2" || f.phase === "end") for (const id of f.zones.battlefield) f.objects[id]!.attacking = null;
      // A seat that left during its turn keeps the turn without acting
      // (CR 800.4j), so the step moves and nothing untaps or draws.
      if (!takesTurns(f, f.active)) break;
      if (action.untap && !f.fired.untap) {
        f.fired.untap = true;
        perform(session, { type: "untap-all", seat: f.active }, undefined, log);
      }
      if (action.draw && !f.fired.draw) {
        f.fired.draw = true;
        perform(session, { type: "draw", count: 1, seat: f.active }, undefined, log);
      }
      break;
    }
    case "untap-all":
      playing(f, seat);
      for (const id of f.zones.battlefield) if (untapsFor(f, f.objects[id]!.controller, seat)) f.objects[id]!.tapped = false;
      break;
    case "life": {
      const seat = action.seat ?? 0;
      const holder = seat ? liveOpponent(f, seat) : f;
      if (action.value !== holder.life)
        log.push({ kind: "life", value: action.value, delta: action.value - holder.life, ...(seat ? { target: seat } : {}) });
      holder.life = action.value;
      break;
    }
    case "move": {
      const intent = action.intent ?? "place";
      const foretell = intent === "foretell";
      const faceDown = !!action.face_down || foretell;
      // Each card of a pile that leaves goes to its own owner's zone (CR 731.3).
      for (const id of action.ids) zoneOf(f, id);
      const parts = action.zone === "battlefield" ? [action.ids] : action.ids.map((id) => takeApart(session, id));
      // Of a commander's pile, the command zone takes the commander alone (CR 903.9c).
      const isCommander = (id: string) => f.objects[id]!.role === "commander";
      const rest = action.zone === "command" ? parts.flatMap((pile) => (pile.some(isCommander) ? pile.filter((id) => !isCommander(id)) : [])) : [];
      const ids = parts.flat().filter((id) => !rest.includes(id));
      if (rest.length) {
        log.push(...moveEntries(session, rest, "graveyard", undefined, intent, false));
        move(f, rest, "graveyard");
      }
      log.push(...moveEntries(session, ids, action.zone, action.index, intent, faceDown));
      const entering = action.zone === "battlefield" ? ids.filter((id) => !f.zones.battlefield.includes(id)) : [];
      move(f, ids, action.zone, action.index, action.row, intent === "cast", faceDown, foretell ? { turn: f.turn, seat: f.active } : undefined);
      // An ability is gone by now.
      for (const id of entering) if (f.objects[id]) enterLoyal(session, f.objects[id]);
      // A resolved Adventure is its card again (CR 716.4), and on an
      // adventure; a copy has ceased to exist.
      if (intent === "resolve" && action.zone === "exile")
        for (const id of action.ids) if (f.objects[id]) Object.assign(f.objects[id], { face: 0, ...(faceDown ? {} : { on_adventure: true }) });
      break;
    }
    case "tap":
      for (const id of action.ids) {
        if (zoneOf(f, id) !== "battlefield")
          throw new ServiceError("Only battlefield objects can be tapped");
        object(f, id).tapped = action.tapped;
      }
      break;
    case "counter": {
      const key = counterKey(action.name), targets = action.ids ?? [action.id!];
      // Counters stop at zero, so each object logs the change it really got.
      const changes = new Map<number, string[]>();
      for (const id of targets) {
        const obj = object(f, id), was = counterValue(obj.counters, key);
        addCounter(obj.counters, key, action.delta);
        const delta = counterValue(obj.counters, key) - was;
        if (delta) changes.set(delta, [...(changes.get(delta) ?? []), id]);
      }
      for (const [delta, ids] of changes)
        log.push(...byVisibility(f, ids, unknown, { kind: "counter", name: key, delta }));
      break;
    }
    case "proliferate": {
      // CR 701.34a (2026-11-06): choose any number of permanents and/or
      // players; each chosen one gets one more counter of each kind it
      // already has. https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
      const hit: string[] = [];
      for (const id of action.ids) {
        if (zoneOf(f, id) !== "battlefield")
          throw new ServiceError("Proliferate chooses battlefield permanents");
        const obj = object(f, id), keys = Object.keys(obj.counters);
        for (const key of keys) addCounter(obj.counters, key, 1);
        if (keys.length) hit.push(id);
      }
      let player = false;
      if (action.player)
        for (const name of PLAYER_COUNTERS)
          if (counterValue(f.player.counters, name) > 0) {
            addCounter(f.player.counters, name, 1);
            player = true;
          }
      // The entry names what actually got counters: permanents, the player, or nothing.
      // A chosen opponent's counters, each kind it has, as its own entries.
      const theirs: LogDraft[] = [];
      for (const s of action.seats ?? []) {
        const counters = livePlayer(f, s).counters;
        for (const name of PLAYER_COUNTERS)
          if (counterValue(counters, name) > 0) {
            addCounter(counters, name, 1);
            theirs.push({ kind: "player-counter", name, delta: 1, target: s });
          }
      }
      const entries = byVisibility(f, hit, unknown, { kind: "proliferate" });
      if (!entries.length && (player || !theirs.length)) entries.push({ kind: "proliferate", count: 0 });
      if (entries.length) entries[0]!.on = player;
      log.push(...entries, ...theirs);
      break;
    }
    case "player-counter": {
      const seat = action.seat ?? 0, counters = livePlayer(f, seat).counters;
      const was = counterValue(counters, action.name);
      addCounter(counters, action.name, action.delta);
      const delta = counterValue(counters, action.name) - was;
      if (delta) log.push({ kind: "player-counter", name: action.name, delta, ...(seat ? { target: seat } : {}) });
      break;
    }
    case "mana": {
      const holder = livePlayer(f, action.seat ?? 0), pool: Record<string, number> = { ...holder.mana };
      for (const color of MANA_COLORS) if (action.delta[color]) addCounter(pool, color, action.delta[color]);
      if (Object.keys(pool).length) holder.mana = pool;
      else delete holder.mana;
      break;
    }
    case "ring-bearer": {
      const holder = livePlayer(f, action.seat);
      const previous = holder.ring_bearer ?? null;
      if (previous === action.id) break;
      if (action.id === null) delete holder.ring_bearer;
      else {
        if (zoneOf(f, action.id) !== "battlefield") throw new ServiceError("Choose a permanent");
        holder.ring_bearer = action.id;
      }
      const marked = action.id ?? previous;
      if (marked) log.push(...byVisibility(f, [marked], unknown, { kind: "ring-bearer", seat: action.seat, on: action.id !== null }));
      break;
    }
    case "temptations": {
      const holder = livePlayer(f, action.seat), was = holder.temptations ?? 0;
      const now = Math.max(0, was + action.delta);
      if (now) holder.temptations = now;
      else delete holder.temptations;
      if (now !== was) log.push({ kind: "player-counter", name: "temptations", delta: now - was, ...(action.seat ? { target: action.seat } : {}) });
      break;
    }
    case "toggle-keyword": {
      const holder = livePlayer(f, action.seat);
      const keywords = new Set(holder.keywords);
      if (!keywords.delete(action.name)) keywords.add(action.name);
      if (keywords.size) holder.keywords = [...keywords];
      else delete holder.keywords;
      break;
    }
    case "designation": {
      const seat = action.seat ?? 0, holder = livePlayer(f, seat);
      if (!!holder[action.name] !== action.value)
        log.push({ kind: "designation", name: action.name, on: action.value, ...(seat ? { target: seat } : {}) });
      // CR 702.131c. This marker is independent for each seat.
      if (action.name === "citys_blessing") {
        if (action.value) holder.citys_blessing = true;
        else delete holder.citys_blessing;
        break;
      }
      // Only one player is the monarch or has the initiative (CR 726.3, 727.3).
      if (action.value) for (const other of [f.player, ...f.opponents]) other[action.name] = false;
      holder[action.name] = action.value;
      break;
    }
    case "opponents": {
      const had = f.opponents.length;
      if (action.count === had) break;
      // Removed seats leave the game from the highest down; added seats join
      // at 40 life.
      // Your permanents never leave with a removed seat: take them back first.
      for (let seat = had; seat > action.count; seat--)
        if (f.zones.battlefield.some((id) => f.objects[id]!.owner === 0 && f.objects[id]!.controller === seat))
          throw new ServiceError(`${f.opponents[seat - 1]!.name} controls a permanent you own; take it back first`);
      for (let seat = had; seat > action.count; seat--) if (f.opponents[seat - 1]!.defeated_turn === null) leave(f, seat);
      f.opponents.length = Math.min(had, action.count);
      // A removed seat's effects and the marks naming it go with it.
      if (f.effects) f.effects = f.effects.filter((e) => e.controller <= action.count);
      pruneEffects(f, (e) => { e.seats = e.seats.filter((s) => s <= action.count); });
      // A removed seat's turn passes back to you, as your next one.
      if (f.active > action.count) {
        f.active = 0;
        if (f.turn) f.turn++;
        delete f.lands_played;
        log.push(...endTurnEffects(f), ...endGoads(f, 0, unknown));
      }
      for (let seat = had + 1; seat <= action.count; seat++) f.opponents.push(makeOpponent(seat));
      log.push({ kind: "opponents", value: action.count });
      break;
    }
    case "attack": {
      if (action.defender !== null) livePlayer(f, action.defender);
      const at = action.permanent === undefined ? undefined : object(f, action.permanent);
      if (at && (action.defender === null || zoneOf(f, at.id) !== "battlefield" || action.ids.includes(at.id)))
        throw new ServiceError("Choose another permanent on the battlefield");
      const target = at && { id: at.id, name: at.face_down ? faceDownLabels(f, [at.id])![0] : faceOf(session, at).name };
      const changed: string[] = [];
      for (const id of action.ids) {
        const obj = object(f, id);
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only permanents on the battlefield attack");
        if (action.defender === null) {
          if (obj.attacking !== null) changed.push(id);
          continue;
        }
        if (!at && obj.controller === action.defender) throw new ServiceError("A permanent cannot attack its own controller");
        if (obj.attacking !== action.defender || !obj.attacking_permanent !== !target || obj.attacking_permanent?.id !== target?.id) changed.push(id);
      }
      for (const id of changed) {
        const obj = object(f, id);
        obj.attacking = action.defender;
        if (action.defender !== null && action.tap) obj.tapped = true;
        if (target) obj.attacking_permanent = { ...target };
        else delete obj.attacking_permanent;
      }
      // Each attacking player's declaration is logged as theirs.
      const entry: LogDraft = action.defender === null ? { kind: "attack", on: false }
        : { kind: "attack", ...(action.defender ? { target: action.defender } : {}), ...(target ? { name: target.name.slice(0, 60) } : {}) };
      for (const by of controllers(f, changed))
        log.push(...byVisibility(f, changed.filter((id) => object(f, id).controller === by), unknown, { ...entry, ...(by ? { seat: by } : {}) }));
      break;
    }
    case "block": {
      // A block mark is the player's, like an attack mark: any permanent on
      // the battlefield not itself attacking, on any attackers. Which may
      // block is the engine's to judge (CR 509.1a).
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield" || object(f, id).attacking !== null) throw new ServiceError("Only a permanent on the battlefield that is not attacking blocks");
      for (const id of action.attackers ?? [])
        if (zoneOf(f, id) !== "battlefield" || object(f, id).attacking === null) throw new ServiceError("Only an attacking creature is blocked");
      const changed = action.ids.filter((id) => (object(f, id).blocking ?? []).join() !== (action.attackers ?? []).join());
      for (const id of changed) {
        if (action.attackers) object(f, id).blocking = [...action.attackers];
        else delete object(f, id).blocking;
      }
      const entry: LogDraft = action.attackers ? { kind: "block" } : { kind: "block", on: false };
      for (const by of controllers(f, changed))
        log.push(...byVisibility(f, changed.filter((id) => object(f, id).controller === by), unknown, { ...entry, ...(by ? { seat: by } : {}) }));
      break;
    }
    case "damage": {
      // Marked damage stays until the player clears it (CR 120.6, 514.2).
      const changes = new Map<number, string[]>();
      for (const id of action.ids) {
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Damage is marked on permanents on the battlefield");
        const obj = object(f, id), was = obj.damage ?? 0, now = Math.min(COUNTER_LIMIT, Math.max(0, was + action.delta));
        if (now) obj.damage = now;
        else delete obj.damage;
        if (now !== was) changes.set(now - was, [...(changes.get(now - was) ?? []), id]);
      }
      for (const [delta, ids] of changes) log.push(...byVisibility(f, ids, unknown, { kind: "damage", delta }));
      break;
    }
    case "clear-damage": {
      // Cleanup removes all marked damage at once (CR 514.2); the player presses it.
      const marked = f.zones.battlefield.filter((id) => f.objects[id]!.damage);
      if (!marked.length) throw new ServiceError("No permanent has damage marked");
      for (const id of marked) delete f.objects[id]!.damage;
      log.push({ kind: "damage", on: false, count: marked.length });
      break;
    }
    case "commander-damage": {
      const o = livePlayer(f, action.seat), obj = object(f, action.id);
      if (obj.role !== "commander") throw new ServiceError("Commander damage comes from a commander");
      const was = o.commander_damage[action.id] ?? 0, now = Math.max(0, was + action.delta);
      if (now > COUNTER_LIMIT) throw new ServiceError("Commander damage is too large");
      if (now) o.commander_damage[action.id] = now;
      else delete o.commander_damage[action.id];
      // A face-down commander stays unnamed to the others.
      if (now !== was) log.push(...byVisibility(f, [action.id], unknown, { kind: "commander-damage", ...(action.seat ? { target: action.seat } : {}), delta: now - was }));
      break;
    }
    case "out": {
      const o = liveOpponent(f, action.seat);
      o.defeated_turn = f.turn;
      log.push({ kind: "defeat", target: action.seat });
      leave(f, action.seat);
      break;
    }
    case "control": {
      // A player who left the game takes control of nothing (CR 800.4b).
      livePlayer(f, action.seat);
      for (const id of action.ids)
        if (zoneOf(f, id) !== "battlefield") throw new ServiceError("Only permanents on the battlefield change control");
      const changed = action.ids.filter((id) => object(f, id).controller !== action.seat);
      // Control changes never change the owner (CR 108.3), and the
      // permanent's attack mark clears.
      for (const id of changed) {
        const obj = object(f, id);
        Object.assign(obj, { controller: action.seat, attacking: null, control: [...obj.control.filter((s) => s !== action.seat), action.seat],
          control_changed: { turn: f.turn, seat: f.active } });
      }
      if (changed.length) log.push(...byVisibility(f, changed, unknown, { kind: "control", ...(action.seat ? { target: action.seat } : {}) }));
      break;
    }
    case "edit": {
      const obj = object(f, action.id), played = playedCard(session.cards, obj), walked = isWalker(playedFace(session, obj));
      if (
        action.face !== undefined &&
        action.face >= Math.max(1, played.faces.length)
      )
        throw new ServiceError("That card face does not exist");
      // Only a double-faced permanent transforms (CR 613.7g): the faces of any
      // other card share its front image.
      if (action.face !== undefined && action.face !== obj.face && !obj.face_down && played.image_back !== null &&
        zoneOf(f, obj.id) === "battlefield") {
        obj.timestamp = NEW_TIMESTAMP;
        log.push({ kind: "transform", cards: [obj.oracle_id], count: 1, value: action.face, ...(obj.controller ? { seat: obj.controller } : {}) });
      }
      for (const key of ["power", "toughness", "face", "cast_count"] as const)
        if (action[key] !== undefined)
          Object.assign(obj, { [key]: action[key] });
      // No card transforms in place into or out of a planeswalker: each is exiled
      // and returns transformed, or enters by that face, so turned over here it entered.
      if (zoneOf(f, obj.id) === "battlefield") turned(session, obj, walked);
      break;
    }
    case "attach": {
      const obj = object(f, action.id);
      if (zoneOf(f, action.id) !== "battlefield")
        throw new ServiceError("Move an attachment onto the battlefield first");
      const from = obj.attached_player ?? obj.attached_to;
      // Attached again to what it is on, nothing happened.
      const attached = (to: number | string | null, name?: string) => {
        if (to === from) return;
        const labels = [...(obj.face_down ? [publicName(session, obj)] : []), ...(name ? [name] : [])];
        log.push({ kind: "attach", count: 1, on: to !== null, ...(obj.face_down ? { private: true } : { cards: [obj.oracle_id] }),
          ...(labels.length ? { labels } : {}), ...(obj.controller ? { seat: obj.controller } : {}) });
      };
      if (action.player !== undefined) {
        if (action.host) throw new ServiceError("Attach to a permanent or a player, not both");
        livePlayer(f, action.player);
        attached(action.player, action.player ? f.opponents[action.player - 1]!.name : "you");
        if (obj.attached_player !== action.player) obj.timestamp = NEW_TIMESTAMP;
        obj.attached_to = null;
        obj.attached_player = action.player;
        break;
      }
      if (action.host) {
        object(f, action.host);
        if (zoneOf(f, action.host) !== "battlefield")
          throw new ServiceError("Choose a battlefield host");
        const visited = new Set([action.id]);
        let host: string | null = action.host;
        while (host) {
          if (visited.has(host))
            throw new ServiceError("Attachments cannot form a cycle");
          visited.add(host);
          host = object(f, host).attached_to;
        }
      }
      attached(action.host, action.host ? publicName(session, object(f, action.host)) : undefined);
      // Attached again to the same host, it keeps its timestamp (CR 701.3b).
      if (action.host && obj.attached_to !== action.host) obj.timestamp = NEW_TIMESTAMP;
      obj.attached_to = action.host;
      delete obj.attached_player;
      break;
    }
    case "merge": {
      const obj = object(f, action.id), host = object(f, action.into);
      if (zoneOf(f, obj.id) !== "battlefield" || zoneOf(f, host.id) !== "battlefield") throw new ServiceError("Only battlefield permanents merge");
      if (obj === host) throw new ServiceError("Choose another permanent to merge with");
      // Named as they were before the merge, a face-down one by its label.
      const into = publicName(session, host);
      log.push({ kind: "merge", ...(obj.face_down ? { labels: [publicName(session, obj), into], private: true } : { cards: [obj.oracle_id], labels: [into] }),
        count: 1, on: action.over, ...(obj.controller ? { seat: obj.controller } : {}) });
      const cards = [obj.id, ...(obj.covered ?? [])], under = [host.id, ...(host.covered ?? [])];
      // The merging permanent is gone as one of its own, so nothing names it: only its cards stay.
      forget(f, [obj.id]);
      for (const other of Object.values(f.objects)) {
        if (other.blocking) other.blocking = other.blocking.filter((id) => id !== obj.id);
        if (other.targets) other.targets = other.targets.filter((t) => !("id" in t && t.id === obj.id));
        if (other.attacking_permanent?.id === obj.id) delete other.attacking_permanent.id;
      }
      for (const holder of [f.player, ...f.opponents]) if (holder.ring_bearer === obj.id) delete holder.ring_bearer;
      f.zones.battlefield = f.zones.battlefield.filter((id) => id !== obj.id);
      stack(f, host, action.over ? [...cards, ...under] : [...under, ...cards]);
      break;
    }
    case "split": {
      const pile = object(f, action.id);
      if (zoneOf(f, pile.id) !== "battlefield" || !pile.covered) throw new ServiceError("Only a merged pile splits");
      const count = pile.covered.length + 1;
      log.push(...byVisibility(f, [pile.id], unknown, { kind: "split", ...(pile.controller ? { seat: pile.controller } : {}) }).map((entry) => ({ ...entry, value: count })));
      takeApart(session, pile.id);
      break;
    }
    case "token": {
      // The creating player owns and controls the token (CR 111.2); none is
      // created for a player who left the game (CR 800.4b).
      const seat = action.for ?? 0;
      livePlayer(f, seat);
      for (let made = 0; made < (action.count ?? 1); made++) {
        let obj: TableObject;
        if (action.copy_id) {
          const original = object(f, action.copy_id);
          if (original.ability) throw new ServiceError("An ability is copied onto the stack, not the battlefield");
          // Only what it is: status, counters, damage, combat and every other
          // mark stay with the original (CR 707.2).
          const { face, row, power, toughness } = original;
          obj = { ...makeObject(playedCard(session.cards, original)), token: true, face, row, power, toughness };
          // A copy of a face-down permanent copies its face-down values: a
          // face-up nameless 2/2 that cannot be turned face up (CR 707.2, 708.2a).
          if (original.face_down) {
            session.cards[FACE_DOWN_COPY.oracle_id] ??= structuredClone(FACE_DOWN_COPY);
            Object.assign(obj, { oracle_id: FACE_DOWN_COPY.oracle_id, face: 0, power: null, toughness: null, row: "creatures" });
          }
        } else {
          if (!tokenCard)
            throw new ServiceError("Choose a card from the database");
          session.cards[tokenCard.oracle_id] = tokenCard;
          obj = { ...makeObject(tokenCard), token: true };
        }
        obj.owner = obj.controller = seat;
        f.objects[obj.id] = obj;
        const to = session.cards[obj.oracle_id].emblem ? "command" : "battlefield";
        if (to === "battlefield") {
          Object.assign(obj, { entered: { turn: f.turn, seat: f.active }, timestamp: NEW_TIMESTAMP });
          enterLoyal(session, obj);
        }
        f.zones[to].push(obj.id);
        // Like tokens made in one step share a line: "Created Warrior ×3".
        const last = log.at(-1);
        if (last?.kind === "token" && last.cards?.[0] === obj.oracle_id && last.to === to && last.target === (seat || undefined)) last.count = (last.count ?? 1) + 1;
        else log.push({ kind: "token", cards: [obj.oracle_id], count: 1, to, ...(seat ? { target: seat } : {}) });
      }
      break;
    }
    case "copied": {
      const obj = object(f, action.id), { oracle_id } = action, card = oracle_id === null ? null : session.cards[oracle_id];
      if (zoneOf(f, obj.id) !== "battlefield") throw new ServiceError("Only a permanent is a copy");
      if (card === undefined || (action.face ?? 0) >= Math.max(1, card?.faces.length ?? 0)) throw new ServiceError("Choose a card on the table to copy");
      if (card && (obj.token || obj.face_down)) throw new ServiceError("Only a card that is face up can be a copy");
      if (!card && obj.copied === undefined) break;
      const walked = isWalker(playedFace(session, obj));
      // What it chose, exiled or unlocked belongs to what it was.
      for (const mark of ["copied", "remembered", "exiled_with", "locked", "class_level"] as const) delete obj[mark];
      Object.assign(obj, { ...(card ? { copied: card.oracle_id } : {}), face: action.face ?? 0, power: null, toughness: null });
      if (!obj.face_down) {
        obj.row = defaultRow(playedFace(session, obj));
        turned(session, obj, walked);
      }
      const of = playedFace(session, obj);
      log.push(...byVisibility(f, [obj.id], unknown, { kind: "copied", on: !!card, ...(card ? { labels: [of.name.slice(0, 60)] } : {}), ...(obj.controller ? { seat: obj.controller } : {}) }));
      break;
    }
    case "effect-add": {
      // Recorded as the player states it: the table checks only that what it
      // names is there.
      const source = action.source === null ? null : object(f, action.source);
      if (source && !["stack", "battlefield"].includes(zoneOf(f, source.id))) throw new ServiceError("An effect's source is on the stack or battlefield");
      for (const id of action.cards)
        if (zoneOf(f, object(f, id).id) !== "battlefield") throw new ServiceError("Effects apply to permanents on the battlefield");
      for (const s of action.seats) livePlayer(f, s);
      const controller = source?.controller ?? action.seat ?? 0;
      livePlayer(f, controller);
      (f.effects ??= []).push({
        id: randomUUID(), text: action.text, controller, cards: [...action.cards], seats: [...action.seats], ends: action.ends, tone: action.tone,
        source: source && action.source ? { oracle_id: source.oracle_id, id: action.source } : null,
      });
      // A face-down source is logged by its public label alone (CR 708.5).
      const labels = source?.face_down ? faceDownLabels(f, [source.id]) : undefined;
      log.push({ kind: "effect", name: action.text, on: true, ...(controller ? { seat: controller } : {}),
        ...(labels ? { labels, private: true } : source ? { cards: [source.oracle_id] } : {}) });
      break;
    }
    case "effect-remove": {
      const gone = endEffects(f, (e) => action.ids.includes(e.id));
      if (gone.length !== action.ids.length) throw new ServiceError("That effect has already ended");
      log.push(...gone);
      break;
    }
    case "effect-clear":
      log.push(...endTurnEffects(f));
      break;
    case "ability": {
      // The player puts any ability on the stack; the table checks only
      // that its source can be shown: a card nobody's library hides, and no
      // face-down permanent, which has no abilities (CR 708.2a).
      const source = object(f, action.source), from = zoneOf(f, source.id);
      if (from === "library" || (source.face_down && !source.ability)) throw new ServiceError("Choose a face-up card outside the library");
      const obj: TableObject = { ...makeObject(session.cards[source.oracle_id]!), oracle_id: source.oracle_id, face: source.face,
        owner: source.controller, controller: source.controller, ability: { kind: action.kind, text: action.text, ...(source.ability ? { copy: true as const } : {}) }, ...(source.ability ? announced(source) : {}) };
      f.objects[obj.id] = obj;
      f.zones.stack.push(obj.id);
      log.push({ kind: "ability", cards: [obj.oracle_id], count: 1, name: action.kind, on: true, ...(source.ability ? { from: "stack" as const } : {}), ...(obj.controller ? { seat: obj.controller } : {}) });
      break;
    }
    case "copy": {
      // Any spell on the stack is copied; the player records what the copy
      // then does (new targets, its resolution) by hand.
      const source = object(f, action.id);
      if (zoneOf(f, source.id) !== "stack" || source.ability) throw new ServiceError("Copy a spell on the stack");
      const obj: TableObject = { ...makeObject(session.cards[source.oracle_id]!), oracle_id: source.oracle_id, face: source.face,
        owner: source.controller, controller: source.controller, token: true, copy: true, ...announced(source) };
      f.objects[obj.id] = obj;
      f.zones.stack.push(obj.id);
      log.push({ kind: "copy", cards: [obj.oracle_id], count: 1, ...(obj.controller ? { seat: obj.controller } : {}) });
      break;
    }
    case "targets": {
      // The player records what a stack object targets; the table checks only
      // that each is a public object or a player still in the game. Which
      // targets are legal is the engine's to judge (CR 115.1, 601.2c).
      const obj = object(f, action.id);
      if (zoneOf(f, obj.id) !== "stack") throw new ServiceError("Only an object on the stack has targets");
      for (const t of action.targets) {
        if ("seat" in t) livePlayer(f, t.seat);
        else if (t.id === obj.id || !targetable(f, t.id)) throw new ServiceError("Choose a card on the table or a player");
      }
      const keys = action.targets.map((t) => "id" in t ? t.id : `seat:${t.seat}`);
      if (new Set(keys).size !== keys.length) throw new ServiceError("Choose each target once");
      if (JSON.stringify(obj.targets ?? []) === JSON.stringify(action.targets)) break;
      if (action.targets.length) obj.targets = action.targets.map((t) => ({ ...t }));
      else delete obj.targets;
      const labels = action.targets.map((t) => "seat" in t ? (t.seat ? f.opponents[t.seat - 1]!.name : "you") : publicName(session, object(f, t.id)));
      log.push({ kind: "target", cards: [obj.oracle_id], count: 1, ...(labels.length ? { labels } : { on: false }),
        ...(obj.ability ? { name: obj.ability.kind } : {}), ...(obj.controller ? { seat: obj.controller } : {}) });
      break;
    }
    case "modes":
      choose(f, action.id, "modes", action.modes.length ? [...action.modes] : undefined, log, { kind: "mode", ...(action.modes.length ? { labels: [...action.modes] } : { on: false }) });
      break;
    case "x":
      choose(f, action.id, "x", action.x ?? undefined, log, { kind: "x", ...(action.x === null ? { on: false } : { value: action.x }) });
      break;
    case "costs":
      choose(f, action.id, "costs", action.costs.length ? [...action.costs] : undefined, log, { kind: "cost", ...(action.costs.length ? { labels: [...action.costs] } : { on: false }) });
      break;
    case "fused": {
      const obj = object(f, action.id);
      if (action.fused && (obj.ability || !hasFuse(session.cards[obj.oracle_id]))) throw new ServiceError("Only a split card with fuse is cast as both halves");
      choose(f, action.id, "fused", action.fused || undefined, log, { kind: "fuse", on: action.fused });
      break;
    }
    case "remove-token": {
      for (const id of action.ids)
        if (!object(f, id).token)
          throw new ServiceError("Only tokens can be removed from the table");
      vanish(f, action.ids);
      break;
    }
    case "bottom": {
      const { opening } = playing(f, seat), hand = owned(f, "hand", seat);
      if (action.ids.some((id) => !hand.includes(id))) throw new ServiceError("Choose cards from this hand");
      opening.bottom = action.ids;
      break;
    }
    case "keep": {
      const { opening } = playing(f, seat);
      log.push({ kind: "keep", value: owned(f, "hand", seat).length - opening.bottom.length, ...mine,
        ...(opening.bottom.length ? { cards: named(opening.bottom), count: opening.bottom.length, private: true } : {}) });
      move(f, opening.bottom, "library");
      opening.bottom = [];
      opening.stage = "playing";
      if (!seat && f.turn === 0) f.turn = 1;
      break;
    }
    case "mode":
      f.opening.mode = action.mode;
      break;
    case "mulligan": {
      const { opening } = playing(f, seat);
      move(f, owned(f, "hand", seat), "library");
      shuffleLibrary(f, seat);
      opening.mulligans++;
      opening.bottom = [];
      move(f, owned(f, "library", seat).slice(0, 7), "hand");
      log.push({ kind: "mulligan", value: opening.mulligans, ...mine });
      break;
    }
    case "seat-deck": {
      const o = liveOpponent(f, action.seat);
      if (action.deck_id !== null && deck?.id !== action.deck_id) throw new ServiceError("Choose one of your decks");
      // The cards the seat owns leave with its deck (CR 400.3); tokens
      // created for it stay.
      vanish(f, Object.values(f.objects).filter((obj) => obj.owner === action.seat && !obj.token).map((obj) => obj.id));
      Object.assign(o, { deck: null, opening: null, top_revealed: false });
      if (deck) {
        for (const { card } of deck.cards) session.cards[card.oracle_id] = card;
        dealDeck(f, deck.cards, action.seat);
        // A player starts at 40 life in Commander (CR 903.7).
        Object.assign(o, { deck: { id: deck.id, name: deck.name }, life: 40, opening: { stage: "choosing", mulligans: 0, bottom: [] } });
      }
      log.push({ kind: "deck", target: action.seat, on: !!deck, ...(deck ? { name: deck.name.slice(0, 60) } : {}) });
      break;
    }
    case "new-game": {
      if (deck?.id !== session.deck_id || !next) throw new ServiceError("A new game deals this table's own deck");
      // The session keeps one card map, so a card refreshed since then shows
      // its new facts in the games undo returns to as well.
      for (const { card } of deck.cards) session.cards[card.oracle_id] = card;
      // Seated as a fresh start seats them: the chosen count, board-only.
      session.frame = newGameFrame(f.opening.mode, next.opponents, deck.cards);
      session.frame.game = { step: f.step + 1, deck_revision: next.deck_revision };
      break;
    }
  }
  // Check each move, even when a batch returns the same card to the battlefield.
  for (const holder of [f.player, ...f.opponents])
    if (holder.ring_bearer && !f.zones.battlefield.includes(holder.ring_bearer)) delete holder.ring_bearer;
}

const faceSchema = z.object({
  name: z.string(),
  mana_cost: z.string().nullable().optional(),
  type_line: z.string().optional(),
  oracle_text: z.string().optional(),
  power: z.string().nullable().optional(),
  toughness: z.string().nullable().optional(),
  loyalty: z.string().nullable().optional(),
});
const objectSchema = z.object({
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
  exiled_with: exiledMark.optional(),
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
const openingObject = z.object({
  stage: z.enum(["choosing", "playing"]),
  mulligans: z.number().int().min(0),
  bottom: z.array(z.string()).max(1000),
});
const keywords = z.array(playerKeyword).max(2).refine((a) => new Set(a).size === a.length).optional();
const ring = {
  ring_bearer: z.string().min(1).optional(),
  temptations: z.number().int().min(1).max(COUNTER_LIMIT).optional(),
};
export const frameSchema = z.object({
  step: z.number().int().min(0),
  objects: z.record(z.string(), objectSchema),
  zones: z.object({
    library: z.array(z.string()),
    hand: z.array(z.string()),
    battlefield: z.array(z.string()),
    command: z.array(z.string()),
    companion: z.array(z.string()),
    graveyard: z.array(z.string()),
    exile: z.array(z.string()),
    stack: z.array(z.string()),
  }),
  life: integer,
  player: z
    .object({
      counters: z.partialRecord(z.enum(PLAYER_COUNTERS), integer),
      mana: z.partialRecord(z.enum(MANA_COLORS), integer).optional(),
      keywords,
      ...ring,
      monarch: z.boolean(),
      citys_blessing: z.literal(true).optional(),
      initiative: z.boolean(),
      top_revealed: z.boolean(),
      commander_damage: z.record(z.string(), z.number().int().min(0).max(COUNTER_LIMIT)),
    }),
  opponents: z.array(z.object({
    name: z.string().min(1).max(60),
    life: integer,
    counters: z.partialRecord(z.enum(PLAYER_COUNTERS), integer),
    mana: z.partialRecord(z.enum(MANA_COLORS), integer).optional(),
    keywords,
    ...ring,
    monarch: z.boolean(),
    citys_blessing: z.literal(true).optional(),
    initiative: z.boolean(),
    commander_damage: z.record(z.string(), z.number().int().min(0).max(COUNTER_LIMIT)),
    defeated_turn: z.number().int().min(0).nullable(),
    deck: z.object({ id: z.number().int().min(1), name: z.string().max(200) }).nullable(),
    opening: openingObject.nullable(),
    top_revealed: z.boolean(),
  })).max(MAX_OPPONENTS),
  day_night: z.enum(DAY_NIGHT),
  revealed: z.string().nullable(),
  stats: z.object({
    drawn: z.number().int().min(0),
    lands: z.number().int().min(0),
    spells: z.number().int().min(0),
    since_turn: z.number().int().min(0).nullable(),
  }),
  turn: z.number().int().min(0),
  active: z.number().int().min(0).max(MAX_OPPONENTS),
  phase: z.enum(PHASES),
  fired: z.object({ untap: z.boolean(), draw: z.boolean() }),
  lands_played: z.number().int().min(1).optional(),
  opening: openingObject.extend({ mode: z.enum(["commander", "practice"]) }),
  game: z.object({ step: z.number().int().min(0), deck_revision: z.number().int().min(0) }).optional(),
  effects: z.array(z.object({
    id: z.string().min(1),
    text: z.string().min(1).max(60),
    source: z.object({ oracle_id: z.string().min(1), id: z.string().min(1).nullable() }).nullable(),
    controller: seat,
    cards: z.array(z.string().min(1)).max(1000),
    seats: z.array(seat).max(MAX_OPPONENTS + 1),
    ends: z.enum(["turn", "ongoing"]),
    tone: z.enum(["good", "bad", "neutral"]),
  })).min(1).max(1000).optional(),
});
const boardSchema = frameSchema.pick({ objects: true, zones: true, life: true, player: true, opponents: true, turn: true, active: true, phase: true, lands_played: true, effects: true });
const cardSchema = faceSchema.extend({
  oracle_id: z.string(),
  emblem: z.boolean().optional(),
  faces: z.array(faceSchema),
  image_small: z.string().nullable().optional(),
  image_normal: z.string().nullable().optional(),
  image_art_crop: z.string().nullable().optional(),
  image_back: z.string().nullable().optional(),
  made: z.object({ colors: z.array(z.enum(MANA_COLORS)).max(6), keywords: z.array(z.string()).max(100).nullable(), makers: z.array(z.string()).max(100), text_unknown: z.literal(true).optional() }).optional(),
});
const logSchema = z.object({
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
export const sessionSchema = z.object({
  format: z.literal(1),
  id: z.string().uuid(),
  deck_id: z.number().int(),
  deck_name: z.string(),
  deck_revision: z.number().int().min(0),
  version: z.number().int().min(0),
  updated_at: z.string(),
  cards: z.record(z.string(), cardSchema),
  frame: frameSchema,
  past: z.array(historyStepSchema).max(100),
  future: z.array(historyStepSchema).max(100),
  log: z.array(logSchema).max(LOG_LIMIT),
  ui: uiSchema.required().partial({ rules: true }),
});
