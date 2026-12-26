// The events a trigger watches for: the clause between "when" or "whenever"
// and the comma that starts the effect. Subjects, tails, alternatives and
// qualifiers are read once here for every verb of the table in verbs.ts.
// CR 603.1-603.2 (events and alternatives), 603.6, 603.10 (zone changes),
// 506-509 (combat), 115.1 (targets), 119-120 (life and damage), 122 (counters).
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Comparison, CounterSpec, Happened, HappenedAct, HappenedDetail, HappenedThing, ObjectFilter, ObjectRef, PlayerRef, TurnOwner, ZoneRef } from "../ast.ts";
import { parseChosenColorRef } from "./choices.ts";
import { parseGroupConstraint } from "./compared.ts";
import { Cursor } from "./cursor.ts";
import { dieAndCount, parseDiceRange } from "./dice.ts";
import { parseCastSpells } from "./happened.ts";
import { isPluralPlayerRef, parseAbilityHead, parseAmount, parseComparison, parseCondition, parseCount, parseCounterSpec, parseFilter, parseObjectRef, parsePlayerRef, parsePossessiveObject, parseZoneRef } from "./refs.ts";
import { parseStickerKind } from "./stickers.ts";
import { hasTarget } from "./targets.ts";
import { parsePhase } from "./triggers.ts";
import { type Form, readVerbs } from "./verbs.ts";
import { parseExcludedOrigin } from "./zone-origins.ts";

/** What an event says besides its act. */
type Said = Omit<Happened, "act"> & { act?: HappenedAct };
/** Who or what the clause is about; `declined` after "doesn't", `shared` when
 * the tail belongs to two verbs. */
interface Subject { who?: PlayerRef; what?: ObjectRef | HappenedThing; together?: true; comparison?: Comparison; declined?: true; shared?: true }
/** Reads what stands after a verb. */
type Tail = (c: Cursor, subject: Subject) => Said | null;
/** How the table watches a verb: which subject it takes, and its tail. */
export interface Watched { subject: "player" | "object" | "either"; passive?: true; also?: "together" | "declined"; tail: Tail }

const one = { amount: "fixed", value: 1 } as const;
const some = (filter: ObjectFilter): Extract<ObjectRef, { ref: "filter" }> => ({ ref: "filter", filter, count: one });
const objectThing = (what: ObjectRef): HappenedThing => ({ match: "object", what });
const playerThing = (who: PlayerRef): HappenedThing => ({ match: "player", who });
export const ORDINALS = ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
  "eleventh", "twelfth", "thirteenth", "fourteenth", "fifteenth", "sixteenth", "seventeenth", "eighteenth", "nineteenth", "twentieth"];
const NUMBERS = ["two", "three", "four", "five"];

export function by(tail?: Tail, also?: Watched["also"]): Watched { return { subject: "player", tail: tail ?? (() => ({})), ...(also ? { also } : {}) }; }
export function of(tail?: Tail, or?: "player"): Watched { return { subject: or ? "either" : "object", tail: tail ?? (() => ({})) }; }
export function was(tail?: Tail): Watched { return { subject: "either", passive: true, tail: tail ?? onlyObject }; }
export function words(...fixed: string[]): Tail { return c => c.words(...fixed) ? {} : null; }

function onlyObject(_c: Cursor, { who }: Subject): Said | null { return who ? null : {}; }

// -- Players and things ------------------------------------------------------

/** One player other than "you", the antecedent of a following "their". */
function isSingleOther(who: PlayerRef | "candidate" | undefined): who is PlayerRef {
  if (!who || who === "candidate") return false;
  if (who.player === "filtered") return isSingleOther(who.base);
  return ["an-opponent", "a-player", "enchanted-player", "that-player"].includes(who.player);
}

/** The one player an event names. "One of your opponents" is each single
 * opponent it happens to. "The player with the most life or tied for most
 * life" is any whose total is the highest (CR 119.1). */
function parseOnePlayer(c: Cursor): PlayerRef | null {
  return c.attempt((c): PlayerRef | null => {
    if (c.words("another", "player")) return { player: "filtered", base: { player: "a-player" }, filter: { otherThan: { player: "you" } } };
    if (c.words("one", "of", "your", "opponents")) return { player: "an-opponent" };
    if (c.words("the", "player", "with", "the", "most", "life", "or", "tied", "for", "most", "life"))
      return { player: "filtered", base: { player: "a-player" },
        filter: { lifeTotal: { op: "eq", value: { amount: "life-total-extremum", extremum: "maximum", among: { player: "each-player" } } } } };
    return parsePlayerRef(c);
  });
}

/** "one or more", "two or more" (CR 603.2c). */
function parseTogether(c: Cursor): Pick<Subject, "together" | "comparison"> | null {
  return c.attempt(c => {
    if (c.words("one", "or", "more")) return { together: true as const };
    const minimum = c.word(...NUMBERS);
    return minimum && c.words("or", "more")
      ? { together: true as const, comparison: { op: "ge" as const, value: { amount: "fixed" as const, value: NUMBERS.indexOf(minimum) + 2 } } } : null;
  });
}

/** One described object of the event, which the rest of the text can name;
 * "one or more" describes all that match. */
function parseDescribed(c: Cursor): Pick<Subject, "together" | "comparison"> & { what: ReturnType<typeof some> } | null {
  return c.attempt(c => {
    const together = parseTogether(c);
    if (!together) c.word("a", "an");
    const filter = parseFilter(c);
    return filter && !hasTarget(filter) ? { what: some(filter), ...together } : null;
  });
}

/** One particular object: the source, what it is attached to, "it", a target
 * or an object an earlier instruction chose; or all of a described set. */
function parseParticular(c: Cursor): ObjectRef | null {
  return c.attempt(c => {
    const what = parseObjectRef(c);
    if (!what) return null;
    switch (what.ref) {
      case "self": case "this": case "it": case "enchanted": case "equipped": case "fortified": case "commander": case "all": return what;
      case "that": return what.plural ? null : what;
      case "target": case "from-pool": return !("upTo" in what && what.upTo) && what.count.amount === "fixed" && what.count.value === 1 ? what : null;
      case "choice-result": case "related": return what.number === "singular" ? what : null;
      default: return null;
    }
  });
}

type Described = { what: ObjectRef | HappenedThing; together?: true; comparison?: Comparison };
/** "~", "a creature", "one or more tokens", "~ or another creature": either of
 * several is a separate occurrence, so none of them may be a group. */
function parseThing(c: Cursor): Described | null {
  return c.attempt((c): Described | null => {
    const next = (c: Cursor): Described | null => {
      const what = parseParticular(c);
      return what ? { what } : parseDescribed(c);
    };
    const first = next(c);
    if (!first) return null;
    const things = [first];
    if (!first.together) for (;;) {
      // The words after "or" may belong to the next event instead.
      const other = c.attempt(c => c.word("or") !== null ? next(c) : null, "preserve");
      if (!other) break;
      if (other.together) return null;
      things.push(other);
    }
    return things.length === 1 ? first : { what: { match: "any-of", things: things.map(({ what }) => objectThing(what as ObjectRef)) } };
  });
}

const asThing = (what: ObjectRef | HappenedThing): HappenedThing => "ref" in what ? objectThing(what) : what;

/** The thing done to, before any fixed words after it. */
export function thing(...after: string[]): Tail {
  return c => {
    const read = parseThing(c);
    return read && c.words(...after) ? { ...read, what: asThing(read.what) } : null;
  };
}

