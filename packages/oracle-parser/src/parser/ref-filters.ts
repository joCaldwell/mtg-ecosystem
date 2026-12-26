// Object filter expressions.

import type { Color, ObjectFilter, PropertyConstraint } from "../ast.ts";
import { CARD_TYPES, COLORS, STATUS_WORDS, SUPERTYPES, canonicalSubtypeName, singularize } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { parseAlternatives, parseKinds, parseNounList, parseQualityList } from "./filter-lists.ts";
import { canonicalSubtype, classifyNominal, nominalAt, parseAbilityHead, parseLogicalJoin, parseObjectRelationPredicate } from "./ref-filter-heads.ts";
import { parseFilterQualifier } from "./ref-filter-qualifiers.ts";

const OUTLAW_TYPES = ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"];

export function parseFilter(c: Cursor): ObjectFilter | null {
  return parseFilterExpression(c);
}

interface FilterHeadState {
  sawNominal: boolean;
  independentAlternative: boolean;
  creatureTail: ObjectFilter | null;
  exiledPrefix: boolean;
}

function parseFilterNonPrefix(c: Cursor, f: ObjectFilter, v: string, raw: string): boolean {
  if (!v.startsWith("non")) return false;
  const rest = v.startsWith("non-") ? v.slice(4) : v.slice(3);
  const restSingular = singularize(rest);
  if (CARD_TYPES.has(restSingular)) {
    c.pos++;
    (f.nonTypes ??= []).push(restSingular);
    return true;
  }
  if (COLORS.has(rest)) {
    c.pos++;
    (f.nonColors ??= []).push(rest as Color);
    return true;
  }
  if (SUPERTYPES.has(rest)) {
    c.pos++;
    (f.nonSupertypes ??= []).push(rest);
    return true;
  }
  // "nonattacking", "nonblocking": not attacking/blocking now (CR 506.4),
  // the same test as "that isn't attacking".
  if (rest === "attacking" || rest === "blocking") {
    c.pos++;
    (f.nonStatus ??= []).push(rest);
    return true;
  }
  if (v.startsWith("non-") && canonicalSubtypeName(raw.slice(4))) {
    c.pos++;
    (f.nonSubtypes ??= []).push(canonicalSubtype(rest));
    return true;
  }
  return false;
}

