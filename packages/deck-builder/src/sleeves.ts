import { z } from "zod";
import { requireUi, type Actor } from "./actor.ts";
import { getSetting, setSetting, withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";
import type { Database } from "./sqlite.ts";

const color = z.string().regex(/^#[0-9a-f]{6}$/i);
export const paint = z.object({
  fill: z.enum(["Solid", "Linear", "Radial"]),
  colors: z.array(color).min(1).max(3),
  angle: z.number().min(0).max(360),
}).strict().refine(p => p.fill === "Solid" ? p.colors.length === 1 : p.colors.length >= 2);

const transform = z.object({
  x: z.number().min(-4000).max(4000), y: z.number().min(-4000).max(4000),
  size: z.number().min(1).max(600), rotation: z.number().min(-180).max(180),
  mirror: z.boolean(), opacity: z.number().min(0).max(100), hidden: z.boolean(), locked: z.boolean(),
});
const element = transform.extend({
  kind: z.enum(["Moth", "Crescent", "Pine", "Sun", "Blade", "Flame", "Lotus", "Gem", "Star", "Peak", "Eye", "Crown",
    "Circle", "Square", "Triangle", "Diamond", "Hexagon", "Spark", "Oval", "Rectangle", "Pentagon", "Octagon", "Heart", "Shield",
    "Line", "Dashed line", "Dotted line", "Double line", "Arc", "Wave", "Zigzag", "Corner",
    "Arrow", "Double arrow", "Chevron", "Double chevron", "Curved arrow", "Turn arrow", "Fork", "Feathered arrow",
    "Filigree", "Orbit", "Halo", "Arch", "Stars", "Mountains", "Forest", "Text"]),
  stroke: z.number().min(1).max(24).optional(),
  paint, text: z.string().max(24).optional(), font: z.enum(["Georgia", "Arial", "Courier New"]).optional(),
}).strict();
const group = transform.extend({ kind: z.literal("Group"), children: z.array(element).min(2).max(40) }).strict();
const design = z.object({
  id: z.string().uuid(), name: z.string().trim().min(1).max(40), background: paint,
  layers: z.array(z.union([element, group])).max(40),
}).strict().refine(d => d.layers.reduce((n, l) => n + (l.kind === "Group" ? l.children.length : 1), 0) <= 40);
type Design = z.infer<typeof design>;

export function sleeveLibrary(db: Database, actor: Actor): Design[] {
  requireUi(actor, "view sleeve designs");
  return JSON.parse(getSetting(db, actor, "sleeves") ?? "[]");
}

// Assignments reference immutable designs. A remix must have its own ID even
// when the original is only used as the default or opened in another tab.
export function changeSleeves(db: Database, actor: Actor, body: Record<string, unknown>) {
  requireUi(actor, "manage sleeve designs");
  const parsed = z.union([design, z.object({ remove: z.string().uuid() }).strict()]).safeParse(body);
  if (!parsed.success) throw new ServiceError("Invalid sleeve design");
  const item = parsed.data;
  return withTransaction(db, () => {
    const library = sleeveLibrary(db, actor);
    if ("remove" in item) {
      const used = db.prepare(`SELECT 1 FROM user_settings WHERE user_id=?
        AND (key='table_look' OR key GLOB 'table_look:*') AND json_extract(value, '$.sleeve.design_id')=? LIMIT 1`)
        .get(actor.user_id, item.remove);
      if (used) throw new ServiceError("Choose another sleeve wherever this design is in use first.", 409);
      setSetting(db, actor, "sleeves", JSON.stringify(library.filter(d => d.id !== item.remove)));
    } else {
      if (library.some(d => d.id === item.id)) throw new ServiceError("Save a new copy of this design.", 409);
      if (library.length >= 100) throw new ServiceError("Remove an unused design before saving another.");
      setSetting(db, actor, "sleeves", JSON.stringify([item, ...library]));
    }
    return { ok: true };
  });
}