// -- Tails -------------------------------------------------------------------

/** Whom or what is attacked (CR 508.1b, 508.3e). "One or more of your
 * opponents" and "you and/or one or more planeswalkers you control" are
 * attacked together; each other defender is its own occurrence. */
function parseDefenders(c: Cursor): Happened["other"] | null {
  return c.attempt((c): Happened["other"] | null => {
    const defender = (things: HappenedThing[], together?: true): Happened["other"] =>
      ({ role: "defender", thing: things.length === 1 ? things[0] : { match: "any-of", things }, ...(together ? { together } : {}) });
    // Only a planeswalker or battle can be attacked besides a player (CR 506.3).
    const permanent = (c: Cursor): HappenedThing | null => c.attempt(c => {
      const filter = parseFilter(c);
      return filter && !filter.orPlayer && filter.types?.length && filter.types.every(type => type === "planeswalker" || type === "battle") ? objectThing(some(filter)) : null;
    });
    if (c.words("one", "or", "more")) {
      if (c.words("of", "your", "opponents")) return defender([playerThing({ player: "an-opponent" })], true);
      const what = permanent(c);
      return what && defender([what], true);
    }
    const things: HappenedThing[] = [];
    do {
      const who = parseOnePlayer(c);
      if (who && things.length === 0 && c.attempt(c => c.word("and") !== null && c.punct("/") ? true : null)) {
        const others = c.words("or", "one", "or", "more") ? permanent(c) : null;
        return others && defender([playerThing(who), others], true);
      }
      const next = who ? playerThing(who) : (c.word("a"), permanent(c)) ?? c.attempt(c => { const what = parseParticular(c); return what && objectThing(what); });
      if (!next) return null;
      things.push(next);
    } while (c.word("or") !== null);
    return defender(things);
  });
}

/** CR 508.3a, 509.3g. "~ and at least one other creature attack" is read with
 * the subject. */
export function attacking(c: Cursor): Said | null {
  const alone = c.word("alone") !== null;
  const other = parseDefenders(c);
  if (c.words("and", "isn't", "blocked") || c.words("and", "aren't", "blocked")) return alone ? null : { act: "attacks-unblocked", ...(other ? { other } : {}) };
  return { ...(other ? { other } : {}), ...(alone || other && c.word("alone") !== null ? { detail: { detail: "alone" as const } } : {}) };
}

/** CR 508.3c-e: "with a creature" is each matching attacker; "with one or
 * more", or with nothing said, the whole declaration. */
export function declaring(c: Cursor, { who }: Subject): Said | null {
  const other = parseDefenders(c);
  const said: Said = other ? { other } : {};
  if (c.word("with") === null) return said;
  // CR 903.3: "your commander" is the commander card you own.
  if (who?.player === "you" && c.words("your", "commander")) return { act: "attacks", ...said, what: objectThing(some({ commander: true, own: "you" })) };
  const each = c.word("a", "an") !== null;
  if (!each && !c.isWord("creatures")) {
    const bound = c.words("at", "least") ? "ge" : c.words("at", "most") ? "le" : null;
    const count = parseComparison(c);
    if (!count) return null;
    said.comparison = bound ? { op: bound, value: count.value } : count;
  }
  const filter = parseFilter(c);
  if (!filter) return null;
  const total = !each && !said.comparison && c.isWord("with") ? parseGroupConstraint(c, { parseComparison, parseFilter, parseObjectRef, parsePlayerRef, parseZoneRef } as Parameters<typeof parseGroupConstraint>[1]) : null;
  if (total && total.compared !== "total") return null;
  return { ...(each ? { act: "attacks" as const } : {}), ...said, what: objectThing(some(filter)), ...(total ? { groupConstraints: [total] } : {}) };
}

/** CR 508.3b: once for each declaration that attacks this player. */
export function attacked(_c: Cursor, { who }: Subject): Said | null {
  return who ? { what: undefined, other: { role: "defender", thing: playerThing(who) } } : null;
}

/** The creature on the other side of a block; "one or more" are one
 * occurrence (CR 509.3b, d-e). */
export function meeting(role: "attacker" | "blocker"): Tail {
  return (c, { shared }) => {
    // "Blocks or becomes blocked by a creature": on either side of the block.
    if ((role === "blocker" || shared) && c.word("by") === null) return {};
    const other = c.attempt(parseDescribed) ?? c.attempt(c => { const what = parseParticular(c); return what && { what }; });
    if (!other) return role === "blocker" ? null : {};
    const { what, ...group } = other as Described;
    return { other: { role, thing: asThing(what), ...group } };
  };
}

/** "3 or more" directly before "damage": what one event dealt. */
function parseDamageDealt(c: Cursor): Pick<Happened, "damage" | "excess" | "measure" | "comparison"> | null {
  return c.attempt(c => {
    const excess = c.word("excess") !== null;
    const comparison = excess || c.isWord("combat", "noncombat", "damage") ? null : parseComparison(c);
    const damage = c.word("combat", "noncombat") as "combat" | "noncombat" | null;
    return c.word("damage") === null ? null : { ...(damage ? { damage } : {}), ...(excess ? { excess: true as const } : {}),
      ...(comparison ? { measure: "amount" as const, comparison } : {}) };
  });
}

/** CR 120.3, 603.2c: each player or permanent damaged is its own occurrence,
 * but for "one or more" of them. */
export function dealing(c: Cursor): Said | null {
  const kind = parseDamageDealt(c);
  if (!kind) return null;
  if (c.word("to") === null) return kind;
  const together = c.words("one", "or", "more") ? { together: true as const } : {};
  const recipient = (thing: HappenedThing): Said => ({ ...kind, other: { role: "recipient", thing, ...together } });
  if (together.together) {
    if (c.word("players") !== null) return recipient(playerThing({ player: "a-player" }));
    if (c.words("of", "your", "opponents")) return recipient(playerThing({ player: "an-opponent" }));
    const filter = parseFilter(c);
    return filter && recipient(objectThing(some(filter)));
  }
  // "a player or planeswalker" is one description of both.
  const either = c.attempt(c => {
    const what = parseObjectRef(c);
    return what?.ref === "filter" && what.filter.orPlayer && what.filter.types?.length === 1 && Object.keys(what.filter).length === 2 ? what : null;
  });
  if (either) return recipient(objectThing(either));
  const who = parseOnePlayer(c);
  if (!who) {
    const what = parseObjectRef(c);
    return what && recipient(objectThing(what));
  }
  const permanent = who.player === "you" || isSingleOther(who) ? c.attempt(c => {
    if (c.word("or") === null || c.word("a", "an") === null && who.player === "you") return null;
    const filter = parseFilter(c);
    return filter && !filter.orPlayer && !c.isWord("or") ? objectThing(some(filter)) : null;
  }) : null;
  return recipient(permanent ? { match: "any-of", things: [playerThing(who), permanent] } : playerThing(who));
}

/** "is dealt excess noncombat damage", "is dealt 3 or more damage by a single
 * source". Stated sources make it their own event. */
export function dealt(c: Cursor, { who, what }: Subject): Said | null {
  const kind = parseDamageDealt(c);
  if (!kind) return null;
  if (kind.comparison && who && c.words("by", "a", "single", "source")) return { ...kind, detail: { detail: "single-source" } };
  const sources: HappenedThing[] = [];
  while (who && !kind.comparison) {
    const next = c.attempt(c => {
      if (sources.length && c.word("or") === null || !c.isWord("by")) return null;
      c.pos++;
      if (c.word("a", "an") === null) return null;
      const filter = parseFilter(c);
      return filter && some(filter);
    });
    if (!next) break;
    sources.push(objectThing(next));
  }
  if (!sources.length) return kind;
  return { ...kind, act: "deals-damage", what: sources.length === 1 ? sources[0] : { match: "any-of", things: sources },
    other: { role: "recipient", thing: who ? playerThing(who) : asThing(what!) } };
}

