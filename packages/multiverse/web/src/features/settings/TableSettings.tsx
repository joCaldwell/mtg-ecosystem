import { useState, type ReactNode } from "react";
import { defaultLook, dieFinishes, DieSample, felts, Playmat, sleeveNames, TableLookContext, TableSleeve } from "@multiverse/game-ui";
import type { DeckSummary } from "../../api/client.ts";
import { useCardSearch } from "../../api/useCardSearch.ts";
import { useFolders } from "../../app/Folders.tsx";
import { usePreferences } from "../../app/Preferences.tsx";
import { type TableLook, resolveTableLook, useTableLook, useTableOverrides } from "../../app/TableAppearance.tsx";
import { artCredit, creditedArt } from "../../domain/art.ts";
import { DeckThumbnail } from "../../mtg/index.ts";
import { Button, ErrorLine, ErrorPanel, Icon, Loading, Select, TextField } from "../../ui/index.ts";
import { useSettingsAutosave } from "./useSettingsAutosave.ts";
import { SleevePicker } from "./SleevePicker.tsx";
import { TablePreview, usePreviewCards, usePreviewDice } from "./TablePreview.tsx";
import styles from "./TableSettings.module.css";

const landscapes = ["Study Hall", "Forbidden Orchard", "Dark Depths", "Dreadship Reef", "Thespian's Stage", "The World Tree"];
const sections = { mat: "Playmat", dice: "Dice", sleeve: "Sleeves" };
type Section = keyof typeof sections;
const id = (value?: string | TableLook["sleeve"]) => typeof value === "string" ? value
  : value && "choice" in value ? JSON.stringify(value.choice) : value?.oracle_id;
const label = (value: string | TableLook["sleeve"]) => typeof value === "string" ? value : value.name;
const same = (a: Partial<TableLook>, b: Partial<TableLook>) =>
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
  return <TableScopes />;
}

function useLookField(saved: Partial<TableLook>, deckId?: number) {
  const { reloadPreferences, saveTableLook } = usePreferences();
  return useSettingsAutosave({
    saved, equal: same, label: "Table",
    write: async next => {
      const { sleeve } = next;
      await saveTableLook({ ...next, sleeve: typeof sleeve === "object" && "choice" in sleeve ? sleeve.choice : sleeve }, deckId);
      reloadPreferences();
      return next;
    },
  });
}

type Field = ReturnType<typeof useLookField>;

function TableScopes() {
  const { decks } = useFolders();
  const [selected, select] = useState("");
  const [visited, setVisited] = useState(() => new Set<number>());
  const [section, setSection] = useState<Section>("mat");
  const defaults = useLookField(useTableLook());
  const rows = decks.data ?? [];
  const current = rows.find(deck => String(deck.id) === selected);
  const picker = <Select aria-label="Personalize for" fitLabel autoFocus={visited.size > 0} find={rows.length > 10} value={current ? selected : ""}
    onChange={value => {
      select(value);
      if (value) setVisited(previous => new Set(previous).add(Number(value)));
    }} options={[
      { value: "", label: "All decks", marker: <Icon name="decks" /> },
      ...rows.map(deck => ({ value: String(deck.id), label: deck.name, marker: <DeckThumbnail cards={deck.commander_art} className={styles.cover} /> })),
    ]} />;
  const controls = { section, setSection, picker, cards: usePreviewCards() };
  // Retain each visited field's draft and write queue across quick switches.
  // Only the selected scope mounts a preview or searches for art.
  return <>
    {decks.error && <ErrorLine action={{ label: "Try again", onAction: decks.reload }}>{decks.error}</ErrorLine>}
    {!current ? <TableEditor {...controls} field={defaults} /> : <SaveError field={defaults} />}
    {rows.filter(deck => visited.has(deck.id)).map(deck =>
      <DeckEditor key={deck.id} deck={deck} defaults={defaults} active={current === deck} {...controls} />)}
  </>;
}

type Controls = { section: Section; setSection: (section: Section) => void; picker: ReactNode; cards: ReturnType<typeof usePreviewCards> };

