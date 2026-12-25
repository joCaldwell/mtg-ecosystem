// Static (continuous) ability entry points, target/conditional guards, and clause grouping.
// Children: static-modifiers.ts (subjects/modifiers/state predicates), static-clauses.ts (base static clauses).

import type { ObjectRef, StaticEffect } from "../ast.ts";
import { Cursor } from "./cursor.ts";
import type { Token } from "../lexer.ts";
import { bindStaticOtherExclusions } from "./other-exclusion.ts";
import { parseCantAction, parseGainedAbilities, parsePtModifier, parseSentences } from "./effects.ts";
import { parseStaticPrevention } from "./prevention.ts";
import { parseStaticReplacement } from "./replacement.ts";
import { parseStaticInsteadAlternative } from "./static-instead.ts";
import { parsePlayPermissionStatic, parsePlayPermissionStaticPrefix } from "./permissions.ts";
import { parseStaticSkip } from "./temporal.ts";
import { parseStaticUntapSuppression } from "./untap.ts";
import { hasValueOfChoice } from "./choices.ts";
import { parseUnlessPayment } from "./payment-choices.ts";
import { hasFreshProtectionChoice } from "./protection.ts";
import { isTargetedPlayerRef, parseCondition, parseDuration, parseObjectRef, parsePlayerRef } from "./refs.ts";
import { parseStaticModifiers, parseStaticSubject } from "./static-modifiers.ts";
import { parseStaticBase } from "./static-clauses.ts";

export function parseStatic(c: Cursor): StaticEffect | null {
  return c.attempt((c): StaticEffect | null => {
    if (c.words("as", "you", "cascade")) {
      if (!c.punct(",") || !c.words("you", "may", "put", "a", "land", "card", "from", "among", "the", "exiled", "cards")
        || !c.words("onto", "the", "battlefield", "tapped")) return null;
      c.punct(".");
      if (!c.done()) return c.fail("end of cascade instruction");
      return { static: "as-cascade", controller: { player: "you" },
        choice: { optional: true, from: { ref: "cascade-exiled-cards" }, filter: { types: ["land"], cls: "card" },
          count: 1, to: "battlefield", tapped: true } };
    }
    // A printed ability never opens with a bare pronoun statement: "It's a …"
    // needs the clause that establishes "it" (a condition, or the preceding
    // instruction it completes), so it is not a free-standing static ability.
    if (c.isWord("it's")) return c.fail("static subject");
    const effect = parseStaticUnbound(c);
    if (!effect) return null;
    if (containsStaticTarget(effect)) return c.fail("static effects without announced targets");
    if (hasValueOfChoice(effect)) return c.fail("static effects without resolution-time value choices");
    return bindStaticOtherExclusions(effect) ?? c.fail("unambiguous other-object exclusion");
  });
}

/** Static abilities do not announce targets (CR 115.1, 604.1). Targets in a
 * granted spell/activated/triggered ability belong to that separate scope.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
function containsStaticTarget(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(containsStaticTarget);
  if ("kind" in value && typeof value.kind === "string" && ["spell", "static", "activated", "triggered", "loyalty", "keywords", "saga", "max-speed", "infinity"].includes(value.kind)) return false;
  // A reflexive ability's targets are chosen as it is put on the stack (603.12, 603.3d).
  if ("effect" in value && value.effect === "create-reflexive-trigger") return false;
  if (("ref" in value && (value.ref === "target" || value.ref === "any-target")) || ("to" in value && value.to === "any-target") ||
      ("player" in value && ["target-player", "target-opponent"].includes(String(value.player)))) return true;
  return Object.values(value).some(containsStaticTarget);
}

export function hasUnsupportedStaticTargets(c: Cursor): boolean {
  const start = c.pos;
  const effect = parseStaticUnbound(c);
  c.pos = start;
  return effect !== null && containsStaticTarget(effect);
}

/** A failed static binding must not turn into a one-shot spell on fallback. */
export function hasUnboundStaticOther(c: Cursor): boolean {
  const start = c.pos;
  const effect = parseStaticUnbound(c);
  c.pos = start;
  return effect !== null && bindStaticOtherExclusions(effect) === null;
}

/** A continuous "has/gets ... if" instruction that fails its complete static
 * grammar must not become a one-shot resolving grant on classifier fallback.
 * Explicit temporary durations remain resolution text. */