/** "from <zone>", "from anywhere other than <zone>". */
function parseOrigin(c: Cursor): Pick<Happened, "from" | "notFrom"> | null {
  return c.attempt((c): Pick<Happened, "from" | "notFrom"> | null => {
    const notFrom = parseExcludedOrigin(c, parseZoneRef);
    if (notFrom) return { notFrom };
    if (c.word("from") === null) return null;
    const from = c.word("anywhere") !== null ? "anywhere" : parseZoneRef(c);
    return from && { from };
  });
}

export function entering(c: Cursor): Said | null {
  c.words("the", "battlefield");
  // Of the entry itself (CR 603.6a, 712.11a).
  const as = c.word("untapped", "tapped", "transformed") as "untapped" | "tapped" | "transformed" | null;
  const said: Said = as ? { detail: { detail: "entering", as } } : {};
  for (;;) {
    const from = said.from || said.notFrom ? null : parseOrigin(c);
    if (from) Object.assign(said, from);
    else if (!said.under && c.words("under", "your", "control")) said.under = { player: "you" };
    else return said;
  }
}

export function leaving(c: Cursor): Said | null {
  const from = parseZoneRef(c);
  if (!from) return {};
  if (from.zone !== "battlefield") return { act: "moves", from };
  if (Object.keys(from).length !== 1) return null;
  return c.words("without", "dying") ? { act: "leaves-without-dying" } : {};
}

/** CR 109.2: a creature, artifact and the like describe a permanent; a card or
 * the source's name don't say where it was. */
function isPermanent(what: ObjectRef | HappenedThing | undefined): boolean {
  if (!what || !("ref" in what)) return what?.match === "any-of" && what.things.every(thing => thing.match === "object" && isPermanent(thing.what as ObjectRef));
  const kinds = ["creature", "artifact", "land", "enchantment", "planeswalker", "battle"];
  if (what.ref === "enchanted" && ["plains", "island", "swamp", "mountain", "forest"].includes(what.noun)) return true;
  if (what.ref === "this" || what.ref === "enchanted" || what.ref === "equipped") return !!what.noun && [...kinds, "permanent", "token"].includes(what.noun);
  if (!["filter", "that", "target"].includes(what.ref) || !("filter" in what) || !what.filter) return false;
  const permanent = (filter: ObjectFilter): boolean => {
    if (filter.zone || filter.cls === "card" || filter.cls === "spell" || filter.cls === "ability") return false;
    if (filter.anyOf?.length) return filter.anyOf.every(permanent);
    return filter.cls === "permanent" || filter.cls === "token" || !!filter.types?.some(type => kinds.includes(type)) || !!filter.subtypes?.length;
  };
  return permanent(what.filter);
}

function isOnStack(filter: ObjectFilter): boolean {
  if (filter.cls === "spell" || filter.cls === "ability") return !filter.zone;
  const either = filter.allOf?.length === 1 ? filter.allOf[0].anyOf : undefined;
  return filter.cls === undefined && !filter.zone && !!either?.length && either.every(isOnStack);
}

/** "is put into <zone> [from <zone>]", and onto the stack: that placement
 * itself, also of abilities and copies (CR 405.2). */
export function put(c: Cursor, { who, what }: Subject): Said | null {
  if (who) return null;
  if (c.words("onto", "the", "stack")) return what && "ref" in what && what.ref === "filter" && isOnStack(what.filter) ? { to: { zone: "stack" } } : null;
  if (c.word("into") === null) return null;
  const to = parseZoneRef(c);
  if (!to || to.position || to.zone === "battlefield" || to.zone === "stack") return null;
  // "from your library and/or your graveyard", "from your hand or library".
  const several = c.attempt((c): ZoneRef[] | null => {
    if (c.word("from") === null) return null;
    const zone = (c: Cursor): ZoneRef | null => c.attempt(c => c.word("graveyards") !== null ? { zone: "graveyard" } : parseZoneRef(c));
    const first = zone(c);
    if (!first) return null;
    const both = c.words("and") && c.punct("/");
    if (c.word("or") === null) return null;
    const bareZone = !both && first.owner ? c.word("hand", "library") as "hand" | "library" | null : null;
    const second: ZoneRef | null = bareZone ? { zone: bareZone, owner: first.owner } : both ? zone(c) : null;
    return second && !(first.zone === second.zone && first.owner === second.owner) ? [first, second] : null;
  });
  if (several) return { to, fromAnyOf: several };
  const from = parseOrigin(c);
  if (from) return { to, ...from };
  return to.zone !== "graveyard" || isPermanent(what) ? { to } : null;
}

/** "is exiled from the battlefield": put into exile from there. */
export function exiled(c: Cursor, { who }: Subject): Said | null {
  const from = who ? null : parseOrigin(c);
  return from?.from ? { ...from, to: { zone: "exile" } } : null;
}

export function returned(c: Cursor, { who }: Subject): Said | null {
  if (who || c.word("to") === null) return null;
  const to = parseZoneRef(c);
  return to?.zone === "hand" && to.owner ? { to, ...parseOrigin(c) } : null;
}

/** "each turn", "during each of your turns" and the like: whose turns an
 * ordinal counts in. */
function parseCountedTurns(c: Cursor, who: PlayerRef | undefined): Pick<Happened, "when"> | null {
  return c.attempt((c): Pick<Happened, "when"> | null => {
    if (c.words("each", "turn") || c.words("in", "a", "turn")) return {};
    if (c.word("during") === null) return null;
    const turn = (whose: TurnOwner): Pick<Happened, "when"> => ({ when: { phase: "turn", whose } });
    if (isSingleOther(who) && (c.words("their", "turn") || c.words("each", "of", "their", "turns"))) return turn("event-player");
    if (who?.player === "you" && c.words("each", "of", "your", "turns")) return turn("your");
    return c.word("each") !== null && c.possessive("opponent") !== null && c.word("turn") !== null ? turn("each-opponent") : null;
  });
}

function parseOrdinal(c: Cursor): number | null {
  const word = c.word(...ORDINALS);
  return word === null ? null : ORDINALS.indexOf(word) + 1;
}

/** "your second", "their second": counted for each player apart. */
function parseOwnOrdinal(c: Cursor, who: PlayerRef | undefined): NonNullable<Happened["ordinal"]> | null {
  return c.attempt(c => {
    const own = who?.player === "you" ? c.word("your") : isSingleOther(who) ? c.word("their") : null;
    const nth = own && parseOrdinal(c);
    return nth ? { nth, ...(own === "their" ? { per: "player" as const } : {}) } : null;
  });
}

export function drawing(c: Cursor, { who }: Subject): Said | null {
  const ordinal = parseOwnOrdinal(c, who);
  if (ordinal) {
    const turns = c.word("card") !== null ? parseCountedTurns(c, who) : null;
    return turns && { ordinal, ...turns };
  }
  if (!c.words("a", "card")) return null;
  if (c.word("except") === null) return {};
  const [pronoun, own] = who?.player === "you" ? ["you", "your"] : isSingleOther(who) ? ["they", "their"] : [];
  return pronoun && c.words("the", "first", "one", pronoun, "draw", "in", "each", "of", own!, "draw", "steps")
    ? { notOrdinal: { nth: 1, each: "draw-step" } } : null;
}

