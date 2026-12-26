// Copy replacements happen before entry. Copiable exceptions and entry
// state have different lifetimes (CR614.12,707.2,707.5,707.9a–g).
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Color, CopyCharacteristicChange, EntryCopy, GainedAbility, ObjectRef, StaticEffect, SubtypeFamily, TypeChange } from '../ast.ts';
import { CARD_TYPES, COLORS, SUPERTYPES, canonicalSubtypeName, singularize } from '../vocab.ts';
import type { Cursor } from './cursor.ts';
import { parseCount, parseCounterSpec, parseDuration, parseFilter, parseObjectRef } from './refs.ts';
import { characteristicSubtypeFamily } from './characteristics.ts';
import { hasFreshProtectionChoice } from './protection.ts';
import { parsePrintedName } from './token-names.ts';

type Abilities = (c: Cursor) => GainedAbility[] | null;
type EntryExceptions = NonNullable<EntryCopy['entryExceptions']>;
export type CopyExceptions = { changes: CopyCharacteristicChange[]; entryExceptions: EntryExceptions };

function self(ref: ObjectRef | null): boolean { return ref?.ref === 'self' || ref?.ref === 'this'; }

/** What an exception says something of: the copy, by a pronoun or a noun.
 * Every form names the same object, so none is carried. */
function parseSubject(c: Cursor, verb: 'be' | 'have' | 'enter' | 'lose'): boolean {
  const [one, many] = { be: ['is', 'are'], have: ['has', 'have'], enter: ['enters', 'enter'], lose: ['loses', 'lose'] }[verb];
  if (verb === 'be' && (c.word("it's", "he's", "she's", "they're") !== null)) return true;
  return c.attempt(c => {
    const several = c.word('it', 'he', 'she') !== null || c.selfref() || c.words('the', 'token') || c.words('the', 'copy') ? false
      : c.word('they') !== null || c.words('the', 'tokens') || c.words('the', 'copies') ? true : null;
    return several !== null && c.word(several ? many : one) !== null ? true : null;
  }) === true;
}

const parsePossessive = (c: Cursor): boolean => c.word('its', 'his', 'her', 'their') !== null || c.selfrefPossessive();

/** A definition of the copy, "it's a 1/1 green Frog", or with no subject
 * in a list after one that has it. */
function parseCharacteristics(c: Cursor, abilities: Abilities, continued: boolean): CopyCharacteristicChange[] | null {
  return c.attempt(c => {
    if (!parseSubject(c, 'be') && !(continued && c.word('is', 'are') !== null)) return null;
    c.word('a', 'an');
    const changes: CopyCharacteristicChange[] = [];
    const stats = c.attempt(c => {
      const power = c.number();
      if (power === null || !c.punct('/')) return null;
      const toughness = c.number();
      return toughness === null ? null : { change: 'power-toughness' as const,
        power: { amount: 'fixed' as const, value: power }, toughness: { amount: 'fixed' as const, value: toughness } };
    });
    const cardTypes: string[] = [], supertypes: string[] = [], colors: Color[] = [];
    const subtypes = new Map<SubtypeFamily, string[]>();
    let colorless = false;
    for (;;) {
      const t = c.peek();
      if (t?.kind !== 'word' || t.possessive) break;
      if (COLORS.has(t.value)) {
        if (colorless) return null;
        c.next(); colors.push(t.value as Color);
      } else if (t.value === 'colorless') {
        if (colorless || colors.length) return null;
        c.next(); colorless = true;
      } else if (CARD_TYPES.has(singularize(t.value))) { c.next(); cardTypes.push(singularize(t.value)); }
      else if (SUPERTYPES.has(t.value)) { c.next(); supertypes.push(t.value); }
      else {
        const name = c.words('time', 'lord') ? 'Time Lord' : canonicalSubtypeName(t.raw);
        if (!name) break;
        if (name !== 'Time Lord') c.next();
        const family = characteristicSubtypeFamily(name);
        subtypes.set(family, [...(subtypes.get(family) ?? []), name]);
      }
      // Only a characteristic continuation belongs inside this phrase.
      const separator = c.pos;
      if (c.word('and') !== null) {
        const next = c.peek();
        if (next?.kind !== 'word' || next.possessive || !(COLORS.has(next.value)
          || SUPERTYPES.has(next.value) || CARD_TYPES.has(singularize(next.value)) || canonicalSubtypeName(next.raw))) c.pos = separator;
      }
    }
    // "a 4/4 Dragon creature with flying in addition to its other types"
    const gained = c.attempt(c => {
      if (c.word('with') === null) return null;
      const parsed = abilities(c);
      return parsed && !hasFreshProtectionChoice(parsed) ? { change: 'abilities' as const, abilities: parsed } : null;
    });
    let addTypes = false, addColors = false;
    if (c.words('in', 'addition', 'to')) {
      if (!parsePossessive(c) || c.word('other') === null) return null;
      if (c.word('colors') !== null) {
        addColors = true;
        if (c.word('and') !== null) {
          if (c.word('types') === null) return null;
          addTypes = true;
        }
      } else {
        c.word('creature', 'land');
        if (c.word('types') === null) return null;
        addTypes = true;
      }
      if (addTypes && !cardTypes.length && !supertypes.length && !subtypes.size || addColors && !colors.length) return null;
    }
    const types: TypeChange = {};
    // CR205.1b's artifact-creature exception retains previous card types;
    // a stated "in addition" also retains corresponding subtype families.
    const artifactCreature = cardTypes.includes('artifact') && cardTypes.includes('creature');
    if (cardTypes.length) types.cardTypes = { operation: addTypes || artifactCreature ? 'add' : 'set', types: cardTypes };
    if (supertypes.length) types.supertypes = { operation: 'add', types: supertypes };
    if (subtypes.size) types.subtypes = [...subtypes].map(([family, names]) => ({ family,
      operation: addTypes || artifactCreature && family !== 'creature' ? 'add' : 'set', types: names }));
    if (Object.keys(types).length) changes.push({ change: 'types', types });
    if (colors.length || colorless) changes.push({ change: 'colors', operation: addColors ? 'add' : 'set', colors });
    if (stats) changes.push(stats);
    if (gained) changes.push(gained);
    // "and it loses all other card types" says what setting them does.
    if (types.cardTypes?.operation === 'set') c.attempt(c => {
      c.punct(',');
      return c.word('and') !== null && (parseSubject(c, 'lose') || c.word('loses', 'lose') !== null)
        && c.words('all', 'other', 'card', 'types') ? true : null;
    });
    return changes.length ? changes : null;
  });
}

