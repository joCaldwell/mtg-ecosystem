import type { ReactNode } from "react";
import type { LogEntry } from "../../api/client.ts";
import { ago } from "../../domain/time.ts";
import { CardRef, InlineText } from "../../mtg/index.ts";
import { changePhrases, type ChangePhrase } from "../../domain/changeReview.ts";
import { Button, Chip } from "../../ui/index.ts";
import { canUndo, documentEditLabel } from "./logText.ts";
import styles from "./LogRow.module.css";

/** Past this many cards a sentence of names stops being readable; the entry's own summary takes over. */
const MAX_NAMED = 3;
/** A proposer's reason is shown under the row only when it is a line, not an essay. */
const SHORT_REASON = 140;

type LogCard = LogEntry["cards"][number];

type Lead = { word: string; tone: "add" | "cut" | "neutral" };

const LEAD: Record<LogEntry["kind"], Lead> = {
  accept: { word: "Kept", tone: "neutral" },
  reject: { word: "Skipped", tone: "neutral" },
  edit: { word: "Edited", tone: "neutral" },
  import: { word: "Imported", tone: "neutral" },
  undo: { word: "Undid", tone: "neutral" },
};

function names(cards: LogCard[]): ReactNode {
  const shown = cards.slice(0, MAX_NAMED);
  const more = cards.length - shown.length;
  return (
    <>
      {shown.map((c, i) => (
        <span key={`${c.oracle_id}-${c.action}`}>
          {i > 0 && (i === shown.length - 1 && !more ? " and " : ", ")}
          <CardRef name={c.card_name} />
        </span>
      ))}
      {more > 0 && ` and ${more} more`}
    </>
  );
}

function cardsPhrase(cards: LogCard[]): ReactNode {
  const parts: Array<[string, LogCard[]]> = [
    ["adding", cards.filter((c) => c.action === "add")],
    ["cutting", cards.filter((c) => c.action === "cut")],
    ["changing the printing of", cards.filter(c => c.action === "printing")],
    ["changing the role of", cards.filter((c) => c.action === "role")],
  ];
  const used = parts.filter(([, list]) => list.length > 0);
  return used.map(([verb, list], i) => (
    <span key={verb}>
      {i > 0 && " and "}
      {verb} {names(list)}
    </span>
  ));
}

/** A decision on proposed changes, phrased the way they were proposed: only
 *  cards proposed together as a swap read "A for B". */
function decisionPhrase(cards: LogCard[]): ReactNode {
  const phrases = changePhrases(cards);
  const shown = phrases.slice(0, MAX_NAMED);
  const more = phrases.length - shown.length;
  const one = (p: ChangePhrase) =>
    p.printing ? <>changing the printing of <CardRef name={p.printing} /></> : p.add && p.add === p.cut ? <>moving <CardRef name={p.add} /> between deck and sideboard</> : p.add && p.cut ? <><CardRef name={p.add} /> for <CardRef name={p.cut} />{p.maybe && " (to Maybe)"}</>
      : p.add ? <>adding <CardRef name={p.add} /></>
      : <>{p.maybe ? "moving" : "cutting"} <CardRef name={p.cut!} />{p.maybe && " to Maybe"}</>;
  return <>{shown.map((p, i) => <span key={i}>{i > 0 && (i === shown.length - 1 && !more ? " and " : ", ")}{one(p)}</span>)}{more > 0 && ` and ${more} more`}</>;
}

