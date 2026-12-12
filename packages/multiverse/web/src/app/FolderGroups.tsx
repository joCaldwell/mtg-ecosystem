import { Fragment, type DragEvent, type ReactNode } from "react";
import { DECK_CATEGORY_LABELS } from "../domain/deckCategory.ts";
import type { DeckRow, Folder } from "../domain/folders.ts";
import { Button, Icon, Menu } from "../ui/index.ts";
import { useInbox } from "./Inbox.tsx";
import { useFolders } from "./Folders.tsx";
import styles from "./Folders.module.css";

const deckType = "application/x-multiverse-deck";
const folderType = "application/x-multiverse-folder";

function dragOver(event: DragEvent, folder = false) {
  if (!event.dataTransfer.types.includes(deckType) && !(folder && event.dataTransfer.types.includes(folderType))) return;
  event.preventDefault();
  event.dataTransfer.dropEffect = "move";
  event.currentTarget.setAttribute("data-folder-drop", "");
}
function clear(event: DragEvent) {
  event.currentTarget.removeAttribute("data-folder-drop");
}

/** Share drag targets between the navigation links and both deck card layouts. */
export function useDeckDrag() {
  const { move, groups, folderOf, busy, layout } = useFolders();
  if (layout.grouping !== "folders") return () => ({ draggable: false });
  return (id: number) => ({
    draggable: !busy,
    onDragStart(event: DragEvent) {
      event.dataTransfer.clearData();
      event.dataTransfer.setData(deckType, String(id));
      event.dataTransfer.effectAllowed = "move";
    },
    onDragOver(event: DragEvent) { dragOver(event); },
    onDragLeave: clear,
    onDrop(event: DragEvent) {
      clear(event);
      event.preventDefault();
      const from = Number(event.dataTransfer.getData(deckType));
      if (!from || from === id) return;
      const target = folderOf(id)?.id ?? "";
      const rows = groups.find(group => (group.folder?.id ?? "") === target)!.rows;
      const start = rows.findIndex(row => row.deck.id === from);
      const end = rows.findIndex(row => row.deck.id === id);
      void move([from], target, start >= 0 && start < end ? rows[end + 1]?.deck.id : id);
    },
  });
}

function Heading({ folder, category, count, expanded, filtered, rail, active, waiting }: {
  folder?: Folder; category?: DeckRow["deck"]["category"]; count: number; expanded: boolean; filtered: boolean; rail: boolean; active: boolean; waiting: number;
}) {
  const { layout, busy, edit, move, reorder, save } = useFolders();
  const index = folder ? layout.folders.findIndex(f => f.id === folder.id) : layout.folders.length;
  const name = category ? DECK_CATEGORY_LABELS[category] : folder?.name ?? "Unfiled";
  const toggle = () => category ? save({ ...layout, collapsed_lifecycles: expanded
    ? [...layout.collapsed_lifecycles, category] : layout.collapsed_lifecycles.filter(c => c !== category) })
    : save({ ...layout, folders: layout.folders.map(f => f.id === folder?.id ? { ...f, collapsed: expanded } : f) });
  const title = <>
    {(folder || category) && <Icon name={category ?? "folder"} size={rail ? 15 : 18} />}
    <span>{name}</span>
    <small>{count}<span className="visually-hidden"> {count === 1 ? "deck" : "decks"}</span></small>
    {waiting > 0 && <strong>{waiting}<span className="visually-hidden"> waiting</span></strong>}
  </>;
  return <div className={styles.heading} data-active={active || undefined}
    draggable={!!folder && !busy}
    onDragStart={event => {
      if (!folder) return;
      event.dataTransfer.setData(folderType, folder.id);
      event.dataTransfer.effectAllowed = "move";
    }}
    onDragOver={category ? undefined : event => dragOver(event, true)} onDragLeave={clear}
    onDrop={category ? undefined : event => {
      event.preventDefault();
      clear(event);
      const id = Number(event.dataTransfer.getData(deckType));
      const source = layout.folders.find(f => f.id === event.dataTransfer.getData(folderType));
      if (id) void move([id], folder?.id ?? "");
      else if (source && source !== folder) void reorder(source, index);
    }}>
    {(folder || category) && !filtered ? <button type="button" className={styles.label} aria-expanded={expanded}
      title={name} disabled={busy} onClick={toggle}>{title}<Icon name="chevronDown" size={12} /></button>
      : <div className={styles.label}>{title}</div>}
    {folder && <Menu label={`Actions for folder ${folder.name}`} icon="more" size="sm" align="end" items={[
      { id: "manage", label: "Manage folder", onSelect: () => edit({ kind: "manage", folder }) },
      { id: "up", label: "Move up", disabled: busy || !index, onSelect: () => void reorder(folder, index - 1) },
      { id: "down", label: "Move down", disabled: busy || index === layout.folders.length - 1, onSelect: () => void reorder(folder, index + 1) },
      { id: "delete", label: "Delete folder", separated: true, tone: "cut", onSelect: () => edit({ kind: "delete", folder }) },
    ]} />}
  </div>;
}

/** A search reveals matching rows without rewriting saved disclosure states. */
export function FolderGroups({ rows, children, rail = false, collapsed = false, filtered = false, current }: {
  rows: DeckRow[]; children(rows: DeckRow[]): ReactNode; rail?: boolean; collapsed?: boolean; filtered?: boolean; current?: number | null;
}) {
  const { visibleGroups, layout, edit } = useFolders();
  const { deckWaiting } = useInbox();
  if (collapsed || layout.grouping === "none" || (layout.grouping === "folders" && !layout.folders.length)) return <>{children(rows)}</>;
  const visible = new Set(rows.map(row => row.deck.id));
  return <div className={rail ? styles.rail : styles.library}>
    {visibleGroups.map(({ folder, category, rows: all }) => {
      const members = all.filter(row => visible.has(row.deck.id));
      if (filtered && !members.length) return null;
      const expanded = filtered || !(category ? layout.collapsed_lifecycles.includes(category) : folder?.collapsed);
      const active = !expanded && members.some(row => row.deck.id === current);
      const waiting = rail && !expanded ? members.reduce((n, { deck }) => n + (deckWaiting?.get(deck.id) ?? 0), 0) : 0;
      return <Fragment key={category ?? folder?.id ?? ""}>
        <Heading {...{ folder, category, expanded, filtered, rail, active, waiting }} count={members.length} />
        {expanded && (members.length ? children(members) : !rail && folder ?
          <Button variant="ghost" size="sm" icon={<Icon name="plus" />} onClick={() => edit({ kind: "manage", folder })}>Add decks</Button> : null)}
      </Fragment>;
    })}
  </div>;
}
