// Lists of nouns, of whole descriptions and of whole phrases. Every list asks
// one question at each join: do the words around it describe the whole list
// ("Elf or Goblin creature"), only the member they stand beside ("Vehicle or
// artifact creature"), or could they do either ("Elf or artifact creature")?
// An unclear list fails the phrase around it, so that no other reader splits
// it by guessing (CR 608.2c: the complete English instruction is read before
// any part is applied). A list is a union: an object that is two members is
// still one object.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Color, ObjectFilter, ObjectRef, PlayerRef } from "../ast.ts";
import type { Token } from "../lexer.ts";
import { CARD_TYPES, COLORS, STATUS_WORDS, SUPERTYPES, singularize } from "../vocab.ts";
import { characteristicSubtypeFamily } from "./characteristics.ts";
import type { Cursor } from "./cursor.ts";
import { type Join, type Nominal, nominalAt, parseLogicalJoin } from "./ref-filter-heads.ts";
import { parseFilterQualifier } from "./ref-filter-qualifiers.ts";
import { parseFilterExpression } from "./ref-filters.ts";

type Status = NonNullable<ObjectFilter["status"]>[number];
const wordAt = (c: Cursor, offset = 0) => {
  const token = c.peek(offset);
  return token?.kind === "word" && !token.possessive ? token : null;
};

// ---------------------------------------------------------------------------
// Nouns under one description
// ---------------------------------------------------------------------------

interface Member { noun: Nominal; heads: string[]; status: Status | null; at: number; end: number }
interface NounSite {
  /** The token ahead of the whole description. */
  before: Token | undefined;
  /** Nothing but "other" precedes the first noun. */
  plain: boolean;
  /** Nothing but "legendary" and "other" does. It describes card types alike:
   * "legendary creatures and planeswalkers you control" are legendary
   * creatures and legendary planeswalkers (Mox Amber rulings). */
  legendary: boolean;
  /** "that's a Barbarian, a Warrior, or a Berserker" repeats its article. */
  predicate: boolean;
}
type Reach = { reach: "whole"; member: Member; join: Join | null } | { reach: "own" | "unclear" | "none" };

/** The unbroken run of nouns ahead; the cursor moves past it. */
function nouns(c: Cursor): Nominal[] {
  const run: Nominal[] = [];
  for (let noun = nominalAt(c); noun; noun = nominalAt(c)) { run.push(noun); c.pos += noun.width; }
  return run;
}

/** The join that closes the comma list continuing at `at`, if one does. */
function closing(c: Cursor, at: number): Join | null {
  const from = c.pos;
  c.pos = at;
  let join: Join | null;
  for (;;) {
    const comma = c.punct(",");
    join = parseLogicalJoin(c);
    if (join || !comma) break;
    c.word("a", "an");
    c.word(...STATUS_WORDS);
    if (!nouns(c).length) break;
  }
  c.pos = from;
  return join;
}

/** Words that open a description of their own after "or". */
const OWN_OPENERS = new Set(["a", "an", "another", "other", "colorless", "multicolored", "monocolored", "activated", "triggered", "static", "mana", "loyalty"]);
function opensOwnPhrase(c: Cursor): boolean {
  const word = wordAt(c)?.value;
  if (!word) return false;
  // CR 702.62b: "suspended" is the status of a card.
  if (word === "suspended") return ["card", "cards"].includes(wordAt(c, 1)?.value ?? "");
  return OWN_OPENERS.has(word) || COLORS.has(word) || SUPERTYPES.has(word) || STATUS_WORDS.has(word) || word.startsWith("non");
}

/** Subtypes printed alike in the singular and the plural. */
const INVARIANT_PLURALS = new Set([
  "treefolk", "merfolk", "kithkin", "moonfolk", "kor", "vedalken", "surrakar", "sheep", "fish", "jellyfish",
  "bison", "elk", "aurochs", "astartes", "plains", "equipment",
]);
const SINGULAR_DETERMINERS = new Set(["a", "an", "another", "one", "each", "target", "that", "this", "the"]);

