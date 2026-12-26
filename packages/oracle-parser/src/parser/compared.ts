// How things compare with other things: "shares a color with it", "with the
// same name as a creature you control", "with greater power than that
// creature", "controlled by different players". Every such phrase has a
// comparison and a standard, and both are read here once, whatever the
// sentence does with them: a quality of a described object, a condition on a
// known one, or a restriction on a whole group (whose standard is each other).
// The standard names no new choice and nothing is targeted by it.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Amount, CharacteristicOperand, Compared, Comparison, Condition, ObjectFilter, ObjectRef, PlayerRef } from "../ast.ts";
import type { ConditionGrammar } from "./conditions.ts";
import { Cursor } from "./cursor.ts";

interface Grammar { parseObjectRef(c: Cursor): ObjectRef | null }
type Scalar = "power" | "toughness" | "mana-value";
type Characteristic = Extract<Compared, { compared: "shares" }>["characteristic"];
type Trait = Characteristic | Scalar;

const TRAITS: [Trait, string[], string[]][] = [
  ["creature-type", ["creature", "type"], ["creature", "types"]], ["card-type", ["card", "type"], ["card", "types"]],
  ["permanent-type", ["permanent", "type"], ["permanent", "types"]], ["land-type", ["land", "type"], ["land", "types"]],
  ["color", ["color"], ["colors"]], ["name", ["name"], ["names"]], ["controller", ["controller"], ["controllers"]],
  ["mana-value", ["mana", "value"], ["mana", "values"]], ["power", ["power"], ["powers"]], ["toughness", ["toughness"], ["toughnesses"]],
];
const isScalar = (trait: Trait): trait is Scalar => trait === "power" || trait === "toughness" || trait === "mana-value";
function parseTrait(c: Cursor, plural = false): Trait | null {
  return TRAITS.find(([, one, many]) => c.words(...plural ? many : one))?.[0] ?? null;
}
/** "power", "power or toughness": one quality, or either of two. */
function parseTraits(c: Cursor, plural = false): Trait[] | null {
  const first = parseTrait(c, plural);
  if (!first) return null;
  const second = c.attempt(c => c.word("or") !== null ? parseTrait(c, plural) : null);
  return second === first ? null : second ? [first, second] : [first];
}

/** The standard of a comparison. A queried set is not a new choice. Close
 * definite nouns before parsing outer qualifiers: in Harness Storm, "from your
 * graveyard" qualifies the eligible card, not "that spell". Token slices
 * retain target provenance. */
function parseStandard(c: Cursor, g: Grammar): CharacteristicOperand | null {
  if (c.attempt(c => c.words("each", "other") && (c.done() || c.isPunct(",") || c.isPunct(".")) ? true : null)) return { operand: "each-other" };
  return c.attempt((c): CharacteristicOperand | null => {
    const start = c.pos;
    let length: number | undefined;
    if (c.peek()?.kind === "selfref" || c.isWord("it", "them")) length = 1;
    else if (c.isWord("this", "that", "those", "enchanted", "equipped")) length = 2;
    else if (c.isWord("the")) {
      const next = c.peek(1), noun = c.peek(2);
      if (next?.kind === "word" && ["exiled", "revealed", "discarded", "sacrificed", "destroyed"].includes(next.value)
        && noun?.kind === "word" && ["card", "cards"].includes(noun.value)) length = 3;
    }
    let what: ObjectRef | null;
    if (length !== undefined) {
      const limited = new Cursor(c.tokens.slice(start, start + length));
      what = g.parseObjectRef(limited);
      if (!what || !limited.done()) return null;
      c.pos += length;
      // A fresh eligibility qualifier could describe either this operand or
      // the outer candidate. Spatial/pool tails remain outer syntax, but
      // ambiguous characteristic tails must not be attached by proximity.
      const tail = c.peek(1);
      if (c.isWord("with") || (c.isWord("and") && tail?.kind === "word" && tail.value === "with")) return null;
    } else {
      what = g.parseObjectRef(c);
      if (!what) return null;
      // Post-operand coordinated qualifiers have ambiguous attachment.
      for (let end = start + 1; end < c.pos; end++) {
        const token = c.tokens[end];
        if (token.kind !== "word" || token.possessive || token.value !== "and") continue;
        const before = new Cursor(c.tokens.slice(start, end));
        if (g.parseObjectRef(before) && before.done()) return null;
      }
    }
    if (what.ref === "them" || what.ref === "rest" || what.ref === "card-extraction-group"
      || (what.ref === "that" && what.plural) || ((what.ref === "related" || what.ref === "choice-result" || what.ref === "copy-result") && what.number === "plural")) return null;
    if (("upTo" in what && what.upTo) || ("groupConstraints" in what && what.groupConstraints)
      || ("count" in what && what.count && (what.count.amount !== "fixed" || what.count.value !== 1))) return null;
    if (what.ref === "filter" || what.ref === "each" || what.ref === "all") {
      const first = c.tokens[start];
      const every = first?.kind === "word" && ["each", "all"].includes(first.value);
      return { operand: "matching-set", filter: what.filter, quantifier: every ? "every" : "any" };
    }
    return { operand: "object", what };
  });
}

