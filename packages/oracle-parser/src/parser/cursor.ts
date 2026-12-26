// Backtracking token cursor shared by all parse functions.
//
// Conventions:
//  - Parse functions take a Cursor and return a node or null. On null they
//    must leave the cursor where they found it — use attempt() for that.
//  - fail() records the farthest point reached and what was expected there,
//    so a failed line reports a useful diagnostic instead of "no viable
//    alternative".

import type { PlayerRef } from "../ast.ts";
import type { Token } from "../lexer.ts";
import { tokenCapture, type PrintedCapture } from "../printed/capture.ts";
import type { ImplicitReason } from "../printed/schema.ts";

/** Cursors made while a line session collects (see `collectCursors`). */
let collecting: Cursor[] | undefined;

/** Run fn, adding every cursor it makes (sub-cursors included) to `into`, so a
 * failed line's farthest failure sees every attempt. */
export function collectCursors<T>(into: Cursor[], fn: () => T): T {
  const outer = collecting;
  collecting = into;
  try { return fn(); } finally { collecting = outer; }
}

const PARSER_FRAME = /^\s*at (?:async )?(?:[\w$<>.]+\.)?([\w$]+) \(.*\/parser\/([\w-]+)\.ts:\d+:\d+\)$/;

export class Cursor {
  private position = 0;
  readonly printed: PrintedCapture | undefined;
  private readonly writes: { position: number; start: number; end: number }[] = [];

  get pos(): number { return this.position; }
  set pos(position: number) {
    if (this.printed && position < this.position) {
      while (this.writes.length && this.writes.at(-1)!.position > position) {
        const write = this.writes.pop()!;
        this.printed.rewind(write.start, write.end);
      }
    }
    this.position = position;
  }
  /** Set only while parsing the instructions of a pregame opening-hand action
   * (CR 103.6b), where "the first upkeep" names a turn of the game that has not
   * begun; elsewhere that wording stays unsupported. */
  pregame = false;
  readonly tokens: Token[];
  private farthestPos = 0;
  private farthestExpected: string[] = [];
  /** The call stack of the failure that set `farthestPos`, formatted only
   * when a failed line reports its construct. */
  private farthestTrace?: Error;

  constructor(tokens: Token[]) {
    this.tokens = tokens;
    this.printed = tokenCapture(tokens);
    collecting?.push(this);
  }

  done(): boolean {
    return this.pos >= this.tokens.length;
  }

  peek(offset = 0): Token | undefined {
    return this.tokens[this.pos + offset];
  }

  next(): Token | undefined {
    if (this.done()) return undefined;
    return this.tokens[this.pos++];
  }

  /** Run fn; if it returns null, rewind to where we started. */
  attempt<T>(fn: (c: this) => T | null, origin: "record" | "preserve" = "record"): T | null {
    const start = this.pos;
    const checkpoint = this.printed?.checkpoint();
    const previousWrites = this.writes.length;
    const result = fn(this);
    if (result === null) {
      this.pos = start;
      if (checkpoint !== undefined) {
        this.printed!.rewind(checkpoint);
        // The failed production may have returned null without advancing.
        while (this.writes.length > previousWrites) this.writes.pop();
      }
    } else if (checkpoint !== undefined) {
      if (origin === "record" && result && typeof result === "object" && !Array.isArray(result))
        this.printed!.mark(result, this.tokens.slice(start, this.pos));
      this.noteWrite(checkpoint);
    }
    return result;
  }

  mark<const T extends object>(node: T, start: number, end = this.pos, mode?: "complete-production"): T {
    if (this.printed) {
      const checkpoint = this.printed.checkpoint();
      this.printed.mark(node, this.tokens.slice(start, end), mode);
      this.noteWrite(checkpoint);
    }
    return node;
  }

  markTokens<const T extends object>(node: T, tokens: readonly Token[]): T {
    if (this.printed) {
      const checkpoint = this.printed.checkpoint();
      this.printed.mark(node, tokens);
      this.noteWrite(checkpoint);
    }
    return node;
  }

  fold(node: object, start: number, end = this.pos): void {
    if (this.printed) this.foldTokens(node, this.tokens.slice(start, end));
  }

