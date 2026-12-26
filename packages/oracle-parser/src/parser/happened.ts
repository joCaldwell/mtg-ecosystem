// What happened earlier: one reading of every look back at completed events,
// whoever asks. "You attacked this turn" is a condition, "that attacked this
// turn" describes an object, "who lost life this turn" a player, "creatures
// you attacked with this turn" a number; all of them are one `Happened`.
// CR 608.2i (looking back), 508.1/508.4/509.1 (combat), 120 (damage), 119
// (life), 107.14 (energy), 601.2i (casting), 400.7 (new objects), 700.4 (dies),
// 700.11 (descended), 700.13 (crimes), 702.29a (cycling), 702.185c (warp):
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Amount, Comparison, Condition, Compared, Happened, HappenedAct, HappenedPeriod, HappenedThing, ObjectFilter, ObjectRef, ObjectRelation, PhaseName, PlayerFilter, PlayerRef, Trigger, ZoneRef } from "../ast.ts";
import { type ConditionGrammar, negated, parseComparison } from "./conditions.ts";
import { hasFilterZone } from "./condition-state.ts";
import { Cursor } from "./cursor.ts";
import { parseRelationObject } from "./ref-filter-heads.ts";
import { parseGroupConstraint } from "./compared.ts";
import { parseExcludedOrigin } from "./zone-origins.ts";

export type HappenedGrammar = Omit<ConditionGrammar, "parseAtomic" | "parseCount">;
type Form = "past" | "participle" | "base" | "third";
type Voice = "active" | "passive";
type Part = Happened & { during?: HappenedPeriod };

/** Who or what the clause is about. A group is a quantified description; a
 * candidate is what the enclosing filter describes. */
type Subject =
  | { is: "player"; who: PlayerRef | "candidate" }
  | { is: "object"; thing: Extract<HappenedThing, { match: "object" | "candidate" }> }
  | { is: "group"; filter: ObjectFilter; comparison?: Comparison; bare?: true; under?: PlayerRef };

interface Clause { g: HappenedGrammar; subject: Subject; voice: Voice; negate: boolean; auxiliary: boolean; head?: ObjectFilter; shared?: boolean }
type Complement = (c: Cursor, clause: Clause, act: HappenedAct) => Part | null;
/** What an earlier instruction of the same resolution produced (CR 608.2c). */
export type StepResult = Extract<ObjectRelation, { relation: "event-result" }>["event"];
/** One printed verb. `act` and `complement` read it as a look back; `result`
 * names the objects it left behind as "exiled this way" does. */
interface Verb { past: string; participle: string; base: string; act?: HappenedAct; complement?: Complement; periods: readonly HappenedPeriod[]; result?: StepResult }
type Told = Verb & Required<Pick<Verb, "act" | "complement">>;

const TURNS = ["this-turn", "last-turn"] as const;
const COMBATS = ["this-turn", "last-turn", "this-combat"] as const;
const VERBS: Verb[] = [
  { act: "attack", past: "attacked", participle: "attacked", base: "attack", complement: parseAttack, periods: COMBATS },
  { act: "block", past: "blocked", participle: "blocked", base: "block", complement: parseBlock, periods: COMBATS },
  { act: "deal-damage", past: "dealt", participle: "dealt", base: "deal", complement: parseDamage, periods: COMBATS },
  { act: "die", past: "died", participle: "died", base: "die", complement: parseMove, periods: COMBATS, result: "die" },
  { act: "enter", past: "entered", participle: "entered", base: "enter", complement: parseMove, periods: COMBATS },
  { act: "leave-battlefield", past: "left", participle: "left", base: "leave", complement: parseMove, periods: COMBATS },
  { act: "put-into-zone", past: "put", participle: "put", base: "put", complement: parsePut, periods: COMBATS },
  { act: "put-into-zone", past: "descended", participle: "descended", base: "descend", complement: parseDescent, periods: TURNS },
  { act: "cast", past: "cast", participle: "cast", base: "cast", complement: parseCast, periods: [...TURNS, "this-game"] },
  { act: "warp", past: "warped", participle: "warped", base: "warp", complement: parseCast, periods: TURNS },
  { act: "gain-life", past: "gained", participle: "gained", base: "gain", complement: parseLife, periods: TURNS },
  { act: "lose-life", past: "lost", participle: "lost", base: "lose", complement: parseLife, periods: TURNS },
  { act: "pay-or-lose-energy", past: "paid or lost", participle: "paid or lost", base: "pay or lose", complement: parseEnergy, periods: TURNS },
  { act: "sacrifice", past: "sacrificed", participle: "sacrificed", base: "sacrifice", complement: parseDone, periods: TURNS, result: "sacrifice" },
  // CR 702.29a: cycling discards the card as a cost, so every card cycled is a
  // card discarded and "cycled or discarded" is the discarded set.
  { act: "discard", past: "cycled or discarded", participle: "cycled or discarded", base: "cycle or discard", complement: parseDone, periods: TURNS },
  { act: "discard", past: "discarded", participle: "discarded", base: "discard", complement: parseDone, periods: TURNS, result: "discard" },
  { act: "create-token", past: "created", participle: "created", base: "create", complement: parseDone, periods: TURNS, result: "create" },
  { act: "cycle", past: "cycled", participle: "cycled", base: "cycle", complement: parseDone, periods: TURNS },
  { act: "activate", past: "activated", participle: "activated", base: "activate", complement: parseDone, periods: TURNS },
  { act: "draw", past: "drew", participle: "drawn", base: "draw", complement: parseDone, periods: TURNS, result: "draw" },
  { act: "play-land", past: "played", participle: "played", base: "play", complement: parseDone, periods: TURNS },
  { act: "commit-crime", past: "committed", participle: "committed", base: "commit", complement: parseDone, periods: TURNS },
  { act: "scry", past: "scried", participle: "scried", base: "scry", complement: parseDone, periods: TURNS },
  { act: "surveil", past: "surveilled", participle: "surveilled", base: "surveil", complement: parseDone, periods: TURNS },
  { act: "search", past: "searched", participle: "searched", base: "search", complement: parseSearch, periods: [] },
  ...([["exile", "exiled"], ["reveal", "revealed"], ["destroy", "destroyed"], ["tap", "tapped"], ["return", "returned"], ["counter", "countered"],
    ["mill", "milled"], ["choose", "chosen", "chose"], ["goad", "goaded"]] as [StepResult, string, string?][])
    .map(([result, participle, past = participle]): Verb => ({ past, participle, base: result, periods: [], result })),
];

const fixed = (value: number): Amount => ({ amount: "fixed", value });
const isOne = (comparison: Comparison): boolean => comparison.value.amount === "fixed" && comparison.value.value === 1;
const candidate: () => HappenedThing = () => ({ match: "candidate" });
const personal = (zone: ZoneRef): boolean => ["hand", "library", "graveyard"].includes(zone.zone);
const isWhole = (zone: ZoneRef): boolean => !zone.position && !(personal(zone) && zone.owner === undefined);

function parseVerb<V extends Verb>(c: Cursor, form: Form, reads: (verb: Verb) => verb is V): V | null {
  for (const verb of VERBS) if (reads(verb) && c.words(...(form === "third" ? verb.base + (/(ch|sh|s|x)$/.test(verb.base) ? "es" : "s") : verb[form]).split(" "))) return verb;
  return null;
}
const told = (verb: Verb): verb is Told => !!verb.complement;
const leaves = (verb: Verb): verb is Verb & { result: StepResult } => !!verb.result;

/** "Exiled", "milled": the objects of an earlier step, by what it did to them. */
export function parseResultParticiple(c: Cursor): StepResult | null {
  return parseVerb(c, "participle", leaves)?.result ?? null;
}
export const resultParticiple = (result: StepResult): string => VERBS.find(verb => verb.result === result)!.participle;

/** "You sacrificed", "they didn't discard", "that player draws": what the
 * acting player did in an earlier step. "Unless you ..." offers it instead. */
