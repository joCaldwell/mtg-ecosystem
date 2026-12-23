import { useState, type ReactNode } from "react";
import { defaultLook, dieFinishes, DieSample, felts, Playmat, sleeveNames, TableLookContext, TableSleeve, type TableLook } from "@multiverse/game-ui";
import { api } from "../../api/client.ts";
import { useCardSearch } from "../../api/useCardSearch.ts";
import { usePreferences } from "../../app/Preferences.tsx";
import { useTableLook } from "../../app/TableAppearance.tsx";
import { artCredit, creditedArt, type CreditedArt } from "../../domain/art.ts";
import { Button, ErrorLine, ErrorPanel, Loading, TextField } from "../../ui/index.ts";
import { useSettingsAutosave } from "./useSettingsAutosave.ts";
import { TablePreview, usePreviewDice } from "./TablePreview.tsx";
import styles from "./TableSettings.module.css";

const landscapes = ["Study Hall", "Forbidden Orchard", "Dark Depths", "Dreadship Reef", "Thespian's Stage", "The World Tree"];
const sections = { mat: "Playmat", dice: "Dice", sleeve: "Sleeves" };
type Section = keyof typeof sections;
const id = (value: string | CreditedArt) => typeof value === "string" ? value : value.oracle_id;
const label = (value: string | CreditedArt) => typeof value === "string" ? value : value.name;
const same = (a: TableLook, b: TableLook) =>
  id(a.mat) === id(b.mat) && id(a.sleeve) === id(b.sleeve) && a.dice === b.dice && a.intensity === b.intensity;

function Option({ name, artist, children, selected, choose }: {
  name: string; artist?: string; children: ReactNode; selected: boolean; choose: () => void;
}) {
  return <button type="button" className={styles.option} aria-pressed={selected} onClick={choose} title={artist ? `${name} · Art by ${artist}` : name}>
    <span className={styles.sample}>{children}</span>
    <span>{name}</span>{artist && <small>Art by {artist}</small>}
  </button>;
}

export default function TableSettings() {
  const { tableLook, preferencesError, reloadPreferences } = usePreferences();
  if (tableLook === undefined) return preferencesError
    ? <ErrorPanel title="Couldn't load your table settings" onRetry={reloadPreferences}>{preferencesError}</ErrorPanel>
    : <Loading />;
  return <TableEditor />;
}

function TableEditor() {
  const { reloadPreferences } = usePreferences();
  const saved = useTableLook();
  const { value: look, edit, error, flush } = useSettingsAutosave({
    saved, equal: same, label: "Table",
    write: async next => {
      await api.saveTableLook({ ...next, mat: id(next.mat), sleeve: id(next.sleeve) });
      reloadPreferences();
      return next;
    },
  });
  const [section, setSection] = useState<Section>("mat");
  const [category, setCategory] = useState("Landscapes");
  const [query, setQuery] = useState("");
  const preview = usePreviewDice();
  const categories = section === "mat" ? ["Landscapes", "Felt", "Card art"] : ["Designs", "Card art"];
  const search = category === "Card art";
  const showArt = section !== "dice" && (search || category === "Landscapes");
  const cards = useCardSearch(!showArt ? "" : search && query.trim() ? query : landscapes.map(name => `!"${name}"`).join(" or "));
  const art = cards.results?.flatMap(card => creditedArt([card])) ?? [];
  const update = (patch: Partial<TableLook>) => edit({ ...look, ...patch });
  return <TableLookContext.Provider value={look}>
    <section className={styles.settings}>
      <div className={styles.row}>
        <h2>Table</h2>
        <Button variant="ghost" size="sm" disabled={same(look, defaultLook)} onClick={() => { preview.clear(); edit(defaultLook); }}>Reset to defaults</Button>
      </div>
      {error && <ErrorLine action={{ label: "Try again", onAction: flush }}>{error}</ErrorLine>}
      <TablePreview preview={preview} />
      <div className={styles.tabs} role="group" aria-label="Customize">
        {(Object.keys(sections) as Section[]).map(key => <button key={key} type="button" aria-pressed={section === key} onClick={() => {
          if (section === key) return;
          setSection(key);
          setCategory(key === "mat" ? "Landscapes" : "Designs");
        }}>
          <span className={styles.thumb} data-kind={key}>
            {key === "mat" ? <Playmat sample={look.mat} /> : key === "dice" ? <DieSample finish={look.dice} /> : <TableSleeve />}
          </span>
          <span>{sections[key]}<small>{label(look[key])}</small></span>
        </button>)}
      </div>
      <div className={styles.row}>
        {section === "dice" ? <><h3>Dice finish</h3><small>Pick a finish to roll</small></> : <>
          <div className={styles.categories}>
            {categories.map(name => <Button size="sm" key={name} variant={category === name ? "default" : "ghost"}
              aria-pressed={category === name} onClick={() => setCategory(name)}>{name}</Button>)}
          </div>
          {section === "mat" && typeof look.mat !== "string" && <label className={styles.slider}>Intensity
            <input type="range" min="0" max="100" value={look.intensity} onChange={e => update({ intensity: e.target.valueAsNumber })} />
            <output>{look.intensity}%</output>
          </label>}
        </>}
      </div>
      {showArt && search && <TextField type="search" aria-label="Find card art" placeholder="Find a card…" value={query} onChange={e => setQuery(e.target.value)} />}
      {showArt && (cards.loading ? <Loading /> : cards.error ? <ErrorLine>{cards.error}</ErrorLine> : !art.length && <p>No matching cards with credited art.</p>)}
      <div className={styles.tiles} data-kind={section} data-search={search || undefined}>
        {section === "dice" ? dieFinishes.map(name => <Option key={name} name={name} selected={look.dice === name}
          choose={() => { update({ dice: name }); preview.roll(); }}><DieSample finish={name} /></Option>)
          : showArt ? art.map(item => <Option key={item.oracle_id} name={item.name} artist={item.artist} selected={id(look[section]) === item.oracle_id}
            choose={() => update({ [section]: item })}>
            {section === "mat" ? <Playmat sample={item} /> : <TableSleeve sample={item} />}
          </Option>)
          : section === "mat" ? (Object.keys(felts) as (keyof typeof felts)[]).map(name => <Option key={name} name={name} selected={look.mat === name}
            choose={() => update({ mat: name })}><Playmat sample={name} /></Option>)
          : sleeveNames.map(name => <Option key={name} name={name} selected={look.sleeve === name}
            choose={() => update({ sleeve: name })}><TableSleeve sample={name} /></Option>)}
      </div>
      {section !== "dice" && typeof look[section] !== "string" && <small>{artCredit(look[section], false)}</small>}
    </section>
  </TableLookContext.Provider>;
}
