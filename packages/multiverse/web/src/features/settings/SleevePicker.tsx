import { useState } from "react";
import { TableSleeve } from "@multiverse/game-ui";
import { api, errorWords, type SleeveDesign } from "../../api/client.ts";
import { usePreferences } from "../../app/Preferences.tsx";
import { printedSleeve, type TableLook } from "../../app/TableAppearance.tsx";
import { paint, templates, type Design } from "../../domain/sleeve.ts";
import { Button, ConfirmDialog, ErrorLine, Icon, IconButton, useToast } from "../../ui/index.ts";
import { HandPreview, SleeveEditor } from "./SleeveEditor.tsx";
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
  const [preview, inspect] = useState<Design>();
  const [limit, show] = useState(8);
  const [editing, edit] = useState<{ design: Design; copy: boolean }>();
  const [removing, remove] = useState<SleeveDesign>();
  const [error, fail] = useState("");
  const [busy, pending] = useState(false);
  const target = deck ? "Apply to " + deck : "Set as default";
  const blank = (background: Design["background"]) => ({ name: background.fill === "Solid" ? "Solid" : "Gradient", background, layers: [] });
  const remix = selected ?? (choice && "paint" in choice ? blank(choice.paint) : sleeve === "Plain"
    ? blank(paint("#18171a")) : templates.find(d => d.name === sleeve));
  async function forget(item: SleeveDesign) {
    pending(true);
    try {
      await api.changeSleeves({ remove: item.id });
      reloadPreferences();
      remove(undefined);
    } catch (e) { fail(errorWords(e)); } finally { pending(false); }
  }
  return <>
    {category === "Color & gradient" ? <div className={styles.quick}>
      <button type="button" aria-label="Preview color in hand" onClick={() => inspect(blank(color))}><TableSleeve sample={printedSleeve(color)} deck/></button>
      <SleevePaint paint={color} change={change}/>
      <div className={styles.stack}>
        <Button variant="primary" onClick={() => assign(printedSleeve(color))}>{target}</Button>
        <Button onClick={() => edit({ design: blank(color), copy: false })}>Open in designer</Button>
      </div>
    </div> : <>
      <div className={styles.row}>
        <h3>{category === "My designs" ? "My designs" : "Sleeve designer"}</h3>
        {category === "Designs" && remix && <Button onClick={() => edit({ design: remix, copy: !!selected })}>
          {selected ? "Edit a copy" : "Remix " + remix.name}
        </Button>}
        <Button icon={<Icon name="plus"/>} variant="primary" onClick={() => edit({ design: templates[0], copy: false })}>New design</Button>
      </div>
      {category === "My designs" && (!sleeveDesigns.length ? <small>Save a design to reuse it across decks.</small> :
        <div className={styles.library}>{sleeveDesigns.slice(0, limit).map(item => <div key={item.id} className={styles.item}>
          <button type="button" aria-label={"Preview " + item.name} onClick={() => inspect(item)}><TableSleeve sample={printedSleeve(item)}/></button>
          <div>
            <strong>{item.name}</strong>
            <div className={styles.actions}>
              <Button size="sm" aria-pressed={selected?.id === item.id} onClick={() => assign(printedSleeve(item))}>{target}</Button>
              <Button size="sm" onClick={() => edit({ design: item, copy: true })}>Edit a copy</Button>
              <IconButton label={"Remove " + item.name} onClick={() => { fail(""); remove(item); }}><Icon name="trash"/></IconButton>
            </div>
          </div>
        </div>)}
          {limit < sleeveDesigns.length && <Button onClick={() => show(limit + 8)}>Show more designs</Button>}
        </div>)}
    </>}
    {preview && <HandPreview design={preview} close={() => inspect(undefined)}/>}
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
