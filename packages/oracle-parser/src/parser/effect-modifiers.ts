// Characteristic modifiers, P/T changes, gained/removed abilities, copy/become, fight, and can't restrictions.

import type { AbilityRemoval, Amount, CantAction, GainedAbility, SignedAmount, SpecifiedTokenSpec } from "../ast.ts";
import type { Token } from "../lexer.ts";
import { CARD_TYPES, COLORS, canonicalSubtypeName, singularize } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parseKeyword } from "./keywords.ts";
import { parseCopyExceptions } from "./entry-copy.ts";
import { carryPrintedToken } from "../printed/capture.ts";
import { parseUntargetable } from "./untargetable.ts";
import { parseAllCreatureTypes } from "./type-grants.ts";
import { parseResolvingCharacteristics } from "./resolving-characteristics.ts";
import { parseBecomeChoice } from "./characteristic-choices.ts";
import { isPluralObjectRef } from "./quantified-selections.ts";
import { ownNameAsThisToken } from "./token-names.ts";
import { parseCoordinatedSubjects } from "./subject-lists.ts";
import { parseAbilitiesOf, parseBareSuspendGrant, parseDeferredCostKeyword, parseKeywordChoiceGrant, parseKeywordFamilyRemoval, parseProtectionChoiceGrant } from "./ability-grants.ts";
import { parseAmount, parseDuration, parseObjectRef, parsePlayerRef } from "./refs.ts";
import { type StepParser, followsEarlierSentence, skipAlso, lineParser, parseActor, transactionalStep } from "./effect-core.ts";

export const parseGainControl: StepParser = transactionalStep((c, ctx) => {
  const who = parseActor(c, ctx, "gain", "gains");
  if (!who) return null;
  if (!c.words("control", "of")) return null;
  const what = parseObjectRef(c);
  if (!what) return null;
  return [{ effect: "gain-control", who, what }];
});

function parseSignedAmount(c: Cursor): SignedAmount | null {
  return c.attempt((c): SignedAmount | null => {
    const sign = c.punct("+") ? 1 : c.punct("-") ? -1 : null;
    if (sign === null) return null;
    const amount = parseAmount(c);
    if (!amount) return null;
    return { sign: sign as 1 | -1, amount };
  });
}

/** "+1/+1", "-2/-0", "+X/+X" */
export function parsePtModifier(c: Cursor): { power: SignedAmount; toughness: SignedAmount } | null {
  return c.attempt((c) => {
    const power = parseSignedAmount(c);
    if (!power || !c.punct("/")) return null;
    const toughness = parseSignedAmount(c);
    if (!toughness) return null;
    return { power, toughness };
  });
}

/** keyword-or-quoted ability list after gains/has. */
export function parseGainedAbilities(c: Cursor, options: { allowFreshProtectionChoices: boolean; tokenName?: string } = { allowFreshProtectionChoices: true }): GainedAbility[] | null {
  const parseOne = (c: Cursor): GainedAbility | null => c.attempt(c => {
    if (c.punct('"')) {
      const inner: Token[] = [];
      while (!c.done() && !c.isPunct('"')) inner.push(c.next()!);
      if (!c.punct('"') || !lineParser) return null;
      const body = options.tokenName ? ownNameAsThisToken(inner, options.tokenName) : inner;
      // An ability quoted inside this one uses single quotation marks; within
      // the quoted ability's own text they are its ordinary quotation marks.
      const ability = lineParser(body.map((token): Token => token.kind === "punct" && token.value === "'" ? carryPrintedToken(token, { ...token, value: '"' }) : token), []);
      // The successful production attests to the entire printed body even
      // when the token's self-name was rewritten for the inner parse.
      return ability ? { gained: "quoted", ability: c.markTokens(ability, inner) } : null;
    }
    const abilitiesOf = parseAbilitiesOf(c);
    if (abilitiesOf) return abilitiesOf;
    // Resolution-time forms: never part of a copiable token/emblem definition.
    const choice = options.allowFreshProtectionChoices ? parseKeywordChoiceGrant(c) ?? parseProtectionChoiceGrant(c) : null;
    if (choice) return choice;
    const keyword = parseKeyword(c, options);
    if (keyword) return { gained: "keyword", keyword };
    if (!options.allowFreshProtectionChoices) return null;
    return parseBareSuspendGrant(c) ?? parseDeferredCostKeyword(c);
  });
  return c.attempt(c => {
    const first = parseOne(c);
    if (!first) return null;
    const list = [first];
    for (;;) {
      const next = c.attempt(c => {
        if (c.punct(",")) c.word("and");
        else if (c.word("and") === null) return null;
        return parseOne(c);
      });
      if (!next) break;
      list.push(next);
    }
    return list;
  });
}