function parseFilterPrenominalWord(c: Cursor, f: ObjectFilter, state: FilterHeadState, v: string, raw: string, filterStart: number): "continue" | "fail" | "none" {
  const following = c.peek(1);
  const qualities = state.sawNominal ? null : parseQualityList(c);
  if (qualities) {
    (f.allOf ??= []).push(qualities);
    return "continue";
  }
  const ability = parseAbilityHead(c);
  if (ability) {
    if (f.cls && f.cls !== "ability") { c.fail("unambiguous ability selector"); return "fail"; }
    Object.assign(f, ability);
    state.sawNominal = true;
    if (c.isWord("or")) state.independentAlternative = true;
    return "continue";
  }
  if (v === "other" || v === "another") {
    c.pos++;
    f.other = true;
    return "continue";
  }
  if (v === "commander" || v === "commanders") {
    c.pos++;
    f.commander = true;
    state.sawNominal = true;
    return "continue";
  }
  // CR 701.54b: Ring-bearer is a designation, not a type.
  if (v === "ring-bearer" || v === "ring-bearers") {
    c.pos++;
    f.ringBearer = true;
    state.sawNominal = true;
    return "continue";
  }
  // CR 123.4: "stickered" describes an object with a sticker on it now.
  if (v === "stickered" && following?.kind === "word" && !following.possessive) {
    const nominal = classifyNominal(following.value, following.raw);
    if (!nominal || nominal.cls === "player") { c.fail("stickered object"); return "fail"; }
    c.pos++;
    f.sticker = "any";
    return "continue";
  }
  if (SUPERTYPES.has(v)) {
    c.pos++;
    (f.supertypes ??= []).push(v);
    return "continue";
  }
  // CR 700.6: historic is legendary, artifact, or Saga.
  if (v === "historic") {
    c.pos++;
    (f.allOf ??= []).push({ anyOf: [{ supertypes: ["legendary"] }, { types: ["artifact"] }, { subtypes: ["Saga"] }] });
    return "continue";
  }
  // CR 700.12: an outlaw has the Assassin, Mercenary, Pirate, Rogue
  // and/or Warlock creature type; the bare noun is a permanent (700.12a).
  if (v === "outlaw" || v === "outlaws" || v === "non-outlaw") {
    c.pos++;
    if (v === "non-outlaw") { (f.nonSubtypes ??= []).push(...OUTLAW_TYPES); return "continue"; }
    (f.allOf ??= []).push({ anyOf: OUTLAW_TYPES.map(subtype => ({ subtypes: [subtype] })) });
    const head = c.peek();
    const nominal = v === "outlaw" && head?.kind === "word" && !head.possessive ? classifyNominal(head.value, head.raw) : null;
    if (!nominal || nominal.cls === "player") {
      if (f.cls && f.cls !== "permanent") { c.fail("an outlaw permanent"); return "fail"; }
      f.cls = "permanent";
      state.sawNominal = true;
    }
    return "continue";
  }
  // CR 702.33d: a kicked spell.
  if (v === "kicked" && following?.kind === "word" && !following.possessive && (following.value === "spell" || following.value === "spells")) {
    c.pos++;
    f.kicked = true;
    return "continue";
  }
  // "exiled cards", "face-up exiled cards you own": cards in exile (CR 406.1).
  // Only cards are exiled in this sense; "exiled creatures" would need
  // another reading, so a non-card noun fails below.
  // A bare "exiled cards", or one after a definite or demonstrative
  // determiner ("those exiled cards"), names the result of an earlier
  // exile, which is another reference.
  const determiner = c.tokens[filterStart - 1];
  const definite = determiner?.kind !== "word"
    || ["the", "those", "these", "that", "this", "its", "their"].includes(determiner.value);
  if (v === "exiled" && !state.sawNominal && !definite && !f.zone && following?.kind === "word" && !following.possessive) {
    c.pos++;
    f.zone = c.mark({ zone: "exile" }, c.pos - 1);
    state.exiledPrefix = true;
    return "continue";
  }
  // CR 702.62b: a suspended card is in exile, has suspend and has a time
  // counter on it; a defined state of a card, like the condition status.
  if (v === "suspended" && following?.kind === "word" && !following.possessive && (following.value === "card" || following.value === "cards")) {
    c.pos++;
    (f.status ??= []).push("suspended");
    return "continue";
  }
  if (STATUS_WORDS.has(v)) {
    c.pos++;
    // CR 506.5: attacking/blocking alone is a status of its own.
    const alternatives = [(v === "attacking" || v === "blocking") && c.word("alone") !== null ? `${v}-alone` : v];
    let connector: "and" | "or" | null = null;
    let mixed = false;
    while (c.attempt(c => {
      const comma = c.punct(",");
      const lexical = parseLogicalJoin(c);
      if (!comma && !lexical) return null;
      const nextConnector = lexical === "and-or" ? "or" : lexical;
      const next = c.anyWord();
      if (!next || !STATUS_WORDS.has(next.value)) return null;
      if (nextConnector && connector && connector !== nextConnector) { mixed = true; return null; }
      if (nextConnector) connector = nextConnector;
      alternatives.push(next.value);
      return true;
    })) { /* e.g. attacking or blocking, not both simultaneously */ }
    if (mixed) { c.fail("unambiguous status conjunction"); return "fail"; }
    if (connector !== "or") (f.status ??= []).push(...alternatives);
    else (f.allOf ??= []).push({ anyOf: alternatives.map(status => ({ status: [status] })) });
    return "continue";
  }
  if (COLORS.has(v)) {
    c.pos++;
    const colors: Color[] = [v as Color];
    let join: string | undefined;
    for (;;) {
      const next = c.attempt((c) => {
        const comma = c.punct(",");
        const lexical = parseLogicalJoin(c);
        const connector = lexical === "and-or" ? "or" : lexical;
        if (!comma && connector === null) return null;
        const color = c.anyWord();
        if (!color || !COLORS.has(color.value)) return null;
        return { connector, color: color.value as Color };
      });
      if (!next) break;
      if (next.connector) {
        if (join && join !== next.connector) { c.fail("unambiguous color conjunction"); return "fail"; }
        join = next.connector;
      }
      colors.push(next.color);
    }
    if (colors.length > 1 && !join) { c.fail("explicit color conjunction"); return "fail"; }
    if (join === "or") (f.allOf ??= []).push({ anyOf: colors.map(color => ({ colors: [color] })) });
    else colors.forEach(color => (f.colors ??= []).push(color));
    return "continue";
  }
  if (v === "colorless") { c.pos++; f.colorless = true; return "continue"; }
  if (v === "multicolored") { c.pos++; f.multicolored = true; return "continue"; }
  if (v === "monocolored") { c.pos++; f.monocolored = true; return "continue"; }
  if (v === "nontoken") { c.pos++; f.nonToken = true; return "continue"; }
  if (v === "noncommander") { c.pos++; f.nonCommander = true; return "continue"; }
  if (parseFilterNonPrefix(c, f, v, raw)) return "continue";
  return "none";
}