export function hasUnsupportedStaticConditional(c: Cursor): boolean {
  const start = c.pos;
  const freshObjectChoice = c.attempt(c => {
    const what = parseStaticSubject(c);
    if (!what || containsStaticTarget(what)) return null;
    const group = parseStaticModifiers(c, what, true);
    return group?.modifiers.some(modifier => modifier.modifier === "abilities" && hasFreshProtectionChoice(modifier.abilities)) ? true : null;
  });
  c.pos = start;
  if (freshObjectChoice) return true;
  const freshPlayerChoice = c.attempt(c => {
    const who = parsePlayerRef(c);
    if (!who || isTargetedPlayerRef(who) || c.word("have", "has") === null) return null;
    const abilities = parseGainedAbilities(c);
    if (!abilities || !hasFreshProtectionChoice(abilities)) return null;
    const duration = parseDuration(c);
    return !duration || duration.duration === "as-long-as" ? true : null;
  });
  c.pos = start;
  if (freshPlayerChoice) return true;
  // CR 508.1g-h / 509.1f-g: these payments are declaration costs, not
  // optional payments made while resolving an instruction (CR 118.12a).
  const declarationCost = c.attempt(c => {
    if (!parseStaticSubject(c) || c.word("can't") === null) return null;
    const action = parseCantAction(c);
    if (!["attack", "block", "attack-or-block"].includes(typeof action === "string" ? action : "") || c.word("unless") === null) return null;
    return parseUnlessPayment(c) ? true : null;
  });
  c.pos = start;
  if (declarationCost) return true;
  const matched = c.attempt(c => {
    const what = parseStaticSubject(c);
    if (!what || what.ref === "target") return null;
    const verb = c.word("has", "have", "get", "gets");
    if (!verb) return null;
    // Ignore durations inside the granted keyword/quoted ability; those do
    // not give this outer grant a resolution-time duration.
    if (verb === "get" || verb === "gets") {
      if (!parsePtModifier(c)) return null;
    } else if (!parseGainedAbilities(c)) return null;
    // Only an outer duration on this first instruction distinguishes a
    // resolving pump. A later sentence's temporary grant, or a duration in
    // a coordinated quoted ability, cannot give the opening static a lifetime.
    // CR 611.3a-b and 614.15 distinguish continually evaluated modifiers from
    // self-replacement effects of a resolving spell/ability.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    let quoted = false;
    const remaining = c.tokens.slice(c.pos).filter(token => {
      if (token.kind === "punct" && token.value === '"') {
        quoted = !quoted;
        return false;
      }
      return !quoted;
    });
    const isWord = (values: string[]) => (token: typeof remaining[number] | undefined) => token?.kind === "word" && !token.possessive && values.includes(token.value);
    const firstIf = remaining.findIndex(isWord(["if"]));
    if (firstIf < 0) return null;
    const firstPeriod = remaining.findIndex(token => token.kind === "punct" && token.value === ".");
    const beforeCondition = remaining.slice(0, firstPeriod < 0 ? firstIf : Math.min(firstIf, firstPeriod));
    const temporary = beforeCondition.some(isWord(["until"])) || beforeCondition.some((token, index) =>
      token.kind === "word" && token.value === "this" && isWord(["turn", "combat"])(beforeCondition[index + 1]));
    return !temporary ? true : null;
  });
  c.pos = start;
  return matched === true;
}

