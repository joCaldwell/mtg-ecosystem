import { requireDeckOwner } from "../actor.ts";
// The solo table owns a private membership/card-fact snapshot. It never writes
// deck_cards, and its undo history contains game frames only (design brief).
import { randomUUID } from "node:crypto";
import type { Database } from "../sqlite.ts";
import { z } from "zod";
import { type Actor, requireUi } from "../actor.ts";
import { CARD_COLUMNS } from "../cards.ts";
import { getSetting, setSetting, withTransaction } from "../db.ts";
import { getDeck, requireDeck } from "../deck/service.ts";
import { ServiceError } from "../errors.ts";
import type { TokenFacts } from "../token-catalog.ts";
import { getMemory, remember } from "../memory.ts";
import { applyChange, bump } from "./change.ts";
import { hold, lean, type Held, type LeanPlaytest } from "./lean.ts";
import {
  actionSchema,
  newGameFrame,
  MAX_OPPONENTS,
  uiSchema,
  view,
  ZONES,
  sessionSchema,
} from "./model.ts";
import type { Frame, Mode, PlaytestSession, PlaytestView, SeatDeck, TableCard } from "./model.ts";
export type {
  PlaytestAction,
  PlaytestUiPatch,
  PlaytestView,
  TableCard,
  TableObject,
  CardFace,
  Zone,
  Row,
  Mode,
  PlayerState,
  Opponent,
  Opening,
  OpeningState,
  PlayerCounter,
  CounterKind,
  DayNight,
  Phase,
  GameStats,
  MoveIntent,
  PlaytestLogEntry,
  PlaytestLogKind,
} from "./model.ts";

/** A card's table facts. Global card data, readable without an account (§18.6). */
export function tableCard(db: Database, _actor: Actor | null, oracleId: string): TableCard {
  const c = db
    .prepare(
      `SELECT ${CARD_COLUMNS}, faces_json, layout FROM cards WHERE oracle_id = ?`,
    )
    .get(oracleId) as (TableCard & { faces_json: string | null; layout: string | null }) | undefined;
  if (!c) throw new ServiceError("This card is not in the database", 404);
  return {
    image_small: c.image_small, image_normal: c.image_normal, image_art_crop: c.image_art_crop,
    ...withBack(backImage(c.layout, c.image_normal)),
    oracle_id: c.oracle_id,
    name: c.name,
    mana_cost: c.mana_cost,
    type_line: c.type_line,
    oracle_text: c.oracle_text,
    power: c.power,
    toughness: c.toughness,
    loyalty: c.loyalty,
    faces: c.faces_json ? JSON.parse(c.faces_json) : [],
  };
}
/** A card, or else a token or emblem from the token catalog (ingest keeps
 * their layouts out of cards), as the table shows it. The catalog keeps one
 * printing's front: a two-sided token shows its front and its joined text. */
function tokenSource(db: Database, actor: Actor, oracleId: string): TableCard {
  const row = db.prepare("SELECT facts_json FROM token_catalog WHERE oracle_id = ?").get(oracleId) as { facts_json: string } | undefined;
  if (!row) return tableCard(db, actor, oracleId);
  const t = JSON.parse(row.facts_json) as TokenFacts;
  return {
    image_small: t.image_small, image_normal: t.image_normal, image_art_crop: t.image_art_crop,
    oracle_id: t.oracle_id, name: t.name, mana_cost: null, type_line: t.type_line, oracle_text: t.oracle_text,
    power: t.power, toughness: t.toughness, loyalty: null, faces: [],
  };
}
// Two-sided layouts print a separate back image. Ingest stores only the front
// URL; Scryfall serves the back at the same path under /back/
// (https://scryfall.com/docs/api/images). null means every face shares the
// front image (split, adventure, flip); an unknown back is left out, and the
// table shows that face's text.
const TWO_SIDED = new Set(["transform", "modal_dfc", "double_faced_token", "reversible_card"]);
function backImage(layout: string | null, front: string | null | undefined): string | null | undefined {
  if (!layout || !TWO_SIDED.has(layout)) return null;
  return front?.includes("/front/") ? front.replace("/front/", "/back/") : undefined;
}
function withBack(back: string | null | undefined): { image_back?: string | null } {
  return back === undefined ? {} : { image_back: back };
}
/** A deck's main cards for the table, maybeboard left out. */
function deckCards(db: Database, actor: Actor, entries: ReturnType<typeof getDeck>["cards"]): SeatDeck["cards"] {
  return entries.filter((c) => !c.maybe).map((entry) => ({ card: tableCard(db, actor, entry.oracle_id), role: entry.role, quantity: entry.quantity }));
}
/** A deck an opponent seat plays, read as opening it would be: one of the
 * player's own decks, any other a 404 (`requireDeck`). */
