import type { Observation, PrintedFace } from '@multiverse/game-server-sdk';
import { counterBadge, EXILED_FACE_DOWN, facePair, fusedHalves } from '@multiverse/game-ui/badges';
import type { PlayBadge, PlayCard, PlayDoor, PlayFace, PlayLimited } from '@multiverse/game-ui';
import { costText } from '../mana/cost.ts';
import { protectionText } from './live-effects.ts';
import { departedToken, isRoom, LOCKED_ROOM, printedFaces, printingImage, tokenFaces, tokenPrinting, type CardImages, type Printings, type VisibleKeyword, type VisibleObject } from './live-printings.ts';

export const words = (value: string) => value[0]!.toUpperCase() + value.slice(1).replaceAll('_', ' ');

/** A keyword core says a permanent lost, as a struck mark on the card. */
export function lostKeywordMark({ text }: VisibleKeyword): PlayBadge {
  return { key: `lost:${text}`, short: words(text), label: `Lost ${text}`, struck: true };
}

/** One struck mark for a permanent with none of its printed abilities (CR 613.1f). */
export const LOST_ABILITIES: PlayBadge = { key: 'lost:abilities', short: 'Abilities', label: 'Lost all printed abilities', struck: true };

/** Each basic land type, with the mana it makes (CR 305.6). */
const LAND_TYPES = [['Plains', 'W'], ['Island', 'U'], ['Swamp', 'B'], ['Mountain', 'R'], ['Forest', 'G']] as const;

/** A land whose basic land types are not those of `line`, the type line its
 * face shows. `replaced` where core says an effect set them, which takes its
 * printed types and abilities (CR 305.7); an added type takes neither.
 * Up to two types are named beside their symbols. */
export function landTypeMark(object: VisibleObject, line: string | null | undefined): { replaced: boolean; mark: PlayBadge } | null {
  const c = object.characteristics;
  if (!c || !line || object.zone.zone !== 'battlefield' || object.face_down || !cardTypes(c).includes('land')) return null;
  const shown = line.split(' — ')[1]?.split(' ') ?? [];
  const printed = LAND_TYPES.filter(([name]) => shown.includes(name)), now = LAND_TYPES.filter(([name]) => c.subtypes.includes(name));
  const replaced = !!object.basic_land_types_set, added = now.filter((type) => !printed.includes(type));
  const said = replaced && (added.length || now.length < printed.length) ? now : added;
  if (!said.length) return null;
  const short = `${replaced ? '' : '+ '}${said.map(([, mana]) => `{${mana}}`).join('')}`;
  const list = said.map(([name]) => `${name === 'Island' ? 'an' : 'a'} ${name}`).join(', ').replace(/, (?=[^,]*$)/, ' and ');
  return { replaced, mark: { key: `land:${short}`, short, ...(said.length < 3 ? { named: said.map(([name]) => name).join(', ') } : {}), label: `${replaced ? 'Now' : 'Also'} ${list}` } };
}

/** Keyword abilities as rules text: "Flying, first strike". */
export const keywordText = (keywords: readonly { readonly text: string }[]) => keywords.length ? words(keywords.map((k) => k.text).join(', ')) : null;

/** Card types in the order type lines print them: "Artifact Creature". */
const TYPE_ORDER = ['kindred', 'enchantment', 'artifact', 'land', 'creature', 'planeswalker', 'instant', 'sorcery'];
export const cardTypes = (c: NonNullable<VisibleObject['characteristics']>) =>
  [c.kind, ...(c.additional_types ?? [])].sort((a, b) => TYPE_ORDER.indexOf(a) - TYPE_ORDER.indexOf(b));

export const COLOR_WORDS: Record<string, string> = { W: 'White', U: 'Blue', B: 'Black', R: 'Red', G: 'Green', C: 'Colorless' };

/** Core's lines for the abilities an object was granted (CR 113.10a); null
 * while any lacks one. Identical lines (two grantors of one name) show once, counted. */
export function grantLines({ granted_abilities: grants = [] }: VisibleObject): string[] | null {
  const said = new Map<string, number>();
  for (const { text } of grants) { if (!text) return null; said.set(text, (said.get(text) ?? 0) + 1); }
  return [...said].map(([text, n]) => n > 1 ? `${text} (×${n})` : text);
}

