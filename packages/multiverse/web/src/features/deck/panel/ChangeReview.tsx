// The changes waiting on a deck, reviewed together (contract §8): every
// proposal's changes grouped under who proposed them, Keep or Skip on each,
// and one Apply that sends every decision at once. Nothing changes before
// Apply, and one Undo takes the whole review back.

import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, type Proposal, type ProposalItem } from "../../../api/client.ts";
import { errorWords } from "../../../api/transport.ts";
import { useInbox } from "../../../app/Inbox.tsx";
import { href } from "../../../app/routes.ts";
import {
  changesOf, countNote, phrasesOf, proposer, reviewDecisions, tally, waitingProposals,
  type Change, type ChangePhrase, type Verdict,
} from "../../../domain/changeReview.ts";
import { ago } from "../../../domain/time.ts";
import { CardRef, InlineText, ManaCost } from "../../../mtg/index.ts";
import { Button, Byline, TextField, useToast } from "../../../ui/index.ts";
import { useDeck, useDeckState } from "../DeckStore.tsx";
import styles from "./ChangeReview.module.css";

interface Receipt {
  logIds: number[];
  kept: number;
  skipped: number;
  proposals: Array<{ id: number; title: string; kept: ChangePhrase[]; skipped: ChangePhrase[] }>;
  /** The agents among the proposers: they read the decisions and reasons. */
  agents: string[];
}