/** Bare nouns joined by "and" are one union when one determiner covers both:
 * two plurals ("Treefolk and Forests you control") or two singulars under
 * "each" ("each creature and planeswalker your opponents control"). */
function oneDeterminer(c: Cursor, first: Member, noun: Nominal, end: number, before: Token | undefined): boolean {
  const determiner = before?.kind === "word" ? before.value : undefined;
  const singular = ([[first.noun, first.at + first.noun.width], [noun, end]] as const).map(([noun, end]) =>
    (c.tokens[end - 1] as { value: string }).value === noun.word.split(" ").at(-1)!.toLowerCase());
  if (singular.every(Boolean)) return determiner === "each" && [first.noun, noun].every(noun => noun.cls === "type" || noun.cls === "subtype");
  if (!singular.some(Boolean)) return true;
  const invariant = c.tokens[(singular[0] ? first.at + first.noun.width : end) - 1] as { value: string };
  return INVARIANT_PLURALS.has(invariant.value) && !SINGULAR_DETERMINERS.has(determiner ?? "");
}

/** CR 205.3c, 205.3k, 205.3m: a subtype belongs to its own card types only.
 * Instants and sorceries share theirs, as do creatures and kindreds; a
 * Vehicle or Saga is no kind of creature (205.3g-h, 301.7). */
function belongsTo(noun: Nominal, type: string): boolean {
  if (noun.cls !== "subtype") return true;
  const family = characteristicSubtypeFamily(noun.word);
  return family === "spell" ? type === "instant" || type === "sorcery" : family === type || (family === "creature" && type === "kindred");
}

/** CR 109.2, 109.2b: a bare type beside a bare "spell" names a permanent. */
const isSpell = (noun: Nominal) => noun.cls === "class" && noun.word === "spell";
const isPermanentType = (noun: Nominal) => noun.cls === "type" && noun.word !== "instant" && noun.word !== "sorcery";

/** Read one join and the noun after it, and decide how far the words reach. */
function nextMember(c: Cursor, members: Member[], site: NounSite): Reach {
  const before = c.pos, first = members[0];
  const comma = c.punct(",");
  const join = parseLogicalJoin(c);
  const either = join === "or" || join === "and-or", both = join === "and" && !comma;
  if ((!comma && !join)) return { reach: "none" };
  if (either && opensOwnPhrase(c)) return { reach: "own" };
  // A repeated article opens another selection: "a creature card and a land
  // card" is two picks, never one choice.
  if (c.isWord("a", "an", "another") && !(site.predicate && !join && closing(c, before) === "or")) return { reach: "none" };
  if (!both) c.word("a", "an");
  // "Auras, Equipment, and modified creatures": in a serial "and" list a
  // status describes only its own member.
  const at = c.pos;
  const status = comma && closing(c, before) === "and" ? c.word(...STATUS_WORDS) as Status | null : null;
  const nounAt = c.pos;
  const [noun, ...tail] = nouns(c);
  if (!noun) return { reach: "none" };
  const end = nounAt + noun.width;
  if (either) {
    // The same noun again begins another description of its own.
    if ([noun, ...tail].some(noun => noun.cls === first.noun.cls && noun.word === first.noun.word)) return { reach: "own" };
    if (tail.some(noun => noun.cls !== "class" && !(first.noun.cls === "subtype" && noun.cls === "type"))) return { reach: "unclear" };
  }
  // Players are no objects, so one beside object nouns is an alternative of
  // its own; "a permanent or player" alone names two recipients, which event
  // readers keep apart, while "target permanent or player" is one target (CR
  // 115.1). "An artifact, enchantment, or token" ends in a class.
  const player = [noun, ...members.map(member => member.noun)].some(noun => noun.cls === "player");
  const apart = (player && !(members.length === 1 && first.noun.word === "permanent" && !(site.before?.kind === "word" && site.before.value === "target"))) || (either && noun.word === "token" && !tail.length);
  if (!apart && (first.noun.cls === "class") !== (noun.cls === "class")) {
    const pair = either && site.plain && members.length === 1 && !tail.length && !c.isWord("or", "and")
      && (isSpell(first.noun) && isPermanentType(noun) || isPermanentType(first.noun) && isSpell(noun));
    return { reach: pair ? "own" : "none" };
  }
  if (both && tail[0]?.cls !== "class" && !(first.noun.cls === "subtype" && tail[0]?.cls === "type")
    && !((site.plain || site.legendary && first.noun.cls === "type" && noun.cls === "type") && oneDeterminer(c, first, noun, end, site.before))) return { reach: "none" };
  if (status && noun.cls === "player") return { reach: "none" };
  // Whose noun is a card type after the closing member? It reaches back only
  // to nouns it can describe, and must reach all of them or none.
  const other = tail.findIndex(noun => noun.cls !== "type");
  const heads = join ? tail.slice(0, other < 0 ? tail.length : other) : [];
  const reached = heads.length ? members.filter(member => belongsTo(member.noun, heads.at(-1)!.word)).length : members.length;
  if (reached > 0 && heads.length && !(reached === members.length && noun.cls === "subtype" && heads.length === 1)) return { reach: "unclear" };
  const owned = reached === 0 ? heads.map(head => head.word) : [];
  return { reach: "whole", join, member: { noun, heads: owned, status, at, end: end + (reached === 0 ? heads.length : 0) } };
}

