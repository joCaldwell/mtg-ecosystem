// "If … this way" outcome tests. They ask what an earlier instruction of the
// same spell or ability actually did, after replacement effects and
// impossibility (CR 608.2c, 609.3, 614.6), never what it was told to do and
// never the current game state (608.2h–i). An actor restricts the result to
// what that player did ("if you sacrificed a creature this way" after "each
// player sacrifices").
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Comparison, Condition, ObjectFilter, ObjectRef, ObjectRelation, PlayerFilter, PlayerRef, ZoneRef } from "../ast.ts";
import type { ConditionGrammar } from "./conditions.ts";
import { Cursor } from "./cursor.ts";
import { wordNumber } from "../vocab.ts";
import { parseResultParticiple, parseResultVerb } from "./happened.ts";

const atLeastOne: Comparison = { op: "ge", value: { amount: "fixed", value: 1 } };
const isSome = ({ op, value }: Comparison): boolean => op === "ge" && value.amount === "fixed" && value.value >= 1;

function hasRelation(filter: ObjectFilter): boolean {
  return !!filter.relation || !!filter.happened || !!filter.allOf?.some(hasRelation) || !!filter.anyOf?.some(hasRelation);
}

/** "A creature card" is one or more; a bare number is that many or more, as
 * in the other history counts; "no" and explicit bounds are kept exactly. */
type SubjectGrammar = Pick<ConditionGrammar, "parseComparison" | "parseFilter" | "parseObjectRef">;

function parseQuantifier(c: Cursor, g: SubjectGrammar, barePlural: boolean): Comparison | null {
  return c.attempt((c): Comparison | null => {
    if (c.word("a", "an") !== null) return atLeastOne;
    if (c.word("no") !== null) return { op: "eq", value: { amount: "fixed", value: 0 } };
    const first = c.peek();
    const numeric = first?.kind === "number" || (first?.kind === "word" && !first.possessive &&
      (wordNumber(first.value) !== undefined || ["exactly", "at", "fewer", "more", "less"].includes(first.value)));
    if (!numeric) return barePlural ? atLeastOne : null;
    const exact = c.isWord("exactly");
    const comparison = g.parseComparison(c);
    if (!comparison) return null;
    return comparison.op === "eq" && !exact ? { op: "ge", value: comparison.value } : comparison;
  });
}

/** "a permanent's ability": an ability whose source matches the plain
 * description; a stack object of any other source (a spell, a card in a
 * graveyard) does not qualify (CR 113.7, 113.8). */
function parsePossessedAbility(c: Cursor, g: SubjectGrammar): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    if (c.word("a", "an") === null) return null;
    let offset = 0;
    while (c.peek(offset)?.kind === "word" && !(c.peek(offset) as { possessive?: boolean }).possessive) offset++;
    const head = c.peek(offset);
    if (head?.kind !== "word" || !head.possessive) return null;
    const phrase = new Cursor([...c.tokens.slice(c.pos, c.pos + offset), { ...head, possessive: false }]);
    const source = g.parseFilter(phrase);
    if (!source || !phrase.done() || hasRelation(source) || source.fromAmong) return null;
    c.pos += offset + 1;
    if (c.word("ability") === null) return null;
    return { cls: "ability", abilitySource: { ref: "filter", filter: source, count: { amount: "fixed", value: 1 } } };
  });
}

type Subject = { match: "object"; what: ObjectRef } | { match: "filter"; filter: ObjectFilter; comparison: Comparison };