/** "a creature you control or a creature card in your graveyard": one negated
 * existential across both comparison sets (CR 201.2a, 603.4). Each alternative
 * is a complete phrase; a shared final zone or controller is never assumed. */
function parseEitherStandard(c: Cursor, g: Grammar): CharacteristicOperand | null {
  return c.attempt(c => {
    const end = c.tokens.findIndex((token, i) => i >= c.pos && token.kind === "punct" && token.value === ",");
    if (end < 0) return null;
    const phrase = c.tokens.slice(c.pos, end);
    const or = (token: typeof phrase[number]) => token.kind === "word" && !token.possessive && token.value === "or";
    const separator = phrase.findIndex(or);
    if (separator < 1 || phrase.slice(separator + 1).some(or)) return null;
    const sides = [phrase.slice(0, separator), phrase.slice(separator + 1)].map(tokens => {
      const side = new Cursor(tokens);
      const standard = parseStandard(side, g);
      return standard?.operand === "matching-set" && standard.quantifier === "any" && side.done() ? standard.filter : null;
    });
    const [first, second] = sides;
    if (!first || !second || (!first.control && !first.zone) || !second.zone) return null;
    c.pos = end;
    return { operand: "matching-set", filter: { anyOf: [first, second] }, quantifier: "any" };
  });
}

interface Said {
  how: "shares" | "differs" | "gt" | "ge" | "lt" | "le";
  traits: Trait[];
  /** null: the words print no standard. */
  standard: CharacteristicOperand | null;
  denied: boolean;
  among?: true;
  /** "with the same name", not "that has the same name". */
  noun?: true;
}

const DEGREES = { greater: "gt", lesser: "lt", less: "lt" } as const;
/** "greater", "less", "equal or lesser", "greater than or equal to". */
function parseDegree(c: Cursor): "gt" | "ge" | "lt" | "le" | null {
  return c.attempt(c => {
    const inclusive = c.words("equal", "or");
    const degree = c.word("greater", "lesser", "less") as keyof typeof DEGREES | null;
    return degree && (inclusive ? (degree === "greater" ? "ge" : "le") : DEGREES[degree]);
  });
}

/** One comparison from its verb or preposition on: "with ...", "that shares
 * ...", "doesn't have ...", "controlled by the same player". */
