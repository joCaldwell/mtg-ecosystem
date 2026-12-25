// Replacement effect entry points, core dispatch, and specialized skip/mana/entry/damage/copy forms.
// Children: replacement-events.ts (watched events/headers), replacement-bodies.ts (quantity/token/body binding).
// CR 614.1, 614.5–6, 614.11, 614.16, 616.1:
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

import type { Duration, Effect, ObjectFilter, ObjectRef, PlayerRef, ReplacementEvent, ReplacementInstruction, Sentence, StaticEffect } from "../ast.ts";
import type { Token } from "../lexer.ts";
import { Cursor } from "./cursor.ts";
import type { EffectContext } from "./effects.ts";
import { parseActionReplacement } from "./replacement-actions.ts";
import { parseAmount, parseCount, parseDuration, parseObjectRef, parsePlayerRef, parseZoneRef } from "./refs.ts";
import { type ParsedHeader, eventObject, eventPlayer, one, parseHeader, word, you } from "./replacement-events.ts";
import { bindBody, containsAnaphor, isEventPlayer, parseQuantityReplacement, parseTokenReplacement } from "./replacement-bodies.ts";

export type ReplacementBodyParser = (c: Cursor, ctx: EffectContext) => Sentence[] | null;
export interface ReplacementOptions {
  leadingDuration?: Duration;
  /** The replacement is a whole static paragraph. */
  paragraph?: boolean;
}
export interface StaticReplacementOptions {
  /** The static replacement completes the cast permission printed before it. */
  afterCastPermission?: boolean;
}
function parseCore(c: Cursor, ctx: EffectContext, parseBody: ReplacementBodyParser, options: ReplacementOptions): { replacement: ReplacementInstruction; duration?: Duration } | null {
  return c.attempt(c => {
    let duration = options.leadingDuration;
    if (!duration) {
      const prefix = c.attempt(c => { const value = parseDuration(c); return value && c.punct(",") ? value : null; });
      if (prefix) duration = prefix;
    }
    const floor = parseLifeFloor(c);
    if (floor) return { replacement: floor, ...(duration ? { duration } : {}) };
    // "Each time X would …" states the recurrence that "if" leaves implicit.
    const occurrence = c.words("the", "next", "time") ? "next" : c.word("if") !== null || c.words("each", "time") ? "each" : null;
    if (!occurrence) return null;
    const headerStart = c.pos;
    for (let comma = headerStart; comma < c.tokens.length; comma++) {
      const token = c.tokens[comma];
      if (token.kind === "punct" && token.value === ".") break;
      if (token.kind !== "punct" || token.value !== ",") continue;
      const header = parseHeader(c.tokens.slice(headerStart, comma));
      if (!header) continue;
      // A comma inside a list ("an Army, Goblin, or Orc you control") also
      // ends a shorter event; that reading has no body.
      const parsed = c.attempt(c => { c.pos = comma + 1; return parseAfterHeader(c, ctx, parseBody, header, occurrence, duration, options); });
      if (parsed) return parsed;
    }
    return null;
  });
}

