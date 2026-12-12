import { z } from "zod";
import { requireUi, type Actor } from "./actor.ts";
import { getSetting, normalizeName, setSetting, withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";
import type { Database } from "./sqlite.ts";

const ids = z.array(z.number().int().positive());
const layout = z.object({
  revision: z.number().int().nonnegative(),
  folders: z.array(z.object({
    id: z.string().uuid(), name: z.string().trim().min(1).max(60), collapsed: z.boolean(), decks: ids,
  })),
  loose: ids,
  grouping: z.enum(["lifecycle", "folders", "none"]),
  collapsed_lifecycles: z.array(z.enum(["paper", "theorycrafted", "archived"])),
  created_folder: z.boolean(),
});
type Layout = z.infer<typeof layout>;

// Unlisted decks (including newly created decks) follow the manual order at the root.
export function deckLayout(db: Database, actor: Actor): Layout {
  requireUi(actor, "view deck folders");
  const value = getSetting(db, actor, "deck_layout");
  const saved = value ? JSON.parse(value) : { revision: 0, folders: [], loose: [] };
  const filed = saved.folders.length > 0;
  return { grouping: filed ? "folders" : "lifecycle", collapsed_lifecycles: ["archived"], created_folder: filed, ...saved };
}

export function saveDeckLayout(db: Database, actor: Actor, input: unknown): Layout {
  requireUi(actor, "organize decks");
  const parsed = layout.safeParse(input);
  if (!parsed.success) throw new ServiceError("Choose a folder name of 1 to 60 characters and valid decks.");
  const next = parsed.data;
  const names = new Set(next.folders.map(f => normalizeName(f.name)));
  if (names.size !== next.folders.length || names.has("unfiled") || names.has("all folders"))
    throw new ServiceError("Choose a different folder name.");
  if (new Set(next.folders.map(f => f.id)).size !== next.folders.length)
    throw new ServiceError("Duplicate folder.");
  return withTransaction(db, () => {
    if (deckLayout(db, actor).revision !== next.revision)
      throw new ServiceError("Your folders changed elsewhere. Try again.", 409);
    const owned = new Set((db.prepare("SELECT id FROM decks WHERE user_id=?").all(actor.user_id) as { id: number }[]).map(row => row.id));
    for (const id of [...next.loose, ...next.folders.flatMap(f => f.decks)]) {
      if (!owned.delete(id)) throw new ServiceError("A deck is unavailable or listed twice.", 409);
    }
    next.revision++;
    setSetting(db, actor, "deck_layout", JSON.stringify(next));
    return next;
  });
}

// A deck deletion can also originate outside the UI. Remove its pointer atomically.
export function forgetFiledDeck(db: Database, actor: Actor, id: number) {
  const value = getSetting(db, actor, "deck_layout");
  if (!value) return;
  const saved: Layout = JSON.parse(value);
  for (const list of [saved.loose, ...saved.folders.map(f => f.decks)]) {
    const index = list.indexOf(id);
    if (index < 0) continue;
    list.splice(index, 1);
    saved.revision++;
    setSetting(db, actor, "deck_layout", JSON.stringify(saved));
    return;
  }
}
