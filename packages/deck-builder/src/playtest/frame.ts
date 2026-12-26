// Frame, player, opponent, session, rules choices and UI types, constructors and stored schemas.
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import { DEFAULT_FORMAT } from "../formats.ts";
import { randomUUID } from "./chance.ts";
import { historyStepSchema, type HistoryStep } from "./history.ts";
import {
  cardSchema, COUNTER_LIMIT, DAY_NIGHT, defaultRow, exiledMark, integer, LOG_LIMIT, logSchema, MANA_COLORS,
  MAX_OPPONENTS, objectSchema, PHASES, PLAYER_COUNTERS, playerKeyword, rememberedMark, seat, ZONES,
  type DayNight, type ManaColor, type Mode, type Phase, type PlayerCounter, type PlaytestLogEntry,
  type TableCard, type TableObject, type Zone,
} from "./object.ts";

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
  /** What a player of this deck's format starts at (CR 119.1, 903.7). */
  life: number;
  cards: { card: TableCard; printing?: TableObject["printing"]; role: TableObject["role"]; quantity: number }[];
}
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
export interface GameStats {
  drawn: number;
  lands: number;
  spells: number;
  /** The turn a session saved before these totals began counting them;
   * null when they cover the whole game. */
  since_turn: number | null;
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
   * dealt from and its starting life, which undo and redo restore. Absent
   * while the session holds one game. */
  game?: GameStart;
  /** Recorded effects, oldest first. Absent while there are none. */
  effects?: ManualEffect[];
}
export interface GameStart { step: number; deck_revision: number; starting_life: number }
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
export interface PlaytestSession {
  format: 1;
  id: string;
  deck_id: number;
  deck_name: string;
  deck_revision: number;
  starting_life: number;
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
export const UNREADABLE = "The saved playtest cannot be read. It was preserved; explicitly start a new session to replace it.";

const rulesSchema = z.object({
  /** The step the game it is about began at (`GameStart`), 0 for the first. */
  game: z.number().int().min(0),
  /** The cards left out, by object. */
  removed: z.array(z.string()).max(1000),
  /** Whether an Adventure card in exile is on an adventure. */
  adventure: z.record(z.string(), z.boolean()),
  remembered: z.record(z.string(), rememberedMark),
  exile_answers: z.record(z.string(), exiledMark),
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
  const links = Object.entries(whole ? within(rules.exile_answers, "battlefield") : {}).map(([id, mark]) => [id, { ...mark, cards: mark.cards.filter((card) => exile.includes(card)) }]);
  return { ...rules, removed: rules.removed.filter((id) => !!f.objects[id]), adventure: within(rules.adventure, "exile"),
    remembered: within(rules.remembered, "battlefield"), exile_answers: Object.fromEntries(links), exile };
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
/** A new board-only opponent at the table's starting life. Each gets its
 * own counter and damage maps. */
export function makeOpponent(seat: number, life: number): Opponent {
  return { name: `Opponent ${seat}`, life, counters: {}, monarch: false, initiative: false, commander_damage: {}, defeated_turn: null,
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
/** Refuses a save that would take the session's version past what a stored
 * session reads back (a safe integer). */
export function checkSaveRoom(session: PlaytestSession): void {
  if (session.version >= Number.MAX_SAFE_INTEGER)
    throw new ServiceError("This session has been saved too many times; start a new one");
}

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
    deck: z.object({ id: z.number().int(), name: z.string().max(200) }).nullable(),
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
  game: z.object({ step: z.number().int().min(0), deck_revision: z.number().int().min(0),
    starting_life: z.number().int().positive().default(DEFAULT_FORMAT.life) }).optional(),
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
export const boardSchema = frameSchema.pick({ objects: true, zones: true, life: true, player: true, opponents: true, turn: true, active: true, phase: true, day_night: true, lands_played: true, effects: true });
export const sessionSchema = z.object({
  format: z.literal(1),
  id: z.string().uuid(),
  deck_id: z.number().int(),
  deck_name: z.string(),
  deck_revision: z.number().int().min(0),
  starting_life: z.number().int().positive().default(DEFAULT_FORMAT.life),
  version: z.number().int().min(0),
  updated_at: z.string(),
  cards: z.record(z.string(), cardSchema),
  frame: frameSchema,
  past: z.array(historyStepSchema).max(100),
  future: z.array(historyStepSchema).max(100),
  log: z.array(logSchema).max(LOG_LIMIT),
  ui: uiSchema.required().partial({ rules: true }),
});