export function parseResultVerb(c: Cursor): { result: StepResult; negate: boolean; past: boolean } | null {
  return c.attempt(c => {
    const { form, voice, negate } = parseAuxiliary(c);
    const past = voice === "active" ? parseVerb(c, form, leaves) : null;
    const verb = voice === "active" ? past ?? (form === "past" ? parseVerb(c, "base", leaves) ?? parseVerb(c, "third", leaves) : null) : null;
    return verb && verb.result !== "die" ? { result: verb.result, negate, past: !!past && past.past !== past.base } : null;
  });
}

/** "Last turn" is the whole turn before the current one, whoever's it was; it
 * is not "your last turn" or "since your last turn". */
function parsePeriod(c: Cursor, periods: readonly HappenedPeriod[]): HappenedPeriod | null {
  return c.attempt(c => {
    const period = c.words("this", "turn") ? "this-turn" : c.words("this", "combat") ? "this-combat"
      : c.words("this", "game") ? "this-game" : c.words("last", "turn") && !c.isWord("ended") ? "last-turn" : null;
    return period && periods.includes(period) ? period : null;
  });
}

function parseOwner(c: Cursor, g: HappenedGrammar): PlayerRef | null {
  return c.attempt(c => c.word("your") !== null ? { player: "you" } : g.parsePossessivePlayer?.(c) ?? null);
}

/** One particular object already identified by the text. Generic quantified
 * nouns describe some object, and cannot silently become this one. */
export function parseHistoricalObject(c: Cursor, g: Pick<HappenedGrammar, "parseObjectRef">): ObjectRef | null {
  return c.attempt(c => {
    const what = g.parseObjectRef(c);
    return what && ["self", "this", "it", "them", "that", "enchanted", "equipped"].includes(what.ref) ? what : null;
  });
}

/** An indefinite description is some one matching object; it chooses nothing. */
function thingOf(what: ObjectRef): HappenedThing | null {
  if (what.ref === "each" || what.ref === "all") return null;
  if (what.ref !== "filter") return { match: "object", what };
  if (what.count.amount !== "fixed" || what.count.value !== 1 || what.upTo || what.random || what.groupConstraints) return null;
  return { match: "filter", filter: what.filter };
}

/** The other object or player of the event, never a sum over several. */
function parseParticipant(c: Cursor, clause: Clause, players: boolean): HappenedThing | null {
  return c.attempt((c): HappenedThing | null => {
    const who = players ? clause.g.parsePlayerRef(c) : null;
    if (who) return ["each-player", "each-opponent", "each-opponent-of", "those-players"].includes(who.player) ? null : { match: "player", who };
    const described = clause.head !== undefined || clause.subject.is === "player" && clause.subject.who === "candidate";
    const what = described ? parseRelationObject(c) : clause.g.parseObjectRef(c);
    return what && (described || what.ref !== "them") ? thingOf(what) : null;
  });
}

/** What the clause is about, as the thing the event was done by or to. */
function subjectThing(subject: Subject): HappenedThing | null {
  if (subject.is === "player") return subject.who === "candidate" ? candidate() : { match: "player", who: subject.who };
  if (subject.is === "object") return subject.thing;
  return subject.comparison && !(subject.comparison.op === "ge" && isOne(subject.comparison)) ? null : { match: "filter", filter: subject.filter };
}

/** The moved, cast or acted-on things with their count, when it is stated. */
function subjectThings(subject: Subject, bare: "at-least" | "refuse"): Pick<Happened, "what" | "comparison" | "under"> | null {
  if (subject.is === "player") return null;
  if (subject.is === "object") return { what: subject.thing };
  if (subject.bare && bare === "refuse") return null;
  return { what: { match: "filter", filter: subject.filter }, ...(subject.comparison ? { comparison: subject.comparison } : {}),
    ...(subject.under ? { under: subject.under } : {}) };
}

/** "A Food" is any; "no", a bound and "exactly" are kept. A bare number does
 * not say whether more qualify. */
function parseHowMany(c: Cursor, g: HappenedGrammar): { comparison?: Comparison; bare?: true } | null {
  return c.attempt(c => {
    if (c.word("a", "an") !== null) return {};
    const exact = c.isWord("no", "exactly");
    const comparison = parseComparison(c, g as ConditionGrammar);
    if (!comparison) return null;
    return comparison.op === "eq" && !exact ? { comparison: { op: "ge", value: comparison.value }, bare: true } : { comparison };
  });
}

// -- Combat -----------------------------------------------------------------

/** CR 508.1a-b, 508.4: declared attackers, and whom they attacked. */
function parseAttack(c: Cursor, clause: Clause): Part | null {
  const { g, subject } = clause;
  if (clause.voice === "passive") {
    // "You've been attacked this step": declared as an attacker's target.
    return subject.is === "player" && c.words("this", "step")
      ? { act: "attack", other: { role: "defender", thing: subjectThing(subject)! }, during: "this-step" } : null;
  }
  if (subject.is === "object") return { act: "attack", what: subject.thing };
  if (subject.is === "group") {
    if (subject.under) return null;
    const creatures = Object.keys(subject.filter).length === 1 && subject.filter.types?.join() === "creature";
    return { act: "attack", ...(creatures ? {} : { what: { match: "filter", filter: subject.filter } }), measure: "attackers",
      comparison: subject.comparison ?? { op: "ge", value: fixed(1) } };
  }
  const { who } = subject;
  const defender = clause.negate ? null : c.attempt((c): Part | null => {
    const defending = g.parsePlayerRef(c);
    const own = who !== "candidate" && who.player === "you" ? "your" : "their";
    return defending && c.words("during", own, "last", "turn")
      ? { act: "attack", who, other: { role: "defender", thing: { match: "player", who: defending } }, during: "own-last-turn" } : null;
  });
  if (defender) return defender;
  if (c.word("with") === null) return { act: "attack", who };
  const article = c.word("a", "an") !== null;
  // "attacked with three or more creatures": a count of the attackers (CR 508.1a).
  const count = article || clause.negate ? null : c.attempt(c => {
    const comparison = parseComparison(c, g as ConditionGrammar);
    return comparison && comparison.op !== "eq" && comparison.op !== "lt" ? comparison : null;
  });
  const filter = g.parseFilter(c);
  if (!filter) return null;
  // "attacked with creatures with total power 6 or greater" (pack tactics): a
  // total over the creatures attacked with, not each one.
  const total: Compared | null = !article && !clause.negate && c.isWord("with") ? parseGroupConstraint(c, { ...g, parseComparison: c => parseComparison(c, g as ConditionGrammar) }) : null;
  if (total && total.compared !== "total") return null;
  return { act: "attack", who, what: { match: "filter", filter }, ...(count ? { measure: "attackers" as const, comparison: count } : {}),
    ...(total ? { groupConstraints: [total] } : {}) };
}

/** CR 509.1g-h, 509.4: a creature blocked if it was declared as a blocker or an
 * effect made it block; an attacker was blocked once it became a blocked
 * creature. An operand is the counterpart of that block; it selects nothing. */
function parseBlock(c: Cursor, clause: Clause): Part | null {
  if (clause.subject.is !== "object") return null;
  const what = clause.subject.thing;
  if (clause.voice === "passive") {
    const blocker = c.word("by") !== null ? parseParticipant(c, clause, false) : undefined;
    return blocker === null ? null : { act: "become-blocked", what, ...(blocker ? { other: { role: "blocker" as const, thing: blocker } } : {}) };
  }
  // "blocked or was blocked by X": X is the counterpart in either role.
  const by = clause.shared && c.word("by") !== null;
  const attacker = by ? parseParticipant(c, clause, false) : c.attempt(c => c.isWord("this") && c.peek(1)?.kind === "word"
    && ["turn", "combat"].includes((c.peek(1) as { value: string }).value) ? null : parseParticipant(c, clause, false));
  return by && !attacker ? null : { act: "block", what, ...(attacker ? { other: { role: "attacker" as const, thing: attacker } } : {}) };
}

// -- Damage -----------------------------------------------------------------

