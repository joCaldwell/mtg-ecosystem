import { Suspense, useState } from "react";
import { Picker } from "../deck/index.ts";
import type { ReactNode } from "react";
import type { ImportChoices, ImportDiff } from "../../api/client.ts";
import { primaryType, quantityOf, TYPE_GROUPS } from "../../domain/cards.ts";
import { CardRef, ColorIdentity, DeckThumbnail, ManaCost, useCardHover } from "../../mtg/index.ts";
import { Button, Menu, Text } from "../../ui/index.ts";
import styles from "./ImportResult.module.css";

/** Close names offered for one line; past these the list is easier to edit. */
const OFFERED = 3;

interface ResultProps {
  diff: ImportDiff;
  /** A new deck shows its cards; an existing one shows what changes. */
  fresh: boolean;
  choices: ImportChoices;
  onChoose: (choices: ImportChoices) => void;
  onLine: (line: number) => void;
}

/** What the list makes, as the owner's approval of it (contract §12). */
export function ImportResult(props: ResultProps) {
  const [fix, setFix] = useState<NonNullable<ImportDiff["printing_misses"]>[number]>();
  return <>
    <Commanders {...props} />
    {/* Focusable, so the keyboard can scroll it. */}
    <div className={styles.scroll} role="region" aria-label="Import result" tabIndex={0}>
      <Names {...props} />
      {props.diff.printing_misses && <section className={styles.misses}>
        <b>These copies will use default art</b>
        {props.diff.printing_misses.map(m => <div key={m.line_no}>
          <span>{m.raw}</span><Button size="sm" onClick={() => setFix(m)}>Fix printing</Button>
        </div>)}
      </section>}
      {fix && <Suspense fallback={null}><Picker repair name={fix.name} oracleId={fix.oracle_id} onClose={() => setFix(undefined)}
        save={async ([{ set, number, finish }]) => {
          props.onChoose({ ...props.choices, printings: { ...props.choices.printings, [fix.line_no]: { set, number, finish } } });
          return true;
        }} /></Suspense>}
      {props.fresh ? <NewDeck diff={props.diff} /> : <Changes diff={props.diff} />}
      {props.diff.set_aside.length > 0 && <Rows title="Maybe list" rows={props.diff.set_aside.map(c => ({ ...c, detail: c.category }))} />}
    </div>
  </>;
}

function Commanders({ diff, choices, onChoose }: ResultProps) {
  const options = diff.commander_options;
  if (!options.length) return null;
  const chosen = diff.commanders.map(id => options.find(card => card.oracle_id === id)!);
  const choose = (commanders: string[]) => onChoose({ ...choices, commanders });
  const [first] = chosen;
  const partners = options.filter(card => card.pairs);
  const item = (card: typeof first, commanders: string[], checked: boolean) =>
    ({ id: card.oracle_id, label: card.name, checked, onSelect: () => choose(commanders) });
  const leading = options.filter(card => card.leads || card === first).map(card => item(card, [card.oracle_id], card === first));
  const none = { id: "none", label: "No commander", checked: false, separated: true, onSelect: () => choose([]) };
  if (!first) return <div className={styles.commanders}>
    <div className={styles.commander}>
      <Text>{leading.length ? "Which card is the commander?" : "No commander"}</Text>
      {leading.length > 0 && <Menu align="end" label="Choose commander" items={leading} />}
    </div>
  </div>;
  return <div className={styles.commanders}>
    {chosen.map((card, i) => <div key={card.oracle_id} className={styles.commander}>
      <DeckThumbnail cards={[card]} className={styles.art} />
      <div className={styles.who}>
        <Text size="sm" tone="muted" as="div">Commander</Text>
        <Text size="lg" weight="medium" as="div"><CardRef name={card.name} /></Text>
        <ColorIdentity colors={card.color_identity} />
      </div>
      {i === 0 ? <Menu align="end" label="Change" ariaLabel={`Change commander ${card.name}`} items={[...leading, none]} />
        : <Menu align="end" label="Change" ariaLabel={`Change commander ${card.name}`} items={[
          ...partners.map(other => item(other, [first.oracle_id, other.oracle_id], other === card)),
          { id: "none", label: "No second commander", checked: false, separated: true, onSelect: () => choose([first.oracle_id]) },
        ]} />}
    </div>)}
    {chosen.length === 1 && partners.length > 0 && <Menu align="end" variant="ghost" label="Second commander"
      items={partners.map(card => item(card, [first.oracle_id, card.oracle_id], false))} />}
  </div>;
}

