// Object filter expressions and pooled/each filter entry points.

import { parseIndependentFilterList } from "./filter-lists.ts";
import type { Color, ObjectFilter, PropertyConstraint } from "../ast.ts";
import { CARD_TYPES, COLORS, STATUS_WORDS, SUPERTYPES, canonicalSubtypeName, singularize } from "../vocab.ts";
import { Cursor } from "./cursor.ts";
import { barePluralPair } from "./plural-nouns.ts";
import { parsePooledFilter } from "./pooled-counts.ts";
import { type NominalClass, canonicalSubtype, classifyNominal, hasArticleNominalOrTail, hasFilterScope, hoistSelectionPool, joinFilterBranches, nominalAt, nominalOrScope, orCompatible, parseAbilityHead, parseLogicalJoin, parseMixedCardAttributeUnionHead, parseObjectRelationPredicate, parseRepeatedCardUnionHead, typeHeadScope } from "./ref-filter-heads.ts";
import { parseFilterQualifier } from "./ref-filter-qualifiers.ts";

const OUTLAW_TYPES = ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"];

export function parseFilter(c: Cursor): ObjectFilter | null {
  return parseFilterExpression(c, false);
}

/** Filter governed by one singular "each" ("each creature and planeswalker
 * your opponents control", "for each Aura and Equipment attached to it").
 * The single determiner covers both singular nouns, so they are one union of
 * candidates and the trailing qualifiers restrict every member; an object
 * that is both is still one object (CR 608.2c). Only bare nouns coordinate
 * this way: a prenominal modifier on either noun leaves its scope open. */
export function parseEachFilter(c: Cursor): ObjectFilter | null {
  return parseFilterExpression(c, false, true);
}

/** "for each A you control and each B card in your graveyard" as one count
 * over two pools that cannot overlap (see pooled-counts.ts). */
