import { requireDeckOwner } from "../actor.ts";
// The solo table owns a private membership/card-fact snapshot. It never writes
// deck_cards, and its undo history contains game frames only (design brief).
import type { Database } from "../sqlite.ts";
import { z } from "zod";
import { type Actor, requireUi } from "../actor.ts";
import { CARD_COLUMNS } from "../cards.ts";
import { getSetting, setSetting, withTransaction } from "../db.ts";
import { getDeck, requireDeck } from "../deck/service.ts";
import { ServiceError } from "../errors.ts";
import { formatOf, inDeck } from "../formats.ts";
import type { TokenFacts } from "../token-catalog.ts";
import { getMemory, remember } from "../memory.ts";
import { hold, lean, type Held, type LeanPlaytest } from "./lean.ts";
import { view, type PlaytestSession, type PlaytestView } from "./frame.ts";
import { FACE_DOWN_COPY, MADE_TOKEN, type TableCard } from "./object.ts";
import { actionInput, changeSession, checkVersion, newSession, patchSessionUi, readSession, rememberedOpponents, replacedSession, startInput } from "./session.ts";
import type { DealtDeck, Expected } from "./session.ts";
export type { PlaytestAction } from "./actions.ts";
export type {
  PlaytestUiPatch,
  PlaytestView,
  RulesChoices,
  PlayerState,
  Opponent,
  Opening,
  GameStats,
} from "./frame.ts";
export type {
  TableCard,
  TableObject,
  CardFace,
  Zone,
  Row,
  Mode,
  RememberedChoice,
  PlayerCounter,
  CounterKind,
  DayNight,
  Phase,
  MoveIntent,
  PlaytestLogEntry,
  PlaytestLogKind,
} from "./object.ts";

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
 * their layouts out of cards), as the table shows it. A two-sided token
 * shows only its front here, with its joined text. */