function parseFilterNominalStep(
  c: Cursor,
  f: ObjectFilter,
  state: FilterHeadState,
  filterStart: number,
  predicate: boolean,
): "continue" | "break" | "fail" {
  const nominal = nominalAt(c);
  if (!nominal) return "break";
  state.creatureTail = null;
  // "player" only heads a filter when part of an or-union
  // ("target player or planeswalker") — bare players are PlayerRefs.
  const start = c.pos;
  const list = parseNounList(c, nominal, {
    before: c.tokens[filterStart - 1], plain: Object.keys(f).every(key => key === "other"), predicate,
    legendary: Object.entries(f).every(([key, words]) => key === "other" || key === "supertypes" && String(words) === "legendary"),
  });
  if (list === "unclear") { c.fail("unambiguous compound nominal alternatives"); return "fail"; }
  if (!list.union && list.nouns.every(noun => noun.cls === "player")) { c.pos = start; return "break"; }
  state.sawNominal = true;
  state.creatureTail = list.creature;
  if (list.own) state.independentAlternative = true;
  if (list.union) {
    // "Creature token, player, or planeswalker": the type before "token" is
    // the token's own. Anything more before it has no clear reach.
    const [token, ...others] = list.union.anyOf!;
    if (token.cls === "token" && f.types && others.some(other => !other.cls)) {
      if (Object.keys(f).length > 1) { c.fail("unambiguous compound nominal alternatives"); return "fail"; }
      token.types = f.types;
      delete f.types;
      c.fold(token, filterStart, start);
      c.fold(list.union, filterStart, start);
    }
    (f.allOf ??= []).push(list.union);
  }
  for (const { cls, word } of list.nouns) {
    if (cls === "type") (f.types ??= []).push(word);
    else if (cls === "subtype") (f.subtypes ??= []).push(word);
    else if (cls === "player") { if (word === "opponent") f.orOpponent = true; else f.orPlayer = true; }
    else {
      // CR 110.4a: a permanent card/spell has a permanent card type;
      // it is not itself a permanent outside the battlefield.
      // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
      if (f.cls === "permanent" && (word === "card" || word === "spell")) f.permanent = true;
      else if (f.cls && f.cls !== word) (f.allOf ??= []).push({ cls: f.cls });
      f.cls = word as ObjectFilter["cls"];
    }
  }
  return "continue";
}

