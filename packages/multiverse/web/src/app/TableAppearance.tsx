import type { ReactNode } from "react";
import { defaultLook, dieFinishes, felts, sleeveNames, TableLookContext, type TableLook } from "@multiverse/game-ui";
import { creditedArt } from "../domain/art.ts";
import { usePreferences } from "./Preferences.tsx";

// Preserve absent choices so a deck keeps following later changes to the defaults.
function choices(saved: ReturnType<typeof usePreferences>["tableLook"]): Partial<TableLook> {
  if (!saved) return {};
  const { mat, intensity, dice, sleeve } = saved;
  const look: Partial<TableLook> = {};
  if (mat !== undefined && intensity !== undefined) {
    look.mat = typeof mat === "string" ? Object.hasOwn(felts, mat) ? mat as keyof typeof felts : defaultLook.mat
      : creditedArt([mat])[0] ?? defaultLook.mat;
    look.intensity = intensity;
  }
  if (dice !== undefined) look.dice = dieFinishes.find(name => name === dice) ?? defaultLook.dice;
  if (sleeve !== undefined) look.sleeve = typeof sleeve === "string" ? sleeveNames.find(name => name === sleeve) ?? defaultLook.sleeve
    : creditedArt([sleeve])[0] ?? defaultLook.sleeve;
  return look;
}

export function useTableOverrides(deckId?: number): Partial<TableLook> {
  const { deckLooks } = usePreferences();
  return choices(deckId === undefined ? undefined : deckLooks[deckId]);
}

export function resolveTableLook(defaults?: Partial<TableLook>, overrides?: Partial<TableLook>): TableLook {
  return { ...defaultLook, ...defaults, ...overrides };
}

export function useTableLook(deckId?: number): TableLook {
  const { tableLook } = usePreferences();
  const overrides = useTableOverrides(deckId);
  return resolveTableLook(choices(tableLook), overrides);
}

export function TableAppearance({ children, deckId, own = true }: { children: ReactNode; deckId?: number; own?: boolean }) {
  const look = useTableLook(deckId);
  return <TableLookContext.Provider value={own ? look : defaultLook}>{children}</TableLookContext.Provider>;
}
