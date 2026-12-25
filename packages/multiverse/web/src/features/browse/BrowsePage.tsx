// `/browse` (contract §18.6): everyone's Public decks, signed in or not.
// Unlisted and Private decks never reach this list; the server decides that.

import { findFormat, formatOf, FORMATS } from "@mtg-ecosystem/deck-builder/formats";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { useDeckView } from "../../mtg/index.ts";
import { errorWords } from "../../api/transport.ts";
import type { Currency, PublicDeckQuery, PublicDeckSort, PublicDeckTile } from "../../api/client.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { APP_TITLE, useScrollRestore } from "../../app/routes.ts";
import { Button, Checkbox, EmptyState, ErrorLine, ErrorPanel, Icon, Loading, MultiSelect, Page, Select, TextField } from "../../ui/index.ts";
import { PublicShell } from "../public/PublicShell.tsx";
import { amount, DeckTiles, publicDecks, search, type PublicDeckListing } from "./DeckTile.tsx";
import styles from "./BrowsePage.module.css";

const CommanderSearch = lazy(() => import("../decks/index.ts").then(m => ({ default: m.CommanderSearch })));

const SORTS: Array<{ value: PublicDeckSort; label: string }> = [
  { value: "views", label: "Most viewed" }, { value: "copies", label: "Most copied" }, { value: "new", label: "Newest" },
  { value: "name", label: "Name A–Z" }, { value: "price", label: "Lowest price" },
  { value: "size", label: "Most cards" }, { value: "bracket", label: "Highest bracket" },
];
const COLORS = [
  { value: "W", label: "White" }, { value: "U", label: "Blue" }, { value: "B", label: "Black" },
  { value: "R", label: "Red" }, { value: "G", label: "Green" }, { value: "C", label: "Colourless" },
];
const BUDGETS = [5_000, 10_000, 25_000, 50_000, 100_000];
// Commander Brackets as the server names them (deck/power.ts).
const BRACKETS = ["Exhibition", "Core", "Upgraded", "Optimized", "cEDH"];

interface Terms { q: string; name: string; creator: string }
interface Filters extends Terms {
  format: string;
  colors: string[]; budget: string; power: string; commander: string; sort: PublicDeckSort;
  include: string[]; exclude: string[]; complete: boolean;
}
const NONE: Filters = {
  q: "", name: "", creator: "", format: "", colors: [], budget: "", power: "", commander: "", sort: "views",
  include: [], exclude: [], complete: false,
};

function readFilters(): Filters {
  const p = new URLSearchParams(location.search);
  const sort = p.get("sort") as PublicDeckSort | null;
  return {
    format: findFormat(p.get("format"))?.id ?? "",
    name: p.get("name") ?? "", creator: p.get("creator") ?? "", complete: p.get("complete") === "true",
    include: p.getAll("include"), exclude: p.getAll("exclude"),
    q: p.get("q") ?? "", colors: [...(p.get("colors") ?? "")].filter(c => COLORS.some(o => o.value === c)),
    budget: p.get("max_cents") ?? "", power: p.get("bracket") ?? "", commander: p.get("commander") ?? "", sort: SORTS.some(s => s.value === sort) ? sort! : "views",
  };
}

type Listing = { key: string; decks: PublicDeckTile[]; total: number; currency: Currency; next: number | null; commander: PublicDeckListing["commander"]; error: string | null };

function queryOf(f: Filters): PublicDeckQuery {
  return {
    name: f.name.trim() || undefined, creator: f.creator.trim() || undefined, complete: f.complete || undefined,
    include: f.include, exclude: f.exclude,
    format: f.format || undefined, q: f.q.trim() || undefined, colors: f.colors.length ? COLORS.map(c => c.value).filter(c => f.colors.includes(c)).join("") : undefined,
    max_cents: f.budget ? Number(f.budget) : undefined, bracket: f.power ? Number(f.power) : undefined,
    commander: f.commander || undefined, sort: f.sort === "views" ? undefined : f.sort,
  };
}

/** Inside the signed-in app. */
export function BrowsePage() {
  return <Page width="lg"><BrowseDecks /></Page>;
}

/** Signed out: the shared pages' frame. */
export function PublicBrowse() {
  return <PublicShell><div className={styles.public}><div className={styles.column}><BrowseDecks /></div></div></PublicShell>;
}