function parseAfterHeader(c: Cursor, ctx: EffectContext, parseBody: ReplacementBodyParser, header: ParsedHeader,
  occurrence: ReplacementInstruction["occurrence"], leading: Duration | undefined, options: ReplacementOptions): { replacement: ReplacementInstruction; duration?: Duration } | null {
  {
    let duration = leading;
    if (duration && header.duration) return null;
    duration ??= header.duration;
    const bodyStart = c.pos;
    let end = bodyStart;
    let quoted = false;
    for (; end < c.tokens.length; end++) {
      const token = c.tokens[end];
      if (token.kind === "punct" && token.value === '"') quoted = !quoted;
      if (!quoted && token.kind === "punct" && token.value === ".") break;
    }
    const raw = c.tokens.slice(bodyStart, end);
    const body = new Cursor(raw);
    const optional = body.attempt(c => {
      const who = parsePlayerRef(c);
      return who && c.word("may") !== null ? { who, length: c.pos } : null;
    });
    if (optional) body.pos = 0;
    let tokens = optional ? raw.slice(optional.length) : raw;
    if (header.event.event === "tap-for-mana" || header.event.event === "lose-unspent-mana") {
      const replace = optional ? null : header.event.event === "tap-for-mana" ? parseManaReplacement(tokens, header.event) : parseKeptMana(tokens);
      const next = c.tokens[end + 1];
      if (!replace || (next && !(next.kind === "word" && next.value === "activate"))) return null;
      c.pos = end;
      c.punct(".");
      return { replacement: { event: header.event, occurrence, replace, ...(header.condition ? { condition: header.condition } : {}) }, ...(duration ? { duration } : {}) };
    }
    // CR 614.8, 701.19b: "instead" is implicit in regenerating.
    if (header.event.event === "destroy" && !optional && tokens.length === 2 && word(tokens[0], "regenerate") && word(tokens[1], "it")) {
      const next = c.tokens[end + 1];
      if (next && !(next.kind === "word" && next.value === "activate")) return null;
      c.pos = end;
      c.punct(".");
      return { replacement: { event: header.event, occurrence, replace: { replacement: "effects", effects: [{ steps: [{ effect: "regenerate", what: eventObject("affected") }] }] },
        ...(header.condition ? { condition: header.condition } : {}) }, ...(duration ? { duration } : {}) };
    }
    const positions = tokens.flatMap((token, index) => word(token, "instead") ? [index] : []);
    if (positions.length !== 1) return null;
    const position = positions[0];
    // "… instead of putting it anywhere else" restates that every destination
    // of a leaves-the-battlefield event is replaced; the event says so already.
    const elsewhere = tokens.slice(position + 1);
    if (elsewhere.length === 5 && header.event.event === "move-zone" && !header.event.to
      && header.event.from !== "anywhere" && header.event.from?.zone === "battlefield"
      && word(elsewhere[0], "of") && word(elsewhere[1], "putting") && (word(elsewhere[2], "it") || word(elsewhere[2], "them"))
      && word(elsewhere[3], "anywhere") && word(elsewhere[4], "else")) tokens = tokens.slice(0, position);
    // "… instead of putting it into your graveyard" names the discarded
    // card's own destination (CR 701.9a); "anywhere else" covers every one.
    else if (header.event.event === "discard" && header.event.who.player === "you" && word(elsewhere[0], "of") && word(elsewhere[1], "putting") && word(elsewhere[2], "it")
      && ((elsewhere.length === 6 && word(elsewhere[3], "into") && word(elsewhere[4], "your") && word(elsewhere[5], "graveyard"))
        || (elsewhere.length === 5 && word(elsewhere[3], "anywhere") && word(elsewhere[4], "else")))) tokens = tokens.slice(0, position);
    else
    if (position === 0) tokens = tokens.slice(1);
    else if (position === tokens.length - 1) tokens = tokens.slice(0, -1);
    else if (position === tokens.length - 4 && tokens[position + 1]?.kind === "punct"
      && (tokens[position + 1] as Extract<Token, { kind: "punct" }>).value === ","
      && word(tokens[position + 2], "rounded") && (word(tokens[position + 3], "up") || word(tokens[position + 3], "down")))
      tokens = tokens.filter((_, index) => index !== position);
    else return null;
    if (!tokens.length) return null;
    // Optionality belongs to choosing the replacement, not to later actions
    // inside it; preserve an explicit non-you actor by reusing their tokens.
    if (optional && optional.who.player !== "you") tokens = [...raw.slice(0, optional.length - 1), ...tokens];
    const direct = new Cursor(tokens);
    let replace = parseSkip(tokens, header.event, Boolean(optional), ctx, parseBody)
      ?? parseQuantityReplacement(direct, header.event) ?? parseActionReplacement(new Cursor(tokens), header.event)
      ?? parseTokenReplacement(tokens, header.event, ctx, parseBody);
    if (!replace) {
      const nested = new Cursor(tokens);
      const sentences = parseBody(nested, { modalOptions: ctx.modalOptions });
      const effects = sentences && nested.done() ? bindBody(sentences, header.event) : null;
      if (effects) replace = { replacement: "effects", effects };
    }
    const following = c.tokens[end + 1];
    if (options.paragraph && (!replace || replace.replacement === "effects" && following)) {
      const body = parseDrawBody(tokens, c.tokens.slice(end), header.event, ctx, parseBody);
      if (body) { replace = { replacement: "effects", effects: body }; end = c.tokens.length - 1; }
    }
    if (!replace) return null;
    let instructionChoice = optional;
    const outcome = parseEntryOutcome(c.tokens, end + 1, header.event, replace, optional?.who);
    if (outcome) { replace = outcome.replace; end = outcome.end; instructionChoice = null; }
    const after = replace.replacement === "skip" && optional ? parseAfterSkip(c.tokens, end + 1, ctx, parseBody) : null;
    if (after) { replace = { replacement: "skip", after: after.sentences }; end = after.end; }
    const reflexive = replace.replacement === "effects" ? parseReflexiveAfter(c.tokens, end + 1, ctx, parseBody) : null;
    if (reflexive && replace.replacement === "effects") { replace = { ...replace, effects: [...replace.effects, ...reflexive.sentences] }; end = reflexive.end; }
    // A following linked conditional or reflexive trigger can belong inside
    // the replacement body; reject until that scope is represented explicitly.
    // An instruction whose object is this source itself ("Exile ~.") is a
    // separate instruction, not a continuation of the replacement body.
    const next = c.tokens[end + 1], object = c.tokens[end + 2];
    const aboutSource = next?.kind === "word" && !next.possessive && (object?.kind === "selfref" && !object.possessive || word(object, "this"));
    if (next && !(next.kind === "word" && next.value === "activate") && !aboutSource) return null;
    c.pos = end;
    c.punct(".");
    return { replacement: { event: header.event, occurrence, replace,
      ...(header.condition ? { condition: header.condition } : {}),
      ...(instructionChoice ? { optional: { who: isEventPlayer(instructionChoice.who, header.event)
        && ["that-player", "they"].includes(instructionChoice.who.player) ? eventPlayer("actor") : instructionChoice.who } } : {}) }, ...(duration ? { duration } : {}) };
  }
}

