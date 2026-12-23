import { paint, sleeveLibrary } from "./sleeves.ts";
import { z } from "zod";
import { creditedArt, type CardArt } from "./art.ts";
import { deckLayout } from "./folders.ts";
// First-run voice (§11), scoped to the authenticated principal.
import type { Database } from "./sqlite.ts";
import { requireActor, requireDeckOwner, requireUi, SAMPLE_AGENT_LABEL, type Actor } from "./actor.ts";

import { agentConnections } from "./agent-status.ts";
import { getSetting, setSetting, withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";

// One indexed probe per table (v15's partial agent-author indexes, and
// activity by user and label), each stopping at its first row. The sample
// deck's synthetic writes carry the reserved label and are demonstration
// data, not a connected agent (§11), including after the deck is deleted.
const PROBES = [
  "SELECT 1 FROM activity WHERE user_id=? AND actor_via='agent' AND actor_label<>? LIMIT 1",
  "SELECT 1 FROM memories WHERE user_id=? AND author_via='agent' AND author_label<>? LIMIT 1",
  "SELECT 1 FROM proposals WHERE author_user_id=? AND author_via='agent' AND author_label<>? LIMIT 1",
  "SELECT 1 FROM document_edits WHERE user_id=? AND author_via='agent' AND author_label<>? LIMIT 1",
  "SELECT 1 FROM log WHERE user_id=? AND author_via='agent' AND author_label<>? LIMIT 1",
];

export function uiPreferences(db: Database, actor: Actor) {
  requireActor(actor);
  const written = PROBES.some(sql => db.prepare(sql).get(actor.user_id, SAMPLE_AGENT_LABEL));
  // Memories the owner or a real agent wrote (not the sample's) show the Memories page.
  const memories = !!db.prepare("SELECT 1 FROM memories WHERE user_id=? AND status='active' AND author_label<>? LIMIT 1").get(actor.user_id, SAMPLE_AGENT_LABEL);
  // A live token or OAuth consent: the agent pages and tabs are relevant from then on.
  const connected = actor.via === "ui" && agentConnections(db, actor).length > 0;
  return { ...tableLooks(db, actor), sleeve_designs: sleeveLibrary(db, actor), deck_layout: deckLayout(db, actor), has_agent: connected, has_agent_activity: written, has_memories: memories, sidebar_collapsed: getSetting(db, actor, "sidebar_collapsed") === "true" };
}

/** Desktop navigation only (§11); absent keys default to expanded. */
export function setSidebarCollapsed(db: Database, actor: Actor, value: unknown): void {
  requireUi(actor, "collapse the sidebar");
  if (typeof value !== "boolean") throw new ServiceError("Sidebar collapsed must be a boolean");
  setSetting(db, actor, "sidebar_collapsed", String(value));
}

const tableChoices = z.object({
  mat: z.union([z.enum(["Classic", "Charcoal", "Navy", "Wine", "Plum", "Walnut"]), z.string().uuid()]),
  intensity: z.number().int().min(0).max(100),
  dice: z.enum(["Ivory", "Obsidian", "Amber", "Frost", "Jade", "Amethyst", "Bloodstone", "Celestial"]),
  sleeve: z.union([z.enum(["Multiverse", "Daybreak", "Eclipse", "Canopy", "Obsidian", "Aether", "Wildfire", "Plain"]), z.string().uuid(),
    z.object({ paint }).strict(), z.object({ design_id: z.string().uuid() }).strict()]),
});

function tableArt(db: Database, id: string) {
  const card = db.prepare("SELECT oracle_id, name, image_art_crop, artist FROM cards WHERE oracle_id=? AND retired=0").get(id) as CardArt | undefined;
  return card && creditedArt(card);
}

const deckChoices = tableChoices.partial().extend({ deck_id: z.number().int().positive() }).strict()
  .refine(look => (look.mat === undefined) === (look.intensity === undefined));
const tableInput = z.union([tableChoices.strict(), deckChoices]);
type Choices = Partial<z.infer<typeof tableChoices>>;
const deckKey = (id: number) => `table_look:${id}`;

// Persist catalog IDs only. Resolve each printing and credit again after a refresh.
function resolveChoices(db: Database, choices: Choices) {
  const resolve = (id: string, fallback: string) => id.includes("-") ? tableArt(db, id) ?? fallback : id;
  return {
    ...choices,
    ...(choices.mat && { mat: resolve(choices.mat, "Classic") }),
    ...(choices.sleeve && { sleeve: typeof choices.sleeve === "string" ? resolve(choices.sleeve, "Multiverse") : choices.sleeve }),
  };
}

function tableLooks(db: Database, actor: Actor) {
  requireUi(actor, "view table preferences");
  const stored = getSetting(db, actor, "table_look");
  const deck_looks: Record<number, ReturnType<typeof resolveChoices>> = {};
  const rows = db.prepare("SELECT key, value FROM user_settings WHERE user_id=? AND key GLOB 'table_look:*'")
    .all(actor.user_id) as { key: string; value: string }[];
  for (const { key, value } of rows)
    deck_looks[Number(key.slice("table_look:".length))] = resolveChoices(db, JSON.parse(value));
  return { table_look: stored ? resolveChoices(db, JSON.parse(stored)) : null, deck_looks };
}

export function forgetDeckLook(db: Database, actor: Actor, id: number) {
  db.prepare("DELETE FROM user_settings WHERE user_id=? AND key=?").run(actor.user_id, deckKey(id));
}

export function saveTableLook(db: Database, actor: Actor, body: Record<string, unknown>) {
  requireUi(actor, "personalize the table");
  const parsed = tableInput.safeParse(body);
  if (!parsed.success) throw new ServiceError("Choose a valid table finish and intensity");
  const input = parsed.data;
  return withTransaction(db, () => {
    if ("deck_id" in input) requireDeckOwner(db, actor, input.deck_id);
    const sleeve = input.sleeve;
    if (typeof sleeve === "object" && "design_id" in sleeve && !sleeveLibrary(db, actor).some(d => d.id === sleeve.design_id))
      throw new ServiceError("Choose a saved sleeve design");
    for (const choice of [input.mat, input.sleeve]) {
      if (typeof choice === "string" && choice.includes("-") && !tableArt(db, choice)) throw new ServiceError("Choose a card with credited art");
    }
    if ("deck_id" in input) {
      const { deck_id, ...choices } = input;
      if (Object.keys(choices).length) setSetting(db, actor, deckKey(deck_id), JSON.stringify(choices));
      else forgetDeckLook(db, actor, deck_id);
      return resolveChoices(db, choices);
    }
    setSetting(db, actor, "table_look", JSON.stringify(input));
    return resolveChoices(db, input);
  });
}
