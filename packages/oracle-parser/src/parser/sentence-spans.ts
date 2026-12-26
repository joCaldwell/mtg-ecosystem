// Mark each new sentence and fold clauses into the sentence they update.
// An attributed loop result skips the whole-result fallback.
import type { Token } from "../lexer.ts";
import type { Sentence } from "../ast.ts";
import type { Cursor } from "./cursor.ts";

type Fields = Record<string, unknown>;
const object = (value: unknown): value is Fields => typeof value === "object" && value !== null;

const recorded = new WeakSet<readonly Sentence[]>();

/** The objects from the sentence down to the innermost one that holds every
 * change between `before` and `after`; empty when nothing changed. A clause
 * that adds one object to a sentence ("otherwise") states that object. */
function changed(before: unknown, after: Fields): Fields[] {
  if (!object(before)) return [after];
  const keys = [...new Set([...Object.keys(before), ...Object.keys(after)])]
    .filter(key => JSON.stringify(before[key]) !== JSON.stringify(after[key]));
  if (!keys.length) return [];
  const [key] = keys, next = after[key];
  const inner = keys.length === 1 && object(next) && (object(before[key]) || "steps" in after) ? changed(before[key], next) : [];
  return Array.isArray(after) ? inner : [after, ...inner];
}

export class SentenceRecorder {
  private attributed: boolean | null = null;
  private from: number;
  private before: Sentence[] | null = null;
  private readonly starts: number[] = [];
  private several = false;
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
    this.before = this.c.tokens[this.from]?.provenance ? structuredClone(this.sentences) : null;
  }

  /** Where the last sentence of the result begins. */
  lastStart(): number {
    return this.starts[this.sentences.length - 1] ?? this.from;
  }

  /** The last step read several sentences, which begin at these tokens. */
  began(starts: number[]): void {
    this.starts.splice(this.before?.length ?? this.sentences.length, Infinity, ...starts);
    this.several = true;
  }

  /** Close the previous loop step (if it consumed tokens) and open the next.
   * False when it consumed a sentence that states nothing in the result. */
  step(): boolean {
    const { before, from } = this;
    let stated = true;
    if (this.c.pos > from && before !== null) {
      const tokens = this.c.tokens.slice(from, this.c.pos);
      const sourceId = tokens[0].provenance?.sourceId;
      if (!this.several) for (let i = before.length; i < this.sentences.length; i++) this.starts[i] = from;
      if (this.several) this.close(this.sentences.at(-1)!, tokens);
      else if (this.c.printed && this.sentences.length === before.length + 1) {
        const sentence = this.c.mark(this.sentences[before.length], from);
        this.close(sentence, tokens);
        if (this.modalOptions.length && sentence.steps.some(step => step.effect === "modal"))
          this.c.foldTokens(sentence, this.modalOptions.flat());
      } else if (this.sentences.length === before.length) {
        const updated = this.sentences.map((sentence, i) => changed(before[i], sentence as unknown as Fields));
        const [path, second] = updated.filter(path => path.length);
        stated = path !== undefined;
        if (path && !second) {
          const at = this.starts[this.sentences.indexOf(path[0] as unknown as Sentence)];
          // A rebuilt sentence still prints what it did before.
          this.c.mark(path[0], at);
          for (const node of path) this.c.complete(node, tokens);
        }
      }
      this.attributed = this.attributed !== false && !!sourceId &&
        tokens.every(token => token.provenance?.sourceId === sourceId);
    }
    this.several = false;
    this.snapshot();
    return stated;
  }

  /** A step read on past its own full stop ("Spend this mana only …", "It's
   * still a land") also prints the stop that ends what it read. */
  private close(sentence: Sentence, tokens: Token[]): void {
    let quoted = false;
    const stops = tokens.filter(token => {
      if (token.kind !== "punct") return false;
      if (token.value === '"') quoted = !quoted;
      return token.value === "." && !quoted;
    });
    const [inner, last] = stops.slice(-2);
    if (!last || last !== tokens.at(-1)) return;
    const read = (value: unknown): object | undefined => {
      if (!object(value)) return undefined;
      const here = !Array.isArray(value) && this.c.printed!.covers(value, inner) && this.c.printed!.covers(value, tokens.at(-2)!);
      return Object.values(value).map(read).find(node => node) ?? (here ? value : undefined);
    };
    const step = read(sentence.steps);
    if (step) this.c.foldTokens(step, [last]);
  }

  /** Mark the accepted result as attributed when all its steps used provenance. */
  finish(result: Sentence[]): Sentence[] | null {
    if (!this.step()) return this.c.fail("a sentence that states something of the instruction it completes");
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