function parseSaid(c: Cursor, g: Grammar, asCondition: boolean): Said | null {
  return c.attempt((c): Said | null => {
    if (!asCondition && c.words("controlled", "by")) {
      const how = c.words("the", "same", "player") ? "shares" : c.words("different", "players") ? "differs" : null;
      return how && { how, traits: ["controller"], standard: null, denied: false };
    }
    const preposition = !asCondition && c.word("with") !== null;
    const noun = preposition ? { noun: true as const } : {};
    const that = !asCondition && !preposition && c.word("that") !== null;
    let denied = !preposition && (c.word("doesn't", "don't") !== null || c.words("does", "not") || c.words("do", "not"));
    /** The standard after `words`; null when they are not there, false when it can't be read. */
    const standard = (...words: string[]): CharacteristicOperand | null | false => {
      if (c.word(...words) === null) return null;
      if (c.words("one", "another")) return { operand: "each-other" };
      return (denied && asCondition ? parseEitherStandard(c, g) : null) ?? parseStandard(c, g) ?? false;
    };
    if (!preposition && c.word("share", "shares", "sharing") !== null) {
      // "shares one of those types with it": a card type from the preceding type list.
      const among = !denied && c.words("one", "of", "those", "types");
      const none = !denied && !among && c.word("no") !== null;
      // "shares at least one creature type with it" is "shares a creature type".
      if (!among && !none && c.word("a", "an") === null && !(!denied && c.words("at", "least", "one"))) return null;
      const traits: Trait[] | null = among ? ["card-type"] : parseTraits(c, none);
      if (none) denied = true;
      const than = traits && standard("with");
      if (!traits || than === false || (among && than?.operand !== "object")) return null;
      return { how: "shares", traits, standard: than, denied, ...(among ? { among: true as const } : {}) };
    }
    // "that creature has greater power than ..." states a condition on it.
    if (!preposition && (!(that || asCondition) || c.word("has", "have") === null)) return null;
    const article = c.word("the", "a") !== null;
    const same = c.word("same") !== null, different = !same && c.word("different") !== null;
    if (same || different) {
      const plural = different && !article;
      const traits = plural ? parseTraits(c, true) : parseTraits(c);
      const than = traits && (same ? standard("as") : plural ? null : standard("than", "from"));
      return traits && than !== false && !(different && denied) ? { how: same ? "shares" : "differs", traits, standard: than, denied, ...noun } : null;
    }
    const how = article ? null : parseDegree(c);
    const traits = how && parseTraits(c);
    if (!how || !traits?.every(isScalar) || c.isWord("and") && traits.length === 1 && isStat(c.peek(1))) return null;
    const than = standard("than");
    return than === false ? null : { how, traits, standard: than, denied, ...noun };
  });
}
const isStat = (token: ReturnType<Cursor["peek"]>) => token?.kind === "word" && ["power", "toughness", "mana"].includes(token.value);

/** One quality against a standard: a test, or a comparison of two numbers. */
type Read = { is: Compared } | { attribute: Scalar; comparison: Comparison };
function reads({ how, traits, standard, denied, among }: Said): Read[] | null {
  const deny = (is: Compared): Read => ({ is: denied ? { compared: "not", of: is } : is });
  const out = traits.map((trait): Read | null => {
    if (how === "differs") {
      if (!standard || denied || (trait !== "name" && trait !== "controller" && (standard.operand !== "each-other" || trait === "toughness"))) return null;
      return trait === "name" || trait === "controller" || trait === "power" || trait === "mana-value"
        ? { is: { compared: "differs", characteristic: trait, with: standard } } : null;
    }
    if (!isScalar(trait))
      return standard && how === "shares" ? deny({ compared: "shares", characteristic: trait, with: standard, ...(among ? { among: "those-types" as const } : {}) }) : null;
    if (standard?.operand === "object" && standard.what.ref !== "affected-object") {
      const value: Amount = { amount: "attribute", attribute: trait, of: standard.what };
      return denied ? null : { attribute: trait, comparison: { op: how === "shares" ? "eq" : how, value } };
    }
    if (denied || how === "shares") return null;
    if (standard?.operand === "unstated") return { is: { compared: "ranks", attribute: trait, op: how } };
    // "greater power than each other creature you control": a tie fails.
    if (standard?.operand !== "matching-set" || standard.quantifier !== "every" || !standard.filter.other || (how !== "gt" && how !== "lt")) return null;
    const { other: _other, ...others } = standard.filter;
    return { is: { compared: "extremum", attribute: trait, extremum: how === "gt" ? "maximum" : "minimum", among: others } };
  });
  return out.every(read => read !== null) ? out : null;
}

/** A quality of each described object. A standard that the words leave out
 * ("with the same name", "with greater power") is contextual. */