function parseFilterPostfixQualifiers(c: Cursor, f: ObjectFilter, creatureTail: ObjectFilter | null): boolean {
  // Postfix qualifiers, any order. Keep repeated constraints conjunctive:
  // assigning a second controller or zone would otherwise erase the first.
  let qualified = false;
  for (;;) {
    const qualifierStart = c.pos;
    const qualifier = c.attempt(c => {
      // A connector belongs here only if a complete qualifier follows.
      const connector = c.word("and", "or");
      const conjunction = connector === "and";
      // "creatures you control each with power greater than …": a filter
      // already tests each object, so the distributive "each" adds nothing.
      const next = c.peek(1);
      if (!connector && c.isWord("each") && next?.kind === "word" && next.value === "with") c.pos++;
      const result = parseFilterQualifier(c, f);
      if (!result) return null;
      // "... on the battlefield or in the command zone": "or" joins only a second zone.
      if (connector === "or" && !(Object.keys(result).length === 1 && result.zone && f.zone)) return null;
      if (conjunction) {
        // "...and you control a Mountain" is another condition, whereas
        // "...and that player controls" qualifies this same object.
        const next = c.peek();
        if (c.isWord("a", "an", "another") || (next?.kind === "word" && classifyNominal(next.value, next.raw))) return null;
      }
      return result;
    });
    if (!qualifier) break;
    qualified = true;
    const keys = Object.keys(qualifier) as (keyof ObjectFilter)[];
    const creatureOnly = keys.length === 1 && (keys[0] === "withAbility" || keys[0] === "withoutAbility"
      || (keys[0] === "properties" && qualifier.properties!.every(property => property.property !== "mana-value")));
    if (creatureTail && creatureOnly) {
      Object.assign(creatureTail, qualifier);
      c.fold(creatureTail, qualifierStart);
      creatureTail = null;
      continue;
    }
    creatureTail = null;
    if (keys.length === 1 && qualifier.zone && f.zone) {
      // No object is in two zones at once: "cards you own in exile and in
      // your graveyard" counts the cards in either zone (Crackling Drake).
      (f.allOf ??= []).push({ anyOf: [{ zone: f.zone }, { zone: qualifier.zone }] });
      delete f.zone;
      continue;
    }
    if ((qualifier.otherThan && f.other) || keys.some(key => f[key] !== undefined)) (f.allOf ??= []).push(qualifier);
    else Object.assign(f, qualifier);
  }
  return qualified;
}

/** A relative predicate may be adjective-only ("that's white or blue").
 * Ordinary object selections still require a noun. */