export function ChangeReview({ heading = "h1", embedded = false }: { heading?: "h1" | "h2"; embedded?: boolean }) {
  const state = useDeckState();
  const { run, deckId } = useDeck();
  const inbox = useInbox();
  const { toast } = useToast();
  const [verdicts, setVerdicts] = useState<ReadonlyMap<string, Verdict>>(new Map());
  const [reasons, setReasons] = useState<ReadonlyMap<string, string>>(new Map());
  const [receipt, setReceipt] = useState<Receipt | null>(null);
  const [busy, setBusy] = useState(false);
  const sending = useRef(false);
  // The toast's Undo outlives this review; the deck store reports errors only while mounted.
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);

  const archived = state.deck.category === "archived";
  const proposals = archived ? [] : waitingProposals(state.proposals);
  const changes = useMemo(() => proposals.flatMap(changesOf), [proposals]);
  const copies = (oracleId: string) => state.cards.filter((c) => c.oracle_id === oracleId && !c.maybe).reduce((n, c) => n + c.quantity, 0);
  const before = state.computed.card_count;
  const count = tally(changes, verdicts, before, copies);
  const note = countNote(formatOf(state.deck.format), before, count.after);
  const H = heading;

  const decide = (keys: string[], verdict: Verdict | null) => setVerdicts((old) => {
    const next = new Map(old);
    for (const key of keys) verdict ? next.set(key, verdict) : next.delete(key);
    return next;
  });
  const open = (list: Change[]) => list.filter((c) => !verdicts.has(c.key)).map((c) => c.key);

  async function apply() {
    if (sending.current || count.kept + count.skipped === 0) return;
    sending.current = true;
    setBusy(true);
    const decided = changes.filter((c) => verdicts.has(c.key));
    const result = await run(() => api.applyReview(deckId, state.deck.revision, reviewDecisions(decided, verdicts, reasons)),
      (words) => `Nothing was applied. ${words}`);
    sending.current = false;
    setBusy(false);
    if (!result) return;
    inbox.apply(result.inbox);
    // Decided changes leave the list; if Undo brings them back, they come back undecided.
    const done = new Set(decided.map((c) => c.key));
    setVerdicts((old) => new Map([...old].filter(([key]) => !done.has(key))));
    setReasons((old) => new Map([...old].filter(([key]) => !done.has(key))));
    const decidedBy = proposals.filter((p) => decided.some((c) => c.proposalId === p.id)).map(proposer);
    const next: Receipt = {
      logIds: result.log_ids,
      kept: count.kept,
      skipped: count.skipped,
      agents: [...new Set(decidedBy.filter((w) => w.agent).map((w) => w.name))],
      proposals: proposals.flatMap((p) => {
        const mine = decided.filter((c) => c.proposalId === p.id);
        if (!mine.length) return [];
        return [{ id: p.id, title: proposalTitle(p),
          kept: phrasesOf(mine.filter((c) => verdicts.get(c.key) === "keep")),
          skipped: phrasesOf(mine.filter((c) => verdicts.get(c.key) === "skip")) }];
      }),
    };
    setReceipt(next);
    toast(applied(next, state.deck.name), { action: { label: "Undo", onAction: () => void undo(next) } });
  }

  async function undo(which: Receipt) {
    if (sending.current) return;
    sending.current = true;
    setBusy(true);
    const result = await run(async () => {
      try {
        return await api.undoReview(deckId, which.logIds);
      } catch (error) {
        if (!mounted.current) toast(`Couldn't undo. ${errorWords(error)}`, { tone: "error" });
        throw error;
      }
    }, (words) => `Couldn't undo. ${words}`);
    sending.current = false;
    setBusy(false);
    if (!result) return;
    inbox.apply(result.inbox);
    setReceipt((r) => (r === which ? null : r));
    const n = which.kept + which.skipped;
    toast(result.skipped.length
      ? `Undid what it could. ${result.skipped.join(". ")}.`
      : `Put back ${n} ${n === 1 ? "change" : "changes"}. ${n === 1 ? "It is" : "They are"} waiting again.`);
  }

  const who = [...new Set(proposals.map((p) => proposer(p).name))];
  const top = <div className={styles.top}><a href={href({ page: "deck", deckId })}>{state.deck.name}</a></div>;

  return (
    <div className={embedded ? `${styles.review} ${styles.embedded}` : styles.review} data-change-review>
      {!embedded && top}
      {changes.length === 0 ? <>
        <H className={styles.title}>Nothing waiting</H>
        <p className={styles.lede}>{receipt
          ? <>You {receipt.kept ? "applied" : "skipped"} <b>{plural(receipt.kept || receipt.skipped, "change")}</b> {receipt.kept ? "to" : "on"} {state.deck.name}. It has <b>{plural(before, "card")}</b>.</>
          : archived ? "This deck is archived, so it takes no changes." : `${state.deck.name} has ${plural(before, "card")}.`}</p>
      </> : <>
        <H className={styles.title}>{plural(changes.length, "change")} waiting</H>
        <p className={styles.lede}>From {who.map((name, i) => <span key={name}>{i > 0 && (i === who.length - 1 ? " and " : ", ")}<b>{name}</b></span>)}. Nothing changes until you apply.</p>
      </>}

      {receipt && <ReceiptView receipt={receipt} busy={busy} onUndo={() => void undo(receipt)} />}

      {proposals.map((p) => {
        const list = changes.filter((c) => c.proposalId === p.id);
        const rest = open(list);
        return (
          <div key={p.id} role="group" className={styles.proposal} aria-label={`Changes from ${proposer(p).name}`}>
            <Who proposal={p} />
            {p.summary && <p className={styles.summary}><InlineText text={p.summary} /></p>}
            {p.stale && <p className={styles.stale}>{staleWords(p)}</p>}
            {list.map((change) => (
              <ChangeRow key={change.key} change={change} agent={proposer(p).agent} verdict={verdicts.get(change.key)} busy={busy}
                reason={reasons.get(change.key) ?? ""}
                onReason={(text) => setReasons((old) => new Map(old).set(change.key, text))}
                onVerdict={(v) => decide([change.key], verdicts.get(change.key) === v ? null : v)} />
            ))}
            {rest.length > 1 && (
              <div className={styles.foot}>
                <Button variant="ghost" size="sm" disabled={busy} onClick={() => decide(rest, "keep")}>Keep the rest</Button>
              </div>
            )}
          </div>
        );
      })}

      {changes.length > 0 && (
        <div className={styles.bar} role="region" aria-label="Apply">
          <p className={styles.count} aria-live="polite">
            <b>Deck {before} → {count.after}</b>
            {note && <span className={note.warn ? styles.warn : undefined}> {note.text}</span>}
            <br />
            {count.kept} kept, {count.skipped} skipped, {count.open} open
          </p>
          {count.open > 0 && <Button disabled={busy} onClick={() => decide(open(changes), "keep")}>Keep all open</Button>}
          <Button variant="primary" disabled={busy || count.kept + count.skipped === 0} onClick={() => void apply()}>
            {count.kept > 0 && count.skipped > 0 ? `Apply ${count.kept} kept, skip ${count.skipped}`
              : count.kept > 0 ? `Apply ${plural(count.kept, "change")}` : count.skipped > 0 ? `Skip ${plural(count.skipped, "change")}` : "Apply"}
          </Button>
        </div>
      )}
    </div>
  );
}