function Names({ diff, choices, onChoose, onLine }: ResultProps) {
  const hover = useCardHover();
  const missed = [
    ...diff.unresolved.map(line => ({ ...line, offers: line.suggestions.slice(0, OFFERED).map(name => ({ value: name, name, on: line.used?.name === name })) })),
    // The same printed name on several cards: the id tells apart two that match in full.
    ...diff.ambiguous.map(line => ({ ...line, offers: line.candidates.map(c => ({
      value: c.oracle_id, on: line.used?.oracle_id === c.oracle_id,
      name: line.candidates.some(o => o !== c && o.name === c.name) ? `${c.name} (${c.oracle_id.slice(0, 8)})` : c.name,
    })) })),
  ].sort((a, b) => a.line_no - b.line_no);
  const line = (n: number) => <button type="button" className={styles.line} onClick={() => onLine(n)}>line {n}</button>;
  const leaveOut = (n: number, out: boolean) => {
    const others = (choices.left_out ?? []).filter(other => other !== n);
    onChoose({ ...choices, left_out: out ? [...others, n] : others });
  };
  return <>
    {diff.miscounted.length > 0 && <section className={styles.section}>
      <Text as="h3" size="lg" weight="medium" tone="warn">A card can have 1 to {diff.max_copies.toLocaleString("en")} copies</Text>
      <ul className={styles.names}>{diff.miscounted.map(({ line_no, name, quantity, left_out }) => <li key={line_no} role="group" aria-label={`Line ${line_no}, ${name}`}>
        <span className={styles.written}>{line(line_no)} {left_out ? <s>{quantity} {name}</s> : <>{quantity} {name}</>}</span>
        <span className={styles.options}><Button size="sm" variant="ghost" aria-pressed={left_out} className={styles.option} onClick={() => leaveOut(line_no, !left_out)}>Leave out</Button></span>
      </li>)}</ul>
    </section>}
    {missed.length > 0 && <section className={styles.section}>
      <Text as="h3" size="lg" weight="medium">{missed.length} {missed.length === 1 ? "name" : "names"} didn't match</Text>
      <ul className={styles.names}>{missed.map(({ line_no, name, used, offers }) => {
        // A press shows at once; the result catches up.
        const picked = choices.fixes && Object.hasOwn(choices.fixes, name) ? choices.fixes[name] : undefined;
        const fix = (value: string | null) => onChoose({ ...choices, fixes: { ...choices.fixes, [name]: value } });
        const option = (value: string | null, label: string, on: boolean) => {
          const pressed = picked === undefined ? on : picked === value;
          return <Button key={value} size="sm" variant={value === null ? "ghost" : undefined} aria-pressed={pressed} className={styles.option}
            {...(value === null ? {} : hover(label))} onClick={() => fix(value)}>{label}</Button>;
        };
        return <li key={line_no} role="group" aria-label={`Line ${line_no}, ${name}`}>
          <span className={styles.written}>{line(line_no)} <s>{name}</s></span>
          <span className={styles.options}>{offers.map(o => option(o.value, o.name, o.on))}{option(null, "Leave out", !used)}</span>
        </li>;
      })}</ul>
    </section>}
    {diff.unparsed.length > 0 && <section className={styles.section}>
      <Text as="h3" size="lg" weight="medium">{diff.unparsed.length} {diff.unparsed.length === 1 ? "line isn't a card" : "lines aren't cards"}</Text>
      <ul className={styles.unread}>{diff.unparsed.map(u => <li key={u.line_no}>{line(u.line_no)} <span>{u.raw}</span></li>)}</ul>
    </section>}
    {diff.notes.map(note => <Text key={note} as="p" size="sm" tone="soft">{note}</Text>)}
  </>;
}

function NewDeck({ diff }: { diff: ImportDiff }) {
  const cards = diff.adds.filter(card => card.role !== "commander");
  const types = [...TYPE_GROUPS, "Other"].map(type => ({ type, count: quantityOf(cards.filter(card => primaryType(card.type_line) === type)) })).filter(t => t.count);
  return <Rows title={`${diff.card_count} ${diff.card_count === 1 ? "card" : "cards"}`} rows={cards.map(card => ({ ...card, detail: card.role === "companion" ? "companion" : undefined }))}>
    <Counts counts={types.map(({ type, count }) => [count, plural(type, count)])} />
  </Rows>;
}

function Changes({ diff }: { diff: ImportDiff }) {
  const copies = diff.quantity_changes.map(change => ({ ...change, detail: `${change.from} → ${change.to}` }));
  return <>
    <section className={styles.section}>
      <Text as="h3" size="lg" weight="medium">{diff.card_count} {diff.card_count === 1 ? "card" : "cards"}</Text>
      <Counts counts={([[diff.cut_count, "cut"], [diff.add_count, "added"], [diff.unchanged, "unchanged"]] as [number, string][]).filter(([count]) => count)} />
    </section>
    <Rows title="Cut" tone="cut" rows={[...diff.cuts.map(c => ({ ...c, detail: c.role === "card" ? undefined : c.role })), ...copies.filter(c => c.to < c.from)]} />
    <Rows title="Added" tone="add" rows={[...diff.adds.map(c => ({ ...c, detail: addDetail(c) })), ...copies.filter(c => c.to > c.from)]} />
    <Rows title="New role" rows={diff.role_changes.map(c => ({ ...c, detail: `${c.from} → ${c.to}` }))} />
  </>;
}

function Counts({ counts }: { counts: [number, string][] }) {
  return <p className={styles.counts}>{counts.map(([count, label]) => <span key={label}><b>{count}</b> {label}</span>)}</p>;
}

function Rows({ title, tone, rows, children }: {
  title: string; tone?: "add" | "cut"; children?: ReactNode;
  rows: { oracle_id: string; name: string; quantity?: number; mana_cost?: string | null; detail?: string; side?: true }[];
}) {
  if (!rows.length && !children) return null;
  return <section className={styles.section}>
    <Text as="h3" size="lg" weight="medium" tone={tone}>{title}</Text>
    {children}
    <ul className={styles.cards} data-card-list>{rows.map(card => <li key={`${card.oracle_id}-${card.side}`}>
      <span className={styles.quantity}>{card.quantity}</span>
      <span className={styles.name}><CardRef name={card.name} /></span>
      {card.detail && <span className={styles.detail}>{card.detail}</span>}
      <ManaCost cost={card.mana_cost} />
    </li>)}</ul>
  </section>;
}

function addDetail(card: ImportDiff["adds"][number]): string | undefined {
  // The command zone is not part of any slot, so a category says nothing more there.
  if (card.role !== "card") return card.role;
  if (card.side) return "sideboard";
  return card.slot_name ? `to ${card.slot_name}` : card.category ? `no slot “${card.category}”` : undefined;
}

function plural(type: string, count: number): string {
  const word = type.toLowerCase();
  return count === 1 || type === "Other" ? word : type === "Sorcery" ? "sorceries" : `${word}s`;
}
