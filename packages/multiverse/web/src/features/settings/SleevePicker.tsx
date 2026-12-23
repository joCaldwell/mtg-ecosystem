import { useState } from "react";
import { TableSleeve } from "@multiverse/game-ui";
import { api, errorWords, type SleeveDesign } from "../../api/client.ts";
import { usePreferences } from "../../app/Preferences.tsx";
import { printedSleeve, type TableLook } from "../../app/TableAppearance.tsx";
import { paint, templates, type Design } from "../../domain/sleeve.ts";
import { Button, ConfirmDialog, ErrorLine, Icon, IconButton, useToast } from "../../ui/index.ts";
import { SleeveEditor } from "./SleeveEditor.tsx";
import { SleevePaint } from "./SleevePaint.tsx";
import styles from "./Sleeve.module.css";

export function SleevePicker({ category, library, sleeve, assign, deck }: {
  category: string; library: () => void; sleeve: TableLook["sleeve"]; assign: (value: TableLook["sleeve"]) => void; deck?: string;
}) {
  const { sleeveDesigns, reloadPreferences } = usePreferences();
  const { toast } = useToast();
  const choice = typeof sleeve === "object" && "choice" in sleeve ? sleeve.choice : null;
  const selected = choice && "design_id" in choice ? sleeveDesigns.find(d => d.id === choice.design_id) : undefined;
  const [color, change] = useState(() => choice && "paint" in choice ? choice.paint : paint("#22473e"));
  const [editing, edit] = useState<{ design: Design; copy: boolean }>();
  const [removing, remove] = useState<SleeveDesign>();
  const [error, fail] = useState("");
  const [busy, pending] = useState(false);
  const target = deck ? "Apply to " + deck : "Set as default";
  const solid = { name: color.fill === "Solid" ? "Solid" : "Gradient", background: color, layers: [] };
  async function forget(item: SleeveDesign) {
    pending(true);
    try {
      await api.changeSleeves({ remove: item.id });
      reloadPreferences();
      remove(undefined);
    } catch (e) { fail(errorWords(e)); } finally { pending(false); }
  }
  return <>
    {category === "Color" ? <div className={styles.quick}>
      <span><TableSleeve sample={printedSleeve(color)} deck/></span>
      <SleevePaint paint={color} change={change}/>
      <div className={styles.stack}>
        <Button variant="primary" onClick={() => assign(printedSleeve(color))}>{target}</Button>
        <Button onClick={() => edit({ design: solid, copy: false })}>Open in designer</Button>
      </div>
    </div> : <>
      <div className={styles.row}>
        <h3>{category === "My designs" ? "My designs" : "Sleeve designer"}</h3>
        {category === "Designs" && <Button onClick={() => {
          const design = selected ?? (choice && "paint" in choice ? { ...solid, background: choice.paint }
            : templates.find(d => d.name === sleeve) ?? templates[0]);
          edit({ design, copy: !!selected });
        }}>{selected ? "Edit a copy" : "Customize sleeve"}</Button>}
        <Button icon={<Icon name="plus"/>} variant="primary" onClick={() => edit({ design: templates[0], copy: false })}>New design</Button>
      </div>
      {category === "My designs" && (!sleeveDesigns.length ? <small>Save a design to reuse it across decks.</small> :
        <div className={styles.library}>{sleeveDesigns.map(item => <div key={item.id} className={styles.item}>
          <span><TableSleeve sample={printedSleeve(item)}/></span>
          <div>
            <strong>{item.name}</strong>
            <div className={styles.actions}>
              <Button size="sm" aria-pressed={selected?.id === item.id} onClick={() => assign(printedSleeve(item))}>{target}</Button>
              <Button size="sm" onClick={() => edit({ design: item, copy: true })}>Edit a copy</Button>
              <IconButton label={"Remove " + item.name} onClick={() => { fail(""); remove(item); }}><Icon name="trash"/></IconButton>
            </div>
          </div>
        </div>)}</div>)}
    </>}
    {editing && <SleeveEditor initial={editing.design} copy={editing.copy} deck={deck} close={() => edit(undefined)}
      saved={(design, apply) => {
        reloadPreferences();
        if (apply) assign(printedSleeve(design));
        toast("Saved to My designs.");
        edit(undefined);
        library();
      }}/>}
    {removing && <ConfirmDialog title="Remove design?" tone="danger" cancelLabel="Keep design" confirmLabel="Remove" busy={busy}
      onClose={() => remove(undefined)} onConfirm={() => forget(removing)}>
      Remove {removing.name} from My designs? You can only remove unused designs.
      {error && <ErrorLine>{error}</ErrorLine>}
    </ConfirmDialog>}
  </>;
}