/** "[during your turn] other than your first <spell> each turn": the restated
 * description is the event's own. */
function parseAllButFirst(c: Cursor, who: PlayerRef | undefined, filter: ObjectFilter): Said | null {
  return c.attempt((c): Said | null => {
    const during = c.words("during", "your", "turn");
    if (during && who?.player !== "you" || !c.words("other", "than")) return null;
    const own = c.word("your", "their", "the");
    if (own === null || c.word("first") === null || own === "your" && who?.player !== "you" || own !== "your" && !isSingleOther(who)) return null;
    const restated = parseBefore(c, "that", "they", "each");
    if (!restated || JSON.stringify(restated) !== JSON.stringify(filter)) return null;
    if (own !== "your" && !c.words("that", "player", "casts") && !c.words("they", "cast")) return null;
    if (!c.words("each", "turn") && !(during && c.words("that", "turn"))) return null;
    return { notOrdinal: { nth: 1, ...(own === "your" ? {} : { per: "player" as const }) }, ...(during ? { when: { phase: "turn" as const, whose: "your" as const } } : {}) };
  });
}

/** A description that ends exactly before one of these words. */
function parseBefore(c: Cursor, ...stops: string[]): ObjectFilter | null {
  const end = c.tokens.findIndex((token, at) => at >= c.pos && token.kind === "word" && !token.possessive && stops.includes(token.value));
  if (end < 0) return null;
  const phrase = new Cursor(c.tokens.slice(c.pos, end));
  const filter = parseFilter(phrase);
  if (!filter || !phrase.done()) return null;
  c.pos = end;
  return filter;
}

/** CR 601.2a, i: where a spell was cast from is no zone it is in now. */
export function casting(c: Cursor, { who }: Subject): Said | null {
  const what = c.attempt(c => {
    const what = parseParticular(c);
    // CR 303.4b, 400.7: "enchanted card" is this Aura's own.
    return what && ("noun" in what ? ["spell", "card"].includes(what.noun ?? "") : what.ref !== "that" || ["spell", "card"].includes(what.filter.cls ?? "")) ? what : null;
  });
  if (what) return { what: objectThing(what), ...parseOrigin(c) };
  const ordinal = parseOwnOrdinal(c, who);
  if (!ordinal && c.isWord("your", "their")) return null;
  if (!ordinal) c.word("a", "an");
  const restrained = ordinal ? null : c.attempt(c => {
    const at = c.tokens.findIndex((_, i) => i >= c.pos && new Cursor(c.tokens.slice(i)).words("other", "than") && isRestated(c, i + 2));
    const turn = at - 3 >= c.pos && new Cursor(c.tokens.slice(at - 3)).words("during", "your", "turn");
    if (at < 0) return null;
    const phrase = new Cursor(c.tokens.slice(c.pos, turn ? at - 3 : at));
    const filter = parseFilter(phrase);
    if (!filter || !phrase.done()) return null;
    c.pos += phrase.pos;
    const rest = parseAllButFirst(c, who, filter);
    return rest && { what: objectThing(some(filter)), ...rest };
  });
  if (restrained) return restrained;
  const spells = parseCastSpells(c, { parseFilter, parseZoneRef }, "any");
  if (!spells) return null;
  const said: Said = { what: objectThing(some(spells.filter)), ...(spells.from ? { from: spells.from } : parseOrigin(c)) };
  if (said.from === "anywhere") return null;
  if (ordinal) {
    const turns = parseCountedTurns(c, who);
    return turns && { ...said, ordinal, ...turns };
  }
  // CR 601.2g: mana this very source produced was spent on it.
  if (c.words("using", "mana", "produced", "by")) {
    const source = parseObjectRef(c);
    return source?.ref === "self" || source?.ref === "this" ? { ...said, detail: { detail: "mana-from", source } } : null;
  }
  return said;
}

function isRestated(c: Cursor, at: number): boolean {
  const [own, first] = [c.tokens[at], c.tokens[at + 1]];
  return own?.kind === "word" && ["your", "the", "their"].includes(own.value) && first?.kind === "word" && first.value === "first";
}

/** CR 701.18: playing a card is playing it as a land or casting it. */
export function playing(c: Cursor): Said | null {
  const particular = parseParticular(c);
  if (particular) return { what: objectThing(particular) };
  if (c.word("a", "an") === null && !c.isWord("another")) return null;
  const card = parseCastSpells(c, { parseFilter, parseZoneRef }, "any");
  return card && { what: objectThing(some(card.filter)), ...(card.from ? { from: card.from } : parseOrigin(c)) };
}

export function cycling(c: Cursor): Said | null {
  const read = parseThing(c);
  return read && !read.together ? { what: asThing(read.what), detail: { detail: "keyword", keyword: "cycling" } } : null;
}

/** The ability activated: "this creature's outlast ability", "an artifact's
 * ability without {T} in its activation cost", "an ability of a land". */
export function activating(c: Cursor): Said | null {
  const ability = (filter: ObjectFilter): Said => ({ what: objectThing(some(filter)) });
  const own = c.attempt((c): ObjectFilter | null => {
    const abilitySource = parsePossessiveObject(c);
    const head = abilitySource && parseAbilityHead(c);
    return abilitySource && head?.abilityKeyword ? { ...head, abilitySource } : null;
  });
  if (own) return ability(own);
  const possessed = c.attempt((c): ObjectFilter | null => {
    if (c.word("a", "an") === null) return null;
    const source = parsePossessor(c);
    if (!source || c.word("ability", "abilities") === null) return null;
    const tapSymbolInCost = c.attempt(c => {
      const preposition = c.word("with", "without");
      return preposition && c.symbol() === "T" && c.words("in", "its", "activation", "cost") ? preposition === "with" : null;
    });
    return { cls: "ability", abilitySource: some(source), ...(tapSymbolInCost !== null ? { tapSymbolInCost } : {}) };
  });
  if (possessed) return ability(possessed);
  c.word("a", "an");
  const what = parseFilter(c);
  return what && ability(what);
}

/** The description of a possessor: "[a] Saga you control's". */
function parsePossessor(c: Cursor): ObjectFilter | null {
  let end = c.pos;
  while (c.tokens[end]?.kind === "word" && !(c.tokens[end] as { possessive?: boolean }).possessive) end++;
  const head = c.tokens[end];
  if (head?.kind !== "word" || !head.possessive) return null;
  const phrase = new Cursor([...c.tokens.slice(c.pos, end), { ...head, possessive: false }]);
  const source = parseFilter(phrase);
  if (!source || !phrase.done()) return null;
  c.pos = end + 1;
  return source;
}

/** CR 115.1, 601.2c. */
export function targeted(c: Cursor): Said | null {
  c.word("a", "an");
  const filter = parseFilter(c);
  return filter && !hasTarget(filter) ? { by: filter } : null;
}

/** CR 700.14. */
export function expending(c: Cursor): Said | null {
  const reaches = c.number();
  return reaches !== null && Number.isSafeInteger(reaches) && reaches >= 1 ? { reaches } : null;
}