export function parsePooledEachFilter(c: Cursor): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    const first = parseEachFilter(c);
    return first && (parsePooledFilter(c, first, parseEachFilter, true) ?? first);
  });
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
    // "a noncreature or Dragon spell": either test, then the shared head.
    const union = c.attempt((c): ObjectFilter | null => {
      c.pos++;
      if (c.word("or") === null) return null;
      const alternative = c.peek();
      const nominal = alternative?.kind === "word" && !alternative.possessive ? classifyNominal(alternative.value, alternative.raw) : null;
      const head = c.peek(1);
      const sharedHead = head?.kind === "word" && !head.possessive ? classifyNominal(head.value, head.raw) : null;
      if (!nominal || (nominal.cls !== "type" && nominal.cls !== "subtype") || sharedHead?.cls !== "class") return null;
      c.pos++;
      return { anyOf: [{ nonTypes: [restSingular] }, nominal.cls === "type" ? { types: [nominal.word] } : { subtypes: [nominal.word] }] };
    });
    if (union) { (f.allOf ??= []).push(union); return true; }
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
  // CR 506.4: "nonattacking" / "nonblocking" — not an attacking
  // (blocking) creature; no printed antonym status exists.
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
  t: { kind: "word"; value: string; raw: string; possessive: boolean },
  filterStart: number,
  predicate: boolean,
  eachUnion: boolean,
): "continue" | "break" | "fail" {
  const nominal = nominalAt(c);
  if (!nominal) return "break";
  state.creatureTail = null;
  // "player" only heads a filter when part of an or-union
  // ("target player or planeswalker") — bare players are PlayerRefs.
  if (nominal.cls === "player") {
    const nxt = c.peek(1);
    if (!(nxt?.kind === "word" && nxt.value === "or")) return "break";
  }
  const nominalStart = c.pos;
  c.pos += nominal.width;
  state.sawNominal = true;
  const record = (n: { cls: NominalClass; word: string }) => {
    if (n.cls === "type") (f.types ??= []).push(n.word);
    else if (n.cls === "subtype") (f.subtypes ??= []).push(n.word);
    else if (n.cls === "player") { if (n.word === "opponent") f.orOpponent = true; else f.orPlayer = true; }
    else {
      // CR 110.4a: a permanent card/spell has a permanent card type;
      // it is not itself a permanent outside the battlefield.
      // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
      if (f.cls === "permanent" && (n.word === "card" || n.word === "spell")) f.permanent = true;
      else if (f.cls && f.cls !== n.word) (f.allOf ??= []).push({ cls: f.cls });
      f.cls = n.word as ObjectFilter["cls"];
    }
  };
  const alternatives: (typeof nominal & { heads?: string[] })[] = [nominal];
  const positions = [nominalStart];
  const memberStatus: (NonNullable<ObjectFilter["status"]>[number] | null)[] = [null];
  let ambiguousAlternative = false;
  let listJoined = false;
  let lastJoin: ReturnType<typeof parseLogicalJoin> = null;
  const memberAt: number[] = [c.pos];
  const listStart = c.pos;
  while (c.attempt((c) => {
    const before = c.pos;
    const scope = nominalOrScope(c, nominal);
    if (scope !== "shared") {
      state.independentAlternative = scope === "branch";
      ambiguousAlternative = scope === "ambiguous";
      return null;
    }
    const comma = c.isPunct(",");
    if (comma) c.punct(",");
    const join = parseLogicalJoin(c);
    const plainAnd = join === "and" && !comma;
    if (!join && !comma) return null;
    // A shared nominal head unions types: "creature and land cards".
    // Repeated articles instead introduce separate selections:
    // "a creature card and a land card" must not become one OR choice.
    if (c.isWord("a", "an", "another") && (plainAnd || join === "and-or"
      || (comma && !(predicate && !join && hasArticleNominalOrTail(c))))) return null;
    if (!plainAnd) c.word("a", "an");
    // "Auras, Equipment, and modified creatures": in a serial list a
    // status adjective qualifies only its own member.
    const memberStart = c.pos;
    const adjective = c.peek();
    const status = comma && adjective?.kind === "word" && !adjective.possessive && STATUS_WORDS.has(adjective.value)
      ? adjective.value as NonNullable<ObjectFilter["status"]>[number] : null;
    if (status) c.pos++;
    const nt = c.peek();
    if (nt?.kind !== "word" || nt.possessive) return null;
    const n2 = nominalAt(c);
    if (!n2 || !orCompatible(nominal.cls, n2.cls)) return null;
    if (plainAnd) {
      const after = c.peek(1);
      const head = after?.kind === "word" && !after.possessive ? classifyNominal(after.value, after.raw) : null;
      const sharedHead = head?.cls === "class" || (nominal.cls === "subtype" && head?.cls === "type");
      // A modifier before the first noun ("Artifact creatures and Heroes")
      // may or may not reach the second; only "other" is known to.
      const plural = Object.keys(f).every(key => key === "other") && barePluralPair(t, nominal.word, nt, n2.word, c.tokens[filterStart - 1]);
      const singularUnion = eachUnion && Object.keys(f).every(key => key === "other")
        && [nominal, n2].every(noun => noun.cls === "type" || noun.cls === "subtype")
        && t.value === nominal.word.toLowerCase() && nt.value === n2.word.toLowerCase();
      if (!sharedHead && !plural && !singularUnion) return null;
    }
    if (status && n2.cls === "player") return null;
    const heads: string[] = [];
    while (join) {
      const noun = c.peek(n2.width + heads.length);
      const head = noun?.kind === "word" && !noun.possessive ? classifyNominal(noun.value, noun.raw) : null;
      if (head?.cls !== "type") break;
      heads.push(head.word);
    }
    const reach = typeHeadScope(alternatives, n2, heads);
    if (reach === "ambiguous") { ambiguousAlternative = true; return null; }
    const member = reach === "last" ? { ...n2, width: n2.width + heads.length, heads } : n2;
    positions.push(memberStart);
    c.pos += member.width;
    alternatives.push(member);
    memberStatus.push(status);
    memberAt.push(before);
    if (join) { listJoined = true; lastJoin = join; }
    return true;
  })) { /* collect alternatives before assigning their logical scope */ }
  // Per-member statuses belong to a conjunctive list only ("Auras,
  // Equipment, and modified creatures"); in an "or" list the members are
  // independently headed descriptions, which their own grammar reads.
  const firstStatus = memberStatus.findIndex(Boolean);
  if (firstStatus > 0 && lastJoin !== "and") {
    c.pos = memberAt[firstStatus];
    alternatives.length = positions.length = memberStatus.length = firstStatus;
    if (alternatives.length === 1) listJoined = false;
  }
  // A comma-separated list needs its closing conjunction. Otherwise the
  // comma ends this noun phrase: "you control an Island, creatures …".
  const closesLater = () => {
    const position = c.pos;
    c.punct(",");
    const join = parseLogicalJoin(c);
    c.pos = position;
    return join !== null;
  };
  if (alternatives.length > 1 && !listJoined && !closesLater()) {
    c.pos = listStart;
    alternatives.length = 1;
    memberStatus.length = 1;
    ambiguousAlternative = false;
    state.independentAlternative = false;
  }
  if (ambiguousAlternative) { c.fail("unambiguous compound nominal alternatives"); return "fail"; }
  if (alternatives.length === 1) record(nominal);
  else if (alternatives.some(n => n.cls === "player")) {
    // Preserve the existing simple object-or-player union. More complex
    // player unions need their own reference grammar.
    if (alternatives.length !== 2 || alternatives.every(n => n.cls === "player")) { c.fail("simple object-or-player union"); return "fail"; }
    alternatives.forEach(record);
  } else {
    const branches = alternatives.map((n, index): ObjectFilter => c.mark({
      ...(memberStatus[index] ? { status: [memberStatus[index]] } : {}),
      ...(n.cls === "type" ? { types: [n.word, ...n.heads ?? []] } : n.cls === "class" ? { cls: n.word as ObjectFilter["cls"] }
        : { subtypes: [n.word], ...(n.heads ? { types: n.heads } : {}) }),
    }, positions[index], positions[index] + n.width + (memberStatus[index] ? 1 : 0)));
    (f.allOf ??= []).push(c.hull({ anyOf: branches }, nominalStart));
    // "artifact, enchantment, or creature with flying": a keyword or
    // power/toughness test after bare card types that end in "creature"
    // describes the creature alternative only (Broken Wings can destroy
    // any artifact or enchantment). A following shared head noun
    // ("… cards") cancels this.
    state.creatureTail = alternatives.every(n => n.cls === "type") && alternatives.at(-1)!.word === "creature"
      && alternatives.slice(0, -1).every(n => n.word !== "creature") ? branches.at(-1)! : null;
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
export function parseFilterExpression(c: Cursor, predicate: boolean, eachUnion = false, listItem = false): ObjectFilter | null {
  return c.attempt((c): ObjectFilter | null => {
    const filterStart = c.pos;
    const repeated = parseRepeatedCardUnionHead(c) ?? parseMixedCardAttributeUnionHead(c);
    const f: ObjectFilter = repeated ?? {};
    const state: FilterHeadState = {
      sawNominal: !!repeated,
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

      const nominal = parseFilterNominalStep(c, f, state, t, filterStart, predicate, eachUnion);
      if (nominal === "fail") return null;
      if (nominal === "continue") continue outer;
      break;
    }

    if (state.exiledPrefix && f.cls !== "card") return c.fail("exiled cards");
    const hasAdjective = f.colors || f.nonColors || f.colorless || f.multicolored || f.monocolored
      || f.supertypes || f.nonSupertypes || f.nonTypes || f.nonSubtypes || f.nonToken || f.nonCommander || f.status
      || f.allOf;
    if (!state.sawNominal && !(predicate && hasAdjective)) return c.fail("filter");

    const qualified = parseFilterPostfixQualifiers(c, f, state.creatureTail);

    if (listItem) return f;
    if (!predicate) {
      const listed = parseIndependentFilterList(c, f, { item: c => parseFilterExpression(c, false, false, true), scoped: hasFilterScope, hoist: hoistSelectionPool });
      if (listed) return listed;
    }
    // Independently repeated noun phrases retain their own qualifiers. The
    // earlier nominal OR handles shared suffixes ("instant or sorcery card").
    // Do not interpret general AND as intersection: it can enumerate sets.
    if (qualified || state.independentAlternative || predicate) {
      // "that's an instant card, a sorcery card, or a land card": a comma list
      // of predicate descriptions that ends with its own "or" (an unterminated
      // list stays unsupported).
      const listed = predicate && !state.independentAlternative ? c.attempt((c): ObjectFilter | null => {
        if (!c.punct(",") || c.word("a", "an") === null) return null;
        const rest = parseFilterExpression(c, true);
        return rest?.anyOf && Object.keys(rest).length === 1 ? rest : null;
      }) : null;
      if (listed) {
        const { other, ...term } = f;
        return { ...(other ? { other } : {}), anyOf: [term, ...listed.anyOf!] };
      }
      const alternative = c.attempt(c => {
        if (state.independentAlternative) c.punct(",");
        const join = parseLogicalJoin(c);
        if (join !== "or" && join !== "and-or") return null;
        if (join === "and-or" && c.isWord("a", "an", "another")) return null;
        const articled = c.word("a", "an") !== null;
        const filter = parseFilterExpression(c, predicate);
        return filter && { filter, articled };
      });
      if (alternative) return joinFilterBranches(f, alternative.filter, alternative.articled) ?? c.fail("explicit scope for alternative filter qualifiers");
      if (state.independentAlternative) return c.fail("complete alternative filter");
    }
    return f;
  });
}