function BrowseDecks() {
  const { view, switcher } = useDeckView("browse");
  const phone = useIsPhone();
  const [filters, setFilters] = useState(readFilters);
  const [terms, setTerms] = useState<Terms>({ q: filters.q, name: filters.name, creator: filters.creator });
  const [advanced, setAdvanced] = useState(false);
  const find = useRef<HTMLInputElement>(null);
  const [listing, setListing] = useState<Listing | null>(null);
  const [more, setMore] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const query = queryOf(filters), key = JSON.stringify(query);
  const current = listing?.key === key ? listing : null;

  useEffect(() => { document.title = `Browse decks · ${APP_TITLE}`; return () => { document.title = APP_TITLE; }; }, []);
  // Typing settles before it asks the server.
  useEffect(() => {
    const timer = setTimeout(() => setFilters(f => ({ ...f, ...terms })), 250);
    return () => clearTimeout(timer);
  }, [terms]);
  useEffect(() => {
    const params = search(query);
    try { history.replaceState(history.state, "", `${location.pathname}${params.size ? `?${params}` : ""}`); } catch { /* rate-limited: the list stands */ }
    let live = true;
    publicDecks(query).then(
      r => live && setListing({ key, decks: r.decks, total: r.total, currency: r.currency, next: r.next_page, commander: r.commander, error: null }),
      (e: unknown) => live && setListing({ key, decks: [], total: 0, currency: "USD", next: null, commander: null, error: errorWords(e) }),
    );
    return () => { live = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `key` is the query
  }, [key, attempt]);
  useScrollRestore(current !== null);

  const showMore = () => {
    if (!current?.next) return;
    setMore(true);
    publicDecks({ ...query, page: current.next }).then(
      // Counts move between pages, so a deck can reach the next page twice.
      r => setListing(l => l?.key === key ? { ...l, decks: [...l.decks, ...r.decks.filter(d => !l.decks.some(s => s.slug === d.slug))], next: r.next_page, error: null } : l),
      (e: unknown) => setListing(l => l?.key === key ? { ...l, error: errorWords(e) } : l),
    ).finally(() => setMore(false));
  };
  // Brackets and commanders belong to formats that have them.
  const led = !filters.format || !!formatOf(filters.format).commanders;
  const set = (change: Partial<Filters>) => setFilters(f => ({ ...f, ...change }));
  const extra = !!(filters.name || filters.creator || filters.complete || filters.include.length || filters.exclude.length);
  const narrowed = extra || filters.q.trim() !== "" || filters.format !== "" || filters.colors.length > 0 || filters.budget !== "" || filters.power !== "";
  const filtered = narrowed || filters.commander !== "";
  const clear = () => { setTerms({ q: "", name: "", creator: "" }); setFilters(f => ({ ...NONE, sort: f.sort })); };
  const currency = current?.currency ?? listing?.currency ?? "USD";
  // The server names the commander; an id it does not know names nothing.
  const leader = filters.commander ? listing?.commander?.oracle_id === filters.commander ? listing.commander.name : null : null;
  const onlyLeader = leader !== null && !narrowed;

  return <div className={styles.body}>
    <h1 className="visually-hidden">Browse decks</h1>
    <div className={styles.search}>
      <Icon name="search" size={19} />
      <TextField ref={find} type="search" aria-label="Find a deck" value={terms.q} maxLength={100}
        onChange={e => setTerms({ ...terms, q: e.target.value })} placeholder={phone ? "Search decks" : "Search decks, commanders, cards or players"} />
      <Button variant="ghost" icon={<Icon name="settings" />} aria-expanded={advanced} aria-controls={advanced ? "advanced-search" : undefined}
        onClick={() => setAdvanced(!advanced)}>Advanced</Button>
    </div>
    <div className={styles.toolbar} role="group" aria-label="Deck filters">
      <Select fitLabel filterActive={!!filters.format} aria-label="Format" value={filters.format} options={[{ value: "", label: "Any format" }, ...FORMATS.map(({ id, name }) => ({ value: id, label: name }))]}
        onChange={format => set({ format, ...(format && !formatOf(format).commanders ? { power: "", commander: "", sort: filters.sort === "bracket" ? "views" as const : filters.sort } : {}) })} />
      <div className={styles.colours}>
        <MultiSelect compact label="Colours" placeholder="Colours" options={COLORS} value={filters.colors}
        summary={COLORS.filter(c => filters.colors.includes(c.value)).map(c => c.label).join(", ")}
        onChange={next => {
          // Colourless is an identity of its own, not a colour beside others.
          const added = next.find(c => !filters.colors.includes(c));
          set({ colors: added === "C" ? ["C"] : next.filter(c => c !== "C") });
        }} /></div>
      <Select fitLabel filterActive={!!filters.budget} aria-label="Budget" value={filters.budget} onChange={budget => set({ budget })}
        options={[{ value: "", label: "Any budget" }, ...BUDGETS.map(c => ({ value: String(c), label: `Up to ${amount(c, currency)}` }))]} />
      {led && <Select fitLabel filterActive={!!filters.power} aria-label="Power" value={filters.power} onChange={power => set({ power })}
        options={[{ value: "", label: "Any power" }, ...BRACKETS.map((name, i) => ({ value: String(i + 1), label: `Bracket ${i + 1}, ${name}` }))]} />}
      <span className={styles.count} role="status">{current && !current.error && `${current.total.toLocaleString()} public deck${current.total === 1 ? "" : "s"}`}</span>
      {filtered && <Button variant="ghost" size="sm" onClick={clear}>Clear filters</Button>}
      <Select fitLabel className={styles.sort} aria-label="Sort" value={filters.sort} onChange={sort => set({ sort: sort as PublicDeckSort })} options={led ? SORTS : SORTS.filter(s => s.value !== "bracket")} />
      {switcher}
    </div>
    {advanced && <div id="advanced-search" className={styles.advanced}>
      <label>Deck name<TextField type="search" value={terms.name} placeholder="Any deck name" maxLength={100}
        onChange={e => setTerms({ ...terms, name: e.target.value })} /></label>
      <label>Creator<TextField type="search" value={terms.creator} placeholder="@handle" maxLength={25}
        onChange={e => setTerms({ ...terms, creator: e.target.value })} /></label>
      <Suspense fallback={null}>
        {led && <div>Commander<CommanderSearch key={filters.commander} onPick={card => set({ commander: card.oracle_id })} /></div>}
        {(["include", "exclude"] as const).map(kind => {
          const label = kind === "include" ? "Must include" : "Must exclude";
          return <div key={kind}>{label}
            {filters[kind].length >= 10 ? <span>10 cards selected</span> :
              <CommanderSearch key={filters[kind].join("|")} label={label} anyCard onPick={card => {
                const other = kind === "include" ? "exclude" : "include";
                set({ [kind]: [...new Set([...filters[kind], card.name])], [other]: filters[other].filter(n => n !== card.name) });
              }} />}
          </div>;
        })}
      </Suspense>
      <Checkbox label="Complete decks only" checked={filters.complete} onChange={complete => set({ complete })} />
    </div>}
    {(extra || filters.commander) && <div className={styles.applied}>
      {filters.commander && <Button size="sm" icon={<Icon name="close" />} aria-label={`Remove filter: led by ${leader ?? "one commander"}`}
        onClick={() => { set({ commander: "" }); find.current?.focus(); }}>{leader ? `Led by ${leader}` : "Commander"}</Button>}
      {(["include", "exclude"] as const).map(kind => filters[kind].map(name =>
        <Button size="sm" key={kind + name} icon={<Icon name="close" />} onClick={() => set({ [kind]: filters[kind].filter(n => n !== name) })}>
          {kind === "include" ? "Includes" : "Excludes"} {name}
        </Button>))}
      {!advanced && <>
        {filters.name && <Button size="sm" icon={<Icon name="close" />} onClick={() => setTerms({ ...terms, name: "" })}>Name · {filters.name}</Button>}
        {filters.creator && <Button size="sm" icon={<Icon name="close" />} onClick={() => setTerms({ ...terms, creator: "" })}>Creator · {filters.creator}</Button>}
        {filters.complete && <Button size="sm" icon={<Icon name="close" />} onClick={() => set({ complete: false })}>Complete decks</Button>}
      </>}
    </div>}
    {!current ? <Loading />
      : current.decks.length === 0 ? (current.error ? <ErrorPanel title="Couldn't load public decks" onRetry={() => setAttempt(n => n + 1)}>{current.error}</ErrorPanel>
        : <EmptyState icon="search" title={onlyLeader ? `No public ${leader} decks yet` : filtered ? "No public decks match" : "No public decks yet"} />)
      : <>
        <DeckTiles view={view} decks={current.decks} />
        {current.error ? <ErrorLine action={{ label: "Try again", onAction: showMore }}>Couldn't load more decks. {current.error}</ErrorLine>
          : current.next && <Button className={styles.more} onClick={showMore} disabled={more}>{more ? "Loading…" : "Show more"}</Button>}
      </>}
  </div>;
}