/** CR 614.11: what a player does instead of drawing, through the end of the
 * paragraph ("look at the top three cards of your library instead. Put one of
 * those cards into your hand …"). No card is drawn, so an object these
 * sentences refer back to is one they introduced: the first instruction
 * refers to nothing earlier. */
function parseDrawBody(first: Token[], rest: Token[], event: ReplacementEvent, ctx: EffectContext, parseBody: ReplacementBodyParser): Sentence[] | null {
  if (event.event !== "draw" || event.who.player !== "you") return null;
  const c = new Cursor([...first, ...rest]);
  const sentences = parseBody(c, { modalOptions: ctx.modalOptions });
  if (!sentences?.length || !c.done() || sentences[0].condition) return null;
  const [opening] = sentences[0].steps;
  return containsAnaphor("steps" in opening ? opening.steps[0] : opening) ? null : sentences;
}

/** CR 614.10: "that player skips that turn", "you may skip that step",
 * "skips that draw". Skipping a draw and doing something else is replacing
 * the draw with that something else ("instead that player skips that draw
 * and you draw a card"). */
function parseSkip(tokens: Token[], event: ReplacementEvent, optional: boolean, ctx: EffectContext, parseBody: ReplacementBodyParser): ReplacementInstruction["replace"] | null {
  if (event.event !== "begin-time" && event.event !== "draw") return null;
  const c = new Cursor(tokens);
  const who = parsePlayerRef(c);
  if (who ? !isEventPlayer(who, event) || c.word(optional && who.player === "you" ? "skip" : "skips") === null
    : event.who.player !== "you" || c.word("skip") === null) return null;
  if (c.word("that") === null) return null;
  const noun = event.event === "draw" ? "draw" : event.what.kind === "step" ? "step" : "turn";
  if (c.word(noun) === null) return null;
  if (c.done()) return { replacement: "skip" };
  if (event.event !== "draw" || optional || c.word("and") === null) return null;
  const rest = new Cursor(tokens.slice(c.pos));
  const sentences = parseBody(rest, { modalOptions: ctx.modalOptions });
  const effects = sentences && rest.done() ? bindBody(sentences, event) : null;
  return effects && { replacement: "effects", effects };
}

/** "If you do, …" after an optional skip: the next sentence, up to its period. */
function parseAfterSkip(tokens: Token[], start: number, ctx: EffectContext, parseBody: ReplacementBodyParser): { sentences: Sentence[]; end: number } | null {
  const c = new Cursor(tokens.slice(start));
  if (!c.words("if", "you", "do") || !c.punct(",")) return null;
  let end = c.pos;
  while (end < c.tokens.length && !(c.tokens[end].kind === "punct" && (c.tokens[end] as Extract<Token, { kind: "punct" }>).value === ".")) end++;
  const body = new Cursor(c.tokens.slice(c.pos, end));
  const sentences = parseBody(body, { modalOptions: ctx.modalOptions });
  if (!sentences?.length || !body.done() || containsAnaphor(sentences)) return null;
  return { sentences, end: start + end };
}