  foldTokens(node: object, tokens: readonly Token[]): void {
    if (this.printed) {
      const checkpoint = this.printed.checkpoint();
      this.printed.fold(node, tokens);
      this.noteWrite(checkpoint);
    }
  }

  /** Attribute a completing clause to `node`, which may have been rebuilt
   * and so carry no production of its own. */
  complete(node: object, tokens: readonly Token[]): void {
    if (!this.printed) return;
    if (this.printed.origin(node)) return this.foldTokens(node, tokens);
    const checkpoint = this.printed.checkpoint();
    this.printed.hull(node, tokens);
    this.noteWrite(checkpoint);
  }

  foldOrigin(node: object, clause: object): void {
    if (this.printed) {
      const checkpoint = this.printed.checkpoint();
      this.printed.foldOrigin(node, clause);
      this.noteWrite(checkpoint);
    }
  }

  hull<const T extends object>(node: T, start = this.pos, end = this.pos): T {
    if (this.printed) {
      const checkpoint = this.printed.checkpoint();
      this.printed.hull(node, this.tokens.slice(start, end));
      this.noteWrite(checkpoint);
    }
    return node;
  }

  imperativeController(): { player: "you" } {
    return this.implicit({ player: "you" }, "imperative-controller");
  }

  /** An omitted actor after a printed "you" in the same sentence is that
   * subject ("You draw a card and lose 1 life"); otherwise, or when that
   * subject is not kept in the AST, it is the imperative controller. */
  elidedController(previous: PlayerRef | undefined): { player: "you" } {
    const proof = this.printed && previous?.player === "you" && Object.keys(previous).length === 1
      ? this.printed.proof(previous) : undefined;
    if (proof) for (let i = this.pos - 1; i >= 0; i--) {
      const token = this.tokens[i]!;
      if (token.kind === "punct" && token.value === ".") break;
      const at = this.printed!.occurrence(token);
      if (at && proof.some(({ line, index }) => line === at.line && index === at.index))
        return this.alias(previous as { player: "you" }, "imperative-controller");
    }
    return this.imperativeController();
  }

  /** `fallback` applies when the canonical occurrence is not in the final AST. */
  alias<T extends object>(node: T, fallback?: ImplicitReason): T {
    if (!this.printed) return node;
    const checkpoint = this.printed.checkpoint();
    const alias = this.printed.alias(node, fallback);
    this.noteWrite(checkpoint);
    return alias;
  }

  realias(node: object, of: object): void {
    if (this.printed) {
      const checkpoint = this.printed.checkpoint();
      this.printed.realias(node, of);
      this.noteWrite(checkpoint);
    }
  }

  /** `node` says again what `of` printed. */
  repeat(node: object, of: object): void {
    if (!this.printed) return;
    const checkpoint = this.printed.checkpoint();
    this.printed.repeat(node, of);
    this.noteWrite(checkpoint);
  }

  implicit<const T extends object>(node: T, reason: ImplicitReason): T {
    if (this.printed) {
      const checkpoint = this.printed.checkpoint();
      this.printed.implicit(node, reason);
      this.noteWrite(checkpoint);
    }
    return node;
  }

  private noteWrite(start: number): void {
    const end = this.printed!.checkpoint();
    if (end > start) this.writes.push({ position: this.pos, start, end });
  }

  /** Record a failure expectation at the current position; returns null. */
  fail(expected: string): null {
    if (this.pos > this.farthestPos || !this.farthestTrace) {
      this.farthestPos = this.pos;
      this.farthestExpected = [expected];
      // Deep enough that the innermost named parse function is never cut off.
      const limit = Error.stackTraceLimit;
      Error.stackTraceLimit = 1000;
      this.farthestTrace = new Error();
      Error.stackTraceLimit = limit;
    } else if (this.pos === this.farthestPos && !this.farthestExpected.includes(expected)) {
      this.farthestExpected.push(expected);
    }
    return null;
  }

  /** Farthest position any parse attempt reached (for picking best diagnostic). */
  get farthest(): number {
    return this.farthestPos;
  }

