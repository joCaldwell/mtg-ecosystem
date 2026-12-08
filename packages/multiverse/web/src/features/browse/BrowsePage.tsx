// `/browse` (contract §18.6): everyone's Public decks, signed in or not.
// Unlisted and Private decks never reach this list; the server decides that.

import { useEffect, useState } from "react";
import { errorWords, request } from "../../api/transport.ts";
import type { Currency, PublicDeckQuery, PublicDeckSort, PublicDeckTile } from "../../api/client.ts";
import { APP_TITLE, href, useScrollRestore } from "../../app/routes.ts";
import { DeckCard } from "../../mtg/index.ts";
import { Button, EmptyState, ErrorLine, ErrorPanel, Loading, MultiSelect, Page, PageHeader, Segmented, Select, Text, TextField } from "../../ui/index.ts";
import { PublicShell } from "../public/PublicShell.tsx";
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

interface Filters { q: string; colors: string[]; budget: string; power: string; sort: PublicDeckSort }
const NONE: Filters = { q: "", colors: [], budget: "", power: "", sort: "views" };

function readFilters(): Filters {
  const p = new URLSearchParams(location.search);
  const sort = p.get("sort") as PublicDeckSort | null;
  return {
    q: p.get("q") ?? "", colors: [...(p.get("colors") ?? "")].filter(c => COLORS.some(o => o.value === c)),
    budget: p.get("max_cents") ?? "", power: p.get("bracket") ?? "", sort: SORTS.some(s => s.value === sort) ? sort! : "views",
  };
}

type Listing = { key: string; decks: PublicDeckTile[]; total: number; currency: Currency; next: number | null; error: string | null };
// GET /api/public/decks (§18.6). The query string is also this page's own.
const search = (q: PublicDeckQuery) => new URLSearchParams(Object.entries(q).filter(([, v]) => v != null).map(([k, v]) => [k, String(v)]));
const publicDecks = (q: PublicDeckQuery) => request<{ decks: PublicDeckTile[]; total: number; currency: Currency; next_page: number | null }>("GET", `/api/public/decks?${search(q)}`);
// Budgets and tile prices are whole amounts in the viewer's currency.
const amount = (cents: number, currency: Currency) => `${currency === "EUR" ? "€" : "$"}${Math.round(cents / 100).toLocaleString("en-US")}`;

function queryOf(f: Filters): PublicDeckQuery {
  return {
    q: f.q.trim() || undefined, colors: f.colors.length ? COLORS.map(c => c.value).filter(c => f.colors.includes(c)).join("") : undefined,
    max_cents: f.budget ? Number(f.budget) : undefined, bracket: f.power ? Number(f.power) : undefined,
    sort: f.sort === "views" ? undefined : f.sort,
  };
}

/** Inside the signed-in app. */
export function BrowsePage() {
  return <Page width="lg" header={<PageHeader title="Browse decks" />}><BrowseDecks /></Page>;
}

/** Signed out: the shared pages' frame. */
export function PublicBrowse() {
  return <PublicShell><div className={styles.public}><PageHeader title="Browse decks" /><div className={styles.column}><BrowseDecks /></div></div></PublicShell>;
}

function BrowseDecks() {
  const [filters, setFilters] = useState(readFilters);
  const [text, setText] = useState(filters.q);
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
      r => live && setListing({ key, decks: r.decks, total: r.total, currency: r.currency, next: r.next_page, error: null }),
      (e: unknown) => live && setListing({ key, decks: [], total: 0, currency: "USD", next: null, error: errorWords(e) }),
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
  const filtered = filters.q.trim() !== "" || filters.colors.length > 0 || filters.budget !== "" || filters.power !== "";
  const clear = () => { setText(""); setFilters(f => ({ ...NONE, sort: f.sort })); };
  const currency = current?.currency ?? listing?.currency ?? "USD";

  return <div className={styles.body}>
    <div className={styles.toolbar} role="group" aria-label="Deck filters">
      <TextField className={styles.search} type="search" aria-label="Find a deck" value={text}
        onChange={e => setText(e.target.value)} placeholder="Deck, card or player" />
      <div className={styles.filter}><MultiSelect compact label="Colours" placeholder="Any colours" options={COLORS} value={filters.colors}
        onChange={next => {
          // Colourless is an identity of its own, not a colour beside others.
          const added = next.find(c => !filters.colors.includes(c));
          set({ colors: added === "C" ? ["C"] : next.filter(c => c !== "C") });
        }} /></div>
      <Select className={styles.filter} aria-label="Budget" value={filters.budget} onChange={budget => set({ budget })}
        options={[{ value: "", label: "Any budget" }, ...BUDGETS.map(c => ({ value: String(c), label: `Under ${amount(c, currency)}` }))]} />
      <Select className={styles.filter} aria-label="Power" value={filters.power} onChange={power => set({ power })}
        options={[{ value: "", label: "Any power" }, ...BRACKETS.map((name, i) => ({ value: String(i + 1), label: `${i + 1} · ${name}` }))]} />
      <Segmented className={styles.sort} label="Sort" options={SORTS} value={filters.sort} onChange={sort => set({ sort })} />
    </div>
    {!current ? <Loading />
      : current.decks.length === 0 ? (current.error ? <ErrorPanel title="Couldn't load public decks" onRetry={() => setAttempt(n => n + 1)}>{current.error}</ErrorPanel>
        : <EmptyState icon="search" title={filtered ? "No public decks match" : "No public decks yet"}
            action={filtered ? <Button onClick={clear}>Clear filters</Button> : undefined} />)
      : <>
        <Text size="sm" tone="muted" role="status" className={styles.count}>{current.total} public deck{current.total === 1 ? "" : "s"}</Text>
        <ul className={styles.roster}>{current.decks.map(d => <Tile key={d.slug} deck={d} />)}</ul>
        {current.error ? <ErrorLine action={{ label: "Try again", onAction: showMore }}>Couldn't load more decks. {current.error}</ErrorLine>
          : current.next && <Button className={styles.more} onClick={showMore} disabled={more}>{more ? "Loading…" : "Show more"}</Button>}
      </>}
  </div>;
}

function Tile({ deck }: { deck: PublicDeckTile }) {
  return <DeckCard name={deck.name} href={href({ page: "shared", slug: deck.slug })} art={deck.commander_art}
    identity={deck.color_identity} category={deck.category} count={deck.card_count}
    commanders={deck.commanders.join(" + ") || <Text tone="faint">none yet</Text>}
    lineage={<a href={href({ page: "user", handle: deck.owner_handle })}>@{deck.owner_handle}</a>}>
    <span className={styles.figures}>
      <span title={`Every card at its cheapest printing${deck.price.unpriced ? `; ${deck.price.unpriced} unpriced` : ""}`}>{amount(deck.price.cents, deck.price.currency as Currency)}</span>
      {deck.bracket && <span title={deck.bracket.name}>B{deck.bracket.number}</span>}
      <span>{deck.views} view{deck.views === 1 ? "" : "s"}</span>
      {deck.copies > 0 && <span>{deck.copies} cop{deck.copies === 1 ? "y" : "ies"}</span>}
    </span>
  </DeckCard>;
}