/** What one answer to a choice names. */
export function answerWords(value: NonNullable<VisibleObject['choices']>[number]['value'], name: (player: number) => string): string {
  switch (value.chosen) {
    case 'color': return COLOR_WORDS[value.color] ?? value.color;
    case 'creature_type': case 'land_type': return value.kind;
    case 'card_type': return value.kind[0]!.toUpperCase() + value.kind.slice(1);
    case 'number': return value.number;
    case 'parity': return value.odd ? 'Odd' : 'Even';
    case 'word': return value.word;
    case 'card_name': return value.name;
    case 'player': return name(value.player);
    case 'hidden': return 'Not revealed';
  }
}

type DecisionContext = NonNullable<Observation['decision_context']>;
/** What core says forbids casting `card`, or using its abilities, now (CR 101.2, 601.3, 602.5, 702.61a): each rule in
 * its words, after the card that makes it where `named` knows one. A rule in `told`, the card's own bans, is left out. */
export function stoppedCast(context: Pick<DecisionContext, 'stopped'> | null | undefined, card: string,
  named: (by: NonNullable<DecisionContext['source']>) => string | undefined, told: VisibleObject['activation_bans'] = []): string[] {
  return [...new Set((context?.stopped ?? []).flatMap(({ cards, abilities, by, text }) => {
    const name = by && named(by), what = cards.includes(card) ? 'cast' : abilities?.includes(card) && !told.some((ban) => ban.text === text) ? 'use abilities' : null;
    return what ? [cant(what, name, text)] : [];
  }))];
}

const cant = (what: string, name: string | null | undefined, text: string) => `Can't ${what}${name ? ` (${name})` : ''}: ${text}`;
/** Each rule that switches off an ability this permanent has (CR 602.5). */
export const bannedAbilities = (object: VisibleObject): string[] => (object.activation_bans ?? []).map(({ name, text }) => cant('use abilities', name, text));

/** What core states about a permanent now and its printed card cannot show:
 * gained keywords and protections (CR 613.1f, 707.2; lost ones are struck marks), granted
 * abilities (CR 113.10a), combat restrictions, activation bans and a choice made as it entered.
 * With its printed abilities lost, every keyword and protection it has now came from something else. */
export function objectState(object: VisibleObject, name: (player: number) => string): string[] {
  const lost = object.printed_abilities_lost;
  const qualities = (lost ? object.protection_qualities : object.keyword_changes?.gained_qualities) ?? [];
  const gained = keywordText([...(lost ? object.keywords : object.keyword_changes?.gained) ?? [], ...(qualities.length ? [{ text: protectionText(qualities) }] : [])]);
  // Core's granting lines; a count by kind while any lacks one.
  const lines = grantLines(object), granted = new Map<string, number>();
  if (!lines) for (const grant of object.granted_abilities ?? []) granted.set(grant.kind, (granted.get(grant.kind) ?? 0) + 1);
  return [
    gained ? `Gained: ${gained}` : null,
    ...(lines ?? []),
    granted.size ? `Granted: ${[...granted].map(([kind, n]) => `${n} ${kind} ${n === 1 ? 'ability' : 'abilities'}`).join(', ')}` : null,
    ...(object.restrictions ?? []).map((restriction) => restriction.label),
    ...bannedAbilities(object),
    ...(object.choices ?? []).map(({ label, value }) => `${label}: ${answerWords(value, name)}`),
  ].filter((fact): fact is string => fact !== null);
}

const LIMITED_KINDS = { activated: 'Ability', gained: 'Gained ability', granted: 'Granted ability', mana: 'Mana ability', mode: 'Mode' } as const;
/** A permanent's abilities with a limit, in the order its face prints them
 * (core lists the mana abilities last). One core has no line for goes by its number. */
export function limitedAbilities(rows: NonNullable<VisibleObject['limited_abilities']>, printed: string | null | undefined): PlayLimited[] {
  const at = (text: string | null | undefined) => (text && printed?.includes(text) ? printed.indexOf(text) : Infinity);
  return [...rows].sort((a, b) => at(a.text) === at(b.text) ? 0 : at(a.text) - at(b.text)).map(({ ability, once, used, text }) => {
    if (ability.kind === 'mode') return { id: `mode:${ability.link}:${ability.index}`, word: LIMITED_KINDS.mode, text: text ?? `${ability.index + 1}`, used, once };
    const [, word, rest] = /^(\p{Lu}[\p{L}-]*) — (.+)$/su.exec(text ?? '') ?? [];
    return { id: `${ability.kind}:${ability.index}`, ...(word ? { word } : {}), text: rest ?? text ?? `${LIMITED_KINDS[ability.kind]} ${ability.index + 1}`, used, once };
  });
}