/** CR 120.10: "excess damage" is a property of one damage event. A stated
 * number is the total dealt, not the size of one event. */
function parseDamageKind(c: Cursor, g: HappenedGrammar): Pick<Happened, "damage" | "excess" | "measure" | "comparison"> | null {
  return c.attempt(c => {
    const comparison = c.isWord("excess", "combat", "noncombat", "damage") ? null : parseComparison(c, g as ConditionGrammar);
    const excess = !comparison && c.word("excess") !== null;
    const damage = c.word("combat", "noncombat") as "combat" | "noncombat" | null;
    if (c.word("damage") === null) return null;
    return { ...(damage ? { damage } : {}), ...(excess ? { excess: true as const } : {}), ...(comparison ? { measure: "amount" as const, comparison } : {}) };
  });
}

/** CR 120.3-4, 120.8: damage actually dealt, never life totals or marked
 * damage. "By ~ or a Dragon" is any one of the printed sources. */
function parseDamage(c: Cursor, clause: Clause, act: HappenedAct): Part | null {
  const kind = parseDamageKind(c, clause.g);
  return kind && parseDamageRest(c, clause, act, kind, null);
}

function parseDamageRest(c: Cursor, clause: Clause, act: HappenedAct, kind: Pick<Happened, "damage" | "excess" | "measure" | "comparison">, fronted: HappenedThing | null): Part | null {
  const thing = fronted ?? subjectThing(clause.subject);
  if (!thing || "what" in thing && "ref" in thing.what && thing.what.ref === "them") return null;
  const passive = clause.voice === "passive";
  // CR 120.1: objects deal damage; players do not.
  if (!passive && clause.subject.is === "player") return null;
  // "A source you controlled dealt 5 or more damage": whether one source or all
  // of them together is not kept, so a total needs one identified source.
  if (!passive && kind.measure && thing.match === "filter") return null;
  const under = !passive && clause.subject.is === "group" ? clause.subject.under : undefined;
  let source = passive ? null : thing;
  let to = passive ? thing : null;
  let during: HappenedPeriod | null = null;
  let scope: "this-way" | undefined;
  if (!passive && c.word("to") !== null) {
    to = parseParticipant(c, clause, true);
    if (!to) return null;
  }
  // "Hasn't dealt damage yet": no period, the source's whole existence as this
  // object (CR 400.7). Only the printed negative active form.
  if (!passive && clause.negate && !kind.measure && !kind.damage && !to && c.word("yet") !== null) during = "object-lifetime";
  while (!during && !scope || passive && !source && c.isWord("by")) {
    const period: HappenedPeriod | null = during || scope ? null : parsePeriod(c, COMBATS);
    if (period) during = period;
    else if (!during && !scope && clause.head && c.words("this", "way")) scope = "this-way";
    else if (passive && !source && c.word("by") !== null) {
      // CR 608.2i: past control of the source is measured at damage, including
      // sources that have since changed control or left play.
      if (during && clause.head && c.words("a", "source", "you", "controlled")) { source = { match: "filter", filter: { cls: "source", control: "you" } }; continue; }
      const things: HappenedThing[] = [];
      do {
        const next = parseParticipant(c, clause, false);
        if (!next) return null;
        things.push(next);
      } while (c.word("or") !== null);
      source = things.length === 1 ? things[0] : { match: "any-of", things };
    } else return c.fail("explicit damage-history period or event link");
  }
  if (kind.excess && (!to || to.match === "player")) return null;
  return { act, ...(source ? { what: source } : {}), ...(to ? { other: { role: "recipient" as const, thing: to } } : {}), ...(under ? { under } : {}), ...kind,
    ...(during ? { during } : {}), ...(scope ? { scope } : {}) };
}

// -- Zone changes -----------------------------------------------------------

/** "from libraries": a bare plural personal zone is each object's own zone of
 * that kind, whoever owns it (CR 400.1, 400.3), so any one such zone. */
function parseZone(c: Cursor, g: HappenedGrammar): ZoneRef | null {
  const plural = c.word("libraries", "graveyards", "hands");
  return plural ? { zone: plural === "libraries" ? "library" : plural === "graveyards" ? "graveyard" : "hand", owner: "any" } : g.parseZoneRef(c);
}

/** "from <zone>" and "under <player>'s control": where the thing came from and
 * who controlled it as it moved. */
function parseMoveTail(c: Cursor, clause: Clause, part: Part, origin: boolean): Part | null {
  if (c.word("from") !== null) {
    if (!origin) return null;
    const from = c.word("anywhere") !== null ? "anywhere" as const : parseZone(c, clause.g);
    // A second origin ("from your hand or library") is not one zone.
    if (!from || c.isWord("or", "and") || clause.head && from !== "anywhere" && !isWhole(from)) return null;
    part.from = from;
  }
  if (c.word("under") !== null) {
    const under = parseOwner(c, clause.g);
    // Whose control a move that never happened was under is not stated.
    if (part.under || !under || c.word("control") === null || clause.head && clause.negate) return null;
    part.under = under;
  }
  return part;
}

function parseMove(c: Cursor, clause: Clause, act: HappenedAct): Part | null {
  const { g, subject } = clause;
  const things = clause.voice === "active" ? subjectThings(subject, "at-least") : null;
  if (!things) return null;
  if (act === "die") return parseMoveTail(c, clause, { act, ...things }, false);
  if (act === "enter") {
    c.words("the", "battlefield") || c.word("battlefield");
    const { what } = things;
    // "It entered from your graveyard": no period is printed because the
    // question is about the entry that made the object what it is.
    const own = clause.negate || what?.match !== "object" || !["self", "this", "it", "that"].includes(what.what.ref) || "plural" in what.what && what.what.plural
      ? null : c.attempt((c): Part | null => {
        if (c.word("from") === null) return null;
        const from = g.parseZoneRef(c);
        if (!from || !isWhole(from) || from.zone === "battlefield" || c.isWord("this", "last", "under", "since", "during")) return null;
        return { act, what, from, during: "own-entry" };
      });
    return own ?? parseMoveTail(c, clause, { act, ...things }, true);
  }
  if (c.words("the", "battlefield")) return parseMoveTail(c, clause, { act, ...things }, false);
  // CR 603.10a: leaving a graveyard is its own looked-back event.
  const from = g.parseZoneRef(c);
  if (!from || !isWhole(from) || from.zone === "battlefield") return null;
  return parseMoveTail(c, clause, { act: "leave-zone", ...things, from }, false);
}

/** "was put into a graveyard from the battlefield", and the counters a player
 * put or that were put on something (CR 122.6). */
function parsePut(c: Cursor, clause: Clause, act: HappenedAct): Part | null {
  const { g, subject, head } = clause;
  if (clause.voice === "active") return subject.is !== "player" ? null
    : c.attempt(c => parsePlacement(c, clause, { who: subject.who })) ?? parsePutCards(c, clause, { act, who: subject.who });
  const things = subjectThings(subject, "at-least");
  if (!things) return null;
  // "There" is the zone this same noun phrase places the card in.
  const there = head && c.word("there") !== null ? head.zone : undefined;
  const to = there ?? (c.word("into", ...(head ? ["onto"] : [])) !== null ? parseZone(c, g) : null);
  if (!to || head && (to.position || !there && !isWhole(to) || to.zone === "battlefield")) return null;
  return parseMoveTail(c, clause, { act, ...things, to }, true);
}

/** "A [kind] counter" / "one or more [kind] counters". Only that much is read:
 * a larger number would not say whether it is counted on one recipient or
 * across all of them. */
function parseCounters(c: Cursor, g: HappenedGrammar): Pick<Happened, "counter" | "comparison"> | null {
  return c.attempt(c => {
    const article = c.word("a", "an") !== null;
    if (!article && !c.words("one", "or", "more")) return null;
    const counter = c.isWord("counter", "counters") ? "any" as const : g.parseCounterSpec(c);
    return counter && c.word("counter", "counters") !== null
      ? { counter, ...(article ? {} : { comparison: { op: "ge" as const, value: fixed(1) } }) } : null;
  });
}