function seatDeck(db: Database, actor: Actor, deckId: number): SeatDeck {
  const deck = getDeck(db, actor, deckId);
  return { id: deckId, name: deck.deck.name, cards: deckCards(db, actor, deck.cards) };
}
function read(db: Database, actor: Actor, deckId: number): PlaytestSession | null {
  requireDeck(db, actor, deckId);
  const row = db
    .prepare("SELECT payload_json FROM playtest_sessions WHERE deck_id = ? AND user_id = ?")
    .get(deckId, actor.user_id) as { payload_json: string } | undefined;
  if (!row) return null;
  try {
    // The parsed copy carries defaults for fields added within format 1.
    const s = sessionSchema.parse(JSON.parse(row.payload_json)) as PlaytestSession;
    if (
      s.format !== 1 ||
      s.deck_id !== deckId ||
      !s.id ||
      !Number.isInteger(s.version) ||
      !s.cards ||
      !s.ui ||
      !Array.isArray(s.past) ||
      !Array.isArray(s.future)
    )
      throw Error();
    for (const f of [s.frame, ...s.past, ...s.future]) {
      if (
        !f.objects ||
        !Number.isInteger(f.life) ||
        !Number.isInteger(f.turn) ||
        !f.opening ||
        !["choosing", "playing"].includes(f.opening.stage)
      )
        throw Error();
      const all = ZONES.flatMap((z) => {
        if (!Array.isArray(f.zones[z])) throw Error();
        return f.zones[z];
      });
      if (
        new Set(all).size !== all.length ||
        all.length !== Object.keys(f.objects).length
      )
        throw Error();
      const seats = f.opponents.length;
      for (const id of all) {
        const o = f.objects[id];
        const onField = f.zones.battlefield.includes(id);
        if (
          !o ||
          o.id !== id ||
          !s.cards[o.oracle_id] ||
          (o.attached_to && !f.zones.battlefield.includes(o.attached_to)) ||
          // Seats exist; a board-only seat owns only tokens; off the
          // battlefield the owner controls; a creature attacks a live player other than its
          // controller (CR 508.1b).
          o.owner > seats ||
          o.controller > seats ||
          o.control.some((seat) => seat > seats) ||
          (o.control.length > 0 && o.control.at(-1) !== o.controller) ||
          (o.owner !== 0 && (o.token ? !onField : !f.opponents[o.owner - 1]!.deck)) ||
          (!onField && o.controller !== o.owner) ||
          (o.attacking !== null &&
            (!onField || o.attacking === o.controller || o.attacking > seats ||
              (o.attacking > 0 && f.opponents[o.attacking - 1]!.defeated_turn !== null)))
        )
          throw Error();
      }
      for (const o of [f.player, ...f.opponents])
        for (const id of Object.keys(o.commander_damage))
          if (f.objects[id]?.role !== "commander") throw Error();
    }
    uiSchema.parse(s.ui);
    return s;
  } catch {
    throw new ServiceError(
      "The saved playtest cannot be read. It was preserved; explicitly start a new session to replace it.",
      422,
    );
  }
}
function write(db: Database, actor: Actor, session: PlaytestSession) {
  session.updated_at = new Date().toISOString();
  db.prepare(
    `INSERT INTO playtest_sessions (deck_id, user_id, payload_json) VALUES (?, ?, ?)
    ON CONFLICT(deck_id, user_id) DO UPDATE SET payload_json = excluded.payload_json`,
  ).run(session.deck_id, actor.user_id, JSON.stringify(session));
  return view(session);
}
export function getPlaytest(db: Database, actor: Actor, deckId: number) {
  requireDeck(db, actor, deckId);
  requireUi(actor, "Read the owner's playtest");
  const session = read(db, actor, deckId);
  return session ? view(session) : null;
}
/** A write's answer: the whole table, or, when the request asks for it
 * (`?reply=lean`), its change from the table the write was sent against.
 * A client that never asks keeps the whole table. */