/** Counters core reports, by kind, on game-ui's shared badges: +1/+1 and
 * loyalty come in their own fields (core visible.rs), every other kind in
 * `counters`. A planeswalker's loyalty badge is its current loyalty (CR 306.5b). */
export function counters(object: VisibleObject): PlayBadge[] {
  const own = [
    { kind: '+1/+1', count: object.plus_one_counters ?? '0' },
    { kind: 'loyalty', count: object.loyalty_counters ?? '0' },
  ];
  const dedicated = (counter: string) => own.some((o) => o.kind === counter);
  return [...own, ...(object.counters ?? []).filter((counter) => !dedicated(counter.kind))].filter((counter) => counter.count !== '0').map((counter) => {
    const kind = counter.kind;
    if (kind === '+1/+1') return counterBadge('p1p1', '+1/+1', counter.count);
    if (kind === '-1/-1') return counterBadge('m1m1', '−1/−1', counter.count);
    if (kind === 'loyalty') return counterBadge('loyalty', 'Loyalty', counter.count);
    if (kind === 'shield') return counterBadge('shield', 'Shield', counter.count);
    const label = kind[0]!.toUpperCase() + kind.slice(1);
    return counterBadge(kind, label, counter.count);
  });
}

/** The printed halves of a Room permanent (CR 709.5): its own card's, or those
 * of the Room it copies (CR 707.2), whose own card says nothing of them. */
function roomHalves(object: VisibleObject, printed: Printings): PrintedFace[] | undefined {
  const halves = printed.cards.get(object.copied_oracle_id ?? object.oracle_id)?.faces;
  return object.zone.zone === 'battlefield' && !object.face_down && object.characteristics?.subtypes?.includes('Room')
    && halves && isRoom(halves) ? halves : undefined;
}

/** A Room's doors, left then right, when core reports either locked: locked
 * is every half with no `unlocked` mark (CR 709.5c); the names and
 * unlock costs are the printed halves'. */
export function roomDoors(object: VisibleObject, printed: Printings): readonly [PlayDoor, PlayDoor] | undefined {
  const halves = roomHalves(object, printed);
  const unlocked = (object.marks ?? []).flatMap(({ name, half }) => name === 'unlocked' && half ? [half] : []);
  if (!halves || unlocked.length === 2) return undefined;
  const door = (half: 0 | 1): PlayDoor => ({ name: halves[half]!.name, locked: !unlocked.includes(half ? 'right' : 'left'),
    ...(halves[half]!.mana_cost ? { cost: halves[half]!.mana_cost! } : {}) });
  return [door(0), door(1)];
}

/** The supplied printing and last name identify the face (CR 701.50b,
 * 708.9, 712.6). A token without a copied card supplies its creator instead. */
export function departedCandidate(printed: Printings, images: CardImages, handle: string, oracle?: string | null, name?: string): PlayCard | undefined {
  if (!oracle || !name) return;
  const id = `left:${handle}`;
  const faces = printedFaces(printed, images, oracle);
  const shown = faces.findIndex((face) => face.name === name);
  if (shown >= 0) return { id, ...facePair(faces, shown) };
  const face = departedToken({ source_name: name, creator_oracle_id: oracle }, printed.tokens, images);
  return face ? { id, face } : undefined;
}

/** The face core names active, matched to producer faces only by that exact
 * name (CR 712.6); never guessed from text or array order. With no face pair,
 * a several-faced card shows the one face named exactly as one of the
 * object's names: a copy of a spell cast as its card's second part has only
 * that face (CR 707.10, 716.3c). An object core names as a copy of a
 * printed card (`copied_oracle_id`, CR 707.2) is drawn as that card, with the
 * face core names (CR 707.8a); a recipe token as its creator's unique
 * printing (`tokenPrinting`); other tokens stay bare. */
export function faceOf(object: VisibleObject | undefined, printed: Printings, images: CardImages): PlayFace {
  return facesOf(object, printed, images).face;
}

/** The face `faceOf` shows, plus the other printed face the preview turns
 * to (game-ui facePair) and, for the viewer's own face-down card, the face
 * core lets its controller see (CR 708.5). A split card off the stack is
 * both halves (CR 709.4): both names, its front half shown first. */