/** CR 106.12a: "for mana", "for {C}", "for mana of the chosen color". */
export function forMana(c: Cursor): Said | null {
  if (c.word("for") === null) return null;
  const mana = (produced?: Extract<HappenedDetail, { detail: "mana" }>["produced"]): Said => produced ? { detail: { detail: "mana", produced } } : {};
  if (c.word("mana") === null) {
    const symbol = c.symbol();
    return symbol && /^[WUBRGC]$/.test(symbol) ? mana(symbol as "C") : null;
  }
  const chosen = c.attempt(c => c.word("of") !== null ? parseChosenColorRef(c, parseFilter) : null);
  return mana(chosen ?? undefined);
}

export function tappingForMana(c: Cursor): Said | null {
  const read = parseThing(c);
  const mana = read && !read.together ? forMana(c) : null;
  return mana && { ...mana, what: asThing(read!.what) };
}

/** CR 122.2, 122.6-7: "a counter" is each one, "one or more" those one event
 * put on one recipient, and on "one or more" recipients all of them. */
function parseCounters(c: Cursor, verb: "put" | "removed"): Said & { plural: boolean } | null {
  return c.attempt(c => {
    const several = c.words("one", "or", "more");
    let reaches: number | undefined;
    if (!several && c.word("a", "an") === null) {
      if (c.word("the") === null) return null;
      const nth = verb === "removed" ? c.word("last") !== null ? 0 : null : parseOrdinal(c);
      if (nth === null) return null;
      reaches = nth;
    }
    const counter: CounterSpec | "any" | null = c.isWord("counter", "counters") ? "any" : parseCounterSpec(c);
    if (!counter || c.word(several ? "counters" : "counter") === null) return null;
    return { counter, plural: several, ...(several ? { comparison: { op: "ge" as const, value: one } } : {}), ...(reaches !== undefined ? { reaches } : {}) };
  });
}

function parseHolder(c: Cursor, verb: "put" | "removed", counted: Said & { plural: boolean }): Said | null {
  const { plural, ...said } = counted;
  if (c.word(verb === "put" ? "on" : "from") === null) return null;
  if (c.words("one", "or", "more")) {
    const filter = plural ? parseFilter(c) : null;
    return filter && !hasTarget(filter) ? { ...said, what: objectThing(some(filter)), together: true } : null;
  }
  const holder = (c: Cursor, again: boolean): HappenedThing | null => c.attempt((c): HappenedThing | null => {
    const who = c.attempt(parsePlayerRef) ?? (again && c.word("player") !== null ? { player: "a-player" as const } : null);
    if (who) return !isPluralPlayerRef(who) && !hasTarget(who) ? playerThing(who) : null;
    const what = parseObjectRef(c);
    // A bare plural says no grouping, and none is guessed from the body.
    return what && !hasTarget(what) && (["self", "this", "it", "enchanted", "equipped"].includes(what.ref) || what.ref === "that" && !what.plural
      || what.ref === "filter" && what.count.amount === "fixed" && what.count.value === 1) ? objectThing(what) : null;
  });
  const first = holder(c, false);
  if (!first) return null;
  const things = [first];
  while (c.word("or") !== null) {
    const next = holder(c, true);
    if (!next || said.reaches !== undefined) return null;
    things.push(next);
  }
  return { ...said, what: things.length === 1 ? first : { match: "any-of", things } };
}

export function counters(verb: "put" | "removed"): Tail {
  return c => {
    const counted = parseCounters(c, verb);
    return counted && parseHolder(c, verb, counted);
  };
}

/** CR 107.14: {E} is one energy counter, put on the player who gets it. */
export function gettingEnergy(c: Cursor, { who }: Subject): Said | null {
  return c.words("one", "or", "more") && c.symbol() === "E"
    ? { who: undefined, counter: { type: "energy" }, comparison: { op: "ge", value: one }, what: playerThing(who!) } : null;
}

export function transforming(c: Cursor): Said | null {
  if (c.word("into") === null) return {};
  // The normalized name is this printed face, whichever is up (CR 712).
  if (c.selfref()) return { detail: { detail: "into", into: "source-face" } };
  const filter = c.word("a", "an") !== null ? parseFilter(c) : null;
  return filter && { detail: { detail: "into", into: filter } };
}

export function level(c: Cursor): Said | null {
  const level = c.number();
  return level !== null && Number.isSafeInteger(level) && level >= 1 ? { detail: { detail: "mark", mark: "level", level } } : null;
}
export function marked(mark: Extract<HappenedDetail, { detail: "mark" }>["mark"]): Tail { return () => ({ detail: { detail: "mark", mark } }); }
export function unlocking(c: Cursor): Said | null { return c.words("this", "door") ? { detail: { detail: "mark", mark: "unlocked" } } : null; }
/** CR 709.5i: only a Room has two halves to unlock. */
export function fullyUnlocking(c: Cursor): Said | null {
  const room = c.word("a") !== null ? parseFilter(c) : null;
  return room && Object.keys(room).length === 1 && room.subtypes?.join() === "Room"
    ? { what: objectThing(some(room)), detail: { detail: "mark", mark: "fully-unlocked" } } : null;
}

/** CR 701.3a, 603.10c: what it is attached to, or was. */
export function hosted(c: Cursor): Said | null {
  if (!c.isWord("a", "an", "this") && c.peek()?.kind !== "selfref") return null;
  const host = parseThing(c);
  return host && { other: { role: "host", thing: asThing(host.what) } };
}

/** CR 603.10d: "from you", "from another player" had it before. */
export function gainingControl(c: Cursor): Said | null {
  const read = parseThing(c);
  const from = read && c.word("from") !== null ? parseOnePlayer(c) : undefined;
  return read && from !== null ? { what: asThing(read.what), ...(from ? { other: { role: "controller", thing: playerThing(from) } } : {}) } : null;
}

export function acting(role: "recipient" | "sacrificed"): Tail {
  return c => {
    const filter = c.word("a", "an") !== null ? parseFilter(c) : null;
    return filter && !hasTarget(filter) ? { other: { role, thing: objectThing(some(filter)) } } : null;
  };
}
/** CR 702.122b, 702.171c: tapped to pay that permanent's crew or saddle cost. */
export function paying(keyword: "crew" | "saddle"): Tail {
  const recipient = acting("recipient");
  return (c, subject) => {
    const said = recipient(c, subject);
    const thing = said?.other?.thing;
    // CR 702.122a: crew is an ability of Vehicles.
    if (!thing || keyword === "crew" && !(thing.match === "object" && thing.what.ref === "filter" && thing.what.filter.subtypes?.includes("Vehicle"))) return null;
    return { ...said, detail: { detail: "keyword", keyword } };
  };
}

export function cranking(c: Cursor): Said | null {
  const what = parseParticular(c);
  return what?.ref === "this" && what.noun === "contraption" ? { what: objectThing(what) } : null;
}
export function sticking(c: Cursor): Said | null {
  const sticker = parseStickerKind(c);
  const on = sticker && c.word("on") !== null ? parseThing(c) : null;
  return on && { what: asThing(on.what), detail: { detail: "sticker", sticker: sticker! } };
}
export function ownLibrary(c: Cursor, { who }: Subject): Said | null {
  const own = !who ? null : who.player === "you" ? "your" : who.player === "controller" || isSingleOther(who) ? "their" : null;
  return own && c.words(own, "library") ? {} : null;
}
export function choosingRingBearer(c: Cursor): Said | null {
  return c.words("a", "creature", "as") && c.word("your", "their") !== null && c.word("ring-bearer") !== null ? {} : null;
}
/** CR 705.2: only the player who flipped wins or loses. */
export function flipping(to: "won" | "lost"): Tail { return c => c.words("a", "coin", "flip") ? { detail: { detail: "turned", to } } : null; }

