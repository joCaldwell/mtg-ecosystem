// Mark each new sentence and fold clauses into the sentence they update.
// An attributed loop result skips the whole-result fallback.
import type { Token } from "../lexer.ts";
import type { Sentence } from "../ast.ts";
import type { Cursor } from "./cursor.ts";

const recorded = new WeakSet<readonly Sentence[]>();

export class SentenceRecorder {
  private attributed: boolean | null = null;
  private from: number;
  private before: string[] | null = null;
  private readonly c: Cursor;
  private readonly sentences: Sentence[];
  private readonly modalOptions: Token[][];

  constructor(c: Cursor, sentences: Sentence[], modalOptions: Token[][]) {
    this.c = c;
    this.sentences = sentences;
    this.modalOptions = modalOptions;
    this.from = c.pos;
    this.snapshot();
  }

  private snapshot(): void {
    this.from = this.c.pos;
    this.before = this.c.tokens[this.from]?.provenance
      ? this.sentences.map(sentence => JSON.stringify(sentence))
      : null;
  }

  /** Close the previous loop step (if it consumed tokens) and open the next. */
  step(): void {
    const before = this.before;
    if (this.c.pos > this.from && before !== null) {
      const tokens = this.c.tokens.slice(this.from, this.c.pos);
      const sourceId = tokens[0].provenance?.sourceId;
      if (this.c.printed && this.sentences.length === before.length + 1) {
        const sentence = this.c.mark(this.sentences[before.length], this.from);
        if (this.modalOptions.length && sentence.steps.some(step => step.effect === "modal"))
          this.c.foldTokens(sentence, this.modalOptions.flat());
      } else if (this.c.printed && this.sentences.length === before.length) {
        const updated = this.sentences.filter((sentence, index) => JSON.stringify(sentence) !== before[index]);
        if (updated.length === 1) this.c.foldTokens(updated[0], tokens);
      }
      this.attributed = this.attributed !== false && !!sourceId &&
        tokens.every(token => token.provenance?.sourceId === sourceId);
    }
    this.snapshot();
  }

  /** Mark the accepted result as attributed when all its steps used provenance. */
  finish(result: Sentence[]): Sentence[] {
    this.step();
    if (this.attributed) recorded.add(result);
    return result;
  }
}

/** Mark a single sentence which the loop did not build or could not attribute. */
export function recordWhole(c: Cursor, start: number, result: Sentence[]): void {
  if (recorded.has(result)) return;
  if (result.length === 1) c.mark(result[0], start);
  const tokens = c.tokens.slice(start, c.pos);
  const sourceId = tokens[0]?.provenance?.sourceId;
  if (sourceId === undefined || tokens.some(token => token.provenance?.sourceId !== sourceId)) return;
  recorded.add(result);
}
