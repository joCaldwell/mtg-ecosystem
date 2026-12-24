import { guestMode } from "../api/guest-mode.ts";
import { createContext, lazy, Suspense, useContext, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, errorWords, type DeckLayout } from "../api/client.ts";
import { useQuery } from "../api/useQuery.ts";
import { familyOrder } from "../domain/familyOrder.ts";
import { displayGroups, groupDecks, moveDecks, type Folder } from "../domain/folders.ts";
import { Field, Menu, Select, useToast } from "../ui/index.ts";
import { FolderDialog, type FolderAction } from "./FolderDialog.tsx";

const NewDeckDialog = lazy(() => import("../features/decks/index.ts").then(m => ({ default: m.NewDeckDialog })));

const empty: DeckLayout = { revision: 0, loose: [], folders: [], grouping: "lifecycle", collapsed_lifecycles: ["archived"], created_folder: false };
const Context = createContext<ReturnType<typeof useLibrary> | null>(null);

function useLibrary(remote: DeckLayout | undefined, reload: () => void) {
  const decks = useQuery(api.listDecks, [], "decks");
  useLayoutEffect(() => {
    if (!guestMode) return;
    window.addEventListener("guest-library", decks.reload);
    return () => window.removeEventListener("guest-library", decks.reload);
  }, [decks.reload]);
  const { toast } = useToast();
  const [saved, setSaved] = useState<DeckLayout>();
  const [busy, setBusy] = useState(false);
  const [action, edit] = useState<FolderAction | { kind: "newDeck" } | null>(null);
  const layout = saved && saved.revision > (remote?.revision ?? 0) ? saved : remote ?? empty;
  const rows = useMemo(() => familyOrder(decks.data ?? []), [decks.data]);
  const groups = useMemo(() => groupDecks(layout, rows), [layout, rows]);
  const visibleGroups = useMemo(() => displayGroups(layout, rows, groups), [layout, rows, groups]);
  const byDeck = useMemo(() => new Map(layout.folders.flatMap(f => f.decks.map(id => [id, f] as const))), [layout]);
  const folderOf = (id: number) => byDeck.get(id);
  // Undo only the view change, even if another edit has advanced the revision.
  const undo = useRef<(previous: DeckLayout["grouping"]) => void>(() => {});
  useLayoutEffect(() => {
    undo.current = previous => {
      if (layout.grouping === "folders") void save({ ...layout, grouping: previous });
    };
  });
  async function save(next: DeckLayout) {
    if (busy) return false;
    setBusy(true);
    try {
      const first = !layout.created_folder && next.folders.length > 0;
      setSaved(await api.saveDeckLayout(first ? { ...next, created_folder: true, grouping: "folders" } : next));
      if (first && layout.grouping !== "folders") toast("Now grouping decks by folder.", {
        action: { label: "Undo", onAction: () => undo.current(layout.grouping) },
      });
      return true;
    } catch (err) {
      toast(errorWords(err), { tone: "error" });
      reload();
      decks.reload();
      return false;
    } finally { setBusy(false); }
  }
  function move(ids: number[], target: string, before?: number) {
    // Include implicitly ordered decks when positioning a deck at the root.
    const loose = target ? layout.loose : groups.at(-1)!.rows.map(row => row.deck.id);
    return save(moveDecks({ ...layout, loose }, ids, target, before));
  }
  function reorder(folder: Folder, index: number) {
    const folders = layout.folders.filter(f => f.id !== folder.id);
    folders.splice(index, 0, folder);
    return save({ ...layout, folders });
  }
  return { decks, groups, visibleGroups, layout, folderOf, busy, save, move, reorder, action, edit };
}

export function FolderProvider({ children, layout, reload }: { children: ReactNode; layout?: DeckLayout; reload: () => void }) {
  const library = useLibrary(layout, reload);
  return <Context.Provider value={library}>
    {children}
    {library.action?.kind === "newDeck"
      ? <Suspense fallback={null}><NewDeckDialog onClose={() => library.edit(null)} /></Suspense>
      : library.action && <FolderDialog key={library.action.kind} action={library.action} />}
  </Context.Provider>;
}

export function useFolders() {
  const library = useContext(Context);
  if (!library) throw new Error("Deck folders require a signed-in library");
  return library;
}

export function FolderSelect({ id, value, onChange, filter = false, disabled }: {
  id?: string; value: string; onChange(value: string): void; filter?: boolean; disabled?: boolean;
}) {
  const { layout } = useFolders();
  return <Select id={id} aria-label={filter ? "Filter by folder" : "Folder"} fitLabel={filter} filterActive={filter && value !== "*"}
    value={value} disabled={disabled} onChange={onChange} options={[
      ...(filter ? [{ value: "*", label: "All folders" }] : []),
      ...layout.folders.map(f => ({ value: f.id, label: f.name })),
      { value: "", label: "Unfiled" },
    ]} />;
}

export function useFolderFilter() {
  const { layout, folderOf } = useFolders();
  const [selected, setSelected] = useState("*");
  const value = layout.folders.length && (!selected || layout.folders.some(f => f.id === selected)) ? selected : "*";
  return {
    active: value !== "*", value, reset: () => setSelected("*"),
    control: layout.folders.length ? <FolderSelect filter value={value} onChange={setSelected} /> : null,
    matches: (id: number) => value === "*" || (folderOf(id)?.id ?? "") === value,
    name: (id: number) => folderOf(id)?.name ?? (layout.folders.length ? "Unfiled" : ""),
  };
}

export const UNFILED_NOTICE = "The deck couldn't be filed, so it's under Unfiled.";

/** New decks and copies can be filed immediately, including forks of a filed deck. */
export function useDestination(initial = "", disabled = false) {
  const { layout, move } = useFolders();
  const { toast } = useToast();
  const [id, setId] = useState(initial);
  const target = layout.folders.some(f => f.id === id) ? id : "";
  const tryFile = async (deckId: number) => !target || await move([deckId], target);
  return {
    field: layout.folders.length ? <Field label="Folder"><FolderSelect value={target} disabled={disabled} onChange={setId} /></Field> : null,
    /** For imports, which include the filing result in their own notice. */
    tryFile,
    async file(deckId: number) {
      if (!await tryFile(deckId)) toast(UNFILED_NOTICE, { tone: "error" });
    },
  };
}

const groupingNames = { lifecycle: "Lifecycle", folders: "Folders", none: "None" };

export function GroupControl({ rail = false }: { rail?: boolean }) {
  const { layout, save, busy } = useFolders();
  const items = (Object.keys(groupingNames) as DeckLayout["grouping"][]).map(grouping => ({
    id: grouping, label: groupingNames[grouping], checked: grouping === layout.grouping, disabled: busy,
    onSelect: () => { if (grouping !== layout.grouping) void save({ ...layout, grouping }); },
  }));
  return rail ? <Menu label="Group decks by" icon="group" size="sm" items={items} />
    : <Menu variant="ghost" label={`Group by: ${groupingNames[layout.grouping]}`} items={items} />;
}
