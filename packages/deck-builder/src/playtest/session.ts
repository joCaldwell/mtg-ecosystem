// The rules of one saved solo table, whoever keeps it: the service in its
// database, a signed-out browser in its own storage. The keeper loads what a
// change names (cards, decks, the remembered opponent count) and writes the
// result only if the saved table is still the one checked here.
// Browser-safe: no server-only import.
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import { applyChange, bump, setRules } from "./change.ts";
import { randomUUID } from "./chance.ts";
import { actionSchema, type PlaytestAction } from "./actions.ts";
import { uiSchema, UNREADABLE, type PlaytestSession, type PlaytestUiPatch, type SeatDeck } from "./frame.ts";
import { newGameFrame } from "./library.ts";
import { MAX_OPPONENTS, type TableCard } from "./object.ts";
import { checkFrame, checkHistory, parseSession } from "./stored.ts";
export { view } from "./frame.ts";

/** A deck as saved now, with its main cards' table facts. */
export interface DealtDeck extends SeatDeck { revision: number }
/** The saved table a write was sent against. */
export interface Expected { session_id?: unknown; expected_version?: unknown }

const startSchema = z.object({
  mode: z.enum(["commander", "practice"]),
  replace: z.boolean().default(false),
  session_id: z.string().optional(),
  expected_version: z.number().int().optional(),
});
export type StartInput = z.infer<typeof startSchema>;
function parsed<T>(schema: z.ZodType<T>, input: unknown): T {
  const result = schema.safeParse(input);
  if (!result.success) throw new ServiceError(result.error.issues.map((i) => i.message).join("; "));
  return result.data;
}
export const startInput = (input: unknown): StartInput => parsed(startSchema, input);
export const actionInput = (input: unknown): PlaytestAction => parsed(actionSchema, input);

/** The saved table. `deep` checks every frame its history restores too, as
 * before replacing it; each action checks the current frame and each frame
 * undo or redo restores. */
export function readSession(json: string, deckId: number, deep = false): PlaytestSession {
  try {
    const s = parseSession(json, deckId);
    if (deep) checkHistory(s);
    return s;
  } catch {
    throw new ServiceError(UNREADABLE, 422);
  }
}

/** Refuses a write sent against any table but the saved one. */
export function checkVersion(s: PlaytestSession, expected: Expected): void {
  if (expected.session_id !== s.id || expected.expected_version !== s.version)
    throw new ServiceError("This table changed in another window. Reload the saved session before continuing.", 409);
}

/** The table a new one replaces: none, one that reads, or one that does not,
 * whose bytes the keeper must keep before writing over it. */
export function replacedSession(json: string | undefined, deckId: number, input: StartInput): PlaytestSession | "unreadable" | null {
  if (json === undefined) return null;
  if (!input.replace) throw new ServiceError("A session already exists. Resume it or confirm replacing it.", 409);
  let previous: PlaytestSession;
  try {
    previous = readSession(json, deckId, true);
  } catch {
    return "unreadable";
  }
  checkVersion(previous, input);
  return previous;
}

/** The remembered opponent count, or none for someone who never chose. */
export function rememberedOpponents(saved: unknown): number {
  const n = Number(saved);
  return Number.isInteger(n) && n >= 0 && n <= MAX_OPPONENTS ? n : 0;
}

/** A fresh table. An observation not saved yet moves over from the last one. */
export function newSession(deck: DealtDeck, mode: StartInput["mode"], opponents: number, previous: PlaytestSession | null): PlaytestSession {
  const session: PlaytestSession = {
    format: 1,
    id: randomUUID(),
    deck_id: deck.id,
    deck_name: deck.name,
    deck_revision: deck.revision,
    starting_life: deck.life,
    version: 0,
    updated_at: "",
    cards: Object.fromEntries(deck.cards.map(({ card }) => [card.oracle_id, card])),
    frame: newGameFrame(mode, opponents, deck),
    past: [],
    future: [],
    log: [],
    ui: { selected: [], pinned: null, viewer: null,
      draft: { text: "", oracle_id: null, request_id: randomUUID(), deck_revision: deck.revision } },
  };
  if (previous?.ui.draft.text) {
    session.ui.draft = { ...previous.ui.draft, deck_revision: previous.ui.draft.deck_revision ?? previous.deck_revision };
    const oid = session.ui.draft.oracle_id;
    if (oid && previous.cards[oid]) session.cards[oid] ??= previous.cards[oid];
  }
  return session;
}

/** Applies one action to the saved table; false when there is nothing to
 * save. `known` is what the keeper loaded for it: a token's card, a seat's
 * deck, or for a new game the table's own deck and the opponents to seat. */
export function changeSession(s: PlaytestSession, action: PlaytestAction,
  known: { token?: TableCard; deck?: DealtDeck; opponents?: number } = {}): boolean {
  const own = action.type === "new-game" ? known.deck : undefined;
  const changed = applyChange(s, action, known.token, known.deck,
    own && { opponents: known.opponents ?? 0, deck_revision: own.revision });
  // The frame undo or redo restored reads as a current frame does.
  const restored = action.type === "undo" || action.type === "redo";
  if (restored || action.type === "board")
    try {
      checkFrame(s, s.frame);
    } catch {
      throw restored ? new ServiceError(UNREADABLE, 422) : new ServiceError("That board does not hold together");
    }
  if (own) s.deck_name = own.name;
  return changed;
}

/** Saves selection, rules choices and the observation draft. */
export function patchSessionUi(s: PlaytestSession, input: unknown, deckRevision: number): void {
  const result = uiSchema.safeParse(input);
  if (!result.success) throw new ServiceError("Invalid playtest selection or draft");
  const patch: PlaytestUiPatch = result.data;
  for (const id of [...(patch.selected ?? []), ...(patch.pinned ? [patch.pinned] : [])])
    if (!s.frame.objects[id]) throw new ServiceError("That object is no longer on the table");
  if (patch.draft?.oracle_id && !s.cards[patch.draft.oracle_id])
    throw new ServiceError("Choose a card in this session for the observation");
  if (patch.draft) {
    patch.draft.deck_revision = patch.draft.text
      ? (patch.draft.deck_revision ?? (s.ui.draft.text ? s.ui.draft.deck_revision : undefined) ?? s.deck_revision)
      : s.deck_revision;
    if (patch.draft.deck_revision > deckRevision)
      throw new ServiceError("The observation revision is newer than this deck");
  }
  Object.assign(s.ui, patch);
  setRules(s);
  bump(s);
}
