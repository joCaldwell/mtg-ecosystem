// Shared effect context, line-parser registry, step wrapper, actors, and object-ref lists.

import type { Ability, Amount, AnnouncementTime, Duration, Effect, ObjectFilter, ObjectRef, PlayerRef } from "../ast.ts";
import type { Token } from "../lexer.ts";
import { Cursor } from "./cursor.ts";
import { type StackCopyInputProof } from "./stack-copy.ts";
import { isPluralTargetPlayers, parsePluralTargetPlayers } from "./player-targets.ts";
import { parsePlayerGroupActor } from "./player-actors.ts";
import { parsePhrases } from "./filter-lists.ts";
import { parseObjectSelection, parsePlayerRef, parseZoneRef } from "./refs.ts";

// Late-bound full-line parser, used for quoted abilities ("gains '{T}: …'").
// Registered by parser/index.ts to avoid a hard import cycle.
export let lineParser: ((tokens: Token[], options: Token[][]) => Ability | null) | null = null;
export function registerLineParser(fn: (tokens: Token[], options: Token[][]) => Ability | null): void {
  lineParser = fn;
}

export interface EffectContext {
  /** Modal bullet options (token lists), when the line owns "Choose one —" bullets. */
  modalOptions: Token[][];
  /** Subject of the previous step, for "…and gains flying" with elided subject. */
  lastSubject?: ObjectRef;
  /** Actor of a coordinated conjugated verb, e.g. "opponent draws ... and discards". */
  lastPlayer?: PlayerRef;
  /** A token-specific immediate-trigger copy proof, never inherited by a
   * newly created/quoted body. The marker is immutable across backtracking. */
  stackCopyInput?: StackCopyInputProof;
  /** The current body belongs to one proven trigger, never a nested body. */
  triggerScope?: "cast" | "leaves-self" | "dies-self" | "adds-mana-chosen" | "taps-for-mana-chosen" | "stack-single-target" | "enters-permanent" | "first-upkeep" | "declared-attackers";
  /** Only result-table row parsers set this; fresh nested bodies do not inherit it. */
  allowRollAgain?: boolean;
  /** Actor of an elided imperative verb after "[player] may"; set only while
   * parseStep parses the instruction that "may" governs. */
  impliedActor?: PlayerRef;
  /** "You gain life and draw cards equal to its power": the amount printed
   * once after the second verb, read at token `at` and owned by that verb's
   * instruction; the first instruction holds an alias of it. */
  sharedTrailingAmount?: { at: number; end: number; amount: Amount };
}

/** "as you cast this spell" / "as you activate this ability" (CR 601.2, 602.2). */
export function parseAnnouncementTime(c: Cursor): AnnouncementTime | null {
  if (c.words("as", "you", "cast", "this", "spell")) return "casting";
  if (c.words("as", "you", "activate", "this", "ability")) return "activation";
  return null;
}

export interface StepOptions { optionalConsumed?: boolean; leadingDuration?: Duration;
  /** The other player whose "may" governs this instruction. */
  mayActor?: PlayerRef }
export type StepParser = (c: Cursor, ctx: EffectContext, options?: StepOptions) => Effect[] | null;

/** Every step production has the same rollback contract, including context. */
export function transactionalStep(parser: StepParser): StepParser {
  return (c, ctx, options) => {
    const previousSubject = ctx.lastSubject;
    const previousPlayer = ctx.lastPlayer;
    const result = c.attempt(() => parser(c, ctx, options));
    if (result === null) { ctx.lastSubject = previousSubject; ctx.lastPlayer = previousPlayer; }
    return result;
  };
}

/** "target creature and target land" → list; single ref → [ref]. */
export function parseObjectRefList(c: Cursor, parseSelection = parseObjectSelection): ObjectRef[] | null {
  return c.attempt((c): ObjectRef[] | null => {
    const list = parsePhrases<ObjectRef>(c, (c, previous) => {
      const start = c.pos;
      // "All creatures and graveyards": the determiner "all" distributes over
      // the elided "all graveyards", every card in each graveyard (CR 404.1).
      // A zone-qualified first member ("all cards from your hand and
      // graveyards") instead lists zones, which this ellipsis cannot read.
      if (previous?.ref === "all" && !previous.filter.zone && c.word("graveyards") !== null)
        return c.mark<ObjectRef>({ ref: "zone-cards", zone: "graveyard", owner: { player: "each-player" } }, start);
      const ref = parseSelection(c);
      // A pronoun followed by a finite verb is the subject of the next
      // instruction ("tap that creature and it doesn't untap ..."), not
      // another object of this one.
      return previous && ref && beginsNextInstruction(c, ref) ? null : ref;
    });
    if (!list) return null;
    const refs = list.phrases;
    // A slot group owns the entire coordinated card extraction. Combining
    // it with a second ordinary list would erase branch/source scope when
    // its parser rejected mixed conjunctions in the full noun phrase.
    if (refs.length > 1 && refs.some(ref => ref.ref === "card-extraction-group"))
      return c.fail("one complete coordinated card-extraction group");
    shareTrailingCardSource(c, refs, list.lastAt);
    const cardFilters = refs.flatMap(ref => "filter" in ref && ref.filter.cls === "card" ? [ref.filter] : []);
    if (cardFilters.some(hasSelectionPool) && cardFilters.some(filter => !hasSelectionPool(filter)))
      return c.fail("unambiguous source scope for coordinated card selections");
    return refs;
  });
}