function Who({ proposal }: { proposal: Proposal }) {
  const p = proposer(proposal);
  return (
    <div className={styles.who}>
      <Byline agent={p.agent}><b>{p.name}</b></Byline>
      <span>{p.agent ? `${p.on ? `for ${p.on}, ` : ""}${ago(proposal.created_at)}` : `suggested, ${ago(proposal.created_at)}`}</span>
    </div>
  );
}

function ChangeRow({ change, agent, verdict, reason, busy, onVerdict, onReason }: {
  change: Change; agent: boolean; verdict: Verdict | undefined; reason: string; busy: boolean;
  onVerdict: (v: Verdict) => void; onReason: (text: string) => void;
}) {
  const glyph = change.kind === "add" ? "+" : change.kind === "cut" ? "−" : "⇄";
  const label = phrasesOf([change]).map(phraseWords).join(", ");
  return (
    <div className={styles.change} data-verdict={verdict} data-change={change.key}>
      <span className={styles.glyph} data-kind={change.kind} aria-hidden="true">{glyph}</span>
      <div className={styles.pair}>
        {change.cuts.map((cut) => <Cardlet key={cut.id} item={cut} out />)}
        {change.cuts.length > 0 && change.adds.length > 0 && <Arrow />}
        {change.adds.map((add) => <Cardlet key={add.id} item={add} />)}
        {change.items.filter(i => i.action === "printing").map(i => <div key={i.id}>
          <b>{i.card_name}</b> · {i.printings?.map(p => `${p.quantity} × ${p.set} #${p.number} ${p.finish}`).join(", ") || "Use default printing"}
        </div>)}
        {change.cuts.length > 0 && change.adds.length === 0 && <span className={styles.where}>{change.cuts.every((c) => c.to_maybe) ? "to Maybe" : "out"}</span>}
      </div>
      <div className={styles.decide} role="group" aria-label={label}>
        <button type="button" className={styles.keep} aria-pressed={verdict === "keep"} disabled={busy} onClick={() => onVerdict("keep")}>Keep</button>
        <button type="button" className={styles.skip} aria-pressed={verdict === "skip"} disabled={busy} onClick={() => onVerdict("skip")}>Skip</button>
      </div>
      {change.why.length > 0 && <div className={styles.why}>{change.why.map((text) => <p key={text}><InlineText text={text} /></p>)}</div>}
      {verdict === "skip" && (
        <TextField className={styles.reason} maxLength={500} value={reason} onChange={(e) => onReason(e.target.value)}
          placeholder={agent ? "Why skip? Optional, the agent reads it" : "Why skip? Optional, for your History"} aria-label={`Why skip ${label}, optional`} />
      )}
    </div>
  );
}

function Cardlet({ item, out = false }: { item: ProposalItem; out?: boolean }) {
  return (
    <span className={styles.cardlet} data-out={out || undefined}>
      {item.image_normal ? <img src={item.image_normal} alt="" loading="lazy" decoding="async" /> : <span className={styles.blank} />}
      <span className={styles.direction} aria-hidden="true">{out ? "−" : "+"}</span>
      <span className={styles.card}>
        <span className={styles.name}><CardRef name={item.card_name} card={{ ...item, name: item.card_name }} /></span>
        {item.mana_cost && <span className={styles.cost}><ManaCost cost={item.mana_cost} /></span>}
      </span>
    </span>
  );
}