function parsePlacement(c: Cursor, clause: Clause, by: Pick<Happened, "who">, put = parseCounters(c, clause.g)): Part | null {
  if (!put || c.word("on") === null) return null;
  const what = clause.g.parseObjectRef(c);
  const thing = what && what.ref !== "them" && !("plural" in what && what.plural) ? thingOf(what) : null;
  // "A permanent under your control" is one you control (CR 108.4).
  if (thing?.match === "filter" && !thing.filter.control && c.words("under", "your", "control")) thing.filter.control = "you";
  return thing && { act: "put-counters", ...by, ...put, other: { role: "holder", thing } };
}

function hasTarget(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if ("selectionId" in value || "ref" in value && value.ref === "target" ||
      "player" in value && ["target-player", "target-opponent"].includes(String(value.player))) return true;
  return Object.values(value).some(hasTarget);
}

/** "You put a land onto the battlefield this way", "you don't put the card into
 * your hand": the move an earlier instruction actually made (CR 609.3, 614.6),
 * never the choice to make it. A failed or declined move is not one: Risen
 * Reef can put a nonland or a declined land into hand
 * (https://magic.wizards.com/en/news/feature/core-set-2020-release-notes-2019-06-25). */
function parsePutCards(c: Cursor, { g, negate }: Clause, by: Pick<Part, "act" | "who">): Part | null {
  const start = c.pos;
  // The bounded phrase keeps the destination out of the card's description.
  const boundary = c.tokens.slice(start).findIndex(t => t.kind === "word" && !t.possessive && ["into", "onto", "on"].includes(t.value));
  if (boundary < 1 || hasTarget(by.who)) return null;
  const phrase = new Cursor(c.tokens.slice(start, start + boundary));
  const put = phrase.attempt((c): Pick<Part, "what" | "comparison"> | null => {
    if (c.words("the", "card") && c.done()) return { what: c.mark({ match: "definite-description", filter: { cls: "card" } } as HappenedThing, 0) };
    c.pos = 0;
    const what = c.attempt(c => {
      const what = g.parseObjectRef(c);
      return what && c.done() && ["self", "this", "it", "them", "that", "related", "choice-result", "enchanted", "equipped"].includes(what.ref) ? what : null;
    });
    if (what) return { what: c.mark({ match: "object", what }, 0) };
    const quantity = parseHowMany(c, g);
    const filter = quantity && !quantity.bare && !(negate && quantity.comparison) ? g.parseFilter(c) : null;
    return filter && c.done() && !hasFilterZone(filter) ? { what: c.mark({ match: "filter", filter }, 0), ...quantity } : null;
  });
  if (!put || hasTarget(put)) return null;
  c.pos = start + boundary + 1;
  const to = g.parseZoneRef(c);
  if (!to || hasTarget(to) || personal(to) && to.owner === undefined) return null;
  // "Put two counters" is a placement; lands and creatures are put onto the battlefield.
  if (put.what!.match === "filter" && put.what!.filter.cls !== "card" && (to.zone !== "battlefield" || put.what!.filter.cls)) return null;
  // Without "this way" only the negative fallback is a look back: "unless you
  // put it onto the battlefield" offers that action (CR 118.12a).
  const explicit = c.words("this", "way");
  return explicit || negate && g.purpose !== "unless" ? { ...by, ...put, to, scope: explicit ? "this-way" : "contextual" } : null;
}

/** "You searched your library this way", whether or not a card was found (CR
 * 701.23a-b). */
function parseSearch(c: Cursor, { g, subject, voice }: Clause, act: HappenedAct): Part | null {
  if (subject.is !== "player" || voice === "passive") return null;
  const zone = g.parseZoneRef(c);
  return zone && isWhole(zone) && c.words("this", "way") ? { act, who: subject.who, zone, scope: "this-way" } : null;
}

/** CR 700.11: a player descended if a permanent card was put into that player's
 * graveyard from anywhere this turn; it need not still be there. */
function parseDescent(_c: Cursor, { subject, voice }: Clause, act: HappenedAct): Part | null {
  if (voice === "passive" || subject.is !== "player" || subject.who === "candidate" || subject.who.player !== "you") return null;
  return { act, what: { match: "filter", filter: { cls: "card", permanent: true } }, from: "anywhere", to: { zone: "graveyard", owner: "your" } };
}

/** "You had a land enter the battlefield under your control" is the same event
 * as "a land entered the battlefield under your control". */
function parseHadEnter(c: Cursor, clause: Clause): Part | null {
  if (clause.subject.is !== "player") return null;
  const { who } = clause.subject;
  const things = parseGroup(c, clause.g);
  if (!things || !c.words("enter", "the", "battlefield", "under", who !== "candidate" && who.player === "you" ? "your" : "their", "control")) return null;
  return { act: "enter", ...subjectThings(things, "at-least"), under: who };
}

// -- Casting ----------------------------------------------------------------

/** A spell cast "from your hand" has a historical origin, not a current zone
 * requirement: exactly one complete trailing origin is lifted out of what
 * describes the spell, so two source clauses never become an origin plus a
 * current zone of the spell already on the stack. */
export function parseCastSpells(c: Cursor, g: HappenedGrammar): { filter: ObjectFilter; from?: ZoneRef } | null {
  return c.attempt(c => {
    const start = c.pos;
    const filter = g.parseFilter(c);
    if (!filter || filter.cls !== "spell") return null;
    if (!hasFilterZone(filter)) return { filter };
    if (!filter.zone || filter.anyOf?.some(hasFilterZone) || filter.allOf?.some(hasFilterZone)) return null;
    const tokens = c.tokens.slice(start, c.pos);
    const origins = tokens.flatMap((token, index) => token.kind === "word" && !token.possessive && token.value === "from" ? [index] : []);
    if (origins.length !== 1) return null;
    const source = new Cursor(tokens.slice(origins[0] + 1));
    const origin = g.parseZoneRef(source);
    if (!origin || !source.done() || JSON.stringify(origin) !== JSON.stringify(filter.zone)) return null;
    const { zone, ...rest } = filter;
    return { filter: rest, from: zone };
  });
}

function parseCast(c: Cursor, clause: Clause, act: HappenedAct): Part | null {
  const { g, subject, voice } = clause;
  if (voice === "active" && subject.is === "player") {
    const { who } = subject;
    const what = act === "cast" ? parseHistoricalObject(c, g) : null;
    if (what) {
      // CR 118.12a: "unless you cast it" is an offered action, not a history.
      if (g.purpose === "unless" && !clause.auxiliary) return c.fail("represented optional casting action");
      return parseOwnCast(c, clause, { act, who, what: { match: "object", what } });
    }
    const both = !clause.negate && c.word("both") !== null;
    const quantity = parseHowMany(c, g) ?? {};
    const spells = parseCastSpells(c, g);
    const notFrom = spells && !spells.from ? parseExcludedOrigin(c, g.parseZoneRef) : null;
    if (both && !c.isWord("and")) return null;
    return spells && { act, who, what: { match: "filter", filter: spells.filter }, ...(quantity.comparison ? { comparison: quantity.comparison } : {}),
      ...(spells.from ? { from: spells.from } : {}), ...(notFrom ? { notFrom } : {}) };
  }
  if (voice !== "passive") return null;
  // "Cards exiled this way that weren't cast" leaves "this way" to the
  // preceding participle; the cast meant is the same one.
  const { head } = clause;
  const ofStep = clause.negate && head?.relation && "scope" in head.relation && head.relation.scope === "this-way" && !c.isWord("this", "last", "from", "by", "during");
  if (subject.is === "object" && act === "cast" && (c.words("this", "way") || ofStep)) return { act, what: subject.thing, scope: "this-way" };
  if (head) return null;
  if (subject.is === "group") {
    const things = subject.filter.cls === "spell" && !hasFilterZone(subject.filter) ? subjectThings(subject, "refuse") : null;
    return things && { act, ...things };
  }
  if (subject.is !== "object" || act !== "cast") return null;
  const by = c.word("by") !== null ? g.parsePlayerRef(c) : undefined;
  return by === null ? null : parseOwnCast(c, clause, { act, ...(by ? { who: by } : {}), what: subject.thing });
}