/** The noun at the cursor and every noun listed with it. `own` says that an
 * alternative with its own description follows the list. A keyword or
 * power/toughness test after bare card types that end in "creature" describes
 * only the last ("artifact, enchantment, or creature with flying" leaves any
 * artifact legal), so that member is handed back as `creature`. Two or more
 * objects come back as one `union`; `nouns` are what the description says of
 * itself, a player alternative ("creature, battle, or opponent") included. */
export function parseNounList(c: Cursor, noun: Nominal, site: NounSite): { nouns: Nominal[]; union?: ObjectFilter; creature: ObjectFilter | null; own: boolean } | "unclear" {
  const at = c.pos;
  const members: Member[] = [{ noun, heads: [], status: null, at, end: at + noun.width }];
  c.pos = members[0].end;
  let joined = false;
  let next: Reach;
  for (;;) {
    const position = c.pos;
    next = nextMember(c, members, site);
    c.pos = next.reach === "whole" ? next.member.end : position;
    if (next.reach !== "whole") break;
    members.push(next.member);
    if (next.join) joined = true;
  }
  // Without its closing conjunction the comma ends this phrase: "you control
  // an Island, creatures …".
  if (members.length > 1 && !joined && !closing(c, c.pos)) {
    c.pos = members[0].end;
    members.length = 1;
    next = { reach: "none" };
  }
  if (next.reach === "unclear") return "unclear";
  const own = next.reach === "own";
  const players = members.filter(member => member.noun.cls === "player").map(member => member.noun);
  const objects = members.filter(member => member.noun.cls !== "player");
  if (objects.length < 2) return { nouns: members.map(member => member.noun), creature: null, own };
  const branches = objects.map(({ noun, heads, status, at, end }): ObjectFilter => c.mark({
    ...(status ? { status: [status] } : {}),
    ...(noun.cls === "type" ? { types: [noun.word, ...heads] } : noun.cls === "class" ? { cls: noun.word as ObjectFilter["cls"] }
      : { subtypes: [noun.word], ...(heads.length ? { types: heads } : {}) }),
  }, at, end));
  const creature = members.every(member => member.noun.cls === "type") && members.findIndex(member => member.noun.word === "creature") === members.length - 1;
  return { nouns: players, union: c.hull({ anyOf: branches }, at), creature: creature ? branches.at(-1)! : null, own };
}

/** Different kinds of quality listed before one noun: "legendary and/or
 * enchantment cards", "noncreature or Dragon spell", "other snow and Zombie
 * creatures". The noun is shared, and an object needs any one of them.
 * Without a join the same words are conjunctive ("legendary enchantment
 * cards"). Lists of one kind have their own readers. */