export function rolling(c: Cursor): Said | null {
  if (c.words("one", "or", "more", "dice")) return { together: true };
  if (c.words("a", "die")) return {};
  const highest = c.attempt(c => c.word("a") !== null && c.possessive("die") !== null && c.words("highest", "natural", "result") ? true : null);
  if (highest) return { detail: { detail: "die", result: { basis: "natural", highest } } };
  const dice = c.attempt(c => dieAndCount(c, { parseAmount, parseCount, parsePlayerRef }));
  if (dice) return dice.die.die === "numeric" && dice.count.amount === "fixed" && dice.count.value === 1 ? { detail: { detail: "die", die: dice.die } } : null;
  c.word("a");
  const basis = c.word("natural") !== null ? "natural" : "final";
  const range = parseDiceRange(c);
  return range && { detail: { detail: "die", result: { basis, range } } };
}

/** The source's own cumulative upkeep or echo cost (CR 702.24a, 702.30a). */
function parseUpkeepCost(c: Cursor): { what: ObjectRef; keyword: "cumulative-upkeep" | "echo" } | null {
  return c.attempt(c => {
    const what = parsePossessiveObject(c);
    if (what?.ref !== "self" && what?.ref !== "this") return null;
    return c.words("cumulative", "upkeep") ? { what, keyword: "cumulative-upkeep" as const } : c.words("echo", "cost") ? { what, keyword: "echo" as const } : null;
  });
}
export function payingUpkeep(c: Cursor, { declined }: Subject): Said | null {
  const cost = parseUpkeepCost(c);
  return cost && { what: objectThing(cost.what), detail: { detail: "upkeep", keyword: cost.keyword, paid: !declined } };
}

// -- Events with a subject of their own --------------------------------------

/** Events whose grammatical subject is no participant: counters, damage, an
 * ability, a cost, or the game itself. */
function parseImpersonal(c: Cursor): Happened | null {
  const read = (read: (c: Cursor) => Happened | null): Happened | null => c.attempt(read);
  if (c.words("the", "ring", "tempts", "you")) return { act: "tempts", who: { player: "you" } };
  if (c.words("players", "finish", "voting")) return { act: "finishes-vote" };
  // CR 732.1a: becoming day or night from neither is not this.
  if (c.words("day", "becomes", "night")) return { act: "day-night-changes", detail: { detail: "turned", to: "night" } };
  if (c.words("night", "becomes", "day")) return { act: "day-night-changes", detail: { detail: "turned", to: "day" } };
  return read(c => {
    for (const verb of ["put", "removed"] as const) {
      const said = c.attempt(c => {
        const counted = parseCounters(c, verb);
        return counted && c.word(counted.plural ? "are" : "is") !== null && c.word(verb) !== null ? parseHolder(c, verb, counted) : null;
      });
      if (said) return { act: `counters-${verb}`, ...said };
    }
    return null;
  }) ?? read(c => {
    const kind = parseDamageDealt(c);
    if (!kind) return null;
    const prevented = c.words("that", "would", "be", "dealt", "to");
    if (!prevented && !c.words("is", "dealt", "to")) return null;
    const who = parsePlayerRef(c);
    if (!who || hasTarget(who) || isPluralPlayerRef(who)) return null;
    if (prevented) return c.words("is", "prevented") ? { act: "damage-prevented", what: playerThing(who), ...kind } : null;
    if (c.word("or") === null) return { act: "is-dealt-damage", what: playerThing(who), ...kind };
    const filter = c.word("a", "an") !== null ? parseFilter(c) : null;
    return filter && !hasTarget(filter) ? { act: "is-dealt-damage", what: { match: "any-of", things: [playerThing(who), objectThing(some(filter))] }, ...kind } : null;
  }) ?? read(c => {
    if (c.word("a", "an") === null) return null;
    const filter = parseFilter(c);
    return filter?.cls === "ability" && c.words("is", "activated") ? { act: "activates", who: { player: "a-player" }, what: objectThing(some(filter)) } : null;
  }) ?? read(c => {
    const cost = parseUpkeepCost(c);
    return cost && c.words("is", "paid") ? { act: "pays-upkeep", what: objectThing(cost.what), detail: { detail: "upkeep", keyword: cost.keyword, paid: true } } : null;
  }) ?? read(c => {
    // CR 715.2e.
    if (!c.words("the", "final", "chapter", "ability", "of") || c.word("a", "an") === null) return null;
    const filter = parseFilter(c);
    const event = filter?.subtypes?.includes("Saga") && !hasTarget(filter) ? c.word("triggers", "resolves") as "triggers" | "resolves" | null : null;
    return event && { act: "final-chapter", what: objectThing(some(filter!)), detail: { detail: "chapter", event } };
  }) ?? read(c => {
    // The Nth in the turn of all players' spells.
    const nth = c.word("the") !== null ? parseOrdinal(c) : null;
    const filter = nth && parseBefore(c, "of");
    return filter && filter.cls === "spell" && !hasTarget(filter) && c.words("of", "a", "turn", "is", "cast")
      ? { act: "casts", who: { player: "a-player" }, what: objectThing(some(filter)), ordinal: { nth } } : null;
  });
}

function isSpellOrAbility(filter: ObjectFilter): boolean {
  if (filter.zone) return false;
  return filter.cls === "spell" || filter.cls === "ability"
    || !!filter.allOf?.some(({ anyOf }) => anyOf?.length && anyOf.every(({ cls }) => cls === "spell" || cls === "ability"));
}

/** "A spell or ability an opponent controls causes you to discard this card":
 * the event an effect of it brought about (CR 609.1). */
function parseCaused(c: Cursor): Happened | null {
  return c.attempt((c): Happened | null => {
    if (c.word("a", "an") === null) return null;
    // CR 605.1b: no activation, mana ability or tapped land is implied.
    const adds = c.attempt((c): Happened | null => {
      const source = parsePossessor(c);
      if (!source || !c.words("ability", "causes", "you", "to", "add", "one", "or", "more", "mana", "of")) return null;
      const produced = parseChosenColorRef(c, parseFilter);
      return produced && { act: "taps-for-mana", who: { player: "you" }, what: objectThing(some(source)), detail: { detail: "mana", produced, anyAbility: true } };
    });
    if (adds) return adds;
    const cause = parseFilter(c);
    if (!cause || !isSpellOrAbility(cause) || hasTarget(cause)) return null;
    if (c.word("counters") !== null) {
      const what = parseDescribed(c);
      return what && !what.together && isSpellOrAbility(what.what.filter) ? { act: "is-countered", what: objectThing(what.what), by: cause } : null;
    }
    if (c.word("exiles") !== null) {
      const read = parseDescribed(c);
      // The phrase's own "from <zone>" is where the move began.
      const { zone: from, ...filter } = read?.what.filter ?? {};
      return from ? { act: "moves", what: objectThing(some(filter)), from, to: { zone: "exile" }, by: cause, ...(read!.together ? { together: true } : {}) } : null;
    }
    const who = c.word("causes") !== null ? parsePlayerRef(c) : null;
    if (!who || hasTarget(who) || c.word("to") === null) return null;
    const caused = parsePredicate(c, { who }, "base");
    // "To discard cards" is one collective occurrence, which this isn't.
    if (!caused || !["discards", "gains-life", "loses-life", "shuffles"].includes(caused.act) || caused.ordinal || caused.when || c.tokens[c.pos - 1].kind === "word" && (c.tokens[c.pos - 1] as { value: string }).value === "cards") return null;
    return { ...caused, by: cause };
  });
}

