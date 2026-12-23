import { type ReactNode, useState } from "react";
import { defaultLook, dieFinishes, felts, sleeveNames, TableLookContext, type TableLook as SharedLook } from "@multiverse/game-ui";
import { sleevePrint } from "../mtg/SleevePrint.tsx";
import type { SleeveChoice, SleeveDesign } from "../api/client.ts";
import { creditedArt } from "../domain/art.ts";
import { usePreferences } from "./Preferences.tsx";

type Printed = Extract<SharedLook["sleeve"], { print: ReactNode }>;
export type TableLook = Omit<SharedLook, "sleeve"> & {
  sleeve: Exclude<SharedLook["sleeve"], Printed> | (Printed & { choice: SleeveChoice });
};

export function printedSleeve(source: SleeveDesign | SleeveDesign["background"]) {
  if ("id" in source) return { name: source.name, choice: { design_id: source.id }, print: sleevePrint(source) };
  return { name: source.fill === "Solid" ? "Solid" : source.fill + " gradient", choice: { paint: source },
    print: sleevePrint({ background: source, layers: [] }) };
}

// Preserve absent choices so a deck keeps following later changes to the defaults.
function choices(saved: ReturnType<typeof usePreferences>["tableLook"], designs: SleeveDesign[]): Partial<TableLook> {
  if (!saved) return {};
  const { mat, intensity, dice, sleeve } = saved;
  const look: Partial<TableLook> = {};
  if (mat !== undefined && intensity !== undefined) {
    look.mat = typeof mat === "string" ? Object.hasOwn(felts, mat) ? mat as keyof typeof felts : defaultLook.mat
      : creditedArt([mat])[0] ?? defaultLook.mat;
    look.intensity = intensity;
  }
  if (dice !== undefined) look.dice = dieFinishes.find(name => name === dice) ?? defaultLook.dice;
  if (typeof sleeve === "string") look.sleeve = sleeveNames.find(name => name === sleeve) ?? defaultLook.sleeve;
  else if (sleeve && "paint" in sleeve) look.sleeve = printedSleeve(sleeve.paint);
  else if (sleeve && "design_id" in sleeve) {
    const design = designs.find(d => d.id === sleeve.design_id);
    look.sleeve = design ? printedSleeve(design) : defaultLook.sleeve;
  } else if (sleeve) look.sleeve = creditedArt([sleeve])[0] ?? defaultLook.sleeve;
  return look;
}

export function useTableOverrides(deckId?: number): Partial<TableLook> {
  const { deckLooks, sleeveDesigns } = usePreferences();
  return choices(deckId === undefined ? undefined : deckLooks[deckId], sleeveDesigns);
}

export function resolveTableLook(defaults?: Partial<TableLook>, overrides?: Partial<TableLook>): TableLook {
  return { ...defaultLook, ...defaults, ...overrides };
}

export function useTableLook(deckId?: number): TableLook {
  const { tableLook, sleeveDesigns } = usePreferences();
  const overrides = useTableOverrides(deckId);
  return resolveTableLook(choices(tableLook, sleeveDesigns), overrides);
}

export function TableAppearance({ children, deckId, own = true }: { children: ReactNode; deckId?: number; own?: boolean }) {
  const look = useTableLook(deckId);
  // A library can show every unknown position at once. Serialize the active
  // print once per table and let all backs share the same image. Designs
  // are immutable, so the choice (design ID or paint) identifies the print.
  const custom = own && typeof look.sleeve === "object" && "choice" in look.sleeve ? look.sleeve : null;
  const key = custom && JSON.stringify(custom.choice);
  const [image, setImage] = useState<{ key: string; src: string }>();
  const ready = image?.key === key;
  const sleeve = custom ? {
    name: custom.name,
    print: ready && <img src={image.src} alt="" draggable={false}
      style={{ display: "block", width: "100%", height: "100%", borderRadius: "inherit" }} />,
  } : look.sleeve;
  return <TableLookContext.Provider value={own ? { ...look, sleeve } : defaultLook}>
    {key && !ready && <span hidden ref={node => {
      if (!node?.firstElementChild) return;
      const svg = new XMLSerializer().serializeToString(node.firstElementChild);
      setImage({ key, src: "data:image/svg+xml," + encodeURIComponent(svg) });
    }}>{custom.print}</span>}
    {children}
  </TableLookContext.Provider>;
}