/** "Target instant card and target sorcery card from your graveyard": a
 * description that says "card" denotes a card in the zone named with it
 * (CR 109.2a), and the only zone named for the earlier target cards is the
 * one closing the coordinated phrase. Each target keeps its own selection;
 * only that closing zone is shared. Anything else stays unscoped. */
function shareTrailingCardSource(c: Cursor, refs: ObjectRef[], lastStart: number): void {
  const last = refs.at(-1)!;
  if (refs.length < 2 || !("filter" in last) || last.filter.cls !== "card" || !last.filter.zone) return;
  if (!["target", "all", "each"].includes(last.ref) || last.filter.fromAmong || last.filter.relation) return;
  const earlier = refs.slice(0, -1);
  if (!earlier.every(ref => ref.ref === "target" && ref.filter.cls === "card" && !hasSelectionPool(ref.filter))) return;
  // The zone must be the phrase's final words, not an inner qualifier.
  let from = -1;
  for (let i = lastStart; i < c.pos; i++) {
    const token = c.tokens[i];
    if (token.kind === "word" && !token.possessive && token.value === "from") from = i;
  }
  if (from < 0) return;
  const tail = new Cursor(c.tokens.slice(from + 1, c.pos));
  const zone = parseZoneRef(tail);
  if (!zone || !tail.done() || JSON.stringify(zone) !== JSON.stringify(last.filter.zone)) return;
  for (const ref of earlier) if (ref.ref === "target") {
    ref.filter.zone = c.alias(last.filter.zone);
    c.hull(ref.filter);
  }
}

/** `ref`, the last of several joined by "and", is the subject of the verb
 * after it. The singular form of the verb rules out a joint subject: "damage
 * to target creature and that creature loses flying". */
export function beginsNextInstruction(c: Cursor, ref: ObjectRef): boolean {
  if (ref.ref === "it" || ref.ref === "them") return c.isWord(...PRONOUN_SUBJECT_VERBS);
  return (ref.ref === "that" && !ref.plural || ref.ref === "this" || ref.ref === "self") && c.isWord(...SINGULAR_VERBS);
}

const SINGULAR_VERBS = ["assigns", "becomes", "deals", "doesn't", "fights", "gains", "gets", "has", "loses", "phases"];
const PRONOUN_SUBJECT_VERBS = ["doesn't", "don't", "can't", "deals", "deal", "gets", "get", "gains", "gain",
  "loses", "lose", "becomes", "become", "fights", "fight", "has", "have", "phases", "phase"];

/** "Also" is additive only after an earlier sentence of the same text. */
export function followsEarlierSentence(c: Cursor): boolean {
  return c.tokens.slice(0, c.pos).some(token => token.kind === "punct" && token.value === "." || token.kind === "word" && token.value === "if");
}

/** "~ also deals …", "also regenerate …": one more instruction, after an
 * earlier sentence or when a test holds (CR 608.2c); the word adds nothing. */
export function skipAlso(c: Cursor): void {
  if (c.isWord("also") && followsEarlierSentence(c)) c.pos++;
}

function hasSelectionPool(filter: ObjectFilter): boolean {
  return !!(filter.zone || filter.fromAmong || filter.relation ||
    filter.allOf?.some(hasSelectionPool) || filter.anyOf?.every(hasSelectionPool));
}

/** Imperative verbs act for you; coordinated conjugated verbs retain their
 * stated actor. A sentence boundary resets that elision context. */
export function parseActor(c: Cursor, ctx: EffectContext, imperative: string, conjugated: string, allowGroup = false): PlayerRef | null {
  return c.attempt(c => {
    const explicit = (allowGroup ? parsePlayerGroupActor(c, parsePlayerRef) : null) ?? parsePluralTargetPlayers(c) ?? parsePlayerRef(c);
    // "Also" marks an instruction as one more after the earlier ones, which
    // every instruction in sequence already is (CR 608.2c); no operand.
    skipAlso(c);
    const verb = c.word(imperative, conjugated);
    if (!verb) return null;
    const retainsPluralActor = ctx.lastPlayer?.player === "they" || ctx.lastPlayer?.player === "group" || ctx.lastPlayer?.player === "those-players"
      || (!!ctx.lastPlayer && isPluralTargetPlayers(ctx.lastPlayer));
    const who = explicit ?? (verb === imperative && ctx.impliedActor ? ctx.impliedActor
      : verb === imperative && !retainsPluralActor ? c.elidedController(ctx.lastPlayer) : ctx.lastPlayer && c.alias(ctx.lastPlayer));
    if (!who) return c.fail("actor of conjugated effect");
    if (who.player === "group" && !allowGroup) return c.fail("supported grouped-player action");
    if (who.player === "group" && verb !== imperative) return c.fail("plural grouped-player verb");
    ctx.lastPlayer = who;
    return who;
  }, "preserve");
}