  /** The innermost named function of a `parser/` module (other than this
   * one) that recorded the farthest failure, as `module.function`; arrow and
   * anonymous frames are skipped. Renaming a parse function renames the
   * construct that archived failed lines carry. */
  get construct(): string {
    for (const frame of this.farthestTrace?.stack?.split("\n").slice(1) ?? []) {
      const match = PARSER_FRAME.exec(frame);
      if (match && match[2] !== "cursor" && match[1] !== "anonymous") return `${match[2]}.${match[1]}`;
    }
    return "unknown";
  }

  /** The token at the farthest failure, as printed, or "end". */
  get farthestToken(): string {
    const tok = this.tokens[this.farthestPos];
    return tok ? tokenText(tok) : "end";
  }

  errorMessage(offset = 0): string {
    const tok = this.tokens[this.farthestPos];
    const at = tok ? `"${tokenText(tok)}"` : "end of line";
    const expected = this.farthestExpected.length
      ? this.farthestExpected.slice(0, 8).join(" | ") +
        (this.farthestExpected.length > 8 ? ` | … (${this.farthestExpected.length - 8} more alternatives)` : "")
      : "?";
    return `expected ${expected} at ${at} (token ${offset + this.farthestPos})`;
  }

  // -- token-level matchers -------------------------------------------------

  /** Consume a word token whose value is one of `values`; returns it or null. */
  word(...values: string[]): string | null {
    const t = this.peek();
    if (t?.kind === "word" && !t.possessive && values.includes(t.value)) {
      this.pos++;
      return t.value;
    }
    return this.fail(values.length <= 3 ? values.map((v) => `'${v}'`).join("/") : `'${values[0]}'…`);
  }

  /** Consume a possessive word ("owner's" → "owner"). */
  possessive(...values: string[]): string | null {
    const t = this.peek();
    if (t?.kind === "word" && t.possessive && values.includes(t.value)) {
      this.pos++;
      return t.value;
    }
    return this.fail(values.map((v) => `'${v}'s'`).join("/"));
  }

  /** Consume an exact sequence of word values — all or nothing. */
  words(...seq: string[]): boolean {
    const start = this.pos;
    for (const w of seq) {
      if (this.word(w) === null) {
        this.pos = start;
        return false;
      }
    }
    return true;
  }

  /** Consume any word token (non-possessive). */
  anyWord(): { value: string; raw: string } | null {
    const t = this.peek();
    if (t?.kind === "word" && !t.possessive) {
      this.pos++;
      return { value: t.value, raw: t.raw };
    }
    return this.fail("word");
  }

  number(): number | null {
    const t = this.peek();
    if (t?.kind === "number") {
      this.pos++;
      return t.value;
    }
    return this.fail("number");
  }

  punct(value: string): boolean {
    const t = this.peek();
    if (t?.kind === "punct" && t.value === value) {
      this.pos++;
      return true;
    }
    this.fail(`'${value}'`);
    return false;
  }

  symbol(): string | null {
    const t = this.peek();
    if (t?.kind === "symbol") {
      this.pos++;
      return t.value;
    }
    return this.fail("{symbol}");
  }

  selfref(): boolean {
    const t = this.peek();
    if (t?.kind === "selfref" && !t.possessive) {
      this.pos++;
      return true;
    }
    this.fail("~");
    return false;
  }

  selfrefPossessive(): boolean {
    const t = this.peek();
    if (t?.kind === "selfref" && t.possessive) {
      this.pos++;
      return true;
    }
    this.fail("~'s");
    return false;
  }

  /** Peek: is the next token a word with one of these values? */
  isWord(...values: string[]): boolean {
    const t = this.peek();
    return t?.kind === "word" && !t.possessive && values.includes(t.value);
  }

  isPunct(value: string): boolean {
    const t = this.peek();
    return t?.kind === "punct" && t.value === value;
  }
}

function tokenText(tok: Token): string {
  return tok.kind === "word" || tok.kind === "number" ? tok.raw : tok.kind === "symbol" ? `{${tok.value}}` : tok.kind === "selfref" ? "~" : tok.value;
}