/** The cast that made this object what it is (CR 400.7d), so no period. */
function parseOwnCast(c: Cursor, { g }: Clause, part: Part): Part | null {
  const notFrom = parseExcludedOrigin(c, g.parseZoneRef);
  if (notFrom) part.notFrom = notFrom;
  else if (c.word("from") !== null) {
    const from = g.parseZoneRef(c);
    if (!from) return null;
    part.from = from;
  }
  if (c.word("during") !== null) {
    const whose = parseOwner(c, g);
    const phase: PhaseName | null = !whose ? null : c.words("main", "phase") ? "main"
      : c.words("precombat", "main", "phase") || c.words("first", "main", "phase") ? "precombat-main"
      : c.words("second", "main", "phase") ? "second-main" : c.words("postcombat", "main", "phase") ? "postcombat-main"
      : c.word("turn") !== null ? "turn" : null;
    if (!whose || !phase) return null;
    part.when = { phase, whose };
  }
  part.during = "own-cast";
  return part;
}

// -- Life, energy and the acts of one player --------------------------------

function parseLife(c: Cursor, { g, subject, voice }: Clause, act: HappenedAct): Part | null {
  if (subject.is !== "player" || voice === "passive") return null;
  const comparison = c.isWord("life") ? undefined : parseComparison(c, g as ConditionGrammar);
  if (comparison === null || c.word("life") === null) return null;
  return { act, who: subject.who, ...(comparison ? { measure: "amount" as const, comparison } : {}) };
}

function parseEnergySymbol(c: Cursor): boolean {
  const symbol = c.peek();
  if (symbol?.kind !== "symbol" || symbol.value !== "E") return false;
  c.pos++;
  return true;
}

function parseEnergy(c: Cursor, { g, subject, voice }: Clause, act: HappenedAct): Part | null {
  if (subject.is !== "player" || voice === "passive") return null;
  const comparison = parseComparison(c, g as ConditionGrammar);
  return comparison && parseEnergySymbol(c) ? { act, who: subject.who, measure: "amount", comparison } : null;
}

/** The actor supplies the controller, and history asks about the object as the
 * action happened; the description may not carry its own scope. */
function hasScope(filter: ObjectFilter): boolean {
  return !!(filter.zone || filter.control || filter.controlledBy || filter.own || filter.fromAmong || filter.relation)
    || !!filter.allOf?.some(hasScope) || !!filter.anyOf?.some(hasScope);
}

/** Cards are drawn, discarded or cycled, tokens created and abilities
 * activated; other nouns would describe some different event. */
function actsOn(act: HappenedAct, { cls }: ObjectFilter): boolean {
  return act === "discard" || act === "cycle" || act === "draw" ? cls === "card" : act === "create-token" ? cls === "token"
    : act === "activate" ? cls === "ability" : act === "sacrifice" && !["card", "spell", "ability"].includes(cls!);
}

function parseDone(c: Cursor, { g, subject, voice }: Clause, act: HappenedAct): Part | null {
  if (subject.is !== "player" || voice === "passive") return null;
  const part: Part = { act, who: subject.who };
  if (act === "scry" || act === "surveil") return part;
  if (act === "commit-crime") return c.words("a", "crime") ? part : null;
  if (act === "play-land") return c.words("a", "land") ? part : null;
  const quantity = parseHowMany(c, g);
  if (!quantity || quantity.bare) return null;
  if (quantity.comparison) part.comparison = quantity.comparison;
  // Only cards are drawn; a narrower description would be a different count.
  if (act === "draw") return c.word("card", "cards") !== null ? part : null;
  const filter = g.parseFilter(c);
  return filter && !hasScope(filter) && actsOn(act, filter) ? { ...part, what: { match: "filter", filter } } : null;
}

// -- The clause -------------------------------------------------------------

/** "A creature", "another creature", "no spells", "two or more lands". */
function parseGroup(c: Cursor, g: HappenedGrammar): Extract<Subject, { is: "group" }> | null {
  return c.attempt(c => {
    const start = c.pos;
    const another = c.word("another") !== null;
    const quantity = another ? {} : parseHowMany(c, g);
    const filter = quantity && g.parseFilter(c);
    if (!filter || another && filter.other) return null;
    if (another) {
      filter.other = true;
      c.fold(filter, start, start + 1);
    }
    return { is: "group" as const, filter, ...quantity };
  });
}

function parseAuxiliary(c: Cursor): { form: Form; voice: Voice; negate: boolean; auxiliary: boolean } {
  if (c.word("didn't", "don't", "doesn't") !== null || c.words("did", "not") || c.words("do", "not") || c.words("does", "not")) return { form: "base", voice: "active", negate: true, auxiliary: true };
  if (c.word("wasn't", "weren't") !== null) return { form: "participle", voice: "passive", negate: true, auxiliary: true };
  if (c.word("was", "were") !== null) return { form: "participle", voice: "passive", negate: c.word("not") !== null, auxiliary: true };
  const negative = c.word("haven't", "hasn't") !== null;
  if (negative || c.word("have", "has") !== null) {
    const negate = negative || c.word("not") !== null;
    return { form: "participle", voice: c.word("been") !== null ? "passive" : "active", negate, auxiliary: true };
  }
  return { form: "past", voice: "active", negate: false, auxiliary: false };
}

interface Clauses { happened: Happened[]; join?: "and" | "or"; negate: boolean }

/** Every event names its own participants; one printed occurrence that serves
 * two coordinated events stays the same node. */
function shareComplement(first: Part, second: Part): void {
  for (const key of Object.keys(second) as (keyof Part)[])
    if (JSON.stringify(first[key]) === JSON.stringify(second[key])) (first as unknown as Record<string, unknown>)[key] = second[key];
  if (first.other && second.other && JSON.stringify(first.other.thing) === JSON.stringify(second.other.thing)) first.other.thing = second.other.thing;
}

/** "A player", "an opponent who …": whichever player it is true of. */
const anyOne = (who: PlayerRef): boolean => who.player === "filtered" ? anyOne(who.base) : ["a-player", "an-opponent", "any-one-of"].includes(who.player);

/** Two events in one clause are asked one by one, which is what it says only
 * when nothing ties them together: "a creature attacked and died" is one
 * creature that did both, "an opponent cast … and …" one player, and "two or
 * more creatures entered or died" counts both events at once. */
function joinable(subject: Subject, parts: [Part, Told][], join?: "and" | "or"): boolean {
  if (!join || subject.is === "object") return true;
  if (join === "and") return subject.is === "player" && (subject.who === "candidate" || !anyOne(subject.who));
  return subject.is === "player" || parts.every(([{ comparison }]) => !comparison || comparison.op === "ge" && comparison.value.amount === "fixed" && comparison.value.value === 1);
}

/** Everything after the subject. Coordinated verbs share the complement and
 * the period ("attacked or blocked this turn", "gained or lost life"), and
 * complete coordinated phrases the period alone ("cast a spell from a
 * graveyard or activated an ability this turn"). */
