import type { ReactNode } from "react";
import { cx } from "./internal.ts";
import styles from "./DiffView.module.css";

type RenderText = (text: string) => ReactNode;

export interface DiffLine {
  kind: "same" | "add" | "del";
  text: string;
}

/** Added and deleted lines. `foldSame` shows only the changes: each run of
 *  unchanged lines becomes one closed row ("4 unchanged lines") that opens
 *  in place. */
export function DiffView({ lines, foldSame = false, className, renderText = text => text }: { lines: DiffLine[]; renderText?: RenderText; foldSame?: boolean; className?: string }) {
  const runs: DiffLine[][] = [];
  for (const line of lines) {
    const run = runs.at(-1);
    if (foldSame && run && run[0].kind === "same" && line.kind === "same") run.push(line);
    else runs.push([line]);
  }
  return (
    <div className={cx(styles.diff, className)}>
      {runs.map((run, i) =>
        foldSame && run[0].kind === "same" ? (
          <details key={i} className={styles.fold}>
            <summary className={styles.summary}>
              {run.length} unchanged {run.length === 1 ? "line" : "lines"}
            </summary>
            {run.map((line, j) => <Line renderText={renderText} key={j} line={line} />)}
          </details>
        ) : (
          <Line renderText={renderText} key={i} line={run[0]} />
        ),
      )}
    </div>
  );
}

function Line({ line, renderText }: { line: DiffLine; renderText: RenderText }) {
  return (
    <div className={cx(styles.line, line.kind === "add" && styles.add, line.kind === "del" && styles.del)}>
      {/* Screen readers get the sign too; sighted users get it as a gutter. */}
      {line.kind !== "same" ? (
        <span className={styles.sign} aria-label={line.kind === "add" ? "added" : "removed"}>
          {line.kind === "add" ? "+" : "−"}
        </span>
      ) : null}
      <LineText text={line.text} renderText={renderText} />
    </div>
  );
}

/** A Markdown list line reads as a bullet, so its hyphen never stacks beside
 *  the gutter's + or −. */
function LineText({ text, renderText }: { text: string; renderText: RenderText }) {
  const item = /^(\s*)[-*+]\s+(.*)$/.exec(text);
  if (!item) return <>{renderText(text)}</>;
  return (
    <span className={styles.item}>
      {item[1] ? <span>{item[1]}</span> : null}
      <span className={styles.bullet} aria-hidden="true">•</span>
      <span>{renderText(item[2])}</span>
    </span>
  );
}