export type PlaytestReply = { playtest: PlaytestView } | { playtest_lean: LeanPlaytest };
const answer = (saved: PlaytestView, held: Held | null): PlaytestReply => {
  const change = held && lean(held, saved);
  return change ? { playtest_lean: change } : { playtest: saved };
};
/** A reread that names the table it holds (`?held=<session id>:<version>`)
 * is told when the saved table is that one, instead of being sent it again. */
export function readPlaytest(db: Database, actor: Actor, deckId: number, heldTable?: string | null):
  { playtest: PlaytestView | null } | { playtest_held: { id: string; version: number } } {
  requireDeck(db, actor, deckId);
  requireUi(actor, "Read the owner's playtest");
  const m = heldTable?.match(/^([^:]{1,100}):(\d{1,16})$/);
  if (m) {
    const row = db.prepare("SELECT json_extract(payload_json, '$.id') AS id, json_extract(payload_json, '$.version') AS version FROM playtest_sessions WHERE deck_id = ? AND user_id = ?")
      .get(deckId, actor.user_id) as { id: unknown; version: unknown } | undefined;
    if (row && row.id === m[1] && row.version === Number(m[2])) return { playtest_held: { id: m[1]!, version: Number(m[2]) } };
  }
  return { playtest: getPlaytest(db, actor, deckId) };
}
const startSchema = z.object({
  mode: z.enum(["commander", "practice"]),
  replace: z.boolean().default(false),
  session_id: z.string().optional(),
  expected_version: z.number().int().optional(),
});
/** A new game seats as many opponents as the player last chose, on any
 * deck, stored on its own so which session was saved last never changes it;
 * someone who never chose keeps goldfishing alone. */