export function parseBasePt(c: Cursor): { power: Amount; toughness: Amount } | null {
  return c.attempt(c => {
    if (!c.words("base", "power", "and", "toughness")) return null;
    const power = parseAmount(c);
    if (!power || !c.punct("/")) return null;
    const toughness = parseAmount(c);
    return toughness ? { power, toughness } : null;
  });
}

/** CR 613.1f: removing all abilities or specified abilities, not suppressing
 * their effects retroactively. Choices are made by the stated player.
 * https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt */
export function parseAbilityRemoval(c: Cursor): AbilityRemoval | null {
  return c.attempt((c): AbilityRemoval | null => {
    if (c.words("all", "abilities")) return { removal: "all" };
    if (c.words("all", "other", "abilities")) return { removal: "all-other", than: "abilities-granted-by-this-effect" };
    const family = parseKeywordFamilyRemoval(c);
    if (family) return family;
    if (c.words("your", "choice", "of")) {
      const first = parseKeyword(c);
      if (!first) return null;
      const options = [first];
      let final = false;
      while (!final) {
        if (c.punct(",")) final = c.word("or") !== null;
        else if (c.word("or") !== null) final = true;
        else return null;
        const next = parseKeyword(c);
        if (!next) return null;
        options.push(next);
      }
      return { removal: "choice", who: { player: "you" }, count: { amount: "fixed", value: 1 }, options };
    }
    const abilities = parseGainedAbilities(c, { allowFreshProtectionChoices: false });
    return abilities ? { removal: "listed", abilities } : null;
  });
}

/** Player ability grants are distinct from life gain and object modifiers.
 * Require the player to be printed (or the explicit "you may" already read by
 * the sentence parser); an elided plural "gain" may refer to objects. */
export const parsePlayerGainAbilities: StepParser = transactionalStep((c, ctx, options) => {
  // Bare "Players gain …" grants to every player, as "Players can't …" binds each.
  const printed = parsePlayerRef(c);
  const bare = !printed && c.word("players") !== null;
  const explicit = printed ?? (bare ? { player: "each-player" as const } : null);
  const verb = c.word("gain", "gains");
  if (bare && verb !== "gain") return null;
  if (!verb || (!explicit && (!options?.optionalConsumed || verb !== "gain"))) return null;
  const who = explicit ?? { player: "you" as const };
  const abilities = parseGainedAbilities(c);
  if (!abilities) return null;
  if (who.player === "they") {
    // A bare pronoun cannot choose a player/object semantic domain. Preserve
    // it for binding; neither the last noun nor parser ordering proves it.
    // CR 109.1, 113.1: players are not objects and both may have abilities.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    delete ctx.lastSubject;
    delete ctx.lastPlayer;
    return [{ effect: "gain-abilities", what: { recipient: "they" }, abilities }];
  }
  ctx.lastPlayer = who;
  return [{ effect: "player-gain-abilities", who, abilities }];
});

/** A coordinated subject list has no single subject for a later elided
 * verb, so it leaves none behind. */
export const parseSubjectList: StepParser = transactionalStep((c, ctx) => {
  const effects = parseCoordinatedSubjects(c, { parseObjectRef, parsePlayerRef, parsePtModifier, parseGainedAbilities, parseCantAction });
  if (!effects) return null;
  delete ctx.lastSubject;
  delete ctx.lastPlayer;
  return effects;
});

