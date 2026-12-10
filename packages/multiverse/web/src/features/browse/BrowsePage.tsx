// `/browse` (contract §18.6): everyone's Public decks, signed in or not.
// Unlisted and Private decks never reach this list; the server decides that.

import { useEffect, useRef, useState } from "react";
import { errorWords } from "../../api/transport.ts";
import type { Currency, PublicDeckQuery, PublicDeckSort, PublicDeckTile } from "../../api/client.ts";
import { APP_TITLE, useScrollRestore } from "../../app/routes.ts";
import { Button, EmptyState, ErrorLine, ErrorPanel, Icon, Loading, MultiSelect, Page, Select, TextField } from "../../ui/index.ts";
import { PublicShell } from "../public/PublicShell.tsx";
import { amount, DeckTiles, publicDecks, search, type PublicDeckListing } from "./DeckTile.tsx";
import styles from "./BrowsePage.module.css";

const SORTS: Array<{ value: PublicDeckSort; label: string }> = [
  { value: "views", label: "Most viewed" }, { value: "copies", label: "Most copied" }, { value: "new", label: "Newest" },
];
const COLORS = [
  { value: "W", label: "White" }, { value: "U", label: "Blue" }, { value: "B", label: "Black" },
  { value: "R", label: "Red" }, { value: "G", label: "Green" }, { value: "C", label: "Colourless" },
];
const BUDGETS = [5_000, 10_000, 25_000, 50_000, 100_000];
// Commander Brackets as the server names them (deck/power.ts).
const BRACKETS = ["Exhibition", "Core", "Upgraded", "Optimized", "cEDH"];

// `commander` is an oracle id; only a link sets it (a fresh deck's "See public … decks").
interface Filters { q: string; colors: string[]; budget: string; power: string; commander: string; sort: PublicDeckSort }
const NONE: Filters = { q: "", colors: [], budget: "", power: "", commander: "", sort: "views" };

function readFilters(): Filters {
  const p = new URLSearchParams(location.search);
  const sort = p.get("sort") as PublicDeckSort | null;
  return {
    q: p.get("q") ?? "", colors: [...(p.get("colors") ?? "")].filter(c => COLORS.some(o => o.value === c)),
    budget: p.get("max_cents") ?? "", power: p.get("bracket") ?? "", commander: p.get("commander") ?? "", sort: SORTS.some(s => s.value === sort) ? sort! : "views",
  };
}

type Listing = { key: string; decks: PublicDeckTile[]; total: number; currency: Currency; next: number | null; commander: PublicDeckListing["commander"]; error: string | null };

function queryOf(f: Filters): PublicDeckQuery {
  return {
    q: f.q.trim() || undefined, colors: f.colors.length ? COLORS.map(c => c.value).filter(c => f.colors.includes(c)).join("") : undefined,
    max_cents: f.budget ? Number(f.budget) : undefined, bracket: f.power ? Number(f.power) : undefined,
    commander: f.commander || undefined, sort: f.sort === "views" ? undefined : f.sort,
  };
}

/** Inside the signed-in app. The navigation names the page; the heading is for screen readers. */
export function BrowsePage() {
  return <Page width="lg"><h1 className="visually-hidden">Browse decks</h1><BrowseDecks /></Page>;
}

/** Signed out: the shared pages' frame. */
export function PublicBrowse() {
  return <PublicShell><div className={styles.public}><div className={styles.column}><h1 className="visually-hidden">Browse decks</h1><BrowseDecks /></div></div></PublicShell>;
}

function BrowseDecks() {
  const [filters, setFilters] = useState(readFilters);
  const [text, setText] = useState(filters.q);
  const find = useRef<HTMLInputElement>(null);
  const [listing, setListing] = useState<Listing | null>(null);
  const [more, setMore] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const query = queryOf(filters), key = JSON.stringify(query);
  const current = listing?.key === key ? listing : null;

  useEffect(() => { document.title = `Browse decks · ${APP_TITLE}`; return () => { document.title = APP_TITLE; }; }, []);
  // Typing settles before it asks the server.
  useEffect(() => {
    const timer = setTimeout(() => setFilters(f => f.q === text ? f : { ...f, q: text }), 250);
    return () => clearTimeout(timer);
  }, [text]);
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
  const set = (change: Partial<Filters>) => setFilters(f => ({ ...f, ...change }));
  const narrowed = filters.q.trim() !== "" || filters.colors.length > 0 || filters.budget !== "" || filters.power !== "";
  const filtered = narrowed || filters.commander !== "";
  const clear = () => { setText(""); setFilters(f => ({ ...NONE, sort: f.sort })); };
  const currency = current?.currency ?? listing?.currency ?? "USD";
  // The server names the commander; an id it does not know names nothing.
  const leader = filters.commander ? (current ?? listing)?.commander?.name ?? null : null;
  const onlyLeader = leader !== null && !narrowed;

  return <div className={styles.body}>
    <TextField ref={find} className={styles.search} type="search" aria-label="Find a deck" value={text}
      onChange={e => setText(e.target.value)} placeholder="Search decks, commanders, cards or players" />
    <div className={styles.toolbar} role="group" aria-label="Deck filters">
      <div className={`${styles.filter} ${styles.colours}`}><MultiSelect compact label="Colours" placeholder="Any colours" options={COLORS} value={filters.colors}
        onChange={next => {
          // Colourless is an identity of its own, not a colour beside others.
          const added = next.find(c => !filters.colors.includes(c));
          set({ colors: added === "C" ? ["C"] : next.filter(c => c !== "C") });
        }} /></div>
      <Select className={styles.filter} aria-label="Budget" value={filters.budget} onChange={budget => set({ budget })}
        options={[{ value: "", label: "Any budget" }, ...BUDGETS.map(c => ({ value: String(c), label: `Under ${amount(c, currency)}` }))]} />
      <Select className={styles.filter} aria-label="Power" value={filters.power} onChange={power => set({ power })}
        options={[{ value: "", label: "Any power" }, ...BRACKETS.map((name, i) => ({ value: String(i + 1), label: `Bracket ${i + 1}, ${name}` }))]} />
      {filters.commander && <Button className={styles.filter} icon={<Icon name="close" />} aria-label={`Remove filter: led by ${leader ?? "one commander"}`}
        onClick={() => { set({ commander: "" }); find.current?.focus(); }}>{leader ? `Led by ${leader}` : "Commander"}</Button>}
      <Select className={`${styles.filter} ${styles.sort}`} aria-label="Sort" value={filters.sort} onChange={sort => set({ sort: sort as PublicDeckSort })} options={SORTS} />
    </div>
    {!current ? <Loading />
      : current.decks.length === 0 ? (current.error ? <ErrorPanel title="Couldn't load public decks" onRetry={() => setAttempt(n => n + 1)}>{current.error}</ErrorPanel>
        : <EmptyState icon="search" title={onlyLeader ? `No public ${leader} decks yet` : filtered ? "No public decks match" : "No public decks yet"}
            action={filtered ? <Button onClick={clear}>Clear filters</Button> : undefined} />)
      : <>
        <span role="status" className="visually-hidden">{current.total} public deck{current.total === 1 ? "" : "s"}</span>
        <DeckTiles decks={current.decks} />
        {current.error ? <ErrorLine action={{ label: "Try again", onAction: showMore }}>Couldn't load more decks. {current.error}</ErrorLine>
          : current.next && <Button className={styles.more} onClick={showMore} disabled={more}>{more ? "Loading…" : "Show more"}</Button>}
      </>}
  </div>;
}
