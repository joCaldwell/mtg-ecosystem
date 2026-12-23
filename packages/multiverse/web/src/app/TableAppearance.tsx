import type { ReactNode } from "react";
import { defaultLook, dieFinishes, felts, sleeveNames, TableLookContext, type TableLook } from "@multiverse/game-ui";
import { creditedArt } from "../domain/art.ts";
import { usePreferences } from "./Preferences.tsx";

export function useTableLook(): TableLook {
  const { tableLook } = usePreferences();
  if (!tableLook) return defaultLook;
  const { mat, intensity, dice, sleeve } = tableLook;
  return {
    mat: typeof mat === "string" ? Object.hasOwn(felts, mat) ? mat as keyof typeof felts : defaultLook.mat
      : creditedArt([mat])[0] ?? defaultLook.mat,
    intensity,
    dice: dieFinishes.find(name => name === dice) ?? defaultLook.dice,
    sleeve: typeof sleeve === "string" ? sleeveNames.find(name => name === sleeve) ?? defaultLook.sleeve
      : creditedArt([sleeve])[0] ?? defaultLook.sleeve,
  };
}

export function TableAppearance({ children, own = true }: { children: ReactNode; own?: boolean }) {
  const look = useTableLook();
  return <TableLookContext.Provider value={own ? look : defaultLook}>{children}</TableLookContext.Provider>;
}