export function parseQualityList(c: Cursor): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    const quality = (c: Cursor): ObjectFilter | null => c.attempt((c): ObjectFilter | null => {
      const word = wordAt(c)?.value;
      const noun = nominalAt(c);
      if (!word) return null;
      c.pos += noun?.width ?? 1;
      const type = word.replace(/^non-?/, "");
      if (noun) return noun.cls === "type" ? { types: [noun.word] } : noun.cls === "subtype" ? { subtypes: [noun.word] } : null;
      if (type !== word) return CARD_TYPES.has(type) ? { nonTypes: [type] } : null;
      return SUPERTYPES.has(word) ? { supertypes: [word] } : COLORS.has(word) ? { colors: [word as Color] }
        : STATUS_WORDS.has(word) ? { status: [word as Status] } : null;
    });
    const first = quality(c);
    if (!first || first.types || first.subtypes) return null;
    const anyOf = [first];
    let join: Join | null = null;
    while (!join) {
      const comma = c.punct(",");
      join = parseLogicalJoin(c);
      if (!comma && !join) return null;
      const next = quality(c);
      if (!next) return null;
      anyOf.push(next);
    }
    const kinds = new Set(anyOf.map(term => Object.keys(term)[0]));
    if (kinds.size === 1 && !kinds.has("supertypes")) return null;
    const head = nominalAt(c), token = wordAt(c);
    if (!head || (head.cls !== "class" && head.cls !== "type")) return null;
    if (join === "and" && token!.value === head.word) return null;
    return { anyOf };
  });
}

// ---------------------------------------------------------------------------
// Whole descriptions
// ---------------------------------------------------------------------------

/** What the words before and including a noun can say. Everything else is a
 * qualifier after it, whose reach over a list has to be decided. */
const HEAD_KEYS = new Set<keyof ObjectFilter>([
  "cls", "types", "nonTypes", "subtypes", "nonSubtypes", "supertypes", "nonSupertypes", "colors", "nonColors", "colorless",
  "multicolored", "monocolored", "nonToken", "nonCommander", "commander", "permanent", "status", "other",
]);
function qualifiersOf(filter: ObjectFilter): (keyof ObjectFilter)[] {
  return (Object.keys(filter) as (keyof ObjectFilter)[]).filter(key => key === "allOf" || key === "anyOf"
    ? filter[key]!.some(term => qualifiersOf(term).length) : !HEAD_KEYS.has(key));
}

/** Where, whose and from what: a scope printed only after a later member may
 * restrict that member or the whole list. */
const SCOPE_KEYS = ["zone", "control", "controlledBy", "own", "cast", "fromAmong", "relation", "attachedTo", "blocking", "blockedBy", "abilitySource"] as const;
type ScopeKey = typeof SCOPE_KEYS[number];
const states = (filter: ObjectFilter, key: ScopeKey): boolean => filter[key] !== undefined
  || [...filter.allOf ?? [], ...filter.anyOf ?? []].some(term => states(term, key));

/** One union of separately described members, or null when a closing scope
 * could belong to the last member or to all of them. */