// -- Clauses ------------------------------------------------------------------

/** "One or more opponents lose life", "you're dealt damage", "a creature",
 * "~ or another Elf". */
function parseSubjects(c: Cursor, read: (c: Cursor, subject: Subject) => Clause | null): Clause | null {
  return c.attempt(c => {
    // CR 603.2c: all of them in one event are one occurrence.
    const several = c.words("one", "or", "more", "of", "your", "opponents") || c.words("your", "opponents") || c.words("one", "or", "more", "opponents") ? "an-opponent" as const
      : c.words("one", "or", "more", "players") ? "a-player" as const : null;
    return several && read(c, { who: { player: several }, together: true });
  }, "preserve") ?? c.attempt(c => {
    const start = c.pos;
    if (c.word("you're") !== null) return read(c, { who: c.mark({ player: "you" }, start) });
    const who = parseOnePlayer(c);
    if (!who || hasTarget(who)) return null;
    // "You or a permanent you control becomes the target".
    const other = who.player === "you" && c.word("or") !== null ? parseDescribed(c) : null;
    if (other) return other.together ? null : read(c, { what: { match: "any-of", things: [playerThing(who), objectThing(other.what)] } });
    return read(c, { who });
  }, "preserve") ?? c.attempt(c => {
    // CR 702.55b: the object this card's haunt ability targeted.
    const start = c.pos;
    const haunted = c.words("the", "creature") && (c.word("it") !== null || c.words("this", "card")) && c.word("haunts") !== null;
    if (haunted) return read(c, { what: c.mark({ ref: "haunted-creature" }, start) });
    c.pos = start;
    // The description may end earlier: "~ and at least one other creature".
    const subject = parseThing(c);
    return subject && read(c, subject);
  }, "preserve");
}

/** The events of one clause; `shared` when they are said of one object, or by
 * two verbs with one tail, so that what follows qualifies them all. */
interface Clause { events: Happened[]; shared: boolean }

/** Whether a row of the table takes this subject. */
function takes({ subject, passive, also }: Watched, about: Subject): boolean {
  if (about.who ? subject === "object" : subject === "player") return false;
  if (about.declined && also !== "declined") return false;
  // A group of players acts together only where that is one event.
  return !(about.who && about.together) || passive === true || also === "together";
}

/** What a row and its tail say of the subject. */
function told(act: HappenedAct, { subject }: Watched, { who, what, together, comparison }: Subject, said: Said): Happened | null {
  // A sized group is printed only for attacks, declared together (CR 508.1).
  if (comparison && act !== "attacks") return null;
  const happened = { act, ...(subject === "player" ? { who } : { what: who ? playerThing(who) : asThing(what!) }),
    ...(together ? { together } : {}), ...(comparison ? { comparison } : {}), ...said };
  return Object.fromEntries(Object.entries(happened).filter(([, value]) => value !== undefined)) as unknown as Happened;
}

/** Each way to read the verb written here, in table order. */
function readWatched<T>(c: Cursor, subject: Subject, written: Form | undefined, read: (act: HappenedAct, watched: Watched, about: Subject) => T | null): T | null {
  return c.attempt((c): T | null => {
    const previous = c.tokens[c.pos - 1];
    const passive = c.word("is", "are") !== null || previous?.kind === "word" && previous.value === "you're";
    const about: Subject = !passive && c.word("doesn't", "don't") !== null ? { ...subject, declined: true } : subject;
    const forms: Form[] = passive ? ["participle"] : written ? [written] : ["third", "base"];
    for (const form of forms) {
      const found = readVerbs(c, form, ({ event, act }) => event && act && !!event.passive === passive && takes(event, about) ? read(act, event, about) : null);
      if (found !== null) return found;
    }
    return null;
  }, "preserve");
}

/** One verb of the table and what follows it. */
function parsePredicate(c: Cursor, subject: Subject, written?: Form): Happened | null {
  return readWatched(c, subject, written, (act, watched, about) => {
    const said = watched.tail(c, about);
    return said && told(act, watched, about, said);
  });
}

/** Two verbs that share what follows them: "cast or copy a spell", "gain or
 * lose life", "blocks or becomes blocked by a creature". A first verb that
 * needs nothing more is complete, and the rest is only the second's. */
function parseShared(c: Cursor, subject: Subject): [Happened, Happened] | null {
  return readWatched(c, subject, undefined, (act, watched, about) => {
    const or = c.pos;
    if (!c.isWord("or") || act !== "blocks" && c.attempt(c => watched.tail(c, about))) return null;
    c.pos = or + 1;
    return readWatched(c, subject, undefined, (secondAct, second) => {
      const at = c.pos;
      const both: Subject = { ...about, shared: true };
      const first = watched.tail(c, both);
      const end = c.pos;
      c.pos = at;
      const said = first && end > at ? second.tail(c, both) : null;
      if (!first || !said || c.pos !== end) return null;
      // One printed phrase, told once and meant again.
      const repeated: Said = { ...said };
      for (const key of Object.keys(said) as (keyof Said)[]) {
        const value: unknown = said[key];
        if (!value || typeof value !== "object" || JSON.stringify(first[key]) !== JSON.stringify(value)) continue;
        Object.assign(first, { [key]: value });
        Object.assign(repeated, { [key]: c.alias(value) });
      }
      if (first.other && said.other && JSON.stringify(first.other.thing) === JSON.stringify(said.other.thing)) {
        first.other = { ...first.other, thing: said.other.thing };
        repeated.other = { ...said.other, thing: c.alias(said.other.thing) };
      }
      const one = told(act, watched, both, first), two = told(secondAct, second, again(c, both), repeated);
      return one && two && [one, two];
    });
  });
}

const again = (c: Cursor, subject: Subject): Subject =>
  ({ ...subject, ...(subject.who ? { who: c.alias(subject.who) } : {}), ...(subject.what ? { what: c.alias(subject.what) } : {}) });

/** All a clause says of its subject: "attacks", "enters or dies", "attacks,
 * blocks, or becomes the target of a spell" (CR 603.2c). */
function parsePredicates(c: Cursor, start: number, subject: Subject): Clause | null {
  // CR 508.1: one declaration of the subject and the stated further attackers.
  const alongside = subject.together || !subject.what || !("ref" in subject.what) ? null : c.attempt(c => {
    const count = c.word("and") !== null && c.isWord("at") ? parseComparison(c) : null;
    const filter = count?.op === "ge" ? parseFilter(c) : null;
    return filter && c.word("attack") !== null ? { detail: "alongside" as const, filter, count: count! } : null;
  });
  if (alongside) return { events: [c.mark({ act: "attacks", what: asThing(subject.what!), detail: alongside }, start)], shared: true };
  const events: Happened[] = parseShared(c, subject) ?? [];
  const pair = events.length;
  if (!pair) {
    const first = parsePredicate(c, subject);
    if (!first) return null;
    events.push(first);
  }
  c.mark(events[0], start);
  const next = (c: Cursor): Happened | null => {
    const at = c.pos;
    const event = parsePredicate(c, again(c, subject));
    if (event) c.mark(event, at);
    if (!event || !subject.who || !event.notFrom || event.act !== "casts") return event;
    // "You play a land or cast a spell from anywhere other than your hand"
    // says it of both kinds of play (CR 701.18a-b); of others it is unclear.
    const before = events[events.length - 1];
    if (before.from || before.notFrom) return event;
    const plain = event.what?.match === "object" && event.what.what.ref === "filter" && Object.keys(event.what.what.filter).join() === "cls";
    if (before.act !== "plays" || events.length > 1 || !plain || event.notFrom.zone !== "hand" || event.notFrom.owner !== "your") return null;
    before.notFrom = c.alias(event.notFrom);
    return event;
  };
  // A list ends at its ", or"; without one the comma begins the effect.
  const listed = c.isPunct(",") ? c.attempt((c): Happened[] | null => {
    const found: Happened[] = [];
    while (c.punct(",")) {
      const last = c.word("or") !== null;
      const event = next(c);
      if (!event) return null;
      found.push(event);
      if (last) return found.length > 1 ? found : null;
    }
    return null;
  }) : null;
  if (listed) events.push(...listed);
  else for (;;) {
    const event = c.attempt(c => c.word("or") !== null ? next(c) : null, "preserve");
    if (!event) break;
    events.push(event);
  }
  return { events, shared: !subject.who || events.length === pair };
}