function parsePredicate(c: Cursor, g: HappenedGrammar, subject: Subject, options: { perfect?: boolean; passive?: boolean; negate?: boolean; head?: ObjectFilter } = {}): Clauses | null {
  return c.attempt((c): Clauses | null => {
    const start = c.pos;
    const { form, ...auxiliary } = options.passive ? { form: "participle" as const, voice: "passive" as const, negate: !!options.negate, auxiliary: true }
      : options.perfect ? { form: "participle" as const, voice: c.word("been") !== null ? "passive" as const : "active" as const, negate: false, auxiliary: true }
      : parseAuxiliary(c);
    const clause: Clause = { g, subject, ...auxiliary, ...(options.head ? { head: options.head } : {}) };
    const present = c.pos > start && ["don't", "doesn't", "do", "does"].includes((c.tokens[start] as { value: string }).value);
    let step: Told | null = null;
    const finish = (parts: [Part, Told][], join?: "and" | "or"): Clauses | null => {
      // "Didn't gain and lose" has no single reading.
      if (join === "and" && clause.negate) return null;
      if (!clause.head && !joinable(subject, parts, join)) return null;
      // "A creature you controlled was dealt damage": whose it was is part of
      // what is asked, and only some events keep it (CR 608.2i).
      if (subject.is === "group" && subject.under && !parts.every(([part]) => part.under)) return null;
      // Only the steps of this resolution are told in the present tense.
      if ((present || step) && !parts.every(([part]) => part.scope)) return null;
      for (const [index, [part]] of parts.entries()) if (index && part.during && part.during !== parts[0][0].during) return null;
      if (!parts.every(([part]) => part.during || part.scope)) {
        if (parts.some(([part]) => part.during || part.scope)) return null;
        const periods = parts[0][1].periods.filter(period => parts.every(([, verb]) => verb.periods.includes(period)));
        const during = parsePeriod(c, periods) ?? (subject.is === "object" && ["attack", "block"].includes(parts[0][0].act) ? c.attempt(c => {
          if (c.word("during") === null) return null;
          const lastTurnOf = parseOwner(c, g);
          return lastTurnOf && c.words("last", "turn") ? { lastTurnOf } : null;
        }) : null);
        if (!during) return null;
        for (const [part] of parts) part.during = during;
      }
      return { happened: parts.map(([part]) => c.mark(part, start)), ...(join ? { join } : {}), negate: clause.negate };
    };
    if (!clause.auxiliary && c.word("had") !== null) {
      const part = parseHadEnter(c, clause);
      return part && finish([[part, VERBS.filter(told).find(({ act }) => act === "enter")!]]);
    }
    const past = parseVerb(c, form, told);
    step = !past && form === "past" ? parseVerb(c, "base", told) ?? parseVerb(c, "third", told) : null;
    const verb = past ?? step;
    if (!verb) return null;
    const both = c.attempt((c): Clauses | null => {
      const join = c.word("and", "or") as "and" | "or" | null;
      if (!join) return null;
      const passive = clause.voice === "active" && c.word("was", "were") !== null;
      const next = parseVerb(c, passive ? "participle" : form, told);
      if (!next || next === verb && !passive) return null;
      const complement = c.pos;
      const first = verb.complement(c, { ...clause, shared: true }, verb.act);
      const end = c.pos;
      c.pos = complement;
      const second = first && next.complement(c, { ...clause, ...(passive ? { voice: "passive" as const } : {}), shared: true }, next.act);
      if (!second || c.pos !== end) return null;
      shareComplement(first, second);
      return finish([[first, verb], [second, next]], join);
    });
    if (both) return both;
    const part = verb.complement(c, clause, verb.act);
    if (!part) return null;
    const pair = clause.voice === "active" && verb.act === "cast" ? c.attempt(c => parseSecondKind(c, clause, part)) : null;
    if (pair) return finish([[part, verb], [pair, verb]], "and");
    const phrases = c.attempt((c): Clauses | null => {
      const join = c.word("or") as "or" | null;
      const next = join && parseVerb(c, form, told);
      const second = next && next !== verb ? next.complement(c, clause, next.act) : null;
      return second && finish([[part, verb], [second, next!]], join!);
    });
    return phrases ?? finish([[part, verb]]);
  });
}

/** "You've cast both a creature spell and a noncreature spell this turn": one
 * spell of each kind. Only kinds that no single spell can both match (a card
 * type and its negation, or two names) make two independent counts exact. */
function parseSecondKind(c: Cursor, clause: Clause, first: Part): Part | null {
  if (first.what?.match !== "filter" || first.comparison || first.from || first.notFrom || c.word("and") === null || !c.isWord("a", "an")) return null;
  const second = parseCast(c, clause, "cast");
  if (second?.what?.match !== "filter" || second.from || second.notFrom) return null;
  const [a, b] = [first.what.filter, second.what.filter];
  const names = [a, b].map(({ name }) => name?.name === "literal" ? name.value : null);
  return names[0] && names[1] && names[0] !== names[1] || a.types?.some(type => b.nonTypes?.includes(type)) || b.types?.some(type => a.nonTypes?.includes(type)) ? second : null;
}

const asCondition = (c: Cursor, of: Happened): Condition => {
  const condition: Condition = { condition: "happened", of };
  c.foldOrigin(condition, of);
  return condition;
};

function conditionOf(c: Cursor, { happened, join, negate }: Clauses, start: number): Condition {
  const conditions = happened.map(of => c.mark(asCondition(c, of), start));
  return negated(conditions.length === 1 ? conditions[0] : { condition: join === "and" ? "all-of" : "any-of", conditions }, negate);
}

/** A clause that says something happened, or that it did not. */
export function parseHappenedCondition(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const start = c.pos;
    const clauses = c.attempt(c => c.word("you've") !== null ? parsePredicate(c, g, { is: "player", who: c.mark({ player: "you" }, start) }, { perfect: true }) : null)
      ?? c.attempt(c => {
        const who = g.parsePlayerRef(c);
        return who && parsePredicate(c, g, { is: "player", who });
      })
      ?? c.attempt(c => {
        const what = parseHistoricalObject(c, g);
        return what && (parseEitherEntered(c, g, what) ?? parsePredicate(c, g, { is: "object", thing: { match: "object", what } }));
      })
      ?? c.attempt(c => parseFronted(c, g))
      ?? c.attempt(c => {
        const group = parseGroup(c, g);
        if (!group) return null;
        // Past-tense control belongs to the movement, not the object's present.
        if (c.words("you", "controlled")) group.under = { player: "you" };
        return parsePredicate(c, g, group);
      });
    return clauses ? conditionOf(c, clauses, start) : parseNth(c, g);
  });
}

/** "4 or more damage was dealt to it this turn", "a counter was put on ~ this
 * turn": a passive whose subject is the amount. */
function parseFronted(c: Cursor, g: ConditionGrammar): Clauses | null {
  const start = c.pos;
  const counters = parseCounters(c, g);
  const kind = counters ? null : parseDamageKind(c, g);
  if (!counters && !kind || c.word("was", "were") === null) return null;
  const clause: Clause = { g, subject: { is: "group", filter: {} }, voice: "passive", negate: false, auxiliary: true };
  let part: Part | null;
  if (counters) {
    part = c.word("put") !== null ? parsePlacement(c, clause, {}, counters) : null;
    const during = part && parsePeriod(c, TURNS);
    if (!during) return null;
    part!.during = during;
  } else {
    const to = c.words("dealt", "to") ? parseParticipant(c, clause, true) : null;
    part = to && parseDamageRest(c, clause, "deal-damage", kind!, to);
  }
  return part && { happened: [c.mark(part, start)], negate: false };
}

/** "This creature or another creature entered under your control this turn".
 * CR 603.6a: the coordinated subjects share the same move and moving
 * controller; source identity remains distinct from a type match. */
function parseEitherEntered(c: Cursor, g: ConditionGrammar, what: ObjectRef): Clauses | null {
  return c.attempt((c): Clauses | null => {
    if (what.ref !== "this" || c.word("or") === null || !c.isWord("another")) return null;
    const group = parseGroup(c, g);
    if (!group || group.filter.types?.join() !== what.noun || Object.keys(group.filter).length !== 2) return null;
    const entered = parsePredicate(c, g, group);
    if (entered?.happened.length !== 1 || entered.negate || entered.happened[0].act !== "enter") return null;
    return { happened: [{ ...entered.happened[0], what: { match: "object", what } }, entered.happened[0]], join: "or", negate: false };
  });
}

const ORDINALS = ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"];

/** "It's the second creature spell you cast this turn", "it's the first time
 * counters have been put on that creature this turn": which one of the events
 * of that kind this was. Spells are counted as cast (CR 601.2i); copies are
 * not (707.10). */