/** "… exile it instead. When you do, …": CR 603.12, a reflexive ability
 * created by the replacement's own instruction, performed by its controller.
 * It ends the ability and carries no reference into the replaced event. */
function parseReflexiveAfter(tokens: Token[], start: number, ctx: EffectContext, parseBody: ReplacementBodyParser): { sentences: Sentence[]; end: number } | null {
  const c = new Cursor(tokens.slice(start));
  if (!c.isWord("when") || !(word(tokens[start + 1], "you") && word(tokens[start + 2], "do"))) return null;
  const sentences = parseBody(c, { modalOptions: ctx.modalOptions });
  const step = sentences?.length === 1 && sentences[0].steps.length === 1 && !sentences[0].condition ? sentences[0].steps[0] : undefined;
  if (!c.done() || step?.effect !== "create-reflexive-trigger" || step.event.event !== "preceding-action"
    || !step.event.performed || step.event.who.player !== "you" || containsAnaphor(step.effects)) return null;
  const last = tokens[tokens.length - 1];
  return { sentences: sentences!, end: last.kind === "punct" && last.value === "." ? tokens.length - 1 : tokens.length };
}

/** "Damage that would reduce your life total to less than N reduces it to
 * N instead." (CR 120.3a, 614.1a): a replacement of the life total that
 * results from damage, not of the damage and not of other life loss. */
function parseLifeFloor(c: Cursor): ReplacementInstruction | null {
  return c.attempt(c => {
    if (!c.words("damage", "that", "would", "reduce", "your", "life", "total", "to", "less", "than")) return null;
    const below = parseAmount(c);
    if (!below || !c.words("reduces", "it", "to")) return null;
    const amount = parseAmount(c);
    if (!amount || c.word("instead") === null) return null;
    if (!c.punct(".") && !c.done()) return null;
    return { event: { event: "damage-life-reduction", who: you, below }, occurrence: "each", replace: { replacement: "reduce-life-to", amount } };
  });
}

const MANA_COLOR_SYMBOLS: Record<string, string> = { colorless: "C", white: "W", blue: "U", black: "B", red: "R", green: "G" };
/** "That mana becomes colorless instead": the mana the player would lose. */
function parseKeptMana(tokens: Token[]): ReplacementInstruction["replace"] | null {
  const c = new Cursor(tokens);
  if (!c.words("that", "mana", "becomes")) return null;
  const color = c.word(...Object.keys(MANA_COLOR_SYMBOLS));
  return color && c.word("instead") !== null && c.done() ? { replacement: "keep-mana", as: { symbol: MANA_COLOR_SYMBOLS[color] } } : null;
}

/** CR 106.12b. "It" is the tapped permanent. "Twice as much of that mana"
 * scales the event and keeps its types; "instead of any other type" keeps
 * the amount; "… and amount" replaces the whole production, so the new
 * amount must be printed. */
function parseManaReplacement(tokens: Token[], event: Extract<ReplacementEvent, { event: "tap-for-mana" }>): ReplacementInstruction["replace"] | null {
  const c = new Cursor(tokens);
  if (c.word("it") === null || c.word("produces") === null) return null;
  const factor = c.word("twice") !== null ? 2 : c.attempt(c => {
    const count = parseCount(c);
    return count?.amount === "fixed" && count.value > 1 && c.word("times") !== null ? count.value : null;
  });
  if (factor) {
    return c.words("as", "much", "of", "that", "mana") && c.word("instead") !== null && c.done()
      ? { replacement: "modify-quantity", change: { operation: "multiply", factor } } : null;
  }
  let type: { symbol: string } | { choice: "color"; who: PlayerRef };
  let amount: 1 | undefined;
  const symbol = c.symbol();
  if (symbol !== null) {
    if (!["W", "U", "B", "R", "G", "C"].includes(symbol)) return null;
    type = { symbol }; amount = 1;
  } else if (c.words("colorless", "mana")) type = { symbol: "C" };
  else {
    if (c.word("one") !== null) amount = 1;
    if (!c.words("mana", "of", "a", "color", "of", "your", "choice")) return null;
    type = { choice: "color", who: you };
  }
  if (!c.words("instead", "of")) return null;
  if (c.words("any", "other", "type")) {
    if (c.words("and", "amount")) {
      if (!amount || !c.done()) return null;
      if ("symbol" in type) return { replacement: "mana", mana: { mana: "fixed", symbols: [type.symbol] } };
      // The player adding the mana chooses its color; "your" must be that player.
      const yours = event.by?.player === "you" || ("filter" in event.what && event.what.filter.control === "you");
      return yours ? { replacement: "mana", mana: { mana: "any-color", amount: one } } : null;
    }
    // A printed amount without "and amount" would leave the amount unstated.
    if (!c.done() || (amount && !("symbol" in type))) return null;
    return { replacement: "mana-type", type };
  }
  const color = c.word("white", "blue", "black", "red", "green");
  if (!color || c.word("mana") === null || !c.done() || (amount && !("symbol" in type))) return null;
  return { replacement: "mana-type", type, only: color as NonNullable<ObjectFilter["colors"]>[number] };
}