function parseSubject(c: Cursor, g: SubjectGrammar, barePlural = false): Subject | null {
  return c.attempt((c): Subject | null => {
    const object = c.attempt(c => {
      if (!c.isWord("this", "that", "it") && c.peek()?.kind !== "selfref") return null;
      const what = g.parseObjectRef(c);
      return what && (what.ref === "self" || what.ref === "this" || what.ref === "it" || (what.ref === "that" && !what.plural)) ? what : null;
    });
    if (object) return { match: "object", what: object };
    const ability = parsePossessedAbility(c, g);
    if (ability) return { match: "filter", filter: ability, comparison: atLeastOne };
    const start = c.pos;
    const another = c.word("another") !== null;
    const comparison = another ? atLeastOne : parseQuantifier(c, g, barePlural);
    const filter = comparison && g.parseFilter(c);
    // A second event link or pool on the counted objects needs its own scope.
    if (!filter || !comparison || hasRelation(filter) || filter.fromAmong || another && filter.other) return null;
    if (another) {
      filter.other = true;
      c.fold(filter, start, start + 1);
    }
    return { match: "filter", filter, comparison };
  });
}

function outcome(subject: Subject, link: Pick<ObjectFilter, "relation" | "happened">): Condition {
  return subject.match === "object"
    ? { condition: "is-filter", what: subject.what, filter: link }
    : { condition: "count", of: { ...subject.filter, ...link }, comparison: subject.comparison };
}

/** "[subject] is exiled / was destroyed / dies / is dealt damage this way". */
function parsePassiveOutcome(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const subject = parseSubject(c, g);
    if (!subject) return null;
    const control = subject.match === "filter" ? parsePastControl(c, subject.filter, g) : null;
    if (control && subject.match === "filter") subject.filter = { ...subject.filter, ...control };
    let link: Pick<ObjectFilter, "relation" | "happened">;
    if (c.word("dies", "die", "died") !== null) link = { relation: { relation: "event-result", event: "die", scope: "this-way" } };
    else {
      if (c.word("is", "was", "are", "were") === null) return null;
      if (c.isWord("put")) {
        // "is put into a graveyard / onto the battlefield this way": the move
        // the earlier instruction actually made (CR 400.7, 608.2c, 614.6).
        const relation = parseZoneChangeRelation(c, g.parseZoneRef);
        return relation && relation.scope === "this-way" && !relation.period ? outcome(subject, { relation }) : null;
      }
      if (c.word("dealt") !== null) {
        // CR 120.3: damage actually dealt to the object, not damage marked.
        const damage = c.word("combat", "noncombat") as "combat" | "noncombat" | null;
        if (c.word("damage") === null) return null;
        link = { happened: [{ act: "deals-damage", other: { role: "recipient", thing: { match: "candidate" } }, ...(damage ? { damage } : {}), scope: "this-way" }] };
      } else {
        const event = parseResultParticiple(c);
        if (!event) return null;
        link = { relation: { relation: "event-result", event, scope: "this-way" } };
      }
    }
    return c.words("this", "way") ? outcome(subject, link) : null;
  });
}

/** "you sacrificed a creature / that player discards an artifact card / you
 * didn't draw cards this way": the stated player performed the event. */
function parseActiveOutcome(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    const who: PlayerRef | null = g.parsePlayerRef(c);
    const done = who && parseResultVerb(c);
    // A present-tense action in an unless clause is an offered payment (CR 118.12a).
    if (!who || !done || g.purpose === "unless" && !done.past) return null;
    const subject = parseSubject(c, g, true);
    // "If you return a nonland card to your hand this way": the destination
    // restates the earlier return instruction this way links to.
    if (done.result === "return") c.attempt(c => c.words("to", "your", "hand") ? true : null);
    if (!subject || !c.words("this", "way")) return null;
    const result = outcome(subject, { relation: { relation: "event-result", event: done.result, scope: "this-way", who } });
    return done.negate ? { condition: "not", of: result } : result;
  });
}

/** "excess damage was dealt [to that creature] this way": the earlier damage
 * event exceeded lethal damage, loyalty or defense (CR 120.4a, 120.10). */
