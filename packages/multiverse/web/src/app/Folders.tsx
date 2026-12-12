import { createContext, lazy, Suspense, useContext, useMemo, useState, type ReactNode } from "react";
import { api, errorWords, type DeckLayout } from "../api/client.ts";
import { useQuery } from "../api/useQuery.ts";
import { groupDecks, moveDecks, type Folder } from "../domain/folders.ts";
import { Field, Select, useToast } from "../ui/index.ts";
import { FolderDialog, type FolderAction } from "./FolderDialog.tsx";

const NewDeckDialog = lazy(() => import("../features/decks/index.ts").then(m => ({ default: m.NewDeckDialog })));

const empty: DeckLayout = { revision: 0, loose: [], folders: [] };
const Context = createContext<ReturnType<typeof useLibrary> | null>(null);

function useLibrary(remote: DeckLayout | undefined, reload: () => void) {
  const decks = useQuery(api.listDecks, [], "decks");
  const { toast } = useToast();
  const [saved, setSaved] = useState<DeckLayout>();
  const [busy, setBusy] = useState(false);
  const [action, edit] = useState<FolderAction | { kind: "newDeck" } | null>(null);
  const layout = saved && saved.revision > (remote?.revision ?? 0) ? saved : remote ?? empty;
  const groups = useMemo(() => groupDecks(layout, decks.data ?? []), [layout, decks.data]);
  const byDeck = useMemo(() => new Map(layout.folders.flatMap(f => f.decks.map(id => [id, f] as const))), [layout]);
  const folderOf = (id: number) => byDeck.get(id);
  async function save(next: DeckLayout) {
    if (busy) return false;
    setBusy(true);
    try {
      setSaved(await api.saveDeckLayout(next));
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
  return { decks, groups, layout, folderOf, busy, save, move, reorder, action, edit };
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

export function FolderSelect({ id, value, onChange, filter = false }: {
  id?: string; value: string; onChange(value: string): void; filter?: boolean;
}) {
  const { layout } = useFolders();
  return <Select id={id} aria-label={filter ? "Filter by folder" : "Folder"} fitLabel={filter} filterActive={filter && value !== "*"}
    value={value} onChange={onChange} options={[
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

/** New decks and copies can be filed immediately, including forks of a filed deck. */
export function useDestination(initial = "") {
  const { layout, move } = useFolders();
  const [id, setId] = useState(initial);
  const target = layout.folders.some(f => f.id === id) ? id : "";
  return {
    field: layout.folders.length ? <Field label="Folder"><FolderSelect value={target} onChange={setId} /></Field> : null,
    file: async (deckId: number) => { if (target) await move([deckId], target); },
  };
}