const OPPONENTS_SETTING = "playtest_opponents";
function opponentCount(db: Database, actor: Actor): number {
  const n = Number(getSetting(db, actor, OPPONENTS_SETTING));
  return Number.isInteger(n) && n >= 0 && n <= MAX_OPPONENTS ? n : 0;
}
export function startPlaytest(
  db: Database,
  actor: Actor,
  deckId: number,
  input: unknown,
) {
  requireDeckOwner(db, actor, deckId);
  requireUi(actor, "Start a playtest");
  const parsed = startSchema.safeParse(input);
  if (!parsed.success)
    throw new ServiceError(
      parsed.error.issues.map((i) => i.message).join("; "),
    );
  return withTransaction(db, () => {
    const existingRow = db
      .prepare("SELECT payload_json FROM playtest_sessions WHERE deck_id = ? AND user_id = ?")
      .get(deckId, actor.user_id) as { payload_json: string } | undefined;
    if (existingRow && !parsed.data.replace)
      throw new ServiceError(
        "A session already exists. Resume it or confirm replacing it.",
        409,
      );
    let previous: PlaytestSession | null = null;
    if (existingRow) {
      try {
        previous = read(db, actor, deckId);
      } catch (error) {
        if (!(error instanceof ServiceError) || error.status !== 422)
          throw error;
        // D19: a table that no longer reads is kept byte for byte before
        // anything replaces it.
        db.prepare("INSERT INTO playtest_unreadable (deck_id, user_id, payload_json) VALUES (?, ?, ?)")
          .run(deckId, actor.user_id, existingRow.payload_json);
      }
      if (previous)
        checkVersion(
          previous,
          parsed.data.session_id,
          parsed.data.expected_version,
        );
    }
    const deck = getDeck(db, actor, deckId),
      cards: Record<string, TableCard> = {};
    const dealt = deckCards(db, actor, deck.cards);
    for (const { card } of dealt) cards[card.oracle_id] = card;
    const frame = newGameFrame(parsed.data.mode as Mode, opponentCount(db, actor), dealt);
    const session: PlaytestSession = {
      format: 1,
      id: randomUUID(),
      deck_id: deckId,
      deck_name: deck.deck.name,
      deck_revision: deck.deck.revision,
      version: 0,
      updated_at: "",
      cards,
      frame,
      past: [],
      future: [],
      log: [],
      ui: {
        selected: [],
        pinned: null,
        viewer: null,
        draft: {
          text: "",
          oracle_id: null,
          request_id: randomUUID(),
          deck_revision: deck.deck.revision,
        },
      },
    };
    if (previous?.ui.draft.text) {
      session.ui.draft = {
        ...previous.ui.draft,
        deck_revision:
          previous.ui.draft.deck_revision ?? previous.deck_revision,
      };
      const oid = session.ui.draft.oracle_id;
      if (oid && previous.cards[oid])
        session.cards[oid] ??= previous.cards[oid];
    }
    return write(db, actor, session);
  });
}
function checkVersion(
  s: PlaytestSession,
  sessionId: unknown,
  expected: unknown,
) {
  if (sessionId !== s.id || expected !== s.version)
    throw new ServiceError(
      "This table changed in another window. Reload the saved session before continuing.",
      409,
    );
}
export function changePlaytest(db: Database, actor: Actor, deckId: number,
  input: { session_id?: unknown; expected_version?: unknown; action?: unknown }): PlaytestView;
export function changePlaytest(db: Database, actor: Actor, deckId: number,
  input: { session_id?: unknown; expected_version?: unknown; action?: unknown }, reply: "lean"): PlaytestReply;
export function changePlaytest(
  db: Database,
  actor: Actor,
  deckId: number,
  input: { session_id?: unknown; expected_version?: unknown; action?: unknown },
  reply?: "lean",
): PlaytestView | PlaytestReply {
  requireDeckOwner(db, actor, deckId);
  requireUi(actor, "Change a playtest");
  const parsed = actionSchema.safeParse(input?.action);
  if (!parsed.success)
    throw new ServiceError(
      parsed.error.issues.map((i) => i.message).join("; "),
    );
  return withTransaction(db, () => {
    const s = read(db, actor, deckId);
    if (!s) throw new ServiceError("Start a session first", 404);
    checkVersion(s, input.session_id, input.expected_version);
    const held = reply ? hold(s) : null;
    const action = parsed.data;
    // A new game is dealt from the deck as it is saved now, seated as a
    // fresh start seats it.
    const own = action.type === "new-game" ? getDeck(db, actor, deckId) : null;
    const changed = applyChange(
      s,
      action,
      action.type === "token" && action.oracle_id
        ? tokenSource(db, actor, action.oracle_id)
        : undefined,
      own ? { id: deckId, name: own.deck.name, cards: deckCards(db, actor, own.cards) }
        : action.type === "seat-deck" && action.deck_id !== null ? seatDeck(db, actor, action.deck_id) : undefined,
      own ? { opponents: opponentCount(db, actor), deck_revision: own.deck.revision } : undefined,
    );
    if (own) s.deck_name = own.deck.name;
    // The count is the player's choice for the next game, even when it seats no one.
    if (action.type === "opponents") setSetting(db, actor, OPPONENTS_SETTING, String(action.count));
    const saved = changed ? write(db, actor, s) : view(s);
    return reply ? answer(saved, held) : saved;
  });
}
export function savePlaytestUi(db: Database, actor: Actor, deckId: number,
  input: { session_id?: unknown; expected_version?: unknown; ui?: unknown }): PlaytestView;