/** "If this land would enter, sacrifice X instead. If you do, put this land
 * onto the battlefield. If you don't, put it into its owner's graveyard."
 * (CR 614.12a, 614.13): the two outcome sentences belong to the replacement
 * and test whether its one action was performed. A printed "may" then makes
 * that action optional, not the replacement: declining leads to the
 * graveyard, never to an unmodified entry. */
function parseEntryOutcome(tokens: Token[], start: number, event: ReplacementEvent, replace: ReplacementInstruction["replace"],
  chooser: PlayerRef | undefined): { replace: ReplacementInstruction["replace"]; end: number } | null {
  if (event.event !== "move-zone" || event.from || event.to?.zone !== "battlefield" || (event.what.ref !== "this" && event.what.ref !== "self")) return null;
  if (replace.replacement !== "effects" || replace.effects.length !== 1 || replace.effects[0].steps.length !== 1) return null;
  const action = replace.effects[0].steps[0];
  if ((action.effect !== "sacrifice" && action.effect !== "discard") || action.who.player !== "you" || (chooser && chooser.player !== "you")) return null;
  const watched = event.what;
  const c = new Cursor(tokens.slice(start));
  const entering = (): boolean => c.word("it") !== null || c.selfref()
    || (watched.ref === "this" && c.words("this", watched.noun));
  if (!c.words("if", "you", "do") || !c.punct(",") || c.word("put") === null || !entering() || !c.words("onto", "the", "battlefield") || !c.punct(".")) return null;
  if (!c.words("if", "you", "don't") || !c.punct(",") || c.word("put") === null || !entering() || c.word("into") === null) return null;
  const graveyard = parseZoneRef(c);
  if (graveyard?.zone !== "graveyard" || graveyard.owner !== "its-owner" || graveyard.position) return null;
  const affected = eventObject("affected");
  const effects: Sentence[] = [
    { steps: [chooser ? { ...action, optional: true } : action] },
    { condition: { condition: "you-do" }, conditionKind: "if", steps: [{ effect: "move-zone", what: affected, to: { zone: "battlefield" } }] },
    { condition: { condition: "you-dont" }, conditionKind: "if", steps: [{ effect: "move-zone", what: affected, to: graveyard }] }];
  return { replace: { replacement: "effects", effects }, end: start + c.pos };
}

function watchesCastThisWay(event: ReplacementEvent): boolean {
  if (event.event !== "move-zone" || !("filter" in event.what)) return false;
  const relation = event.what.filter.relation;
  return relation?.relation === "event-result" && relation.event === "cast";
}

/** Invoke before the enclosing parser consumes an ordinary `if` condition.
 * This owns the complete replacement sentence, including its final period. */
export function parseReplacementSentence(c: Cursor, ctx: EffectContext, parseBody: ReplacementBodyParser, options: ReplacementOptions = {}): Sentence | null {
  return c.attempt(c => {
    const parsed = parseCore(c, ctx, parseBody, options);
    // Without "if", only a printed duration marks this as a resolving effect.
    if (parsed?.replacement.event.event === "damage-life-reduction" && !parsed.duration) return null;
    return parsed && { steps: [{ effect: "create-replacement", ...parsed }] };
  });
}