/** Subject-first characteristic modifiers, with a shared elided subject. */
export const parsePumpOrGain: StepParser = transactionalStep((c, ctx) => {
  let what = c.attempt(parseObjectRef);
  if (!what) {
    // elided subject: "…and gains flying until end of turn"
    if (!ctx.lastSubject) return null;
    what = c.alias(ctx.lastSubject);
  }
  // A floating "each" after a plural subject only marks that the modifier
  // applies to every member, which a pump/grant over a group already means.
  const distributive = isPluralObjectRef(what) && c.word("each") !== null;
  // Distributive "each" restates that a plural subject's members are
  // modified individually, which every such modifier already means.
  if (c.isWord("each")) {
    const next = c.peek(1);
    if (next?.kind !== "word" || next.possessive || !["get", "gain", "have", "lose"].includes(next.value)) return null;
    c.pos++;
  }
  // "Also" marks an addition to an earlier modification; continuous effects
  // are cumulative regardless (CR 613.7), so it adds no separate operand.
  if (c.isWord("also")) {
    const next = c.peek(1);
    if (next?.kind !== "word" || next.possessive || !["gain", "gains", "has", "have", "get", "gets"].includes(next.value)) return null;
    if (next.value.startsWith("get") && !followsEarlierSentence(c)) return null;
    c.pos++;
  }
  const verb = c.word("get", "gets", "gain", "gains", "has", "have", "lose", "loses");
  if (!verb || (distributive && verb.endsWith("s"))) return null;
  if (verb.startsWith("get")) {
    // Modifiers are cumulative (CR 613.4c): "an additional +1/+1" is another
    // ordinary modification beside the earlier one, never a replacement.
    c.words("an", "additional");
    const pt = parsePtModifier(c);
    if (!pt) return null;
    ctx.lastSubject = what;
    const alternative = c.attempt(c => c.word("or") !== null ? parsePtModifier(c) : null);
    if (alternative) return [{ effect: "choice", who: { player: "you" }, options: [
      { effect: "pump", what, power: pt.power, toughness: pt.toughness },
      { effect: "pump", what, power: alternative.power, toughness: alternative.toughness }] }];
    return [{ effect: "pump", what, power: pt.power, toughness: pt.toughness }];
  }
  if (verb === "has" || verb === "have") {
    const pt = parseBasePt(c);
    if (pt) {
      ctx.lastSubject = what;
      return [{ effect: "set-pt", what, ...pt }];
    }
  }
  const allCreatureTypes = parseAllCreatureTypes(c, verb);
  if (allCreatureTypes) {
    ctx.lastSubject = what;
    return [{ effect: "modify-characteristics", what, modifiers: [{ modifier: "types", change: allCreatureTypes }], snapshot: "effect-created" }];
  }
  if (verb === "lose" || verb === "loses") {
    // "This ability" is the resolving ability of the object that has it.
    const itself = (what.ref === "this" || what.ref === "self") && c.words("this", "ability");
    const removal: AbilityRemoval | null = itself ? { removal: "this-ability" } : parseAbilityRemoval(c);
    if (!removal) return null;
    // Only one static modifier group proves which abilities "other" spares.
    if (removal.removal === "all-other") return c.fail("abilities granted by the same effect");
    ctx.lastSubject = what;
    return [{ effect: "lose-abilities", what, removal }];
  }
  const abilities = parseGainedAbilities(c);
  if (!abilities) return null;
  ctx.lastSubject = what;
  return [{ effect: "gain-abilities", what, abilities }];
});