export function facesOf(object: VisibleObject | undefined, printed: Printings, images: CardImages): Pick<PlayCard, 'face' | 'otherFace' | 'hiddenFace'> {
  if (!object) return { face: { name: 'Unavailable object' } };
  const c = object.characteristics;
  // Only what core states: no characteristics leaves the face blank.
  const typeLine = c ? `${[c.legendary ? 'Legendary' : null, c.basic ? 'Basic' : null, c.snow ? 'Snow' : null,
    ...cardTypes(c).map(words)].filter(Boolean).join(' ')}${
    c.subtypes?.length ? ` — ${c.subtypes.join(' ')}` : ''}` : null;
  const stats = c && c.power !== null && c.toughness !== null ? `${c.power}/${c.toughness}` : c?.loyalty ?? null;
  if (object.face_down) {
    // An opponent's row carries no identity; the controller's does, and in
    // exile the player core lets look (CR 406.3). On the battlefield its
    // characteristics are whatever core states for the face-down permanent
    // (a 2/2, or those an effect lists, such as a Forest land: CR 708.2), so
    // the real face shows only printed facts; in exile it has none (CR 406.3a).
    const hidden = object.oracle_id ? facesOf({ ...object, face_down: false, characteristics: null }, printed, images).face : null;
    const face = object.zone.zone === 'exile' ? EXILED_FACE_DOWN : { name: 'Face-down', typeLine, stats };
    return { face, ...(hidden ? { hiddenFace: hidden } : {}) };
  }
  const copied = object.copied_oracle_id;
  if (object.token && !copied) {
    const two = tokenFaces(object, printed.tokens);
    // Only the face that is up has what core states of the token now.
    if (two) return facePair(two.faces.map(({ name, print }, i): PlayFace => ({ name, image: print?.image_normal ? images(print.image_normal, object.zone.zone) : null, manaCost: null,
      typeLine: (i === two.up ? typeLine : null) ?? print?.type_line ?? null, text: print?.oracle_text ?? null, stats: i === two.up ? stats : null })), two.up);
    const t = tokenPrinting(object, printed.tokens);
    return { face: { name: object.token.name, image: t?.image_normal ? images(t.image_normal, object.zone.zone) : null,
      manaCost: null, typeLine: typeLine ?? t?.type_line ?? null, text: t?.oracle_text ?? keywordText(object.token.keywords), stats } };
  }
  const card = printed.cards.get(copied ?? object.oracle_id);
  const own = object.faces ?? null;
  // CR 707.9b: a copy with a name of its own shows the face it copies.
  const renamed = object.copy_exceptions?.name ?? null;
  const names = renamed ? [object.copy_exceptions?.copied_name ?? renamed] : object.names;
  const up = own ? (own.active_face === 'back' ? own.back_name : own.front_name) : null;
  // CR 707.2: a copy still sends its own card's faces, which describe it only
  // while `names` agrees (a split card's, while it copies that same card).
  const faces = !copied || (own?.layout === 'split' ? card?.faces.some((f) => f.name === own.front_name) : names?.includes(up!)) ? own : null;
  const room = roomHalves(object, printed);
  const active = faces ? up : null;
  const named = card?.faces.filter((f) => names?.includes(f.name));
  const face = active !== null ? card?.faces.find((f) => f.name === active)
    : card?.faces.length === 1 ? card.faces[0] : named?.length === 1 ? named[0] : renamed ? card?.faces[0] : undefined;
  // CR 707.9b: colours a copy exception sets (eternalize, embalm) are not
  // the printing's: the face carries them as an indicator, as they are now.
  const set = object.copy_exceptions?.recolored?.length ? object.copy_exceptions.recolored : undefined;
  // CR 719.3: a prototype has one printing, with the selected mana
  // cost and colours in its current characteristics, including copies.
  const selected = faces?.layout === 'prototype'
    || (copied && card?.faces.length === 1 && face?.mana_cost && !c?.hybrid_mana?.length && !c?.mana_cost_x) ? c : null;
  const recolored = selected ? selected.colors : set ? c?.colors ?? set : [];
  const shown = (f: PrintedFace, own: boolean): PlayFace => ({
    // The host's token name is not the copied face's once it turns over or copies something else.
    name: own && renamed ? renamed : f.name,
    ...printingImage(printed, object, f, images),
    // CR 707.9b: the face a copy shows is worded from its published
    // characteristics once exceptions change them, mana cost included.
    manaCost: object.copy_exceptions?.no_mana_cost || (own && c?.no_mana_cost) ? null : selected ? costText(selected.mana_cost) : f.mana_cost ?? null,
    typeLine: own && typeLine && object.copy_exceptions ? typeLine
      : f.type_line ? exceptedTypeLine(f.type_line, object.copy_exceptions) : own ? typeLine : null,
    text: f.oracle_text != null ? exceptedText(f.oracle_text, object.copy_exceptions) : null,
    stats: own ? stats : null,
    ...(own && recolored.length ? { colors: recolored } : {}),
  });
  const tokenText = object.token ? keywordText(object.token.keywords) : null;
  if (room) {
    // A Room permanent has only its unlocked doors' names, costs and text (CR 709.5b), as core lists them.
    const pair = facePair(room.map((f, i) => shown(f, i === 0)), 0);
    const doors = room.filter((f) => object.names?.includes(f.name));
    const text = doors.flatMap((f) => f.oracle_text ? [exceptedText(f.oracle_text, object.copy_exceptions)] : []).join('\n') || null;
    const manaCost = pair.face.manaCost === null ? null : doors.flatMap((f) => f.mana_cost ? [f.mana_cost] : []).join(' // ') || null;
    return { ...pair, face: { ...pair.face, name: doors.map((f) => f.name).join(' // ') || LOCKED_ROOM, manaCost, text } };
  }
  if (!face || !card) return { face: { name: active ?? object.token?.name ?? 'Unidentified card', image: null, manaCost: null, typeLine, text: tokenText, stats } };
  // Only a card core gives a face pair has another face to turn to; a copy
  // of one half of a split spell has only that half (CR 707.10).
  const at = card.faces.indexOf(face);
  if (!faces || card.faces.length < 2) return { face: shown(face, true) };
  const pair = facePair(card.faces.map((f, i) => shown(f, i === at)), at);
  // CR 702.102b: a fused split spell is both halves, on the stack too.
  const whole = faces.layout === 'split' && (faces.active_face === 'fused' || faces.active_face === null && object.zone.zone !== 'stack');
  if (!whole) return pair;
  const { name, manaCost, text } = fusedHalves(card.faces.map((f) => ({ name: f.name, manaCost: f.mana_cost ?? null, text: f.oracle_text ?? null })));
  if (faces.active_face !== 'fused') return { ...pair, face: { ...pair.face, name } };
  return { ...pair, face: { ...pair.face, name, manaCost: pair.face.manaCost === null ? null : manaCost, text: exceptedText(text, object.copy_exceptions) } };
}