export function tokenSource(db: Database, actor: Actor | null, oracleId: string): TableCard {
  const row = db.prepare("SELECT facts_json FROM token_catalog WHERE oracle_id = ?").get(oracleId) as { facts_json: string } | undefined;
  if (!row) return tableCard(db, actor, oracleId);
  const t = JSON.parse(row.facts_json) as TokenFacts;
  return {
    ...(t.kind === "emblem" ? { emblem: true } : {}),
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
/** A deck as it is saved now, its main cards as table facts, read as opening
 * it would be: one of the player's own, any other a 404 (`requireDeck`). */
export function dealtDeck(db: Database, actor: Actor, deckId: number): DealtDeck {
  const { deck, cards } = getDeck(db, actor, deckId);
  return { id: deckId, name: deck.name, revision: deck.revision, life: formatOf(deck.format).life,
    cards: cards.filter(inDeck).flatMap(c => {
      const card = tableCard(db, actor, c.oracle_id);
      let defaults = c.quantity;
      const groups: DealtDeck["cards"] = [];
      for (const pick of c.printings ?? []) {
        if (!pick.printing?.image_normal || (card.image_back && !pick.printing.image_back)) continue;
        const { image_normal, image_back, image_art_crop } = pick.printing;
        groups.push({ card, role: c.role, quantity: pick.quantity, printing: { image_normal, image_back, image_art_crop } });
        defaults -= pick.quantity;
      }
      if (defaults) groups.push({ card, role: c.role, quantity: defaults });
      return groups;
    }) };
}
const saved = (db: Database, actor: Actor, deckId: number) => (db
  .prepare("SELECT payload_json FROM playtest_sessions WHERE deck_id = ? AND user_id = ?")
  .get(deckId, actor.user_id) as { payload_json: string } | undefined)?.payload_json;
function read(db: Database, actor: Actor, deckId: number): PlaytestSession | null {
  requireDeck(db, actor, deckId);
  const json = saved(db, actor, deckId);
  return json === undefined ? null : readSession(json, deckId);
}
/** The saved table a write was sent against. */
function current(db: Database, actor: Actor, deckId: number, input: Expected): PlaytestSession {
  const s = read(db, actor, deckId);
  if (!s) throw new ServiceError("Start a session first", 404);
  checkVersion(s, input);
  return s;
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
/** A write's answer: its change from the table the write was sent against
 * when that says it exactly, or else the whole table. */
export type PlaytestReply = { playtest: PlaytestView } | { playtest_lean: LeanPlaytest };
const answer = (saved: PlaytestView, held: Held): PlaytestReply => {
  const change = lean(held, saved);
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
    // A row that is not JSON is read in full below, which answers it as unreadable.
    const row = db.prepare(`SELECT json_extract(payload_json, '$.id') AS id, json_extract(payload_json, '$.version') AS version
      FROM playtest_sessions WHERE deck_id = ? AND user_id = ? AND json_valid(payload_json)`)
      .get(deckId, actor.user_id) as { id: unknown; version: unknown } | undefined;
    if (row && row.id === m[1] && row.version === Number(m[2])) return { playtest_held: { id: m[1]!, version: Number(m[2]) } };
  }
  return { playtest: getPlaytest(db, actor, deckId) };
}
/** A new game seats as many opponents as the player last chose, on any
 * deck, stored on its own so which session was saved last never changes it;
 * someone who never chose keeps goldfishing alone. */
const OPPONENTS_SETTING = "playtest_opponents";
const opponentCount = (db: Database, actor: Actor) => rememberedOpponents(getSetting(db, actor, OPPONENTS_SETTING));
export function startPlaytest(
  db: Database,
  actor: Actor,
  deckId: number,
  input: unknown,
) {
  requireDeckOwner(db, actor, deckId);
  requireUi(actor, "Start a playtest");
  const start = startInput(input);
  return withTransaction(db, () => {
    const json = saved(db, actor, deckId);
    const previous = replacedSession(json, deckId, start);
    // A table that no longer reads is kept byte for byte before anything
    // replaces it.
    if (previous === "unreadable")
      db.prepare("INSERT INTO playtest_unreadable (deck_id, user_id, payload_json) VALUES (?, ?, ?)").run(deckId, actor.user_id, json!);
    return write(db, actor, newSession(dealtDeck(db, actor, deckId), start.mode, opponentCount(db, actor), previous === "unreadable" ? null : previous));
  });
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
  const action = actionInput(input?.action);
  return withTransaction(db, () => {
    const s = current(db, actor, deckId, input);
    const held = reply ? hold(s) : null;
    if (action.type === "board")
      for (const oracle_id of Object.values(action.frame.objects).flatMap((obj) => [obj.oracle_id, ...(obj.copied === undefined ? [] : [obj.copied])]))
        if (oracle_id === FACE_DOWN_COPY.oracle_id) s.cards[oracle_id] ??= structuredClone(FACE_DOWN_COPY);
        else if (!MADE_TOKEN.test(oracle_id)) s.cards[oracle_id] ??= tokenSource(db, actor, oracle_id);
    // A new game is dealt from the deck as it is saved now, seated as a
    // fresh start seats it.
    const deck = action.type === "new-game" ? deckId : action.type === "seat-deck" ? action.deck_id : null;
    const changed = changeSession(s, action, {
      token: action.type === "token" && action.oracle_id ? tokenSource(db, actor, action.oracle_id) : undefined,
      deck: deck === null ? undefined : dealtDeck(db, actor, deck),
      opponents: opponentCount(db, actor),
    });
    // The count is the player's choice for the next game, even when it seats no one.
    if (action.type === "opponents") setSetting(db, actor, OPPONENTS_SETTING, String(action.count));
    const after = changed ? write(db, actor, s) : view(s);
    return held ? answer(after, held) : after;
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
  return withTransaction(db, () => {
    const s = current(db, actor, deckId, input);
    const held = reply ? hold(s) : null;
    patchSessionUi(s, input?.ui, requireDeck(db, actor, deckId).revision);
    const after = write(db, actor, s);
    return held ? answer(after, held) : after;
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