function parseNth(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const start = c.pos;
    const its = c.word("it's") !== null;
    if (its && c.words("the", "first", "time")) {
      const event = parseEvent(c, g);
      const during = event && parsePeriod(c, ["this-turn"]);
      return event && during ? asCondition(c, c.mark({ act: "occur", event, during }, start)) : null;
    }
    const what: ObjectRef | null = its ? c.mark({ ref: "it" }, start) : g.parseObjectRef(c);
    if (!what || !["it", "self", "this"].includes(what.ref) || !its && c.word("was", "is") === null || c.word("the") === null) return null;
    const nth = ORDINALS.indexOf(c.word(...ORDINALS) ?? "") + 1;
    const unit = nth ? parseHappenedUnit(c, g, false) : null;
    if (unit?.amount !== "happened") return null;
    const { act, who, what: among, during, ...rest } = unit.of;
    if (act !== "cast" || !who || who === "candidate" || who.player !== "you" || among?.match !== "filter" || during !== "this-turn" || Object.keys(rest).length) return null;
    return asCondition(c, c.mark({ act, who, what: { match: "object", what }, ordinal: { nth, among: among.filter }, during }, start));
  });
}

/** CR 603.4: an event told in the perfect tense, as the trigger it matches;
 * its object is the printed reference. */
function parseEvent(c: Cursor, g: ConditionGrammar): Trigger | null {
  const single = (c: Cursor): ObjectRef | null => {
    const what = g.parseObjectRef(c);
    return what && (what.ref === "it" || what.ref === "that" && !what.plural) ? what : null;
  };
  return c.attempt((c): Trigger | null => {
    // CR 122.6: counters put on the object, including as it enters.
    const counter = c.isWord("counters") ? "any" as const : g.parseCounterSpec(c);
    if (!counter || !c.words("counters", "have", "been", "put", "on")) return null;
    const what = single(c);
    return what && { trigger: "counter-change", direction: "put", counter, on: { recipient: "object", what },
      match: { counters: "one-or-more", recipients: "each" } };
  }) ?? c.attempt((c): Trigger | null => {
    // CR 701.26a: becoming tapped, for any reason.
    const what = single(c);
    return what && c.words("has", "become", "tapped") ? { trigger: "becomes-tapped", what } : null;
  });
}

// -- Descriptions -----------------------------------------------------------

/** In a filter "didn't" is a count of zero, and alternatives need `anyOf`. */
function asEntries(c: Cursor, clauses: Clauses | null): Happened[] | null {
  if (!clauses) return null;
  const { happened, negate } = clauses;
  if (!negate) return happened;
  // "Didn't attack or enter" is neither of them.
  if (happened.some(({ comparison }) => comparison)) return null;
  return happened.map(of => c.mark({ ...of, comparison: { op: "eq", value: fixed(0) } }, c.pos));
}

/** What an object did or what was done to it: "that attacked this turn", "it
 * blocked this turn", "dealt damage by ~ this turn", "you had enter the
 * battlefield under your control this turn", "that was put there this turn". */
export function parseHappenedObjectQualifier(c: Cursor, head: ObjectFilter, g: HappenedGrammar): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    const subject: Subject = { is: "object", thing: { match: "candidate" } };
    const start = c.pos;
    if (c.isWord("it", "this", "that") || c.peek()?.kind === "selfref") {
      // "creatures it blocked this turn": the candidates were blocked by it.
      const blocked = c.attempt((c): ObjectFilter | null => {
        const blocker = parseRelationObject(c);
        const thing = blocker && c.word("blocked") !== null ? thingOf(blocker) : null;
        const during = thing && parsePeriod(c, COMBATS);
        return during ? { happened: [c.mark({ act: "become-blocked", what: { match: "candidate" }, other: { role: "blocker", thing: thing! }, during }, start)] } : null;
      });
      if (blocked) return blocked;
    }
    if (c.words("you", "had", "enter", "the", "battlefield", "under", "your", "control")) {
      const under = c.mark({ player: "you" }, start, start + 1);
      const during = parsePeriod(c, COMBATS);
      return during && { happened: [c.mark({ act: "enter", what: { match: "candidate" }, under, during }, start)] };
    }
    // "Spells you've cast this turn", "permanents you sacrificed this turn".
    const acted = head.happened ? null : c.attempt((c): ObjectFilter | null => {
      const actor = parseActor(c, g);
      const verb = actor?.who ? parseVerb(c, actor.form, told) : null;
      // "The next spell you cast this turn" is still to come.
      if (!verb || verb.act === "draw" || verb.past === verb.base && actor!.form !== "participle" || !(verb.act === "cast" ? head.cls === "spell" : actsOn(verb.act, head))) return null;
      const during = parsePeriod(c, TURNS);
      return during && { happened: [c.mark({ act: verb.act, who: actor!.who, what: { match: "candidate" }, during }, start)] };
    });
    if (acted) return acted;
    const relative = c.word("that") !== null;
    // Only damage, and what was not cast, is described without a relative word.
    const negate = !relative && c.word("not") !== null;
    if (!relative && !c.isWord(negate ? "cast" : "dealt")) return null;
    const clauses = parsePredicate(c, g, subject, { head, ...(relative ? {} : { passive: true, negate }) });
    if (clauses?.join === "or" && !clauses.negate) return { anyOf: clauses.happened.map(of => ({ happened: [of] })) };
    const happened = asEntries(c, clauses);
    return happened && { happened };
  });
}

/** What a player did or what happened to them: "who lost life this turn",
 * "dealt combat damage by ~ this turn". `relative` when "whose controller"
 * already names the described player. */
export function parseHappenedPlayerQualifier(c: Cursor, g: HappenedGrammar, relative = false): PlayerFilter | null {
  return c.attempt((c): PlayerFilter | null => {
    const passive = !relative && c.word("who", "that") === null;
    if (passive && !c.isWord("dealt")) return null;
    const clauses = parsePredicate(c, g, { is: "player", who: "candidate" }, { head: {}, passive });
    const happened = clauses?.join === "or" && !clauses.negate ? null : asEntries(c, clauses);
    return happened && { happened };
  });
}

// -- Numbers ----------------------------------------------------------------

const asAmount = (c: Cursor, of: Happened, start: number): Amount => ({ amount: "happened", of: c.mark(of, start) });

/** The actor of "spells <actor> cast": "you've", "they've", "your opponents
 * have"; none is the passive that names nobody. */
function parseActor(c: Cursor, g: Pick<HappenedGrammar, "parsePlayerRef">): { who?: PlayerRef; form: Form } | null {
  return c.attempt(c => {
    const start = c.pos;
    if (c.word("you've") !== null) return { who: c.mark({ player: "you" }, start), form: "participle" as const };
    if (c.word("they've") !== null) return { who: c.mark({ player: "they" }, start), form: "participle" as const };
    const who: PlayerRef | null = c.words("your", "opponents") ? c.mark({ player: "each-opponent" }, start) : g.parsePlayerRef(c);
    if (!who || who.player === "target-player" || who.player === "target-opponent") return null;
    return { who, form: c.word("have", "has") !== null ? "participle" as const : "past" as const };
  });
}

/** The noun of "spells you've cast this turn": it ends where the clause that
 * counts its events begins, which would otherwise describe the objects. */
function parseActedOn(c: Cursor, g: HappenedGrammar): ObjectFilter | null {
  for (let at = c.pos + 1; c.tokens[at]?.kind === "word"; at++) {
    const clause = new Cursor(c.tokens.slice(at));
    const actor = parseActor(clause, g);
    if (!actor?.who || !parseVerb(clause, actor.form, told)) continue;
    const noun = new Cursor(c.tokens.slice(c.pos, at));
    const filter = g.parseFilter(noun);
    if (!filter || !noun.done()) return null;
    c.pos = at;
    return filter;
  }
  return null;
}

/** After "the number of" (plural) or "for each": what was done, counted as it
 * happened and wherever it is now. `it` is what "it" denotes there. */