function unite(members: ObjectFilter[], articled: boolean): ObjectFilter | null {
  const lift: ObjectFilter = {};
  let last = members.at(-1)!;
  let earlier = members.slice(0, -1);
  // "a Mount creature card or a Plains card from among them": every pick is
  // made from that pool. A last member that is qualified further without an
  // article of its own ("land and/or legendary permanent cards with mana
  // value X or less from among them") leaves the qualifier's reach open.
  const { fromAmong, ...picked } = last;
  if (fromAmong && !states(picked, "fromAmong") && !earlier.some(member => states(member, "fromAmong"))
    && (articled || !qualifiersOf(picked).length)) {
    lift.fromAmong = fromAmong;
    last = picked;
  }
  const plain = (filter: ObjectFilter, ...also: (keyof ObjectFilter)[]) => qualifiersOf(filter).every(key => also.includes(key));
  // "an artifact or non-Aura enchantment card from your graveyard": the card
  // noun and its zone close the whole list of plain nouns.
  if (last.cls === "card" && last.zone && plain(last, "zone"))
    earlier = earlier.map(member => !member.zone && (member.cls ?? "card") === "card" && plain(member) ? { ...member, cls: "card", zone: last.zone } : member);
  // "artifact, enchantment, or nonbasic land an opponent controls", "creatures
  // and nonbasic lands your opponents control": nothing but nouns precede the
  // last member, so the closing controller is the only one printed for them.
  // It also closes one noun described twice: "an enchanted creature or
  // enchantment creature you control" is yours either way (Kestia rulings).
  if (last.control && plain(last, "control") && earlier.every(member => onlyNouns(member) || describedAgain(member, last) || ownWords(member, last))) {
    const { control, ...rest } = last;
    lift.control = control;
    last = rest;
    earlier = earlier.flatMap(member => sole(member, "allOf") && member.allOf!.length === 1 && sole(member.allOf![0], "anyOf") ? member.allOf![0].anyOf! : [member]);
  }
  if (members.length === 2 && [earlier[0], last].some(member => sole(member, "cls") && member.cls === "spell")) {
    const permanent = (member: ObjectFilter): ObjectFilter => sole(member, "types") ? { cls: "permanent", ...member } : member;
    earlier = earlier.map(permanent);
    last = permanent(last);
  }
  for (const key of SCOPE_KEYS) if (states(last, key) && !earlier.every(member => states(member, key))) return null;
  for (const key of SCOPE_KEYS) if (earlier.slice(1).some(member => states(member, key)) && !states(earlier[0], key)) return null;
  // A leading "another/other" excludes the source from the whole selection.
  const [{ other, ...first }, ...rest] = earlier;
  return { ...(other ? { other } : {}), ...lift, anyOf: [first, ...rest, last] };
}
/** One bare noun, or a list of them. A second one ("artifact creatures") may
 * modify the first alone or reach the next member. */
const onlyNouns = (filter: ObjectFilter): boolean => (Object.keys(filter) as (keyof ObjectFilter)[]).every(key =>
  key === "allOf" || key === "anyOf" ? filter[key]!.every(onlyNouns) : ["other", "cls", "types", "subtypes"].includes(key))
  && (filter.types?.length ?? 0) + (filter.subtypes?.length ?? 0) <= 1;
/** At most one word describes the noun. In "tapped red creatures and white
 * creatures" the outer word could describe both nouns or only the first. */
const oneWord = ({ other: _other, cls: _cls, ...words }: ObjectFilter): boolean =>
  Object.values(words).reduce((count, value) => count + (Array.isArray(value) ? value.length : 1), 0) - (words.types ? 1 : 0) <= 1;
/** The same card type again, under another word of its own. */
const describedAgain = (first: ObjectFilter, last: ObjectFilter): boolean => !!first.types && first.types.at(-1) === last.types?.at(-1)
  && oneWord(first) && !qualifiersOf(first).length && last.types!.length + Object.keys(last).filter(key => !["types", "control"].includes(key)).length > 1;
/** The first noun's own words can't describe the noun after "and": an
 * artifact Hero is an artifact creature already, so "artifact creatures and
 * Heroes" means every Hero, and only a creature is "equipped" (CR 301.5). */
function ownWords(first: ObjectFilter, last: ObjectFilter): boolean {
  const { types = [], status = [], other: _other, ...words } = first;
  if (Object.keys(words).length || last.types || last.subtypes?.length !== 1 || Object.keys(last).some(key => key !== "subtypes" && key !== "control")) return false;
  const family = characteristicSubtypeFamily(last.subtypes[0]);
  return types.length > 1 ? !status.length && types.includes(family)
    : types[0] === "creature" && status.length === 1 && status[0] === "equipped" && family !== "creature";
}
const sole = (filter: ObjectFilter, key: keyof ObjectFilter) => Object.keys(filter).length === 1 && filter[key] !== undefined;

/** After a complete description, the alternatives that have a description of
 * their own: "legendary creature or creature with mana value 1", "enchantment,
 * tapped artifact, or tapped creature", "an instant card, a sorcery card, or a
 * land card" (with "and" those are separate picks). `own` marks a first description that is known to
 * be followed by one; `open` one after which "or" can only join another. */
