import { guestMode } from "../api/guest-mode.ts";
import { useIsPhone } from "./breakpoints.ts";
import { useId, useState, type FormEvent } from "react";
import { moveDecks, type Folder } from "../domain/folders.ts";
import { Button, Checkbox, ConfirmDialog, Dialog, ErrorLine, Field, Icon, Select, Stack, Text, TextField } from "../ui/index.ts";
import { FolderSelect, useFolders } from "./Folders.tsx";
import styles from "./Folders.module.css";

export type FolderAction =
  | { kind: "create"; deck?: number }
  | { kind: "manage" | "delete"; folder: Folder }
  | { kind: "move"; deck: number };

export function FolderDialog({ action }: { action: FolderAction }) {
  const phone = useIsPhone();
  const { decks, groups, layout, folderOf, busy, edit, save, move } = useFolders();
  const folder = "folder" in action ? action.folder : undefined;
  const deckId = "deck" in action ? action.deck : undefined;
  const deck = decks.data?.find(d => d.id === deckId);
  const [name, setName] = useState(folder?.name ?? "");
  const [target, setTarget] = useState(deckId ? folderOf(deckId)?.id ?? "" : "");
  const source = deckId ? folderOf(deckId)?.id ?? "" : "";
  const positions = groups.find(g => (g.folder?.id ?? "") === target)?.rows ?? [];
  const original = source === target ? positions.findIndex(row => row.deck.id === deckId) : -1;
  const [position, setPosition] = useState<number | null>(null);
  const others = positions.filter(row => row.deck.id !== deckId);
  const index = Math.min(position ?? (original < 0 ? others.length : original), others.length);
  const [selected, setSelected] = useState(() => new Set(folder?.decks ?? (deckId ? [deckId] : [])));
  const [query, setQuery] = useState("");
  const [revision] = useState(layout.revision);
  const form = useId();
  const close = () => edit(null);
  const stale = revision !== layout.revision;
  const moving = action.kind === "move";
  const duplicate = [...layout.folders.filter(f => f.id !== folder?.id).map(f => f.name), "Unfiled", "All folders"]
    .some(n => n.toLowerCase().normalize() === name.trim().toLowerCase().normalize());
  const matches = (decks.data ?? []).filter(d => [d.name, ...d.commanders, folderOf(d.id)?.name ?? ""]
    .some(text => text.toLowerCase().includes(query.trim().toLowerCase())));
  const conflict = stale && <ErrorLine>Your folders changed. Close and reopen to see the latest order.</ErrorLine>;

  if (action.kind === "delete" && stale) return <Dialog title="Folder changed" onClose={close}>{conflict}</Dialog>;
  if (action.kind === "delete") return <ConfirmDialog sheet={phone} title={`Delete “${action.folder.name}”?`} tone="danger"
    confirmLabel="Delete folder" cancelLabel="Keep folder" onClose={close} busy={busy}
    onConfirm={async () => {
      const next = moveDecks(layout, action.folder.decks, "");
      if (await save({ ...next, folders: next.folders.filter(f => f.id !== action.folder.id) })) close();
    }}>
    All decks in this folder will move to Unfiled. Their contents and sharing settings stay the same.
  </ConfirmDialog>;

  const disabled = busy || stale || (moving ? !deck || original === index : !name.trim() || duplicate);
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (disabled) return;
    if (moving) {
      if (await move([deckId!], target, others[index]?.deck.id)) close();
      return;
    }
    const id = folder?.id ?? crypto.randomUUID();
    let next = folder ? layout : { ...layout, folders: [...layout.folders, { id, name, collapsed: false, decks: [] }] };
    const removed = folder?.decks.filter(key => !selected.has(key)) ?? [];
    if (removed.length) next = moveDecks(next, removed, "");
    const added = [...selected].filter(key => folderOf(key)?.id !== id);
    if (added.length) next = moveDecks(next, added, id);
    if (await save({ ...next, folders: next.folders.map(f => f.id === id ? { ...f, name: name.trim() } : f) })) close();
  }
  return <Dialog placement={phone ? "sheet" : "center"} title={moving ? "Move deck" : folder ? "Manage folder" : "New folder"} busy={busy}
    onClose={close} footer={<>
      <Button size={phone ? "touch" : "md"} variant="ghost" onClick={close} disabled={busy}>Cancel</Button>
      <Button size={phone ? "touch" : "md"} form={form} type="submit" variant="primary" disabled={disabled}>
        {moving ? "Move deck" : folder ? "Save changes" : "Create folder"}
      </Button>
    </>}>
    <form id={form} onSubmit={submit}>
      <Stack gap={5}>
        {conflict}
        {moving ? <>
          <strong>{deck?.name}</strong>
          <Field label="Folder">
            <FolderSelect value={target} onChange={value => { setTarget(value); setPosition(null); }} />
          </Field>
          {others.length > 0 && <Field label="Position">
            <Select value={String(index)} onChange={value => setPosition(Number(value))}
              options={[...others.map(({ deck }, i) => ({ value: String(i), label: `Before ${deck.name}` })),
                { value: String(others.length), label: "Last" }]} />
          </Field>}
          <Button icon={<Icon name="plus" />} variant="ghost" onClick={() => edit({ kind: "create", deck: deckId })}>New folder</Button>
        </> : <>
          <Field label="Folder name" hint={guestMode ? "Folders are saved in this browser." : "Only you can see your folders."}>
            <TextField data-autofocus required maxLength={60} value={name} onChange={e => setName(e.target.value)} />
          </Field>
          {duplicate && <ErrorLine>That name is already in use.</ErrorLine>}
          {!!decks.data?.length && <>
            <TextField type="search" aria-label="Find decks to file" placeholder="Search decks, commanders or folders" value={query} onChange={e => setQuery(e.target.value)} />
            <Text tone="muted" size="sm">{selected.size} selected. Selected decks move here.{folder && " Deselect a deck to move it to Unfiled."}</Text>
            <div className={styles.choices}>
              {matches.map(d => <Checkbox key={d.id} checked={selected.has(d.id)}
                label={<>{d.name} {folderOf(d.id) && <Text tone="faint" size="sm">{folderOf(d.id)?.name}</Text>}</>}
                onChange={on => {
                  const next = new Set(selected);
                  if (on) next.add(d.id); else next.delete(d.id);
                  setSelected(next);
                }} />)}
              {!matches.length && <Text tone="muted">No decks match</Text>}
            </div>
          </>}
        </>}
      </Stack>
    </form>
  </Dialog>;
}
