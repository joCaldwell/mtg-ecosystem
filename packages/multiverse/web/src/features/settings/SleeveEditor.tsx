import { useRef, useState, type KeyboardEvent } from "react";
import { TableSleeve } from "@multiverse/game-ui";
import { api, errorWords, type SleeveDesign } from "../../api/client.ts";
import { guestMode } from "../../api/guest-mode.ts";
import { arrows, clamp, count, defaultStroke, dimensions, element, frames, group, lines, shapes, sizeRange, symbols, templates, title, turn, ungroup,
  type Design, type ElementLayer, type Layer, type Motif } from "../../domain/sleeve.ts";
import { motif, sleevePrint } from "../../mtg/SleevePrint.tsx";
import { Button, ConfirmDialog, Dialog, ErrorLine, Icon, IconButton, Segmented, Select, Tabs, TextField } from "../../ui/index.ts";
import { SleeveCanvas } from "./SleeveCanvas.tsx";
import { Slider, SleevePaint } from "./SleevePaint.tsx";
import styles from "./Sleeve.module.css";

type Snapshot = { design: Design; index: number };
type Props = {
  initial: Design; copy: boolean; deck?: string; close: () => void;
  saved: (design: SleeveDesign, assign: boolean) => void;
};

function Picture({ kind, stroke }: { kind: Motif; stroke?: number }) {
  const [w, h] = dimensions(kind);
  return <svg data-weight={stroke} viewBox={[-w * .54, -h * .54, w * 1.08, h * 1.08].join(" ")} aria-hidden="true"
    fill="currentColor" stroke="currentColor" strokeWidth="0">{motif(kind, stroke)}</svg>;
}

export function Preview({ design, deck }: { design: Design; deck?: boolean }) {
  return <TableSleeve deck={deck} sample={{ name: design.name, print: sleevePrint(design) }}/>;
}

export function HandPreview({ design, close }: { design: Design; close: () => void }) {
  return <Dialog title="In hand" onClose={close}>
    <div className={styles.fan}>{[0, 1, 2].map(i => <span key={i}><Preview design={design}/></span>)}</div>
  </Dialog>;
}

function Elements({ insert, full, choose }: { insert: (layer: ElementLayer) => void; full: boolean; choose: (d: Design) => void }) {
  const [all, show] = useState(false);
  const [tab, setTab] = useState("Shapes");
  function grid(name: string, kinds: readonly Motif[], outline = false) {
    return <div>
      <h3>{name}</h3>
      <div className={styles.motifs}>{kinds.map(kind => {
        const label = "Add " + kind + (outline ? " outline" : "");
        const item = element(kind);
        if (outline) item.stroke = defaultStroke;
        return <button key={kind} type="button" aria-label={label} title={label} disabled={full}
          onClick={() => insert(item)}><Picture kind={kind} stroke={item.stroke}/></button>;
      })}</div>
    </div>;
  }
  const template = (d: Design) => <button type="button" key={d.name} className={styles.template} onClick={() => { choose(d); show(false); }}>
    <span><Preview design={d}/></span>{d.name}
  </button>;
  return <>
    <div className={styles.pair}>
      <Button size="sm" onClick={() => show(true)}>Templates</Button>
      <Button size="sm" disabled={full} icon={<Icon name="plus"/>} onClick={() => insert(element("Text"))}>Add text</Button>
    </div>
    <Tabs className={styles.categories} aria-label="Elements" value={tab} onChange={setTab}
      tabs={["Shapes", "Lines", "Art"].map(id => ({ id, label: id }))}/>
    {tab === "Shapes" && <>{grid("Filled", shapes)}{grid("Outlines", shapes, true)}</>}
    {tab === "Lines" && <>{grid("Lines", lines)}{grid("Arrows", arrows)}</>}
    {tab === "Art" && <>{grid("Symbols", symbols)}{grid("Frames & scenery", frames)}</>}
    {full && <small>40 elements used</small>}
    {all && <Dialog title="Choose a template" onClose={() => show(false)}>
      <div className={styles.gallery}>{templates.map(template)}</div>
    </Dialog>}
  </>;
}