export function savePlaytestUi(db: Database, actor: Actor, deckId: number,
  input: { session_id?: unknown; expected_version?: unknown; ui?: unknown }, reply: "lean"): PlaytestReply;
export function savePlaytestUi(
  db: Database,
  actor: Actor,
  deckId: number,
  input: { session_id?: unknown; expected_version?: unknown; ui?: unknown },
  reply?: "lean",
): PlaytestView | PlaytestReply {
  requireDeckOwner(db, actor, deckId);
  requireUi(actor, "Save playtest selection and draft");
  const parsed = uiSchema.safeParse(input?.ui);
  if (!parsed.success)
    throw new ServiceError("Invalid playtest selection or draft");
  return withTransaction(db, () => {
    const s = read(db, actor, deckId);
    if (!s) throw new ServiceError("Start a session first", 404);
    checkVersion(s, input.session_id, input.expected_version);
    const held = reply ? hold(s) : null;
    const patch = parsed.data;
    for (const id of [
      ...(patch.selected ?? []),
      ...(patch.pinned ? [patch.pinned] : []),
    ])
      if (!s.frame.objects[id])
        throw new ServiceError("That object is no longer on the table");
    if (patch.draft?.oracle_id && !s.cards[patch.draft.oracle_id])
      throw new ServiceError(
        "Choose a card in this session for the observation",
      );
    if (patch.draft) {
      patch.draft.deck_revision = patch.draft.text
        ? (patch.draft.deck_revision ??
          (s.ui.draft.text ? s.ui.draft.deck_revision : undefined) ??
          s.deck_revision)
        : s.deck_revision;
      if (patch.draft.deck_revision > requireDeck(db, actor, deckId).revision)
        throw new ServiceError(
          "The observation revision is newer than this deck",
        );
    }
    Object.assign(s.ui, patch);
    bump(s);
    const saved = write(db, actor, s);
    return reply ? answer(saved, held) : saved;
  });
}
const observationSchema = z.object({
  session_id: z.string(),
  request_id: z.string().uuid(),
  text: z.string().min(1),
  oracle_id: z.string().nullable(),
  deck_revision: z.number().int().min(0).optional(),
});
export function saveObservation(
  db: Database,
  actor: Actor,
  deckId: number,
  input: unknown,
) {
  requireDeckOwner(db, actor, deckId);
  requireUi(actor, "Save a playtest observation");
  const parsed = observationSchema.safeParse(input);
  if (!parsed.success)
    throw new ServiceError("An observation needs text and a session");
  const data = parsed.data;
  return withTransaction(db, () => {
    // Idempotence lets a timed-out save be retried without writing a duplicate.
    const prior = db
      .prepare(
        "SELECT memory_id, input_json FROM playtest_observations WHERE deck_id = ? AND request_id = ?",
      )
      .get(deckId, data.request_id) as
      | { memory_id: number; input_json: string }
      | undefined;
    if (prior) {
      if (prior.input_json !== JSON.stringify(data))
        throw new ServiceError(
          "This save already has different text; start a new observation",
          409,
        );
      return getMemory(db, actor, prior.memory_id);
    }
    const s = read(db, actor, deckId);
    if (!s || data.session_id !== s.id)
      throw new ServiceError(
        "The playtest was replaced. Your text is still in the editor; reload before saving.",
        409,
      );
    if (data.oracle_id && !s.cards[data.oracle_id])
      throw new ServiceError("That card is not in the tested session");
    const memory = remember(db, actor, {
      text: data.text,
      scope: "deck",
      deck_id: deckId,
      cards: data.oracle_id ? [data.oracle_id] : [],
      deck_revision:
        data.deck_revision ??
        (s.ui.draft.request_id === data.request_id
          ? s.ui.draft.deck_revision
          : undefined) ??
        s.deck_revision,
    }).memory;
    db.prepare(
      "INSERT INTO playtest_observations (deck_id, request_id, memory_id, input_json) VALUES (?, ?, ?, ?)",
    ).run(deckId, data.request_id, memory.id, JSON.stringify(data));
    return memory;
  });
}