function parseExcessDamageOutcome(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt((c): Condition | null => {
    if (!c.words("excess", "damage") || c.word("was", "is") === null || c.word("dealt") === null) return null;
    let to: ObjectRef | undefined;
    if (c.word("to") !== null) {
      const what = g.parseObjectRef(c);
      if (!what || !["self", "this", "it", "that"].includes(what.ref) || (what.ref === "that" && what.plural)) return null;
      to = what;
    }
    if (!c.words("this", "way")) return null;
    return { condition: "compare", value: { amount: "event-quantity", event: "damage", measure: "excess", ...(to ? { to } : {}), scope: "this-way" }, comparison: atLeastOne };
  });
}

export function parseEventOutcome(c: Cursor, g: ConditionGrammar): Condition | null {
  return g.outcomes ? parsePassiveOutcome(c, g) ?? parseActiveOutcome(c, g) ?? parseExcessDamageOutcome(c, g) : null;
}

/** "who discarded a card this way" / "who didn't discard a nonland card this
 * way" after a quantified player: each candidate is tested on what that
 * player did. Only the negation of "a/an" is a count of zero; a negated
 * number ("who didn't discard two cards") has no single reading here. */
export function parseEventResultPlayerQualifier(c: Cursor, g: SubjectGrammar): PlayerFilter | null {
  return c.attempt((c): PlayerFilter | null => {
    if (c.word("who") === null) return null;
    const done = parseResultVerb(c);
    if (!done) return null;
    const article = c.isWord("a", "an");
    const subject = parseSubject(c, g, true);
    if (!subject || subject.match !== "filter" || !c.words("this", "way") || (done.negate && !article)) return null;
    const comparison: Comparison = done.negate ? { op: "eq", value: { amount: "fixed", value: 0 } } : subject.comparison;
    return { eventResults: { of: { ...subject.filter, relation: { relation: "event-result", event: done.result, scope: "this-way" } }, comparison } };
  });
}

/** "When you discard a nonland card this way," / "When you sacrifice one or
 * more Zombies this way,": the event of a reflexive triggered ability (CR
 * 603.12), or "when one or more cards are exiled this way", whoever did it.
 * Called after "when"; a negated outcome is not an event. */
export function parseReflexiveOutcome(c: Cursor, g: SubjectGrammar & Pick<ConditionGrammar, "parsePlayerRef" | "parseZoneRef">): { of: ObjectFilter; comparison: Comparison } | null {
  return c.attempt(c => {
    const passive = c.attempt(c => {
      const subject = parseSubject(c, g);
      if (subject?.match !== "filter" || !isSome(subject.comparison) || c.word("is", "are") === null) return null;
      // "is put onto the battlefield this way": wherever the step put it.
      const moved = c.isWord("put") ? parseZoneChangeRelation(c, g.parseZoneRef) : null;
      if (moved) return moved.scope === "this-way" && !moved.period && !moved.from ? { of: { ...subject.filter, relation: moved }, comparison: subject.comparison } : null;
      const event = parseResultParticiple(c);
      return event && c.words("this", "way")
        ? { of: { ...subject.filter, relation: { relation: "event-result" as const, event, scope: "this-way" as const } }, comparison: subject.comparison } : null;
    });
    if (passive) return passive;
    const who = g.parsePlayerRef(c);
    if (who && c.word("put") !== null) {
      const subject = parseSubject(c, g);
      if (subject?.match !== "filter" || !c.words("onto", "the", "battlefield", "this", "way")) return null;
      return { of: { ...subject.filter, relation: { relation: "zone-change", to: { zone: "battlefield" }, scope: "this-way", who } }, comparison: subject.comparison };
    }
    const done = who && parseResultVerb(c);
    if (!who || !done || done.negate) return null;
    const subject = parseSubject(c, g);
    if (!subject || subject.match !== "filter" || !c.words("this", "way")) return null;
    return { of: { ...subject.filter, relation: { relation: "event-result", event: done.result, scope: "this-way", who } }, comparison: subject.comparison };
  });
}

/** "you controlled": control as the event happened to the object, never now
 * (CR 608.2h-i). Nothing between two steps says when else it was. */