function parseStaticUnbound(c: Cursor): StaticEffect | null {
  return c.attempt((c): StaticEffect | null => {
    const prevention = parseStaticPrevention(c, parseSentences);
    if (prevention) return prevention;
    const permission = parsePlayPermissionStatic(c);
    if (permission) return permission;
    // "If a spell cast this way would be put into your graveyard, exile it
    // instead." is a replacement effect (CR 614.1a) of the same static
    // ability, watching the spells its cast permission lets a player cast.
    const castReplacement = c.attempt((c): StaticEffect | null => {
      const permitted = parsePlayPermissionStaticPrefix(c);
      if (permitted?.static !== "play-permission" || permitted.permission.action !== "cast") return null;
      const rider = parseStaticReplacement(c, parseSentences, { afterCastPermission: true });
      return rider && { static: "group", effects: [permitted, rider] };
    });
    if (castReplacement) return castReplacement;
    const untapSuppression = parseStaticUntapSuppression(c);
    if (untapSuppression) return untapSuppression;
    const damageRetention = c.attempt((c): StaticEffect | null => {
      if (!c.words("damage", "isn't", "removed", "from")) return null;
      const what = parseObjectRef(c);
      if (!what || what.ref !== "self" && what.ref !== "this" || !c.words("during", "cleanup", "steps")) return null;
      c.punct(".");
      return c.done() ? { static: "retain-damage-during-cleanup", what } : null;
    });
    if (damageRetention) return damageRetention;
    const skip = parseStaticSkip(c, { player: parsePlayerRef, condition: parseCondition });
    if (skip) return skip;
    const alternative = parseStaticInsteadAlternative(c, c => parseStaticBase(c) ?? parseStaticGroup(c), (c, what) => parseStaticModifiers(c, what));
    if (alternative) return alternative;
    const effect = parseStaticBase(c) ?? parseStaticGroup(c);
    if (!effect) return null;
    if (c.word("otherwise") === null) return effect;
    c.punct(",");
    const otherwise = parseStaticBase(c);
    if (!otherwise || !c.done()) return null;
    if (effect.static === "conditional") return { ...effect, otherwise };
    if (effect.static === "modify" && effect.condition) {
      if (effect.conditionScope) return c.fail("per-object static otherwise branch");
      const { condition, ...inner } = effect;
      return { static: "conditional", condition, effect: inner, otherwise };
    }
    return c.fail("condition for static otherwise branch");
  });
}

/** Parse independently continuous clauses joined by "and" or a sentence
 * boundary. This grammar never converts resolving Effect nodes into statics.
 * The conjunction inherits only its explicit preceding grammatical subject;
 * pronouns inside granted abilities retain their separate source scope.
 * CR 611.3: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parseStaticGroup(c: Cursor): StaticEffect | null {
  return c.attempt(c => {
    const tokens = c.tokens.slice(c.pos);
    const subjectCursor = new Cursor(tokens);
    const subject = parseStaticSubject(subjectCursor);
    if (!subject || subject.ref === "target") return null;
    const subjectTokens = tokens.slice(0, subjectCursor.pos);
    let quoted = false;
    for (let index = subjectCursor.pos; index < tokens.length; index++) {
      const token = tokens[index];
      if (token.kind === "punct" && token.value === '"') { quoted = !quoted; continue; }
      if (quoted) continue;
      const isAnd = token.kind === "word" && !token.possessive && token.value === "and";
      const isPeriod = token.kind === "punct" && token.value === ".";
      if (!isAnd && !isPeriod) continue;
      let end = index;
      const previous = tokens[end - 1];
      if (previous?.kind === "punct" && previous.value === ",") end--;
      const leftCursor = new Cursor(tokens.slice(0, end));
      const left = parseStaticBase(leftCursor);
      if (!left || !leftCursor.done()) continue;
      // Separate entry replacement abilities can share a paragraph. Their
      // group represents the same entering source, not sequential resolving
      // tap/choose actions (CR 614.1c-d, 614.12, 616.1).
      const entry = isPeriod && (left.static === "enters-tapped" || left.static === "enters-with-counters") &&
        (subject.ref === "this" || subject.ref === "self");
      // A sentence boundary closes a condition's scope: "Equipped creature
      // gets +1/+1. As long as it's red, it has trample." (Tenza, Godo's
      // Maul). Only a conjunction leaves a trailing condition ambiguous.
      const clause = (effect: StaticEffect): boolean => isUngovernedStaticClause(effect) || (isPeriod && isSentenceStaticClause(effect));
      if (!entry && !clause(left)) continue;
      let tail = tokens.slice(index + 1);
      if (entry && tail[0]?.kind === "word" && tail[0].value === "as" && tail[1]?.kind === "word" && tail[1].value === "it")
        tail = [tail[0], ...subjectTokens, ...tail.slice(2)];
      const remaining = staticContinuationTokens(tail, subject, subjectTokens, isAnd);
      if (!remaining) continue;
      const rightCursor = new Cursor(remaining);
      const right = parseStaticUnbound(rightCursor);
      if (!right || !rightCursor.done() || (entry ? right.static !== "as-enters" : !clause(right))) continue;
      // A conditional sentence accepted only at the sentence boundary may
      // name no second singular object: "As long as this Equipment is
      // tapped, it doesn't untap …" leaves "it" ambiguous.
      if (!entry && !isUngovernedStaticClause(right) && namesAnotherObject(tail)) continue;
      if (entry && right.static === "as-enters" && JSON.stringify(right.what) !== JSON.stringify(subject)) continue;
      // "..., where X is ..." can bind the preceding instruction as well.
      // Do not assign a final binding solely to the right clause when a left
      // clause also depends on that same free variable.
      if (containsField(right, "variable", "x") && containsField(left, "amount", "x")) continue;
      // A quoted continuation needs its own enclosure. Keep the inherited
      // subject at the earlier clause so its tokens cannot overlap the grant.
      const printedSubject = "what" in left && left.what;
      if (c.printed && remaining[0] === subjectTokens[0] && printedSubject &&
        typeof printedSubject === "object" && containsField(right, "gained", "quoted")) {
        const inherit = (clause: StaticEffect): void => {
          if (clause.static === "group") clause.effects.forEach(inherit);
          else if ("what" in clause && clause.what && typeof clause.what === "object" &&
            JSON.stringify(clause.what) === JSON.stringify(printedSubject))
            c.realias(clause.what, printedSubject);
        };
        inherit(right);
      }
      c.pos = c.tokens.length;
      return { static: "group", effects: [left, ...(right.static === "group" ? right.effects : [right])] };
    }
    return null;
  });
}

function containsField(value: unknown, key: string, expected: string): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(item => containsField(item, key, expected));
  if (key in value && (value as Record<string, unknown>)[key] === expected) return true;
  return Object.values(value).some(item => containsField(item, key, expected));
}

/** The active-player prefix is represented for continuous modifiers and
 * player ability grants; permissions, prevention and cost rules scoped to a
 * turn keep their own grammars. */