function Arrow() {
  return (
    <svg className={styles.arrow} width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">
      <path d="M3 9h11M10 5l4 4-4 4" />
    </svg>
  );
}

function ReceiptView({ receipt, busy, onUndo }: { receipt: Receipt; busy: boolean; onUndo: () => void }) {
  return (
    <div className={styles.receipts} aria-label="What you applied">
      {receipt.proposals.map((p) => (
        <div key={p.id} className={styles.receipt}>
          <p>
            <b>{p.title}</b> <span className={styles.quiet}>kept {p.kept.length}, skipped {p.skipped.length}</span>
            <br />
            <span className={styles.phrases}>
              {p.kept.map((ph, i) => <span key={i}>{i > 0 && ", "}<Phrase p={ph} /></span>)}
              {p.kept.length > 0 && "."}
              {p.skipped.length > 0 && <span className={styles.quiet}>{p.kept.length > 0 && " "}Skipped {p.skipped.map(phraseWords).join(", ")}.</span>}
            </span>
          </p>
        </div>
      ))}
      <div className={styles.receiptFoot}>
        <p className={styles.quiet}>{receipt.agents.length > 0 && `${receipt.agents.join(" and ")} ${receipt.agents.length === 1 ? "reads" : "read"} what you kept and skipped, with your reasons.`}</p>
        <Button size="sm" disabled={busy} onClick={onUndo}>Undo</Button>
      </div>
    </div>
  );
}

function Phrase({ p }: { p: ChangePhrase }): ReactNode {
  if (p.printing) return <>Printing for {p.printing}</>;
  if (p.add && p.cut) return <><span className={styles.add}>+ {p.add}</span> for <span className={styles.cut}>{p.cut}</span>{p.maybe && " (to Maybe)"}</>;
  if (p.add) return <span className={styles.add}>+ {p.add}</span>;
  return <><span className={styles.cut}>− {p.cut}</span>{p.maybe && " to Maybe"}</>;
}

/** A phrase in plain words, for labels and the skipped list. */
function phraseWords(p: ChangePhrase): string {
  if (p.printing) return `Printing for ${p.printing}`;
  if (p.add && p.cut) return `${p.add} for ${p.cut}`;
  if (p.add) return `adding ${p.add}`;
  return `${p.maybe ? "moving" : "cutting"} ${p.cut}${p.maybe ? " to Maybe" : ""}`;
}

/** A proposal's name in the receipt: the first sentence of its summary as
 * plain text (card links and emphasis dropped), cut at a word. */
function proposalTitle(p: Proposal): string {
  const line = p.summary.replace(/\[\[([^\]]+)\]\]/g, "$1").replace(/[*_`]/g, "")
    .split("\n").map((l) => l.replace(/^\s*(?:[-+]|\d+\.)\s+/, "").trim()).find(Boolean) ?? "";
  const first = line.split(/(?<=[.!?])\s+(?=[A-Z])/)[0];
  if (!first) return `Changes from ${proposer(p).name}`;
  return first.length > 90 ? `${first.slice(0, 90).replace(/\s+\S*$/, "")}…` : first;
}

function applied(r: Receipt, deck: string): string {
  if (r.kept === 0) return `Skipped ${plural(r.skipped, "change")} on ${deck}`;
  return `Applied ${plural(r.kept, "change")} to ${deck}${r.skipped ? `, skipped ${r.skipped}` : ""}`;
}

function staleWords(p: Proposal): string {
  const names = p.changed_since.slice(0, 3).map((c) => c.card_name);
  const more = p.changed_since.length - names.length;
  if (!names.length) return "You edited the deck after this was proposed. Check the changes still make sense.";
  return `You changed ${names.join(", ")}${more > 0 ? ` and ${more} more` : ""} after this was proposed. Check the changes still make sense.`;
}

function plural(n: number, word: string): string {
  return `${n} ${word}${n === 1 ? "" : "s"}`;
}