type CopyExceptions = VisibleObject['copy_exceptions'];
const SUPERTYPES = new Set(['Legendary', 'Basic', 'Snow', 'World', 'Ongoing']);
const spelled = (word: string) => word[0]!.toUpperCase() + word.slice(1).replaceAll('_', ' ');

/** CR 707.9b: the copied card's type line as its copy exceptions change it:
 * supertypes added and removed, card types set or added before the others,
 * subtypes set or added after them. */
function exceptedTypeLine(line: string, exceptions: CopyExceptions): string {
  if (!exceptions) return line;
  const [types = '', ...rest] = line.split(' — ');
  let words = types.split(' ');
  const subtypes = exceptions.set_subtypes?.slice() ?? rest.join(' — ').split(' ').filter(Boolean);
  for (const s of exceptions.added_subtypes ?? []) if (!subtypes.includes(s)) subtypes.push(s);
  const removed = new Set((exceptions.removed_supertypes ?? []).map(spelled));
  words = words.filter((w) => !removed.has(w) && (!exceptions.set_types || SUPERTYPES.has(w)));
  words.push(...(exceptions.set_types ?? []).map(spelled));
  for (const w of (exceptions.added_supertypes ?? []).map(spelled)) if (!words.includes(w)) words.unshift(w);
  const added = (exceptions.added_types ?? []).map(spelled).filter((w) => !words.includes(w));
  if (added.length) {
    const at = words.findIndex((w) => !SUPERTYPES.has(w) && w !== 'Kindred');
    words.splice(at < 0 ? words.length : at, 0, ...added);
  }
  return [words.join(' '), ...(subtypes.length ? [subtypes.join(' ')] : [])].join(' — ');
}

/** CR 707.9a: the copied card's text and the keywords its exceptions add. */
function exceptedText(text: string, exceptions: CopyExceptions): string {
  const added = (exceptions?.added_keywords ?? []).map(spelled);
  return added.length ? [text, ...added].filter(Boolean).join('\n') : text;
}