function parsePastControl(c: Cursor, head: ObjectFilter, g: Pick<ConditionGrammar, "parsePlayerRef">): Pick<ObjectFilter, "control" | "controlledBy"> | null {
  return head.control || head.controlledBy ? null : c.attempt(c => {
    const who = g.parsePlayerRef(c);
    return !who || c.word("controlled") === null ? null : who.player === "you" ? { control: "you" as const } : { controlledBy: who };
  });
}

type ZoneChange = Extract<ObjectRelation, { relation: "zone-change" }>;

/** "Put into your graveyard from the battlefield this turn", "returned to your
 * hand this way": an object that changes zones is a new one (CR 400.7), so the
 * description is of it as that move happened. The participle only names the
 * move; the destination and origin are the event's own. A window ("this way"
 * and/or "this turn") is required: without one the words describe a zone. */
function parseZoneChangeRelation(c: Cursor, parseZoneRef: (c: Cursor) => ZoneRef | null): ZoneChange | null {
  return c.attempt((c): ZoneChange | null => {
    // "exiled from their hand this way": the move into exile with its printed
    // origin. Without an origin, "exiled this way" is the plain event result.
    const exiled = c.word("exiled") !== null;
    if (exiled && !c.isWord("from")) return null;
    if (!exiled && !c.words("put", "into") && !c.words("put", "onto") && !c.words("returned", "to") && !c.words("shuffled", "into")) return null;
    const to: ZoneRef | null = exiled ? { zone: "exile" } : parseZoneRef(c);
    // A positioned or unowned personal zone needs its own grammar.
    if (!to || to.position || (["graveyard", "hand", "library"].includes(to.zone) && to.owner === undefined)) return null;
    let from: ZoneChange["from"];
    if (c.word("from") !== null) {
      const origin = c.word("anywhere") !== null ? "anywhere" as const : parseZoneRef(c);
      if (!origin || (origin !== "anywhere" && origin.position)) return null;
      from = origin;
    }
    const thisWay = c.words("this", "way");
    const thisTurn = c.words("this", "turn");
    if (!thisWay && !thisTurn) return null;
    return { relation: "zone-change", to, ...(from ? { from } : {}), ...(thisWay ? { scope: "this-way" as const } : {}),
      ...(thisTurn ? { period: "this-turn" as const } : {}) };
  });
}

/** What an earlier step did to the described objects: "destroyed this way",
 * "you controlled that were exiled this way", "that died this way", "they
 * discarded this way this turn", "put into a graveyard this way". */
export function parseStepResultQualifier(c: Cursor, head: ObjectFilter, g: Pick<ConditionGrammar, "parsePlayerRef" | "parseZoneRef">): ObjectFilter | null {
  return head.relation ? null : c.attempt((c): ObjectFilter | null => {
    const control = parsePastControl(c, head, g);
    const start = c.pos;
    // "A card that player milled this way" names the player who did it.
    const said = c.attempt(c => c.word("that") !== null ? c.word("died", "was", "were") : null);
    const [relative, died] = [said !== null, said === "died"];
    const relation = died ? null : parseZoneChangeRelation(c, g.parseZoneRef) ?? c.attempt((c): ObjectRelation | null => {
      const who = relative || control ? null : g.parsePlayerRef(c);
      const event = parseResultParticiple(c);
      if (!event || event === "die" || !c.words("this", "way")) return null;
      return { relation: "event-result", event, scope: "this-way", ...(who ? { who } : {}), ...(c.words("this", "turn") ? { period: "this-turn" as const } : {}) };
    });
    if (died) return c.words("this", "way") ? { ...control, relation: c.mark({ relation: "event-result", event: "die", scope: "this-way" } as ObjectRelation, start) } : null;
    // Over a turn the time of control is not stated.
    if (!relation || (relative || control) && (!("scope" in relation) || relation.scope !== "this-way" || relation.period)) return null;
    return { relation, ...control };
  });
}