/** "…, it can't be regenerated this turn, and if it would die this turn,
 * exile it instead." (Disintegrate): a replacement coordinated with the
 * preceding instructions of the same sentence shares their leading
 * condition. Leaves the sentence's final period to the caller. */
export function parseCoordinatedReplacement(c: Cursor, ctx: EffectContext, parseBody: ReplacementBodyParser): Effect[] | null {
  return c.attempt(c => {
    c.punct(",");
    if (c.word("and") === null || !c.isWord("if")) return null;
    const sentence = parseReplacementSentence(c, ctx, parseBody);
    if (!sentence) return null;
    const last = c.tokens[c.pos - 1];
    if (last?.kind === "punct" && last.value === ".") c.pos--;
    return sentence.steps;
  });
}

/** CR 701.10g: to double damage a source would deal, that source deals twice
 * that much damage instead; a replacement effect on all of its damage. A
 * plural subject matches each such source (CR 614.1). */
function parseDoubledDamage(c: Cursor): ReplacementInstruction | null {
  return c.attempt(c => {
    if (!c.words("double", "all", "damage")) return null;
    c.word("that");
    const subject = parseObjectRef(c);
    if (!subject || !c.words("would", "deal")) return null;
    c.punct(".");
    let source: ObjectRef;
    if (subject.ref === "each" && Object.keys(subject).every(key => key === "ref" || key === "filter")) source = { ref: "filter", filter: subject.filter, count: one };
    else if (subject.ref === "self" || subject.ref === "this" || subject.ref === "equipped" || subject.ref === "enchanted") source = subject;
    else return null;
    return { event: { event: "damage", kind: "all", source }, occurrence: "each",
      replace: { replacement: "modify-quantity", change: { operation: "multiply", factor: 2 } } };
  });
}

function parseAdditionalSpellCopy(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    if (!c.words("if", "you", "would", "copy", "a", "spell", "one", "or", "more", "times") || !c.punct(",")
      || !c.words("instead", "copy", "it", "that", "many", "times", "plus", "an", "additional", "time") || !c.punct(".")) return null;
    const retarget = c.words("you", "may", "choose", "new", "targets", "for", "the", "additional", "copy");
    if (retarget && !c.punct(".") || !c.done()) return null;
    // CR 614.1, 707.10c: one replacement augments the pending copy event.
    return { static: "replacement", replacement: {
      event: { event: "copy-spell", who: { player: "you" }, quantity: { op: "ge", value: { amount: "fixed", value: 1 } } },
      occurrence: "each",
      replace: { replacement: "add-spell-copy", ...(retarget ? { mayRetargetAdditional: true } : {}) },
    } };
  });
}

export function parseStaticReplacement(c: Cursor, parseBody: ReplacementBodyParser, options: StaticReplacementOptions = {}): StaticEffect | null {
  if (!options.afterCastPermission) {
    const copies = parseAdditionalSpellCopy(c);
    if (copies) return copies;
  }
  return c.attempt(c => {
    const doubled = options.afterCastPermission ? null : parseDoubledDamage(c);
    if (doubled) return c.done() ? { static: "replacement", replacement: doubled } : null;
    const parsed = parseCore(c, { modalOptions: [] }, parseBody, { paragraph: true });
    if (!parsed || !c.done() || parsed.replacement.occurrence === "next") return null;
    if (watchesCastThisWay(parsed.replacement.event) !== Boolean(options.afterCastPermission)) return null;
    const effect: StaticEffect = { static: "replacement", replacement: parsed.replacement };
    if (!parsed.duration) return effect;
    return parsed.duration.duration === "as-long-as"
      ? { static: "conditional", condition: parsed.duration.condition, effect } : null;
  });
}

/** Keep an unsupported static body from becoming a spell that merely creates
 * the same incomplete replacement. Explicit expiry and next-occurrence
 * effects remain resolution instructions. This check does not consume. */
export function looksLikeStaticReplacement(c: Cursor): boolean {
  const start = c.pos;
  const result = c.attempt(c => {
    if (c.word("if") === null) return null;
    const begin = c.pos;
    for (let end = begin; end < c.tokens.length; end++) {
      const token = c.tokens[end];
      if (token.kind === "punct" && token.value === ".") break;
      if (token.kind !== "punct" || token.value !== ",") continue;
      const header = parseHeader(c.tokens.slice(begin, end));
      if (header) return !header.duration;
    }
    return null;
  });
  c.pos = start;
  return result === true;
}