function DeckEditor({ deck, defaults, active, ...controls }: Controls & { deck: DeckSummary; defaults: Field; active: boolean }) {
  const field = useLookField(useTableOverrides(deck.id), deck.id);
  if (!active) return <SaveError field={field} name={deck.name} />;
  return <TableEditor {...controls} field={field} name={deck.name} inherited={defaults.value} />;
}

function SaveError({ field, name }: { field: Field; name?: string }) {
  return field.error && <ErrorLine action={{ label: "Try again", onAction: field.flush }}>{name && `${name} — `}{field.error}</ErrorLine>;
}

function TableEditor({ field, name, inherited, section, setSection, picker, cards: previewCards }: Controls & {
  field: Field; name?: string; inherited?: Partial<TableLook>;
}) {
  const { value, edit } = field;
  const look = resolveTableLook(inherited, value);
  const [category, setCategory] = useState(section === "mat" ? "Landscapes" : "Designs");
  const [query, setQuery] = useState("");
  const preview = usePreviewDice();
  const categories = section === "mat" ? ["Landscapes", "Felt", "Card art"] : ["Designs", "Color & gradient", "My designs", "Card art"];
  const search = category === "Card art";
  const showArt = section !== "dice" && (search || category === "Landscapes");
  const cards = useCardSearch(!showArt ? "" : search && query.trim() ? query : landscapes.map(name => `!"${name}"`).join(" or "));
  const art = cards.results?.flatMap(card => creditedArt([card])) ?? [];
  function update(patch: Partial<TableLook>) {
    const mat = patch.mat !== undefined || patch.intensity !== undefined;
    edit({ ...value, ...(mat && { mat: look.mat, intensity: look.intensity }), ...patch });
  }
  function inherit() {
    const next = { ...value };
    delete next[section];
    if (section === "mat") delete next.intensity;
    if (section === "dice") preview.clear();
    edit(next);
  }
  return <TableLookContext.Provider value={look}>
    <section className={styles.settings}>
      <div className={styles.row}>
        <h2>Table</h2>
        <div className={styles.scope}>
          <Button variant="ghost" size="sm" icon={<Icon name="undo" />}
            disabled={inherited ? !Object.keys(value).length : same(look, defaultLook)}
            onClick={() => { preview.clear(); edit(inherited ? {} : defaultLook); }}>
            {inherited ? "Reset look" : "Reset to defaults"}
          </Button>
          {picker}
        </div>
      </div>
      <SaveError field={field} />
      <TablePreview preview={preview} cards={previewCards} />
      <div className={styles.tabs} role="group" aria-label="Customize">
        {(Object.keys(sections) as Section[]).map(key => <button key={key} type="button" aria-pressed={section === key} onClick={() => {
          if (section === key) return;
          setSection(key);
          setCategory(key === "mat" ? "Landscapes" : "Designs");
        }}>
          <span className={styles.thumb} data-kind={key}>
            {key === "mat" ? <Playmat sample={look.mat} /> : key === "dice" ? <DieSample finish={look.dice} /> : <TableSleeve />}
          </span>
          <span>
            {sections[key]}
            {inherited && value[key] !== undefined && <span role="img" aria-label="Deck override" title="Deck override" className={styles.dot} />}
            <small>{label(look[key])}</small>
          </span>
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
      {section === "sleeve" && !showArt && <SleevePicker category={category} library={() => setCategory("My designs")}
        sleeve={look.sleeve} deck={name} assign={sleeve => edit({ ...value, sleeve }, true)}/>}
      {(section !== "sleeve" || category === "Designs" || showArt) && <div className={styles.tiles} data-kind={section} data-search={search || undefined}>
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
      </div>}
      {section !== "dice" && typeof look[section] !== "string" && "oracle_id" in look[section] && <small>{artCredit(look[section], false)}</small>}
      {inherited && <div className={styles.row}>
        {value[section] === undefined ? <small>Using the {sections[section].toLowerCase()} from All decks</small> : <>
          <small>Custom {sections[section].toLowerCase()} for {name}</small>
          <Button size="sm" icon={<Icon name="undo" />} onClick={inherit}>Use All decks setting</Button>
        </>}
      </div>}
    </section>
  </TableLookContext.Provider>;
}