/** Everything after the leading word. */
function describe(entry: LogEntry): ReactNode {
  const { kind } = entry;
  // Short entries build a sentence from the rows instead of the saved summary.
  const moved = new Set(entry.cards.filter(c => c.action === "add" || c.action === "cut").map(c => c.oracle_id));
  const cards = entry.cards.filter(c => c.action !== "printing" || c.item_id != null || !moved.has(c.oracle_id));
  // Historical generated summaries also feed agent-facing records. Remove
  // their version markers here and keep optional authored notes as supplied.
  const summary = entry.summary
    .replace(/^(Imported a list) at revision \d+(?=: \+\d+\/−\d+(?:, \d+ quantity change\(s\))?(?:, \d+ role change\(s\))?(?:, \d+ to the maybe list)?$)/, "$1")
    .replace(/^(Forked from "[^\n]*") at its revision \d+(?=(?:, with \d+ deck memor(?:y|ies))?$)/, "$1");
  // The lead word already says "Imported".
  if (kind === "import") return summary.replace(/^Imported /, "") || "a list";
  // Summaries are sentences of their own, so they follow a dash, not the verb directly.
  if (kind === "undo") return `— ${summary.replace(/^Undo of #\d+:\s*/, "")}`;
  if (entry.document_edit_id != null && cards.length === 0) {
    const label = documentEditLabel(summary);
    return label ? `the ${label.charAt(0).toLowerCase()}${label.slice(1)}` : summary;
  }
  if ((kind === "accept" || kind === "reject") && entry.proposal_id != null && cards.length > 0) return decisionPhrase(cards);
  if (cards.length > 0 && cards.length <= MAX_NAMED) return cardsPhrase(cards);
  // Many cards, or none: the entry's own summary says it better than a count.
  return summary ? `— ${summary}` : `${cards.length} cards`;
}

function CardReasons({ cards }: { cards: LogCard[] }) {
  const short = cards.length <= 2 ? cards.filter((c) => c.reason && c.reason.length <= SHORT_REASON) : [];
  // A pair sharing one reason (a suggested swap) says it once, unsigned.
  const shared = short.length === 2 && short[0].reason === short[1].reason;
  const shown = shared ? short.slice(0, 1) : short;
  if (!shown.length) return null;
  return (
    <div className={styles.reasons}>
      {shown.map((c) => (
        <div key={`${c.oracle_id}-${c.action}`} className={styles.cardReason}>
          {cards.length > 1 && !shared && c.action !== "printing" && (
            <span className={styles.sign} aria-label={c.action === "cut" ? "cut" : "add"}>
              {c.action === "cut" ? "−" : "+"}
            </span>
          )}
          <InlineText text={c.reason} />
        </div>
      ))}
    </div>
  );
}

/** One entry of the decisions log (contract §8), compact enough to list dozens. */
export function LogRow({
  entry,
  onUndo,
  onToggleHidden,
  showDeck = false,
}: {
  entry: LogEntry;
  onUndo?: (entry: LogEntry) => void;
  /** Given when the deck publishes its decisions (§18.2): hide this entry from the page, or show it again. */
  onToggleHidden?: (entry: LogEntry) => void;
  showDeck?: boolean;
}) {
  const lead = LEAD[entry.kind];
  const undone = entry.undone_by != null;
  const deck = entry.deck_name ?? "About you";

  return (
    <div className={styles.row}>
      <div className={styles.what}>
        <span className={styles[lead.tone]}>{lead.word}</span> <span className={undone ? styles.dim : undefined}>{describe(entry)}</span>
        {undone && <Chip className={styles.status}>undone</Chip>}
        {onToggleHidden && !!entry.hidden && <Chip className={styles.status}>hidden from the page</Chip>}
      </div>
      <div className={styles.action}>
        {onUndo && !entry.read_only && canUndo(entry) && (
          <Button variant="ghost" size="sm" onClick={() => onUndo(entry)}>
            Undo
          </Button>
        )}
        {onToggleHidden && (
          <Button variant="ghost" size="sm" onClick={() => onToggleHidden(entry)} title="Whether this entry appears on the deck's shared page">
            {entry.hidden ? "Show on page" : "Hide from page"}
          </Button>
        )}
      </div>
      <div className={styles.meta}>
        {entry.decision_reason && <q className={styles.quote}>{entry.decision_reason}</q>}
        <CardReasons cards={entry.cards} />
        <div className={styles.faint}>
          <span>{entry.author_display ?? entry.author}</span>
          {entry.document_edit_id != null && `, via edit ${entry.document_edit_id}`}
          {`, ${ago(entry.ts)}`}
          {showDeck && `, ${deck}`}
        </div>
      </div>
    </div>
  );
}