export function parseAlternatives(c: Cursor, first: ObjectFilter, site: { own: boolean; open: boolean; predicate: boolean; each: boolean }): ObjectFilter | "unclear" | null {
  const members = [first];
  const noun = c.tokens[c.pos - 1];
  const plural = noun?.kind === "word" && singularize(noun.value) !== noun.value;
  let articled = false;
  const list = c.attempt((c): true | null => {
    for (;;) {
      const comma = c.punct(",");
      const join = parseLogicalJoin(c);
      if (!comma && !join) return null;
      if (join === "and") {
        // "creatures and nonbasic lands your opponents control": two plurals
        // under one determiner and one closing controller.
        if (members.length > 1 || comma || !plural && !site.each) return null;
        const member = parseFilterExpression(c, { part: "member" });
        if (!member || !(plural && onlyNouns(first)) && !ownWords(first, member)) return null;
        return member.control && !member.other && !qualifiersOf(member).some(key => key !== "control") && members.push(member) ? true : null;
      }
      if (members.length === 1 && join) {
        if (!site.own && (!site.open || comma)) return null;
        if (join === "and-or" && c.isWord("a", "an", "another")) return null;
        articled = c.word("a", "an") !== null;
        const member = parseFilterExpression(c, { predicate: site.predicate });
        return member && members.push(member) ? true : null;
      }
      // "A snow card, a legendary card, or a Saga card" repeats its article;
      // the closing "or" makes the list one pick.
      const article = c.word("a", "an") !== null;
      if (members.length === 1) articled = article;
      if (articled !== article || site.predicate && !article) return null;
      if (c.isWord("another", "other", "target", "each", "all", "any", "up")) return null;
      const member = parseFilterExpression(c, { predicate: site.predicate, part: "member" });
      if (!member) return null;
      members.push(member);
      if (join) return true;
    }
  });
  if (!list) return site.own ? "unclear" : null;
  return unite(members, articled) ?? "unclear";
}

/** "basic land cards and/or Gate cards", "blue creatures and black creatures":
 * one plural noun repeated under one determiner names kinds of candidate, and
 * an object of two kinds is still one candidate (CR 608.2c). A qualifier after
 * the last describes every kind joined by "and/or"; after a plain "and" only
 * a closing controller does ("red creatures and white creatures you
 * control"), and any other reach is open. Each kind keeps the words before its own noun. */
export function parseKinds(c: Cursor, first: ObjectFilter, start: number): ObjectFilter | null {
  const noun = (filter: ObjectFilter | null) => {
    const token = c.tokens[c.pos - 1];
    const types = filter?.types?.length === 1 && !filter.cls ? filter.types[0] : undefined;
    const word = filter?.cls ?? types;
    return word && token?.kind === "word" && token.value === `${word}s` ? word : null;
  };
  const repeated = noun(first);
  if (!repeated) return null;
  return c.attempt((c): ObjectFilter | null => {
    const kinds = [first];
    let join: Join | null = null;
    while (!join) {
      const comma = c.punct(",");
      join = parseLogicalJoin(c);
      if ((!comma && !join) || join === "or") return null;
      const kind = parseFilterExpression(c, { part: "head" });
      if (!kind || kind.other || noun(kind) !== repeated) return null;
      kinds.push(kind);
    }
    if (join === "and") {
      if (kinds.some(kind => Object.keys(kind).length === 1) || !kinds.slice(0, -1).every(oneWord) || c.isWord("and")) return null;
      const end = c.pos;
      const qualifier = parseFilterQualifier(c, {});
      if (qualifier && !(sole(qualifier, "control") && !parseFilterQualifier(c, {}))) return null;
      c.pos = end;
    }
    // A leading "other" excludes the source from every kind.
    return c.mark({ ...(first.other ? { other: true } : {}), ...(first.cls ? { cls: first.cls } : {}), anyOf: kinds.map(kind => {
      if (!kind.cls && !kind.other) return kind;
      const { cls: _cls, other: _other, ...rest } = kind;
      c.foldOrigin(rest, kind);
      return rest;
    }) }, start);
  }, "preserve");
}

/** Where every member of a pool is: the battlefield (a permanent
 * description with no zone phrase, CR 110.1) or one named zone. */
