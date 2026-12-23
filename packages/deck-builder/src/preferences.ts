import { z } from "zod";
import { creditedArt, type CardArt } from "./art.ts";
import { deckLayout } from "./folders.ts";
// First-run voice (§11), scoped to the authenticated principal.
import type { Database } from "./sqlite.ts";
import { requireActor, requireUi, SAMPLE_AGENT_LABEL, type Actor } from "./actor.ts";

import { agentConnections } from "./agent-status.ts";
import { getSetting, setSetting } from "./db.ts";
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
  return { table_look: actor.via === "ui" ? tableLook(db, actor) : null, deck_layout: deckLayout(db, actor), has_agent: connected, has_agent_activity: written, has_memories: memories, sidebar_collapsed: getSetting(db, actor, "sidebar_collapsed") === "true" };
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
  sleeve: z.union([z.enum(["Multiverse", "Daybreak", "Eclipse", "Canopy", "Obsidian", "Aether", "Wildfire", "Plain"]), z.string().uuid()]),
});

function tableArt(db: Database, id: string) {
  const card = db.prepare("SELECT oracle_id, name, image_art_crop, artist FROM cards WHERE oracle_id=? AND retired=0").get(id) as CardArt | undefined;
  return card && creditedArt(card);
}

// Persist catalog IDs, never client-supplied image URLs or credits. A refresh can
// replace the printing or retire it, independently for the mat and sleeve.
function tableLook(db: Database, actor: Actor) {
  const stored = getSetting(db, actor, "table_look");
  if (!stored) return null;
  const { mat, intensity, dice, sleeve } = JSON.parse(stored) as z.infer<typeof tableChoices>;
  const resolve = (id: string, fallback: string) => id.includes("-") ? tableArt(db, id) ?? fallback : id;
  return { mat: resolve(mat, "Classic"), intensity, dice, sleeve: resolve(sleeve, "Multiverse") };
}

export function saveTableLook(db: Database, actor: Actor, body: Record<string, unknown>) {
  requireUi(actor, "personalize the table");
  const parsed = tableChoices.safeParse(body);
  if (!parsed.success) throw new ServiceError("Choose a valid table finish and intensity");
  for (const choice of [parsed.data.mat, parsed.data.sleeve]) {
    if (choice.includes("-") && !tableArt(db, choice)) throw new ServiceError("Choose a card with credited art");
  }
  setSetting(db, actor, "table_look", JSON.stringify(parsed.data));
  return tableLook(db, actor);
}