export function isTurnScopedModifier(effect: StaticEffect): boolean {
  if (effect.static === "group") return effect.effects.every(isTurnScopedModifier);
  if (effect.static === "conditional") return !effect.otherwise && isTurnScopedModifier(effect.effect);
  // A static prevention applies to each damage event while the turn condition holds.
  // Combat damage is assigned once, in that turn's combat damage step.
  if (effect.static === "combat-rule" && effect.rule.rule === "damage-assignment-value") return true;
  return effect.static === "modify" || effect.static === "player-abilities" || effect.static === "prevent-damage"
    || effect.static === "activation-timing";
}

function isUngovernedStaticClause(effect: StaticEffect): boolean {
  if (effect.static === "group") return effect.effects.every(isUngovernedStaticClause);
  if (!["modify", "cant", "combat-rule", "untap-step-suppression", "player-abilities", "prohibit", "cast-limit"].includes(effect.static)) return false;
  // A trailing condition could govern the whole conjunction. Keep those
  // forms unsupported until their scope has an explicit representation.
  return !hasOuterCondition(effect);
}

/** Unquoted words that introduce or name a singular object other than the
 * continued subject. */
function namesAnotherObject(tokens: Token[]): boolean {
  let quoted = false;
  return tokens.some(token => {
    if (token.kind === "punct" && token.value === '"') { quoted = !quoted; return false; }
    if (quoted) return false;
    if (token.kind === "selfref") return true;
    return token.kind === "word" && ["this", "that", "target", "another", "enchanted", "equipped"].includes(token.value);
  });
}

/** A complete static sentence whose own condition, leading or trailing,
 * cannot reach a neighbouring sentence. */
function isSentenceStaticClause(effect: StaticEffect): boolean {
  if (effect.static === "group") return effect.effects.every(isSentenceStaticClause);
  if (effect.static === "conditional") return !effect.otherwise && isSentenceStaticClause(effect.effect);
  return ["modify", "cant", "combat-rule", "untap-step-suppression", "player-abilities", "prohibit", "cast-limit"].includes(effect.static);
}

function hasOuterCondition(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(hasOuterCondition);
  if ("gained" in value && value.gained === "quoted") return false;
  if ("condition" in value && value.condition) return true;
  if ("prohibition" in value && "when" in value && value.when) return true;
  return Object.values(value).some(hasOuterCondition);
}