function SaveDesign({ design, copy, deck, close, saved }: Omit<Props, "initial"> & { design: Design }) {
  const [name, rename] = useState(copy ? design.name.slice(0, 35) + " copy" : design.name);
  const [assign, setAssign] = useState(false);
  const [busy, pending] = useState(false);
  const [error, fail] = useState("");
  async function save() {
    const item = { ...design, id: crypto.randomUUID(), name: name.trim() };
    pending(true);
    try {
      await api.changeSleeves(item);
      saved(item, assign);
    } catch (e) { fail(errorWords(e)); pending(false); }
  }
  return <Dialog title={copy ? "Save as copy" : "Save design"} busy={busy} onClose={close}
    footer={<><Button variant="ghost" disabled={busy} onClick={close}>Cancel</Button>
      <Button variant="primary" disabled={busy || !name.trim()} onClick={save}>{assign ? "Save and apply" : copy ? "Save copy" : "Save design"}</Button></>}>
    <div className={styles.save}>
      <span><Preview design={design}/></span>
      <div className={styles.stack}>
        <label>Design name<TextField data-autofocus="" value={name} maxLength={40} disabled={busy} onChange={e => rename(e.target.value)}/></label>
        <Select aria-label="Use on" value={assign ? "apply" : "keep"} disabled={busy} onChange={v => setAssign(v === "apply")}
          options={[{ value: "keep", label: "My designs only" }, { value: "apply", label: deck ? "Apply to " + deck : "Set as default" }]}/>
      </div>
    </div>
    <p className={styles.note}>{assign ? deck ? `This changes only the sleeve for ${deck}.` : "All decks using the default sleeve will change. Deck overrides stay the same."
      : "Your deck sleeves will stay the same."} {guestMode && "Saved in this browser."}</p>
    {error && <ErrorLine>{error}</ErrorLine>}
  </Dialog>;
}

function inspector(layer: Layer, replace: (l: Layer, key?: string) => void) {
  if (layer.locked) return <small>Unlock this layer to edit it.</small>;
  const [min, max] = sizeRange(layer);
  return <>
    {layer.kind === "Text" && <>
      <TextField aria-label="Lettering" maxLength={24} value={layer.text ?? ""} onChange={e => replace({ ...layer, text: e.target.value }, "text")}/>
      <Select aria-label="Typeface" value={layer.font ?? "Georgia"} options={["Georgia", "Arial", "Courier New"].map(value => ({ value, label: value }))}
        onChange={font => replace({ ...layer, font: font as ElementLayer["font"] })}/>
    </>}
    {layer.kind !== "Group" && shapes.includes(layer.kind) && <Segmented label="Shape style" className={styles.style}
      value={layer.stroke ? "Outline" : "Filled"} options={["Filled", "Outline"].map(value => ({ value, label: value }))}
      onChange={v => replace({ ...layer, stroke: v === "Filled" ? undefined : layer.stroke ?? defaultStroke })}/>}
    {layer.kind !== "Group" && layer.stroke && <Slider label="Weight" value={layer.stroke} min={1} max={24} unit=""
      onChange={stroke => replace({ ...layer, stroke }, "weight")}/>}
    {layer.kind !== "Group" && <SleevePaint paint={layer.paint} change={(paint, key) => replace({ ...layer, paint }, key)}/>}
    <Slider label="Opacity" value={layer.opacity} min={0} max={100} unit="%" onChange={opacity => replace({ ...layer, opacity }, "opacity")}/>
    <Slider label="Size" value={layer.size} min={min} max={max} unit="%" onChange={size => replace({ ...layer, size }, "size")}/>
    <Slider label="Rotate" value={layer.rotation} min={-180} max={180} unit="°" onChange={rotation => replace({ ...layer, rotation }, "rotation")}/>
  </>;
}