export function parseComparedQualifier(c: Cursor, g: Grammar): ObjectFilter | null {
  return c.attempt(c => {
    const said = parseSaid(c, g, false);
    if (!said || said.standard?.operand === "each-other") return null;
    // Bare "that share a color" and "controlled by the same player" speak of
    // a group; "with the same name" may leave its standard out.
    if (!said.standard && (!said.noun || said.how === "differs" || said.traits.length > 1)) return null;
    // "… that doesn't share a creature type with a creature you control from
    // among those cards": the pool limits the outer selection, never the
    // object it is compared with.
    if (JSON.stringify(said.standard ?? {}).includes('"fromAmong"')) return c.fail("pool of the outer selection, not of the compared object");
    const filters = reads({ ...said, standard: said.standard ?? { operand: "unstated" } })?.map((read): ObjectFilter =>
      "is" in read ? { compared: [read.is] } : { properties: [{ property: read.attribute, comparison: read.comparison }] });
    if (!filters) return null;
    // "Shares no colors or creature types" denies each of them.
    if (said.denied) return { compared: filters.flatMap(filter => filter.compared ?? []) };
    return filters.length === 1 ? filters[0] : { anyOf: filters };
  });
}

/** "that share a color", "with different names", "with the same name as one
 * another": how the members of a picked or counted group compare with each
 * other. `predicate` reads the same after a subject ("shares a card type"). */
export function parseComparedGroup(c: Cursor, g: Grammar, predicate = false): Compared | null {
  return c.attempt(c => {
    const said = parseSaid(c, g, predicate);
    if (!said || said.traits.length > 1 || (said.standard && said.standard.operand !== "each-other")) return null;
    const [read] = reads({ ...said, standard: { operand: "each-other" } }) ?? [];
    return read && "is" in read ? read.is : null;
  });
}

/** Take comparisons with an unstated standard out of a plural description:
 * the members of a group are each other's standard. */
export function liftGroup(filter: ObjectFilter): Compared[] {
  const group: Compared[] = [];
  const own = filter.compared?.filter(is => {
    if (is.compared !== "shares" || is.with.operand !== "unstated") return true;
    is.with = { operand: "each-other" };
    group.push(is);
    return false;
  });
  if (group.length) { if (own?.length) filter.compared = own; else delete filter.compared; }
  return group;
}

/** Restrictions on one selected group, not on each eligible object. CR
 * 601.2c/608.2d preserve the selection timing of the enclosing reference. */
export function parseGroupConstraint(c: Cursor, g: Grammar & { parseComparison(c: Cursor): Comparison | null }): Compared | null {
  return parseComparedGroup(c, g) ?? c.attempt((c): Compared | null => {
    if (!c.words("with", "total")) return null;
    const attribute = parseTrait(c);
    const comparison = attribute && isScalar(attribute) ? g.parseComparison(c) : null;
    return comparison && { compared: "total", attribute: attribute as Scalar, comparison };
  });
}

/** A fixed negative/noninteger number cannot be a selection count. Dynamic
 * amounts remain symbolic and must be checked when their choice is made. */
export function validSelectionCount(count: Amount): boolean {
  return count.amount !== "fixed" || Number.isSafeInteger(count.value) && count.value >= 0;
}

/** Coven is existence of a suitable subset; duplicate-powered creatures
 * outside that subset do not invalidate it, and an intervening-if trigger
 * can use a different subset when it resolves (CR603.4). It neither chooses
 * creatures nor captures them. Names likewise require a pairwise-compatible
 * subset under CR201.2b, not the union of all printed names.
 * https://magic.wizards.com/en/news/feature/innistrad-midnight-hunt-mechanics */
export function parseControlledSubset(c: Cursor, g: Grammar & {
  parsePlayerRef(c: Cursor): PlayerRef | null; parseComparison(c: Cursor): Comparison | null; parseFilter(c: Cursor): ObjectFilter | null;
}): Condition | null {
  return c.attempt(c => {
    const who = g.parsePlayerRef(c);
    if (!who || c.word("control", "controls") === null) return null;
    const each = who.player === "you" ? parseOneOfEach(c, g) : null;
    if (each) return each;
    const comparison = g.parseComparison(c);
    // Upper bounds/negation quantify differently, and bare exact counts are
    // intentionally left to the ordinary control grammar.
    if (comparison?.op !== "ge" || !validSelectionCount(comparison.value)) return null;
    const of = g.parseFilter(c);
    if (!of) return null;
    const constraint = liftGroup(of)[0] ?? parseComparedGroup(c, g);
    if (constraint?.compared !== "differs" && constraint?.compared !== "shares") return null;
    return { condition: "controls-subset", who, of, minimum: comparison.value, groupConstraints: [constraint] };
  });
}