/** One exception (CR 707.9a–f): a change of the copied values, or something
 * else the object does as it enters. `continued`: an earlier one named the
 * subject. */
function parseException(c: Cursor, abilities: Abilities, continued: boolean, into: CopyExceptions): boolean {
  const changes = c.attempt((c): CopyCharacteristicChange[] | null => {
    const negated = c.attempt(c => {
      if (c.words("it's", 'not') || c.words("they're", 'not')) return true;
      if (!continued || !c.isWord("isn't", "aren't")) {
        if (!c.words('the', 'token') && !c.words('the', 'tokens') && !c.words('the', 'copy') && !c.words('the', 'copies')
          && c.word('it', 'they') === null) return null;
      }
      return c.word("isn't", "aren't") !== null ? true : null;
    });
    if (negated) {
      if (c.word('legendary') === null) return null;
      // Removing a supertype the spell doesn't have changes nothing.
      c.words('if', 'the', 'spell', 'is', 'legendary');
      return [{ change: 'types', types: { supertypes: { operation: 'remove', types: ['legendary'] } } }];
    }
    const name = c.attempt((c): string | null => {
      if (!parsePossessive(c) || !c.words('name', 'is')) return null;
      // After normalization the printed name of this ability's card is "~".
      return c.selfref() ? '~' : parsePrintedName(c, true);
    });
    if (name) return [{ change: 'name', name }];
    const gained = c.attempt((c): GainedAbility[] | null => {
      if (!parseSubject(c, 'have') && !(continued && c.word('has', 'have') !== null)) return null;
      const own = (): GainedAbility[] | null => c.words('this', 'ability') ? [{ gained: 'this-ability' as const }] : null;
      const only = own();
      if (only) {
        const joined = c.attempt(c => c.word('and') === null ? null : abilities(c));
        return joined && !hasFreshProtectionChoice(joined) ? [...only, ...joined] : only;
      }
      const parsed = abilities(c);
      if (!parsed || hasFreshProtectionChoice(parsed)) return null;
      return [...parsed, ...(c.attempt(c => { c.punct(','); return c.word('and') === null ? null : own(); }) ?? [])];
    });
    if (gained) return [{ change: 'abilities', abilities: gained }];
    return parseCharacteristics(c, abilities, continued);
  });
  if (changes) { into.changes.push(...changes); return true; }
  const counters = c.attempt((c): EntryExceptions[number] | null => {
    if (!parseSubject(c, 'enter') || c.word('with') === null) return null;
    // "with X additional" and "with an additional" are one count either way.
    const count = parseCount(c);
    if (!count) return null;
    const additional = c.word('additional') !== null;
    const counter = parseCounterSpec(c);
    if (!counter || c.word('counter', 'counters') === null || !c.words('on', 'it')) return null;
    let entrantType: EntryExceptions[number]['entrantType'];
    if (c.word('if') !== null) {
      if (!c.word("it's") && !c.words('it', 'is')) return null;
      if (c.word('a') === null) return null;
      if (c.word('creature') !== null) entrantType = 'creature';
      else if (c.word('planeswalker') !== null) entrantType = 'planeswalker';
      else return null;
    }
    return { exception: 'counters', count, counter, ...(additional ? { additional: true as const } : {}),
      ...(entrantType ? { entrantType } : {}) };
  });
  if (!counters) return false;
  into.entryExceptions.push(counters);
  return true;
}