function poolZone(filter: ObjectFilter): string | null {
  if (filter.anyOf || filter.allOf || filter.happened) return null;
  // CR 702.62b: a suspended card is necessarily in exile.
  if (filter.cls === "card" && filter.status?.includes("suspended"))
    return filter.zone && (filter.zone.zone !== "exile" || filter.zone.position) ? null : "exile";
  // Cards, spells and abilities need a stated place.
  if (!filter.zone) return filter.cls === undefined || filter.cls === "permanent" ? "battlefield" : null;
  return filter.zone.position || filter.zone.zone === "battlefield" ? null : filter.zone.zone;
}

/** Can no object satisfy both descriptions? Only different zones prove it. */
export function disjointPools(a: ObjectFilter, b: ObjectFilter): boolean {
  const zone = poolZone(a);
  return !!zone && !!poolZone(b) && zone !== poolZone(b);
}

/** Everything one count or extremum ranges over: "for each creature you
 * control and each creature card in your graveyard", "among creatures you
 * control and creature cards in your graveyard". Objects in different zones
 * are different objects (CR 400.7), so such pools are counted as one union.
 * Whether an object that two pools share counts twice is not stated. */
export function parseCounted(c: Cursor): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    const determiner = c.tokens[c.pos - 1];
    const each = determiner?.kind === "word" && determiner.value === "each";
    const first = parseFilterExpression(c);
    return first && (c.attempt((c): ObjectFilter | null => {
      if (c.word("and") === null || (each && c.word("each") === null)) return null;
      const second = parseFilterExpression(c);
      return second && disjointPools(first, second) ? { anyOf: [first, second] } : null;
    }) ?? first);
  });
}

// ---------------------------------------------------------------------------
// Whole phrases
// ---------------------------------------------------------------------------

/** "each creature and Vehicle you control": the second noun has no determiner
 * of its own, so its qualifier may describe the first as well. */
function sharesQualifier(previous: ObjectRef | PlayerRef, next: ObjectRef | PlayerRef, opener: Token | undefined): boolean {
  if (!("ref" in previous) || !("ref" in next) || (previous.ref !== "each" && previous.ref !== "all") || next.ref !== "each") return false;
  if (opener?.kind === "word" && opener.value === "each") return false;
  return qualifiersOf(next.filter).some(key => JSON.stringify(next.filter[key]) !== JSON.stringify(previous.filter[key]));
}

/** "A", "A and B" or "A, B, and C", where every member is a phrase with its
 * own determiner. `item` may refuse a member that opens the next instruction
 * instead. A comma list that no "and" closes ends after its first member. */
export function parsePhrases<T extends ObjectRef | PlayerRef>(c: Cursor, item: (c: Cursor, previous: T | undefined) => T | null): { phrases: T[]; lastAt: number } | null {
  return c.attempt((c): { phrases: T[]; lastAt: number } | null => {
    let lastAt = c.pos;
    const first = item(c, undefined);
    if (!first) return null;
    const phrases = [first];
    let unclear = false;
    const next = (c: Cursor, listed: T[]) => c.attempt(c => {
      const opener = c.peek(), at = c.pos, previous = listed.at(-1) ?? phrases.at(-1)!;
      const phrase = item(c, previous);
      if (!phrase) return null;
      if (sharesQualifier(previous, phrase, opener)) unclear = true;
      listed.push(phrase);
      lastAt = at;
      return true;
    });
    for (;;) {
      const outer = { unclear, lastAt };
      const listed: T[] = [];
      const closed = c.attempt(c => {
        if (phrases.length === 1) {
          while (c.attempt(c => c.punct(",") && !c.isWord("and") ? next(c, listed) : null)) { /* middle members */ }
          if (listed.length && !c.punct(",")) return null;
        }
        return c.word("and") !== null ? next(c, listed) : null;
      });
      if (!closed) { ({ unclear, lastAt } = outer); break; }
      phrases.push(...listed);
    }
    if (unclear) return c.fail("represented shared qualifier of coordinated nouns");
    return { phrases, lastAt };
  });
}