/** "A land of each basic land type and a creature of each color": among them
 * they are all five (CR 105.1, 305.6). */
function parseOneOfEach(c: Cursor, g: { parseFilter(c: Cursor): ObjectFilter | null }): Condition | null {
  return c.attempt((c): Condition | null => {
    const conditions: Condition[] = [];
    do {
      const from = c.pos;
      if (c.word("a", "an") === null) return null;
      const of = c.tokens.findIndex((token, at) => at > from && token.kind === "word" && token.value === "of");
      const noun = of > 0 ? new Cursor(c.tokens.slice(c.pos, of)) : null;
      const filter = noun && g.parseFilter(noun);
      if (!filter || !noun!.done()) return null;
      c.pos = of;
      const characteristic = c.words("of", "each", "color") ? "color" as const : c.words("of", "each", "basic", "land", "type") ? "basic-land-type" as const : null;
      if (!characteristic) return null;
      conditions.push({ condition: "compare", value: { amount: "distinct-count", characteristic, among: { ref: "each", filter: { ...filter, control: "you" } } },
        comparison: { op: "ge", value: { amount: "fixed", value: 5 } } });
    } while (c.word("and") !== null);
    return conditions.length === 1 ? conditions[0] : { condition: "all-of", conditions };
  });
}

/** A single, already identified object: never a quantified or fresh one. */
const identified = (ref: ObjectRef | null): ref is ObjectRef => !!ref
  && (["self", "this", "it", "enchanted", "equipped"].includes(ref.ref) || (ref.ref === "that" && !ref.plural));

/** "<object> shares a color with ...", "<object> has greater power or
 * toughness than ...", "<object>'s power is greater than <object>'s". Each side
 * is one object's current value when the condition is checked (CR 208, 603.4).
 * "Power or toughness" is either comparison holding, as CR 702.100a spells
 * out for evolve. */
export function parseComparedCondition(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const what = g.parseObjectRef(c);
    if (!what || ["all", "each", "filter"].includes(what.ref)) return null;
    const said = parseSaid(c, g, true);
    if (!said?.standard || said.standard.operand === "each-other") return null;
    // Whether a denial covers one comparison of numbers or both is open.
    const outer = said.denied && said.traits.every(isScalar);
    if (outer && said.traits.length > 1) return null;
    const tests = reads(outer ? { ...said, denied: false } : said)?.map((read): Condition => "is" in read ? { condition: "compared", what, is: read.is }
      : { condition: "compare", value: { amount: "attribute", attribute: read.attribute, of: what }, comparison: read.comparison });
    if (!tests || tests.length > 1 && said.denied) return null;
    const test: Condition = tests.length === 1 ? tests[0] : { condition: "any-of", conditions: tests };
    return outer ? { condition: "not", of: test } : test;
  }) ?? c.attempt((c): Condition | null => {
    // The compared object's value is the same characteristic, left unrepeated.
    const value = g.parsePossessiveObject ? g.parseAmount(c) : null;
    if (value?.amount !== "attribute" || (value.attribute !== "power" && value.attribute !== "toughness")) return null;
    if (!identified(value.of) || c.word("is") === null) return null;
    const { attribute, of: what } = value;
    const op = parseDegree(c);
    if ((op !== "gt" && op !== "lt") || c.word("than") === null) return null;
    if (c.words("each", "other")) {
      if (!c.possessive("creature") || !c.word(attribute)) return null;
      return { condition: "compared", what, is: { compared: "extremum", attribute, extremum: op === "gt" ? "maximum" : "minimum", among: { types: ["creature"] } } };
    }
    const than = g.parsePossessiveObject!(c);
    // A following characteristic word is the ordinary, unelided comparison.
    if (!identified(than) || c.peek()?.kind === "word") return null;
    return { condition: "compare", value, comparison: { op, value: { amount: "attribute", of: than, attribute } } };
  });
}
