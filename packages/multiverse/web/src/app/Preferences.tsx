import { FolderProvider } from "./Folders.tsx";
import { createContext, useContext, useState, useEffect, type ReactNode } from "react";
import { api, errorWords, type SleeveDesign } from "../api/client.ts";
import { followGuestTabs, guestTableLooks, saveGuestTableLook } from "../api/guest-client.ts";
import type { SavedLook } from "../api/guest-library.ts";
import { applyLocalChanges } from "../api/live.tsx";
import { useQuery } from "../api/useQuery.ts";
import { useToast } from "../ui/index.ts";

async function saveAccountTableLook(look: SavedLook, deckId?: number) {
  const { mat, sleeve } = look;
  await api.saveTableLook({ ...look, deck_id: deckId,
    mat: typeof mat === "string" ? mat : mat?.oracle_id,
    sleeve: typeof sleeve === "object" && "oracle_id" in sleeve ? sleeve.oracle_id : sleeve });
}

const defaults = {
  hasAgent: false, hasAgentActivity: false, hasMemories: false,
  sidebarCollapsed: false, sidebarBusy: false,
  setSidebarCollapsed: (_collapsed: boolean) => {},
  // A successful read with no customization returns null. Until then, don't edit defaults.
  tableLook: undefined as Awaited<ReturnType<typeof api.getPreferences>>["table_look"] | undefined,
  sleeveDesigns: [] as SleeveDesign[],
  deckLooks: {} as Awaited<ReturnType<typeof api.getPreferences>>["deck_looks"],
  preferencesError: null as string | null,
  reloadPreferences: () => {},
  saveTableLook: saveAccountTableLook,
  loaded: false,
};
const Context = createContext(defaults);

export function GuestPreferencesProvider({ children, playtest }: { children: ReactNode; playtest?: boolean }) {
  const looks = useQuery(guestTableLooks, [], "preferences");
  // An open playtest already follows the same browser channel.
  useEffect(() => { if (!playtest) return followGuestTabs(applyLocalChanges); }, [playtest]);
  return <Context.Provider value={{
    ...defaults, ...looks.data, saveTableLook: saveGuestTableLook,
    preferencesError: looks.error, reloadPreferences: looks.reload,
  }}>{children}</Context.Provider>;
}

export function PreferencesProvider({ children }: { children: ReactNode }) {
  const { toast } = useToast();
  const [sidebarSaved, setSidebarSaved] = useState<boolean | null>(null);
  const [sidebarBusy, setSidebarBusy] = useState(false);
  const settings = useQuery(() => api.getPreferences(), [], "preferences");
  useEffect(() => setSidebarSaved(null), [settings.data]);
  async function setSidebarCollapsed(collapsed: boolean) {
    if (sidebarBusy) return;
    setSidebarBusy(true);
    try {
      const result = await api.updateSettings({ sidebar_collapsed: collapsed });
      setSidebarSaved(result.sidebar_collapsed);
    } catch (e) {
      toast(`Couldn't save the sidebar setting. ${errorWords(e)}`, { tone: "error" });
    } finally { setSidebarBusy(false); }
  }
  return <Context.Provider value={{
    sleeveDesigns: settings.data?.sleeve_designs ?? [],
    saveTableLook: saveAccountTableLook, tableLook: settings.data?.table_look, deckLooks: settings.data?.deck_looks ?? {},
    preferencesError: settings.error, reloadPreferences: settings.reload,
    sidebarCollapsed: sidebarSaved ?? settings.data?.sidebar_collapsed ?? false, sidebarBusy, setSidebarCollapsed,
    hasAgent: settings.data?.has_agent ?? false, hasAgentActivity: settings.data?.has_agent_activity ?? false, hasMemories: settings.data?.has_memories ?? false,
    loaded: sidebarSaved !== null || settings.data !== null || settings.error !== null,
  }}>
    <FolderProvider layout={settings.data?.deck_layout} reload={settings.reload}>{children}</FolderProvider>
  </Context.Provider>;
}
export function usePreferences() { return useContext(Context); }
/** Both voices live together so copy reviews can assess the same state. */
export function useVoice() { const { hasAgentActivity } = usePreferences(); return (first: string, connected: string) => hasAgentActivity ? connected : first; }