export function SleeveEditor({ initial, close, ...props }: Props) {
  const [current, set] = useState<Snapshot>({ design: initial, index: -1 });
  const { design, index } = current;
  const { layers } = design, layer = layers[index];
  const [mode, panel] = useState("Edit");
  const [snap, toggleSnap] = useState(true);
  const [dialog, open] = useState<"save" | "discard" | "fan" | null>(null);
  const [chosen, select] = useState<number[] | null>(null);
  const back = useRef<Snapshot[]>([]), forward = useRef<Snapshot[]>([]);
  const gesture = useRef<unknown>(null);
  const disabled = !layer || layer.locked || !!chosen;
  const total = layers.reduce((sum, l) => sum + count(l), 0);
  function pick(i: number) {
    gesture.current = null;
    if (chosen) {
      if (layers[i] && !layers[i].locked && layers[i].kind !== "Group")
        select(chosen.includes(i) ? chosen.filter(j => i !== j) : [...chosen, i]);
    } else {
      set({ design, index: i });
      panel("Edit");
    }
  }
  function commit(next: Design, i: number, key?: unknown) {
    if (!key || gesture.current !== key) {
      back.current = [...back.current.slice(-59), current];
      forward.current = [];
    }
    gesture.current = key;
    set({ design: next, index: i });
  }
  function step(redo: boolean) {
    const from = redo ? forward : back, to = redo ? back : forward;
    const previous = from.current.pop();
    if (!previous) return;
    to.current.push(current);
    gesture.current = null;
    select(null);
    set(previous);
  }
  function change(next: Layer[], i = index, key?: unknown) {
    commit({ ...design, layers: next }, i, key);
  }
  const replace = (l: Layer, key?: string) => change(layers.with(index, l), index, key);
  const remove = () => change(layers.toSpliced(index, 1), index - 1);
  function duplicate() {
    change(layers.toSpliced(index + 1, 0, { ...layer, x: clamp(layer.x + 12, 0, 400), y: clamp(layer.y + 12, 0, 560) }), index + 1);
  }
  function reorder(i: number) {
    change(layers.toSpliced(index, 1).toSpliced(i, 0, layer), i);
  }
  function bundle() {
    if (!chosen || chosen.length < 2) return;
    const items = layers.filter((l, i): l is ElementLayer => chosen.includes(i) && l.kind !== "Group");
    const at = Math.max(...chosen) + 1 - items.length;
    change(layers.filter((_, i) => !chosen.includes(i)).toSpliced(at, 0, group(items)), at);
    select(null);
  }
  function shortcut(e: KeyboardEvent) {
    if (dialog || !e.currentTarget.contains(e.target as Node) || e.target instanceof HTMLInputElement || e.defaultPrevented || chosen) return;
    const key = e.key.toLowerCase();
    if (e.ctrlKey || e.metaKey) {
      if (key === "z" || key === "y") step(key === "y" || e.shiftKey);
      else if (key === "s") open("save");
      else if (key === "d" && !disabled && total + count(layer) <= 40) duplicate();
      else return;
    } else if (!disabled && (key === "delete" || key === "backspace")) remove();
    else if (!disabled && key.startsWith("arrow")) {
      const n = e.shiftKey ? 10 : 1;
      replace({ ...layer, x: clamp(layer.x + (key === "arrowleft" ? -n : key === "arrowright" ? n : 0), 0, 400),
        y: clamp(layer.y + (key === "arrowup" ? -n : key === "arrowdown" ? n : 0), 0, 560) }, "nudge");
    } else return;
    e.preventDefault();
  }
  function dismiss() { if (design === initial) close(); else open("discard"); }
  return <Dialog title="Sleeve designer" hideHeader width="wide" onClose={dismiss} onEscape={dismiss} bodyClassName={styles.body}>
    <div className={styles.editor} tabIndex={-1} data-autofocus="" onKeyDown={shortcut} onBlur={() => gesture.current = null}
      onPointerDown={() => gesture.current = null} data-mode={mode}>
      <div className={styles.head}>
        <strong>{design.name}</strong>
        <IconButton label="Undo" disabled={!back.current.length} onClick={() => step(false)}><Icon name="undo"/></IconButton>
        <IconButton label="Redo" disabled={!forward.current.length} onClick={() => step(true)}><Icon name="redo"/></IconButton>
        <Button variant="primary" onClick={() => open("save")}>{props.copy ? "Save as copy" : "Save design"}</Button>
        <IconButton label="Close" onClick={dismiss}><Icon name="close"/></IconButton>
      </div>
      <aside className={styles.add}>
        <Elements full={total >= 40} choose={d => { commit(d, -1); select(null); panel("Edit"); }}
          insert={item => { change([...layers, item], layers.length); select(null); panel("Edit"); }}/>
      </aside>
      <section className={styles.middle}>
        <div className={styles.well}>
          <div className={styles.tools}>
            <IconButton label="Snap to center" aria-pressed={snap} onClick={() => toggleSnap(!snap)}><Icon name="grid"/></IconButton>
            <IconButton label="Center layer" disabled={disabled} onClick={() => replace({ ...layer, x: 200, y: 280 })}>
              <svg width="18" height="18" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6"><circle cx="10" cy="10" r="6"/><path d="M10 0V7M10 13V20M0 10H7M13 10H20"/></svg>
            </IconButton>
            <IconButton label="Mirror horizontally" disabled={disabled} aria-pressed={layer?.mirror ?? false} onClick={() => replace({ ...layer, mirror: !layer.mirror })}>
              <svg width="18" height="18" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6"><path d="M10 1V19M7 5L2 15H7ZM13 5L18 15H13Z"/></svg>
            </IconButton>
            <IconButton label="Rotate 90 degrees" disabled={disabled} onClick={() => replace({ ...layer, rotation: turn(layer.rotation + 90) })}><Icon name="retry"/></IconButton>
            <IconButton label="Duplicate layer" disabled={disabled || total + count(layer) > 40} onClick={duplicate}><Icon name="decks"/></IconButton>
            <IconButton label="Delete layer" disabled={disabled} onClick={remove}><Icon name="trash"/></IconButton>
          </div>
          <SleeveCanvas design={design} index={chosen ? -1 : index} snap={snap} pick={pick}
            replace={(i, l, drag) => { if (!chosen) change(layers.with(i, l), i, drag); }}/>
        </div>
        <button type="button" className={styles.preview} onClick={() => open("fan")}>
          <span><Preview design={design} deck/></span>Preview in hand<Icon name="search"/>
        </button>
      </section>
      <Segmented className={styles.mobile} label="Designer tools" value={mode} options={["Add", "Edit", "Layers"].map(value => ({ value, label: value }))} onChange={panel}/>
      <aside className={styles.right}>
        <div className={styles.properties} key={index}>
          <h3>{chosen ? "Group layers" : layer ? title(layer) : "Background"}</h3>
          {chosen ? <small>Select two or more unlocked elements.</small> : layer ? inspector(layer, replace)
            : <SleevePaint paint={design.background} change={(background, key) => commit({ ...design, background }, -1, key)}/>}
        </div>
        <div className={styles.layers}>
          <div className={styles.row}><h3>Layers</h3>
            <IconButton label="Bring forward" disabled={disabled || index === layers.length - 1} onClick={() => reorder(index + 1)}><Icon name="arrowUp"/></IconButton>
            <IconButton label="Send backward" disabled={disabled || index < 1} onClick={() => reorder(index - 1)}><Icon name="arrowDown"/></IconButton>
            {chosen ? <Button size="sm" onClick={() => select(null)}>Cancel</Button>
              : layer?.kind === "Group" ? <Button size="sm" disabled={disabled} onClick={() => change(layers.toSpliced(index, 1, ...ungroup(layer)))}>Ungroup</Button>
              : <Button size="sm" disabled={layers.filter(l => !l.locked && l.kind !== "Group").length < 2} onClick={() => select(disabled ? [] : [index])}>Group…</Button>}
          </div>
          {chosen && <Button disabled={chosen.length < 2} onClick={bundle}>Group ({chosen.length})</Button>}
          <div className={styles.list}>
            {layers.map((l, i) => <div key={i} className={styles.layer} data-selected={chosen ? chosen.includes(i) : i === index}>
              <button type="button" aria-pressed={chosen ? chosen.includes(i) : i === index} disabled={!!chosen && (l.locked || l.kind === "Group")} onClick={() => pick(i)}>
                {l.kind === "Group" ? <Icon name="group"/> : <span style={{ color: l.paint.colors[0] }}><Picture kind={l.kind} stroke={l.stroke}/></span>}
                <span>{title(l)}</span>
              </button>
              {!chosen && <>
                <IconButton size="sm" label={(l.locked ? "Unlock " : "Lock ") + title(l)} aria-pressed={l.locked} onClick={() => change(layers.with(i, { ...l, locked: !l.locked }))}>
                  <svg width="15" height="15" viewBox="0 0 18 18" fill="none" stroke="currentColor" strokeWidth="1.5"><rect x="3" y="8" width="12" height="9" rx="2"/><path d={l.locked ? "M5 8V5a4 4 0 0 1 8 0V8" : "M5 8V5a4 4 0 0 1 8 0"}/></svg>
                </IconButton>
                <IconButton size="sm" label={(l.hidden ? "Show " : "Hide ") + title(l)} aria-pressed={l.hidden} onClick={() => change(layers.with(i, { ...l, hidden: !l.hidden }))}>
                  <svg width="16" height="16" viewBox="0 0 18 18" fill="none" stroke="currentColor" strokeWidth="1.5"><path d="M1 9Q9 -2 17 9Q9 20 1 9Z"/><circle cx="9" cy="9" r="2"/>{l.hidden && <path d="M2 2L16 16"/>}</svg>
                </IconButton>
              </>}
            </div>).reverse()}
            {!chosen && <div className={styles.layer} data-selected={index < 0}><button type="button" aria-pressed={index < 0} onClick={() => pick(-1)}>
              <span style={{ background: design.background.colors[0] }}/>Background
            </button></div>}
          </div>
        </div>
      </aside>
    </div>
    {dialog === "fan" && <HandPreview design={design} close={() => open(null)}/>}
    {dialog === "save" && <SaveDesign {...props} design={design} close={() => open(null)}/>}
    {dialog === "discard" && <ConfirmDialog title="Discard changes?" tone="danger" confirmLabel="Discard" cancelLabel="Keep editing"
      onClose={() => open(null)} onConfirm={close}>Your unsaved sleeve changes will be lost.</ConfirmDialog>}
  </Dialog>;
}