export const startsExceptions = (c: Cursor): boolean => {
  const next = c.peek(c.isPunct(',') ? 1 : 0);
  return next?.kind === 'word' && next.value === 'except';
};

/** ", except <exception> [[,] and <exception>]…", the one list every kind of
 * copy has: a permanent that enters as one or becomes one, a token and a copy
 * on the stack (CR 707.9a–f). `null` without a complete list: words that
 * still describe the copy are never left to an ordinary later effect. */
export function parseCopyExceptions(c: Cursor, abilities: Abilities): CopyExceptions | null {
  return c.attempt(c => {
    c.punct(',');
    if (c.word('except') === null) return null;
    const read: CopyExceptions = { changes: [], entryExceptions: [] };
    for (let continued = false; ; continued = true) {
      if (!parseException(c, abilities, continued, read)) return null;
      const connector = c.pos;
      const comma = c.punct(',');
      if (c.word('and') === null && !comma) return read;
      if (!c.isWord('it', "it's", 'he', "he's", 'she', "she's", 'they', "they're", 'its', 'his', 'her', 'their',
        'is', 'are', "isn't", "aren't", 'has', 'have', 'gains', 'loses')
        && !c.attempt(c => c.selfref() || c.word('the') !== null && c.word('token', 'tokens', 'copy', 'copies') !== null ? true : null) && !c.selfrefPossessive()) {
        c.pos = connector;
        return c.done() ? null : read;
      }
    }
  });
}

/** A complete entry-copy ability only. Unsupported exception/rider tails
 * fail as a unit instead of escaping into ordinary resolving instructions. */
export function parseEntryCopy(c: Cursor, abilities: Abilities): StaticEffect | null {
  return c.attempt(c => {
    let what: ObjectRef | null, optional = false, asEnters = false;
    if (c.word('as') !== null) {
      what = parseObjectRef(c);
      if (!self(what) || c.word('enters') === null || !c.punct(',') || !c.words('you', 'may', 'have', 'it', 'become')) return null;
      optional = true; asEnters = true;
    } else if (c.words('you', 'may', 'have')) {
      what = parseObjectRef(c);
      if (!self(what) || c.word('enter') === null) return null;
      optional = true;
    } else {
      what = parseObjectRef(c);
      if (!what || !['self', 'this', 'each', 'all'].includes(what.ref) || c.word('enter', 'enters') === null) return null;
    }
    if (!what) return null;
    const tapped = !asEnters && c.word('tapped') !== null;
    if (!asEnters && c.word('as') === null || !c.words('a', 'copy', 'of')) return null;
    const model = c.attempt((c): EntryCopy['model'] | null => {
      if (c.word('any', 'a', 'an') === null) return null;
      const filter = parseFilter(c);
      return filter ? { model: 'choose', who: { player: 'you' }, filter, count: 1, when: 'before-entry' } : null;
    }) ?? c.attempt((c): EntryCopy['model'] | null => {
      const ref = parseObjectRef(c);
      return ref && ['self', 'this', 'enchanted', 'equipped'].includes(ref.ref) ? { model: 'reference', what: ref } : null;
    });
    if (!model) return null;
    // The only explicit copy lifetime in this bounded entry production.
    const duration = parseDuration(c);
    if (duration && duration.duration !== 'end-of-turn') return null;
    const result: Extract<StaticEffect, { static: 'entry-copy' }> = {
      static: 'entry-copy', what, model, ...(optional ? { optional: { who: { player: 'you' as const } } } : {}),
      ...(tapped ? { entry: { tapped: true } } : {}), ...(duration ? { duration } : {}),
    };
    if (startsExceptions(c)) {
      const exceptions = parseCopyExceptions(c, abilities);
      if (!exceptions) return null;
      if (exceptions.changes.length) result.changes = exceptions.changes;
      if (exceptions.entryExceptions.length) result.entryExceptions = exceptions.entryExceptions;
    }
    c.punct('.');
    return c.done() ? result : null;
  });
}
