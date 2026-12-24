import { useEffect, useState } from "react";
import { api, errorWords, type Currency, type Allocation, type Printing } from "../../../api/client.ts";
import { useIsPhone } from "../../../app/breakpoints.ts";
import { formatPrice } from "../../../domain/price.ts";
import { Button, Dialog, ErrorLine, Loading, Segmented, Select, TextField } from "../../../ui/index.ts";
import styles from "./Picker.module.css";

type Finish = Allocation["finish"];
const labels = { nonfoil: "Regular", foil: "✦ Foil", etched: "✦ Etched" };
const reference = (p: Printing | Allocation) => `${p.set} #${p.number}`;
const year = (p: Printing) => p.released.slice(0, 4);
const money = (n: number | null, currency: Currency) => n == null ? "No price" : formatPrice(n, currency);
const options = (values: string[]) => [...new Set(values.filter(Boolean))].map(value => ({ value, label: value }));
interface Props {
  oracleId: string;
  name: string;
  currency?: Currency;
  copies?: number;
  cheapest?: number | null;
  initial?: Allocation[];
  repair?: boolean;
  onClose: () => void;
  save: (picks: Allocation[]) => Promise<boolean>;
}

export default function Picker({ oracleId, name, currency: initialCurrency, copies = 1, cheapest, initial = [], repair, onClose, save }: Props) {
  const phone = useIsPhone();
  const [currency, setCurrency] = useState<Currency>(initialCurrency ?? "USD");
  const [prints, setPrints] = useState<Printing[]>();
  const [error, setError] = useState("");
  const [attempt, retry] = useState(0);
  const [busy, setBusy] = useState(false);
  const [split, setSplit] = useState(copies > 1);
  const [picks, setPicks] = useState(initial);
  const [selected, select] = useState<Allocation | undefined>(copies === 1 ? initial[0] : undefined);
  const [preview, setPreview] = useState<Printing>();
  const [view, setView] = useState<"Gallery" | "Compare">("Gallery");
  const [query, search] = useState("");
  const [until, setYear] = useState("");
  const [frame, setFrame] = useState("");
  const [finish, setFinish] = useState("");
  const [cap, setCap] = useState("");
  const [sort, setSort] = useState("Newest");
  const [filters, showFilters] = useState(false);
  useEffect(() => {
    let current = true;
    setError("");
    api.paperPrintings(oracleId).then(r => { if (current) { setCurrency(r.currency); setPrints(r.printings); } }, e => { if (current) setError(errorWords(e)); });
    return () => { current = false; };
  }, [oracleId, attempt]);

  const all = prints ?? [];
  const lookup = (p: Allocation) => all.find(i => i.id === p.id && i.finishes.some(f => f.finish === p.finish));
  const price = (p: Allocation) => lookup(p)?.finishes.find(f => f.finish === p.finish)?.cents ?? null;
  const assigned = picks.reduce((n,p) => n + p.quantity, 0);
  const remaining = copies - assigned;
  const subtotal = picks.reduce<number | null>((n,p) => {
    const cents = price(p);
    return n == null || cents == null ? null : n + p.quantity * cents;
  }, remaining && cheapest == null ? null : remaining * (cheapest ?? 0));
  const chosen = selected && lookup(selected);
  const words = query.trim().toLowerCase().replaceAll("#","").split(/\s+/);
  const filtered = all.flatMap(p => {
    const text = [p.set, p.number, p.artist, p.set_name, p.lang].join(" ").toLowerCase();
    if ((until && year(p) > until) || (frame && !p.frame.includes(frame)) || words.some(word => !text.includes(word))) return [];
    const finishes = p.finishes.filter(f => (!finish || f.finish === finish) && (!cap || (f.cents != null && f.cents <= +cap * 100)));
    return finishes.length ? [{ ...p, finishes }] : [];
  });
  const lowest = (p: Printing) => Math.min(...p.finishes.map(f => f.cents ?? Infinity));
  if (sort === "Price ↑") filtered.sort((a,b) => lowest(a) - lowest(b));
  if (sort === "Oldest") filtered.reverse();
  const previewed = preview && filtered.some(p => p.id === preview.id) ? preview : filtered.find(p => p.id === chosen?.id) ?? filtered[0];
  const columns = (Object.keys(labels) as Finish[]).filter(value => filtered.some(p => p.finishes.some(f => f.finish === value)));
  const pick = (p: Printing, finish: Finish) => select({ id:p.id, set:p.set, number:p.number, finish, quantity:1 });
  const visible = selected && filtered.some(p => p.id === chosen?.id && p.finishes.some(f => f.finish === selected.finish));
  const clear = () => { search(""); setYear(""); setFinish(""); setFrame(""); setCap(""); };
  const back = () => copies > 1 && !split ? setSplit(true) : onClose();
  const commit = async (next: Allocation[]) => {
    setBusy(true);
    try { if (await save(next.map(({ id, set, number, finish, quantity }) => ({ id, set, number, finish, quantity })))) onClose(); }
    finally { setBusy(false); }
  };
  function accept() {
    if (split) return void commit(picks.filter(p => p.quantity));
    if (!selected) return;
    if (copies === 1) return void commit([selected]);
    const existing = picks.find(p => p.id === selected.id && p.finish === selected.finish);
    if (existing) setPicks(picks.map(p => p === existing ? { ...p, quantity: p.quantity + 1 } : p));
    else setPicks([...picks, selected]);
    setSplit(true);
  }
  function setCopies(index: number, quantity: number) {
    if (quantity >= 0 && quantity <= remaining + picks[index].quantity)
      setPicks(picks.map((p,i) => index === i ? { ...p, quantity } : p));
  }
  const filter = (label: string, value: string, onChange: (v: string) => void, choices: { label: string; value: string }[]) =>
    <Select fitLabel filterActive={!!value} aria-label={label} value={value} onChange={onChange} options={[{ label, value: "" }, ...choices]} />;
  const footer = <>
    {!repair && (split || copies === 1) && !!initial.length &&
      <Button variant="ghost" disabled={busy} onClick={() => void commit([])}>Use default</Button>}
    <span className={styles.summary}>
      {split ? <>{remaining} default · {money(subtotal,currency)}{cheapest != null && <> · {formatPrice(cheapest * copies,currency)} cheapest</>}</>
        : selected && visible && <>{chosen?.set_name} · {reference(selected)} · {labels[selected.finish]} · {money(price(selected),currency)}</>}
    </span>
    <Button variant="ghost" onClick={back} disabled={busy}>Cancel</Button>
    <Button variant="primary" disabled={busy || !prints || (!split && !visible)} onClick={accept}>
      {split ? "Save printings" : copies === 1 ? "Use printing" : "Add printing"}
    </Button>
  </>;
  return <Dialog width={split ? "wide" : "gallery"} placement={phone ? "sheet" : "center"} busy={busy}
    onClose={onClose} onEscape={back} footer={footer} bodyClassName={styles.body}
    title={<>{name} <span className={styles.count}>{split ? `${copies} copies` : prints && `${filtered.length} of ${all.length} printings`}</span></>}>
    {error ? <ErrorLine action={{ label: "Retry", onAction: () => retry(attempt + 1) }}>{error}</ErrorLine> : !prints ? <Loading /> :
    split ? <>
      <div className={styles.toolbar}>
        <span>{assigned} of {copies} assigned · {picks.filter(p => p.quantity).length} printings</span>
        <Button onClick={() => { select(undefined); setSplit(false); }} disabled={!remaining}>+ Add printing</Button>
      </div>
      {!remaining && <p className={styles.hint}>Reduce a quantity to assign copies to another printing.</p>}
      <div className={styles.split}>
        {picks.map((pick,index) => {
          const p = lookup(pick), cents = price(pick);
          return <div key={index} className={styles.tile}>
            {p?.image_normal && <img alt="" src={p.image_normal} />}
            <b>{p?.set_name ?? "No longer listed"}</b>
            <span>{reference(pick)} · {p?.artist ?? labels[pick.finish]}</span>
            <div className={styles.line}>
              {p && <Select fitLabel aria-label={`Finish for ${reference(p)}`} value={pick.finish}
                options={p.finishes.map(f => ({ label: labels[f.finish], value: f.finish }))}
                onChange={value => setPicks(picks.map((q,i) => i === index ? { ...q, finish: value as Finish } : q))} />}
              {money(cents,currency)}
            </div>
            <div className={styles.line}>
              <Button size="sm" aria-label={`Fewer ${reference(pick)}`} disabled={!pick.quantity} onClick={() => setCopies(index,pick.quantity-1)}>−</Button>
              <TextField type="number" min={0} max={pick.quantity + remaining} aria-label={`Copies of ${reference(pick)}`}
                value={pick.quantity} onChange={e => { const n = +e.target.value; if (Number.isInteger(n)) setCopies(index,n); }} />
              <Button size="sm" aria-label={`More ${reference(pick)}`} disabled={!remaining} onClick={() => setCopies(index,pick.quantity+1)}>+</Button>
              <b>{money(cents == null ? null : cents * pick.quantity,currency)}</b>
            </div>
          </div>;
        })}
        {remaining > 0 && <button type="button" className={styles.empty} onClick={() => { select(undefined); setSplit(false); }}>
          {remaining} with default art<br />+ Choose printing</button>}
      </div>
    </> : <>
      <div className={styles.toolbar}>
        <TextField type="search" placeholder="Set, number or artist" aria-label="Set, number or artist" value={query} onChange={e => search(e.target.value)} />
        {phone && <Button aria-expanded={filters} onClick={() => showFilters(!filters)}>Filters</Button>}
        {(!phone || filters) && <>
          {filter("Year", until, setYear, options(all.map(year)).map(o => ({ ...o, label: `Through ${o.value}` })))}
          {filter("Frame",frame,setFrame, options(["borderless","full art","showcase","extendedart","1993","1997","2003","2015"].filter(v => all.some(p => p.frame.includes(v)))))}
          {filter("Finish",finish,setFinish, Object.entries(labels).map(([value,label]) => ({ value, label })))}
          <TextField type="number" min="0" step="0.01" placeholder={currency === "EUR" ? "Max €" : "Max $"} aria-label="Maximum price" value={cap} onChange={e => setCap(e.target.value)} />
          <Button variant="ghost" onClick={clear}>Clear</Button>
          <Select fitLabel aria-label="Sort printings" options={options(["Newest","Oldest","Price ↑"])} value={sort} onChange={setSort} />
        </>}
        <Segmented label="View printings" value={view} onChange={setView} options={[{value:"Gallery",label:"Gallery"},{value:"Compare",label:"Compare"}]} />
      </div>
      {view === "Compare" && !phone && previewed ? <div className={styles.comparison}>
        <div className={styles.tile}>
          {previewed.image_normal && <img alt={reference(previewed)} src={previewed.image_normal} />}
          <b>{previewed.set_name}</b>
          <span>{reference(previewed)} · {previewed.frame}</span>
          {previewed.artist && <span>Illustrated by {previewed.artist}</span>}
        </div>
        <div className={styles.rows} onMouseLeave={() => setPreview(undefined)}>
          <table>
            <thead><tr><th>Set and artist</th><th>Year</th><th>Number</th>{columns.map(f => <th key={f}>{labels[f]}</th>)}</tr></thead>
            <tbody>{filtered.map(p => <tr key={p.id} data-current={p.id === selected?.id || undefined}
              onMouseEnter={() => setPreview(p)} onFocus={() => setPreview(p)}>
              <td>{p.set_name}<span>{p.artist}</span></td><td>{year(p)}</td><td>{reference(p)}</td>
              {columns.map(value => {
                const quote = p.finishes.find(f => f.finish === value);
                return <td key={value}>{quote ? <button type="button" aria-label={`${reference(p)} ${labels[value]} ${money(quote.cents,currency)}`}
                  aria-pressed={p.id === selected?.id && selected?.finish === value} onClick={() => pick(p, value)}>
                  {money(quote.cents,currency)}</button> : "—"}</td>;
              })}
            </tr>)}</tbody>
          </table>
        </div>
      </div> : <div className={view === "Gallery" ? styles.gallery : styles.compare}>
        {filtered.map(p => {
          const active = !!selected && selected.id === p.id;
          return <div key={p.id} className={styles.tile}>
            <button type="button" className={styles.picture} aria-pressed={active} aria-label={`Select ${p.set_name} ${reference(p)}`}
              onClick={() => pick(p, p.finishes[0].finish)}>
              {p.image_normal ? <img loading="lazy" src={p.image_normal} alt="" /> : "No image"}
              {active && <span>✓</span>}
            </button>
            <div className={styles.caption}>
              <b>{reference(p)}{p.lang !== "en" && ` · ${p.lang}`}</b>
              <span title={p.set_name}>{p.set_name}</span><span>{year(p)} · {p.artist}</span>
            </div>
            <div className={styles.finishes}>{p.finishes.map(({finish,cents}) =>
              <button key={finish} type="button" aria-pressed={active && selected.finish === finish}
                onClick={() => pick(p, finish)}>
                {labels[finish]} {money(cents,currency)}
              </button>)}</div>
          </div>;
        })}
      </div>}
      {!filtered.length && <p>{all.length ? "No matching printings. Clear filters to see all." : "No paper printings are listed for this card."}</p>}
    </>}
  </Dialog>;
}