function parseClause(c: Cursor): Clause | null {
  const start = c.pos;
  const fixed = c.attempt(parseImpersonal) ?? parseCaused(c);
  if (fixed) return { events: [fixed], shared: false };
  return parseSubjects(c, (c, subject) => parsePredicates(c, start, subject));
}

/** Words that go on after a complete event, so it isn't cut short there. */
const AFTER_AN_EVENT = ["or", "and", "for", "during", "on", "while", "if", "this", "each", "with", "without", "from", "to", "by", "in", "at", "under"];

/** A noun before "or" can absorb the next event's subject ("a black spell or a
 * Swamp you control enters"): the event that ends exactly at an "or". */
function parseUpToOr(c: Cursor): Clause | null {
  for (let end = c.pos; end < c.tokens.length; end++) {
    const token = c.tokens[end];
    if (token.kind === "punct") return null;
    if (token.kind !== "word" || token.possessive || token.value !== "or") continue;
    const phrase = new Cursor(c.tokens.slice(c.pos, end));
    const clause = parseClause(phrase);
    if (clause && phrase.done()) {
      c.pos = end;
      return clause;
    }
  }
  return null;
}

/** "You cast a black spell or a Swamp you control enters": alternatives with
 * subjects of their own. */
export function parseEvents(c: Cursor): Happened[] | null {
  return c.attempt((c): Happened[] | null => {
    const start = c.pos;
    let first = parseClause(c), cut = false;
    if (!first || c.peek()?.kind === "word" && !c.isWord(...AFTER_AN_EVENT)) {
      const end = c.pos;
      c.pos = start;
      const shorter = parseUpToOr(c);
      if (shorter) [first, cut] = [shorter, true];
      else if (first) { c.pos = start; first = parseClause(c); if (c.pos !== end) return null; }
    }
    if (!first) return null;
    const events = [...first.events];
    for (;;) {
      const next = c.attempt((c): Clause | null => {
        const comma = c.punct(",");
        if (c.word("or") === null || comma && c.isWord("it", "they")) return null;
        c.word("when", "whenever");
        return parseClause(c);
      }, "preserve");
      if (!next) break;
      // Of which alternatives an excluded origin is said isn't clear (CR 603.2).
      if (next.events.some(event => event.act === "casts" && event.notFrom) && events.some(event => !event.from && !event.notFrom)) return null;
      events.push(...next.events);
      first = { events, shared: false };
    }
    if (cut && events.length === first.events.length && first.shared) return null;
    // A trailing qualifier could be of the last alternative or of all of
    // them; that isn't guessed.
    if (events.length > 1 && !first.shared) return c.isWord("for", "during", "on", "while") ? null : events;
    return parseQualifiers(c, events);
  }, "preserve");
}

/** "for the first time each turn", "during your turn", "during combat",
 * "while saddled": each holds of every event of the clause. */
function parseQualifiers(c: Cursor, events: Happened[]): Happened[] | null {
  const [event] = events;
  const said: Pick<Happened, "ordinal" | "when" | "whileTrue"> = {};
  const who = event.who === "candidate" ? undefined : event.who;
  const nth = c.attempt(c => {
    const nth = c.words("for", "the") ? parseOrdinal(c) : null;
    const turns = nth && c.word("time") !== null ? parseCountedTurns(c, who) : null;
    return turns && nth && (!turns.when || turns.when.whose !== "each-opponent") ? { nth, turns } : null;
  });
  if (nth) {
    if (events.length > 1 || event.ordinal || event.notOrdinal) return null;
    // Over a variable set of recipients it may be counted for each or for
    // all; only one fixed holder is certain (CR 122.6).
    if (event.act.startsWith("counters-") && !(event.what?.match === "object" && ["self", "this"].includes(event.what.what.ref))) return null;
    said.ordinal = { nth: nth.nth, ...(nth.turns.when?.whose === "event-player" ? { per: "player" as const } : {}) };
    Object.assign(said, nth.turns);
  }
  const whose = c.attempt((c): TurnOwner | null => {
    if (c.word("during", "on") === null) return null;
    if (c.words("your", "turn")) return "your";
    if (c.word("each") !== null) return c.possessive("opponent") !== null && c.word("turn") !== null ? "each-opponent" : null;
    if (c.word("an") !== null) return c.possessive("opponent") !== null && c.word("turn") !== null ? "opponent" : null;
    return isSingleOther(who) && c.words("their", "turn") ? "event-player" : null;
  });
  if (whose) {
    if (said.when || event.when) return null;
    said.when = { phase: "turn", whose };
  }
  const phase = c.attempt((c): Happened["when"] | null => {
    if (c.word("during") === null) return null;
    const own = c.word("your") !== null;
    if (!own) c.word("the");
    const phase = parsePhase(c);
    return phase && phase !== "turn" ? { phase, ...(own ? { whose: "your" as const } : {}) } : null;
  });
  if (phase) {
    if (said.when || event.when) return null;
    said.when = phase;
  }
  if (c.word("while") !== null) {
    // An ordinal of all events or of those that qualify isn't told apart, and
    // a group has no one member to ask (CR 603.2c).
    if (said.ordinal || event.ordinal) return null;
    const about = event.what?.match === "object" ? event.what.what : null;
    const saddled = about && c.word("saddled") !== null;
    if (saddled && !events.every(({ act, together }) => act === "attacks" && !together)) return null;
    const condition = saddled ? c.mark({ condition: "status", what: c.alias(about as ObjectRef), status: "saddled" }, c.pos - 1)
      : parseCondition(c) ?? parseExiledState(c);
    // Its targets are chosen only after the event (CR 603.3d).
    if (!condition || hasTarget(condition)) return null;
    said.whileTrue = condition;
  }
  return events.map((event, index) => Object.keys(said).length ? { ...event, ...(index ? Object.fromEntries(Object.entries(said).map(([key, value]) => [key, c.alias(value)])) : said) } : event);
}

function parseExiledState(c: Cursor): Extract<NonNullable<Happened["whileTrue"]>, { condition: "is-filter" }> | null {
  return c.attempt(c => {
    const start = c.pos;
    const what = c.word("it's") !== null ? c.mark({ ref: "it" }, start) : parseObjectRef(c);
    if (!what || c.pos === start + 1 && c.tokens[start].kind === "word" ? !c.words("exiled") : !c.words("is", "exiled")) return null;
    return { condition: "is-filter", what: what!, filter: { zone: { zone: "exile" } } };
  });
}