function staticContinuationTokens(tokens: Token[], subject: ObjectRef, subjectTokens: Token[], conjunction: boolean): Token[] | null {
  const word = (token: Token | undefined, value: string) => token?.kind === "word" && !token.possessive && token.value === value;
  // "As long as it's legendary, it gets an additional +2/+2.": both
  // pronouns of a following conditional sentence name the preceding subject.
  // That one sentence is restated with its condition trailing ("Equipped
  // creature gets an additional +2/+2 as long as equipped creature is
  // legendary"), which has the same meaning and keeps the condition inside
  // its own sentence; any later sentence follows unchanged.
  if (!conjunction && word(tokens[0], "as") && word(tokens[1], "long") && word(tokens[2], "as")) {
    const isPunct = (token: Token | undefined, value: string) => token?.kind === "punct" && token.value === value;
    const comma = tokens.findIndex(token => isPunct(token, ",") || isPunct(token, '"') || isPunct(token, "."));
    if (comma < 0 || !isPunct(tokens[comma], ",")) return null;
    let end = tokens.findIndex((token, index) => index > comma && (isPunct(token, ".") || isPunct(token, '"')));
    if (end < 0) end = tokens.length;
    else if (!isPunct(tokens[end], ".")) return null;
    const condition = pronounSubject(tokens.slice(3, comma), subject, subjectTokens) ?? tokens.slice(3, comma);
    const body = pronounSubject(tokens.slice(comma + 1, end), subject, subjectTokens);
    if (!body) return null;
    // "they also have vigilance": "also" only marks the added modification.
    const also = word(body[subjectTokens.length], "also") ? 1 : 0;
    return [...body.slice(0, subjectTokens.length), ...body.slice(subjectTokens.length + also),
      ...tokens.slice(0, 3), ...condition, ...tokens.slice(end)];
  }
  const first = tokens[0];
  if (!first) return null;
  if (first.kind !== "word" || first.possessive) return tokens;
  if (first.value === "its" && ["self", "this", "enchanted", "equipped"].includes(subject.ref)) {
    const last = subjectTokens[subjectTokens.length - 1];
    if (last?.kind === "word" || last?.kind === "selfref")
      return [...subjectTokens.slice(0, -1), { ...last, possessive: true }, ...tokens.slice(1)];
  }
  if (first.value === "it" || first.value === "they") {
    const explicitlyEach = subjectTokens[0]?.kind === "word" && subjectTokens[0].value === "each";
    const plural = subject.ref === "each" ? !explicitlyEach : subject.ref === "them" ? true :
      "count" in subject && subject.count?.amount === "fixed" ? subject.count.value !== 1 :
      ["self", "this", "enchanted", "equipped", "it", "that"].includes(subject.ref) ? false : undefined;
    if (plural === undefined || plural !== (first.value === "they")) return null;
    return [...subjectTokens, ...tokens.slice(1)];
  }
  if (conjunction && ["get", "gets", "has", "have", "gain", "gains", "lose", "loses", "can't", "can", "doesn't", "don't", "must", "attack", "attacks", "block", "blocks"].includes(first.value))
    return [...subjectTokens, ...tokens];
  return tokens;
}

/** Replace a leading "it"/"they" (or "it's"/"they're") with the preceding
 * subject, when its number agrees; null when there is no such pronoun. */
function pronounSubject(tokens: Token[], subject: ObjectRef, subjectTokens: Token[]): Token[] | null {
  const first = tokens[0];
  if (first?.kind !== "word" || first.possessive) return null;
  const contraction = first.value === "it's" ? "is" : first.value === "they're" ? "are" : null;
  const singular = first.value === "it" || first.value === "it's";
  if (!singular && first.value !== "they" && first.value !== "they're") return null;
  if (subject.ref !== "self" && subject.ref !== "this" && subject.ref !== "enchanted" && subject.ref !== "equipped" &&
    !(subject.ref === "each" && subjectTokens[0]?.kind === "word" && subjectTokens[0].value !== "each")) return null;
  if (singular !== (subject.ref !== "each")) return null;
  const verb: Token[] = contraction ? [{ kind: "word", value: contraction, raw: contraction, possessive: false }] : [];
  return [...subjectTokens, ...verb, ...tokens.slice(1)];
}