export function parseHappenedUnit(c: Cursor, g: HappenedGrammar, plural: boolean, it: ObjectRef | { ref: "affected-object" } = { ref: "it" }): Amount | null {
  return c.attempt((c): Amount | null => {
    const start = c.pos;
    const command = (c: Cursor): boolean => c.words("from", "the", "command", "zone", "this", "game");
    // CR 903.8 counts these casts for the commander tax: the casts themselves,
    // so paid tax is not what is counted. "It" is that one commander, never
    // all of a player's commanders summed.
    if (c.word(plural ? "times" : "time") !== null) {
      if (c.words("it's", "been", "cast") && command(c))
        return asAmount(c, { act: "cast", what: { match: "object", what: it }, from: { zone: "command" }, during: "this-game" }, start);
      const actor = parseActor(c, g);
      if (!actor?.who || actor.who.player !== "you") return null;
      // CR 700.11: once for each permanent card put into that graveyard.
      if (c.word("descended") !== null) {
        const during = parsePeriod(c, TURNS);
        return during && asAmount(c, { ...parseDescent(c, { g, subject: { is: "player", who: actor.who }, voice: "active", negate: false, auxiliary: false }, "put-into-zone")!, during }, start);
      }
      if (c.word("cast") === null) return null;
      const own = c.words("your", "commander");
      return (own || c.words("a", "commander")) && command(c) ? asAmount(c, { act: "cast", who: actor.who,
        what: { match: "filter", filter: { cls: "spell", commander: true, ...(own ? { own: "you" as const } : {}) } }, from: { zone: "command" }, during: "this-game" }, start) : null;
    }
    // CR 107.14: one unit per energy counter paid or lost, not per payment.
    if (parseEnergySymbol(c)) {
      const actor = parseActor(c, g);
      const during = actor?.who && c.words("paid", "or", "lost") ? parsePeriod(c, TURNS) : null;
      return during && asAmount(c, { act: "pay-or-lose-energy", who: actor!.who, measure: "amount", during }, start);
    }
    // "opponents you attacked this turn": players, however often attacked.
    const defenders = c.attempt((c): Amount | null => {
      const noun = c.word(plural ? "players" : "player", plural ? "opponents" : "opponent");
      if (!noun) return null;
      const who = c.mark({ player: noun.startsWith("opponent") ? "each-opponent" : "each-player" }, start) as PlayerRef;
      const actor = parseActor(c, g);
      const during = actor?.who && c.word("attacked") !== null ? parsePeriod(c, COMBATS) : null;
      return during && asAmount(c, { act: "attack", who: actor!.who, other: { role: "defender", thing: { match: "player", who } }, measure: "defenders", during }, start);
    });
    if (defenders) return defenders;
    // "creatures you attacked with", "creatures that attacked": different
    // creatures, including those no longer on the battlefield (400.7, 508.4).
    const attackers = c.attempt((c): Amount | null => {
      if (c.word(plural ? "creatures" : "creature") === null) return null;
      const actor = c.isWord("that") ? null : parseActor(c, g);
      if (!(actor ? c.words("attacked", "with") : c.word("that") !== null && (c.word("has", "have"), c.word("attacked")) !== null)) return null;
      const during = parsePeriod(c, COMBATS);
      return during && asAmount(c, { act: "attack", ...(actor?.who ? { who: actor.who } : {}), measure: "attackers", during }, start);
    });
    if (attackers) return attackers;
    const described = parseActedOn(c, g) ?? g.parseFilter(c);
    if (!described || described.zone || described.control || described.controlledBy) return null;
    // "Spell you cast" may already be read as a description of one spell.
    const { cast, ...spell } = described;
    if (cast && Object.keys(cast).join() !== "by") return null;
    if (cast) c.foldOrigin(spell, described);
    const what = cast ? spell : described;
    const actor = cast ? { who: cast.by, form: "past" as const } : parseActor(c, g);
    const verb = cast ? VERBS.filter(told).find(({ act }) => act === "cast") : parseVerb(c, actor?.form ?? "participle", told);
    if (!verb || !(verb.act === "cast" ? what.cls === "spell" : actsOn(verb.act, what))) return null;
    // Only cards are drawn; a narrower description would be a different count.
    if (verb.act === "draw" && Object.keys(what).length !== 1) return null;
    let notFrom = verb.act === "cast" ? parseExcludedOrigin(c, g.parseZoneRef) : null;
    const during = parsePeriod(c, TURNS);
    if (!during) return null;
    if (verb.act === "cast") notFrom ??= parseExcludedOrigin(c, g.parseZoneRef);
    return asAmount(c, { act: verb.act, ...(actor?.who ? { who: actor.who } : {}), ...(verb.act === "draw" ? {} : { what: { match: "filter" as const, filter: what } }),
      ...(notFrom ? { notFrom } : {}), during }, start);
  });
}

/** After "life": "you've gained this turn", "lost by all players this turn".
 * Life paid or lost to damage is life lost (CR 119.2-119.4). */
export function parseLifeChanged(c: Cursor, g: Pick<HappenedGrammar, "parsePlayerRef"> & { isPluralPlayerRef(ref: PlayerRef): boolean }): Amount | null {
  return c.attempt((c): Amount | null => {
    const start = c.pos;
    const passive = parseVerb(c, "participle", told);
    const act = (verb: Verb | null) => verb?.act === "gain-life" || verb?.act === "lose-life" ? verb.act : null;
    if (passive) return act(passive) && c.words("by", "all", "players", "this", "turn")
      ? asAmount(c, { act: passive.act, measure: "amount", during: "this-turn" }, start) : null;
    const actor = parseActor(c, g);
    // A quantified group needs an explicit per-player or combined reading;
    // "your opponents have lost" is all of their changes added together.
    if (!actor?.who || g.isPluralPlayerRef(actor.who) && c.tokens[start].kind === "word" && (c.tokens[start] as { value: string }).value !== "your") return null;
    const change = act(parseVerb(c, actor.form, told));
    const during = change && parsePeriod(c, ["this-turn"]);
    return during && asAmount(c, { act: change!, who: actor.who, measure: "amount", during }, start);
  });
}

/** "[Noncombat] damage dealt to your opponents this turn", "damage dealt to ~
 * this turn by sources they controlled": all of it added together (CR 120.4,
 * 608.2i), each source's controller read as it dealt the damage. */
export function parseDamageTotal(c: Cursor, g: Pick<HappenedGrammar, "parsePlayerRef" | "parseObjectRef">): Amount | null {
  return c.attempt((c): Amount | null => {
    const start = c.pos;
    const damage = c.word("combat", "noncombat") as "combat" | "noncombat" | null;
    if (c.word("damage") === null) return null;
    c.word("already");
    if (!c.words("dealt", "to")) return null;
    const at = c.pos;
    const who: PlayerRef | null = c.words("your", "opponents") ? c.mark({ player: "each-opponent" }, at)
      : c.attempt(c => {
        const who = g.parsePlayerRef(c);
        return who && ["you", "that-player", "target-player", "target-opponent"].includes(who.player) ? who : null;
      });
    const what = who ? null : parseHistoricalObject(c, g);
    if (!who && (!what || what.ref === "them" || "plural" in what && what.plural)) return null;
    const during = parsePeriod(c, TURNS);
    if (!during || c.isWord("by") && !what) return null;
    const by = c.pos;
    const under = c.words("by", "sources", "they", "controlled") ? c.mark({ player: "they" } as PlayerRef, by + 2, by + 3) : null;
    return asAmount(c, { act: "deal-damage", other: { role: "recipient", thing: who ? { match: "player", who } : { match: "object", what: what! } },
      ...(under ? { under } : {}), ...(damage ? { damage } : {}), measure: "amount", during }, start);
  });
}

/** Whether a description looks back at combat: a count of such objects now is
 * not a count of the creatures that attacked (CR 400.7, 508.4), so it must not
 * fall through to an ordinary object count. */
export function looksBackAtCombat(filter: ObjectFilter): boolean {
  return !!filter.happened?.some(({ act }) => act === "attack" || act === "block" || act === "become-blocked")
    || !!filter.anyOf?.some(looksBackAtCombat) || !!filter.allOf?.some(looksBackAtCombat);
}