export function parseFilterExpression(c: Cursor, { predicate = false, part }: {
  predicate?: boolean;
  /** Only the words up to the noun, or one member without the list after it. */
  part?: "head" | "member";
} = {}): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    const filterStart = c.pos;
    let f: ObjectFilter = {};
    const state: FilterHeadState = {
      sawNominal: false,
      independentAlternative: false,
      creatureTail: null,
      exiledPrefix: false,
    };

    // Prenominal + nominal loop.
    outer: for (;;) {
      // Comma between prenominal qualifiers: "noncreature, nonland permanent".
      if (c.isPunct(",") && !state.sawNominal) {
        // A comma separates qualifiers; it never begins a noun phrase.
        if (c.pos === filterStart) break;
        const consumed = c.attempt((c) => {
          c.punct(",");
          const nxt = c.peek();
          if (nxt?.kind !== "word" || nxt.possessive) return null;
          const w = nxt.value;
          const qualifier =
            w.startsWith("non") || COLORS.has(w) || SUPERTYPES.has(w) || STATUS_WORDS.has(w);
          return qualifier ? true : null;
        });
        if (consumed) continue;
        break;
      }
      const t = c.peek();
      // "target 1/1 creature", "a 1/1 creature", "each 1/1 creature":
      // exactly that power and toughness (CR 208.1).
      const introducer = c.tokens[filterStart - 1];
      if (t?.kind === "number" && !state.sawNominal && c.pos === filterStart && introducer?.kind === "word"
        && !introducer.possessive && ["target", "a", "an", "each"].includes(introducer.value)) {
        const stats = c.attempt((c): PropertyConstraint[] | null => {
          const power = c.number();
          if (power === null || !c.punct("/")) return null;
          const toughness = c.number();
          if (toughness === null || !c.isWord("creature", "creatures") || c.peek(1)?.kind === "word" && ["token", "tokens"].includes((c.peek(1) as { value: string }).value)) return null;
          return [{ property: "power", comparison: { op: "eq", value: { amount: "fixed", value: power } } },
            { property: "toughness", comparison: { op: "eq", value: { amount: "fixed", value: toughness } } }];
        });
        if (stats) { f.properties = stats; continue; }
      }
      // "an Urza's Mine": the land subtype Urza's is spelled as a
      // possessive before the land subtype it pairs with (CR 205.3i).
      if (t?.kind === "word" && t.possessive && t.raw === "Urza" && t.possessiveSuffix === "'s" && !state.sawNominal) {
        const paired = c.peek(1);
        if (paired?.kind === "word" && !paired.possessive
          && ["Mine", "Power-Plant", "Tower"].includes(canonicalSubtypeName(paired.raw) ?? "")) {
          c.pos++;
          (f.subtypes ??= []).push("Urza's");
          continue;
        }
      }
      if (!t || t.kind !== "word" || t.possessive) break;
      const v = t.value;

      // In "a land enchanted player controls", enchanted starts the
      // controller reference, not an adjective on the land. Likewise an
      // attached object's possessive controller must reach the qualifier.
      const following = c.peek(1);
      if (state.sawNominal && ["enchanted", "equipped"].includes(v) && following?.kind === "word"
        && (following.value === "player" || following.possessive)) break;
      if (state.sawNominal && v === "other" && following?.kind === "word" && following.value === "than") break;
      // "creatures tapped this way" names what an instruction tapped, not
      // creatures that are currently tapped.
      if (state.sawNominal && (v === "tapped" || v === "goaded") && following?.kind === "word" && following.value === "this") {
        const way = c.peek(2);
        if (way?.kind === "word" && way.value === "way") break;
      }

      if (state.sawNominal && (v === "blocking" || v === "blocked" || v === "attacking")) {
        // A postnominal blocking relation carries an object operand. The
        // adjective-only form is parsed only if this complete relation fails.
        const position = c.pos;
        const relation = parseObjectRelationPredicate(c);
        c.pos = position;
        if (relation) break;
      }
      const prenominal = parseFilterPrenominalWord(c, f, state, v, t.raw, filterStart);
      if (prenominal === "fail") return null;
      if (prenominal === "continue") continue;

      const nominal = parseFilterNominalStep(c, f, state, filterStart, predicate);
      if (nominal === "fail") return null;
      if (nominal === "continue") continue outer;
      break;
    }

    if (state.exiledPrefix && f.cls !== "card") return c.fail("exiled cards");
    const hasAdjective = f.colors || f.nonColors || f.colorless || f.multicolored || f.monocolored
      || f.supertypes || f.nonSupertypes || f.nonTypes || f.nonSubtypes || f.nonToken || f.nonCommander || f.status
      || f.allOf;
    if (!state.sawNominal && !(predicate && hasAdjective)) return c.fail("filter");

    if (part === "head") return f;
    const kinds = part || predicate ? null : parseKinds(c, f, filterStart);
    if (kinds) { f = kinds; state.independentAlternative = false; state.creatureTail = null; }

    const qualified = parseFilterPostfixQualifiers(c, f, state.creatureTail);
    if (part) return f;
    // Do not interpret general AND as intersection: it can enumerate sets.
    const opener = c.tokens[filterStart - 1];
    const listed = parseAlternatives(c, f, { own: state.independentAlternative, open: qualified || predicate, predicate,
      each: opener?.kind === "word" && opener.value === "each" });
    return listed === "unclear" ? c.fail("explicit scope for alternative descriptions") : listed ?? f;
  });
}