export const parseBecome: StepParser = transactionalStep((c, ctx) => {
  const choice = c.attempt(c => {
    const what = parseObjectRef(c) ?? ctx.lastSubject;
    return what && parseBecomeChoice(c, what, (option, subject) => {
      const effects = parseBecome(option, { ...ctx, lastSubject: subject });
      return effects?.length === 1 ? effects[0] : null;
    });
  });
  if (choice) return [choice];
  const characteristic = parseResolvingCharacteristics(c, ctx.lastSubject, parseGainedAbilities);
  if (characteristic) {
    ctx.lastSubject = characteristic.what;
    return [characteristic];
  }
  const what = parseObjectRef(c) ?? ctx.lastSubject;
  if (!what) return null;
  // "each become a copy" distributes one copy effect over the subjects.
  const eachCopy = c.attempt(c => c.word("each") !== null && c.words("become", "a", "copy", "of") ? true : null);
  if (!eachCopy && c.word("becomes", "become") === null) return null;
  if (!eachCopy) c.word("a", "an");
  if (eachCopy || c.attempt((c) => (c.words("copy", "of") || c.words("copies", "of") ? true : null))) {
    const copyOf = parseObjectRef(c);
    if (!copyOf) return null;
    ctx.lastSubject = what;
    // An exception follows the duration it is printed after (CR 707.9).
    const excepted = c.attempt(c => {
      const duration = parseDuration(c) ?? undefined;
      const exceptions = parseCopyExceptions(c, parseGainedAbilities);
      // It is already on the battlefield, so nothing said of its entry applies.
      return exceptions && !exceptions.entryExceptions.length ? { duration, copyExceptions: exceptions.changes } : null;
    });
    if (!excepted) return [{ effect: "become", what, spec: { copyOf } }];
    return [{ effect: "become", what, spec: { copyOf, copyExceptions: excepted.copyExceptions }, ...(excepted.duration ? { duration: excepted.duration } : {}) }];
  }
  // "a 4/4 green Bear creature (in addition to its other types)"
  const spec = parseTokenSpecLike(c);
  if (!spec) return null;
  const inAddition = c.attempt((c) => {
    if (!c.words("in", "addition", "to") || c.word("its", "their") === null || c.word("other") === null) return null;
    return c.word("types", "colors") as "types" | "colors" | null;
  });
  if (inAddition === "types" && !spec.types?.length && !spec.subtypes?.length) return null;
  if (inAddition === "colors" && !spec.colors?.length) return null;
  ctx.lastSubject = what;
  return [{ effect: "become", what, spec: { ...spec, ...(inAddition ? { inAddition } : {}) } }];
});

export function parseTokenSpecLike(c: Cursor): { types?: string[]; subtypes?: string[]; colors?: SpecifiedTokenSpec["colors"]; power?: Amount; toughness?: Amount } | null {
  return c.attempt((c) => {
    const out: { types: string[]; subtypes: string[]; colors: SpecifiedTokenSpec["colors"]; power?: Amount; toughness?: Amount } = {
      types: [], subtypes: [], colors: [],
    };
    c.attempt((c) => {
      const p = c.number();
      if (p === null || !c.punct("/")) return null;
      const t = c.number();
      if (t === null) return null;
      out.power = c.mark({ amount: "fixed", value: p }, c.pos - 3, c.pos - 2);
      out.toughness = c.mark({ amount: "fixed", value: t }, c.pos - 1);
      return true;
    });
    let consumed = !!out.power;
    for (;;) {
      const t = c.peek();
      if (!t || t.kind !== "word" || t.possessive) break;
      if (COLORS.has(t.value)) { c.pos++; out.colors.push(t.value as SpecifiedTokenSpec["colors"][number]); consumed = true; continue; }
      const singular = singularize(t.value);
      if (CARD_TYPES.has(singular)) { c.pos++; out.types.push(singular); consumed = true; continue; }
      if (c.words("time", "lord")) { out.subtypes.push("Time Lord"); consumed = true; continue; }
      const subtype = canonicalSubtypeName(t.raw);
      if (subtype) { c.pos++; out.subtypes.push(subtype); consumed = true; continue; }
      if (t.value === "and") {
        const next = c.tokens[c.pos + 1];
        if (next?.kind === "word" && (COLORS.has(next.value) || CARD_TYPES.has(singularize(next.value)) || canonicalSubtypeName(next.raw))) { c.pos++; continue; }
      }
      break;
    }
    // "with base power and toughness 4/4"
    c.attempt((c) => {
      if (!c.words("with", "base", "power", "and", "toughness")) return null;
      const p = c.number();
      if (p === null || !c.punct("/")) return null;
      const t = c.number();
      if (t === null) return null;
      out.power = c.mark({ amount: "fixed", value: p }, c.pos - 3, c.pos - 2);
      out.toughness = c.mark({ amount: "fixed", value: t }, c.pos - 1);
      return true;
    });
    if (!consumed) return null;
    // Unmentioned characteristics remain unchanged (CR 205.1, 105.3).
    // Absence of a color change is distinct from explicitly becoming colorless.
    return {
      ...(out.types.length ? { types: out.types } : {}),
      ...(out.subtypes.length ? { subtypes: out.subtypes } : {}),
      ...(out.colors.length ? { colors: out.colors } : {}),
      ...(out.power ? { power: out.power } : {}),
      ...(out.toughness ? { toughness: out.toughness } : {}),
    };
  });
}

export const parseRegenerate: StepParser = transactionalStep((c) => {
  skipAlso(c);
  if (c.word("regenerate", "regenerates") === null) return null;
  const what = parseObjectRef(c);
  if (!what) return null;
  return [{ effect: "regenerate", what }];
});

export const parseFight: StepParser = transactionalStep((c) => {
  const a = parseObjectRef(c);
  if (!a) return null;
  if (c.word("fight", "fights") === null) return null;
  // CR 701.14a: a plural reference to two identified creatures.
  if (c.words("each", "other"))
    return (a.ref === "that" || a.ref === "choice-result") && isPluralObjectRef(a) ? [{ effect: "fight-each-other", what: a }] : null;
  const b = parseObjectRef(c);
  if (!b) return null;
  return [{ effect: "fight", a, b }];
});

export const parseCant: StepParser = transactionalStep((c, ctx) => {
  const indefinite = c.isWord("a", "an");
  let what = parseObjectRef(c);
  if (!what) return null;
  // "Creature spells you cast this turn can't be countered": every spell on
  // the stack was cast this turn (CR 500.2), so the period is the duration.
  const thisTurn = what.ref === "each" && what.filter.cls === "spell" && what.filter.cast !== undefined
    && c.attempt(c => c.words("this", "turn") ? true : null) === true;
  if (c.word("can't") === null) return null;
  const action = parseCantAction(c);
  if (!action) return null;
  if (thisTurn) return action === "be-countered" ? [{ effect: "cant", what, action, duration: { duration: "this-turn" } }] : null;
  // A generic restriction applies to every matching object (e.g. each
  // creature damaged this way after redirection), not one resolution choice.
  // Explicit targets and definite event references retain their cardinality.
  if (indefinite && what.ref === "filter" && what.count.amount === "fixed" && what.count.value === 1)
    what = { ref: "each", filter: what.filter };
  ctx.lastSubject = what;
  return [{ effect: "cant", what, action }];
});

export function parseCantAction(c: Cursor): CantAction | null {
  return c.attempt((c): CantAction | null => {
    if (c.attempt((c) => (c.words("attack", "or", "block") ? true : null))) return "attack-or-block";
    if (c.word("attack") !== null) return "attack";
    if (c.word("block") !== null) return "block";
    if (c.attempt((c) => (c.words("be", "blocked") ? true : null))) return "be-blocked";
    if (c.attempt((c) => (c.words("be", "countered") ? true : null))) return "be-countered";
    if (c.words("be", "copied")) return "be-copied";
    if (c.words("be", "regenerated")) return "be-regenerated";
    if (c.words("be", "sacrificed")) return "be-sacrificed";
    const untargetable = parseUntargetable(c);
    if (untargetable) return untargetable;
    if (c.words("be", "enchanted")) return "be-enchanted";
    if (c.words("be", "equipped")) return "be-equipped";
    if (c.word("untap") !== null) return "untap";
    // "can't become untapped": the same prohibition on its untapping by any
    // means (CR 701.26b), not only during an untap step (502.3).
    if (c.words("become", "untapped")) return "untap";
    if (c.words("phase", "in")) return "phase-in";
    if (c.words("phase", "out")) return "phase-out";
    if (c.word("transform") !== null) return "transform";
    if (c.words("be", "turned", "face", "up")) return "be-turned-face-up";
    if (c.words("become", "suspected")) return "become-suspected";
    return c.fail("can't-action");
  });
}
