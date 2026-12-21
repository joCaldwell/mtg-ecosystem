import { counterBadge, EXILED_FACE_DOWN, facePair } from '@multiverse/game-ui/badges';
import type { PlayBadge, PlayCard, PlayDoor, PlayFace } from '@multiverse/game-ui';
import { counterName } from './counter-name.ts';
import { protectionText } from './live-effects.ts';
import { departedToken, printedFaces, tokenPrinting, type CardImages, type Printed, type Printings, type VisibleObject } from './live-printings.ts';

const words = (value: string) => value[0]!.toUpperCase() + value.slice(1).replaceAll('_', ' ');

/** A keyword core says a permanent lost, as a struck mark on the card. */
export function lostKeywordMark(keyword: string): PlayBadge {
  const name = words(keyword);
  return { key: `lost:${keyword}`, short: name, label: `Lost ${name.toLowerCase()}`, struck: true };
}

/** Keyword abilities as rules text: "Flying, first strike". */
export const keywordText = (keywords: readonly string[]) => keywords.length ? words(keywords.map((k) => k.replaceAll('_', ' ')).join(', ')) : null;

/** Card types in the order type lines print them: "Artifact Creature". */
const TYPE_ORDER = ['kindred', 'enchantment', 'artifact', 'land', 'creature', 'planeswalker', 'instant', 'sorcery'];
export const cardTypes = (c: NonNullable<VisibleObject['characteristics']>) =>
  [c.kind, ...(c.additional_types ?? [])].sort((a, b) => TYPE_ORDER.indexOf(a) - TYPE_ORDER.indexOf(b));

export const COLOR_WORDS: Record<string, string> = { W: 'White', U: 'Blue', B: 'Black', R: 'Red', G: 'Green', C: 'Colorless' };
const RESTRICTION_WORDS: Record<string, string> = {
  cant_attack: "Can't attack", cant_block: "Can't block", cant_be_blocked: "Can't be blocked", cant_attack_or_block: "Can't attack or block",
};

/** Core's lines for the abilities an object was granted (CR 113.10a); null
 * while any lacks one. Identical lines (two grantors of one name) show once, counted. */
export function grantLines({ granted_abilities: grants = [] }: VisibleObject): string[] | null {
  const said = new Map<string, number>();
  for (const { text } of grants) { if (!text) return null; said.set(text, (said.get(text) ?? 0) + 1); }
  return [...said].map(([text, n]) => n > 1 ? `${text} (×${n})` : text);
}

/** What core states about a permanent now and its printed card cannot show:
 * gained keywords and protections (CR 613.1f, 707.2; lost ones are struck marks), granted
 * abilities (CR 113.10a), combat restrictions, an activation ban and a choice made as it entered. */
export function objectState(object: VisibleObject, name: (player: number) => string): string[] {
  const qualities = object.keyword_changes?.gained_qualities ?? [];
  const gained = keywordText([...object.keyword_changes?.gained ?? [], ...(qualities.length ? [protectionText(qualities)] : [])]);
  // Core's granting lines; a count by kind while any lacks one.
  const lines = grantLines(object), granted = new Map<string, number>();
  if (!lines) for (const grant of object.granted_abilities ?? []) granted.set(grant.ability.kind, (granted.get(grant.ability.kind) ?? 0) + 1);
  const choice = object.entry_selection;
  return [
    gained ? `Gained: ${gained}` : null,
    ...(lines ?? []),
    granted.size ? `Granted: ${[...granted].map(([kind, n]) => `${n} ${kind} ${n === 1 ? 'ability' : 'abilities'}`).join(', ')}` : null,
    ...(object.restrictions ?? []).map((restriction) => RESTRICTION_WORDS[restriction] ?? words(restriction)),
    object.activation_ban === 'all' ? "Its activated abilities can't be activated"
      : object.activation_ban === 'non_mana' ? "Its non-mana activated abilities can't be activated" : null,
    !choice ? null : choice.chosen === 'color' ? `Chosen color: ${COLOR_WORDS[choice.color] ?? choice.color}`
      : choice.chosen === 'creature_type' ? `Chosen creature type: ${choice.kind}`
      : choice.chosen === 'anchor' ? `Chosen: ${choice.word}` : `Chosen player: ${name(choice.player)}`,
  ].filter((fact): fact is string => fact !== null);
}

/** Counters core reports, by kind, on game-ui's shared badges: +1/+1 and
 * loyalty come in their own fields (core visible.rs), every other kind in
 * `counters`. A planeswalker's loyalty badge is its current loyalty (CR 306.5b). */
export function counters(object: VisibleObject): PlayBadge[] {
  const own = [
    { kind: { counter: 'plus_one_plus_one' as const }, count: object.plus_one_counters ?? '0' },
    { kind: { counter: 'loyalty' as const }, count: object.loyalty_counters ?? '0' },
  ];
  const dedicated = (counter: string) => own.some((o) => o.kind.counter === counter);
  return [...own, ...(object.counters ?? []).filter((counter) => !dedicated(counter.kind.counter))].filter((counter) => counter.count !== '0').map((counter) => {
    const kind = counter.kind;
    if (kind.counter === 'plus_one_plus_one') return counterBadge('p1p1', '+1/+1', counter.count);
    if (kind.counter === 'minus_one_minus_one') return counterBadge('m1m1', '−1/−1', counter.count);
    if (kind.counter === 'loyalty') return counterBadge('loyalty', 'Loyalty', counter.count);
    if (kind.counter === 'shield') return counterBadge('shield', 'Shield', counter.count);
    const name = counterName(kind);
    const label = name[0]!.toUpperCase() + name.slice(1);
    return counterBadge(kind.counter === 'named' ? kind.name : JSON.stringify(kind), label, counter.count);
  });
}

/** A Room permanent (CR 709.5): a split card on the battlefield with the Room subtype. */
const isRoom = (object: VisibleObject) => object.zone.zone === 'battlefield' && !object.face_down
  && object.faces?.layout === 'split' && !!object.characteristics?.subtypes.includes('Room');

/** A Room's doors, left then right, when core reports either locked: locked
 * is every half not in `designations.unlocked` (CR 709.5c); the names and
 * unlock costs are the printed halves'. */
export function roomDoors(object: VisibleObject, printed: Printings): readonly [PlayDoor, PlayDoor] | undefined {
  const halves = printed.cards.get(object.copied_oracle_id ?? object.oracle_id)?.faces;
  const unlocked = object.designations?.unlocked ?? [];
  if (!isRoom(object) || halves?.length !== 2 || unlocked.length === 2) return undefined;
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
    const t = tokenPrinting(object, printed.tokens);
    return { face: { name: object.token.name, image: t?.image_normal ? images(t.image_normal, object.zone.zone) : null,
      manaCost: null, typeLine: typeLine ?? t?.type_line ?? null, text: t?.oracle_text ?? keywordText(object.token.keywords), stats } };
  }
  const card = printed.cards.get(copied ?? object.oracle_id);
  const faces = object.faces ?? null;
  const active = faces ? (faces.active_face === 'back' ? faces.back_name : faces.front_name) : null;
  const named = card?.faces.filter((f) => object.names?.includes(f.name));
  const face = active !== null ? card?.faces.find((f) => f.name === active)
    : card?.faces.length === 1 ? card.faces[0] : named?.length === 1 ? named[0] : undefined;
  // CR 707.9b: colours a copy exception sets (eternalize, embalm) are not
  // the printing's: the face carries them as an indicator, as they are now.
  const set = object.copy_exceptions?.flatMap((e) => e.exception === 'colors' ? [e.colors] : [])[0];
  const recolored = set ? c?.colors ?? set : [];
  const shown = (f: Printed['faces'][number], own: boolean): PlayFace => ({
    // The host's token name is not the copied face's once it turns over or copies something else.
    name: f.name,
    image: f.image_url ? images(f.image_url, object.zone.zone) : null,
    // CR 707.9b: the face a copy shows is worded from its published
    // characteristics once exceptions change them, mana cost included.
    manaCost: object.copy_exceptions?.some((e) => e.exception === 'no_mana_cost') ? null : f.mana_cost ?? null,
    typeLine: own && typeLine && object.copy_exceptions?.length ? typeLine
      : f.type_line ? exceptedTypeLine(f.type_line, object.copy_exceptions) : own ? typeLine : null,
    text: f.oracle_text != null ? exceptedText(f.oracle_text, object.copy_exceptions) : null,
    stats: own ? stats : null,
    ...(own && recolored.length ? { colors: recolored } : {}),
  });
  const tokenText = object.token ? keywordText(object.token.keywords) : null;
  if (!face || !card) return { face: { name: active ?? object.token?.name ?? 'Unidentified card', image: null, manaCost: null, typeLine, text: tokenText, stats } };
  // Only a card core gives a face pair has another face to turn to; a copy
  // of one half of a split spell has only that half (CR 707.10).
  const at = card.faces.indexOf(face);
  if (!faces || card.faces.length < 2) return { face: shown(face, true) };
  const pair = facePair(card.faces.map((f, i) => shown(f, i === at)), at);
  // CR 702.102b: a fused split spell is both halves, on the stack too.
  const whole = faces.layout === 'split' && (faces.active_face === 'fused' || faces.active_face === null && object.zone.zone !== 'stack');
  if (!whole) return pair;
  if (isRoom(object)) {
    // A Room permanent has only its unlocked doors' names, costs and text (CR 709.5b), as core lists them.
    const doors = card.faces.filter((f) => object.names?.includes(f.name));
    const text = doors.flatMap((f) => f.oracle_text ? [exceptedText(f.oracle_text, object.copy_exceptions)] : []).join('\n') || null;
    const manaCost = pair.face.manaCost === null ? null : doors.flatMap((f) => f.mana_cost ? [f.mana_cost] : []).join(' // ') || null;
    return { ...pair, face: { ...pair.face, name: doors.map((f) => f.name).join(' // ') || 'Locked Room', manaCost, text } };
  }
  const name = card.faces.map((f) => f.name).join(' // ');
  if (faces.active_face !== 'fused') return { ...pair, face: { ...pair.face, name } };
  // Fused, it does both halves' text: each half's own lines, then the lines they share (the Fuse reminder) once.
  const rows = card.faces.map((f) => (f.oracle_text ?? '').split('\n').filter(Boolean));
  const shared = rows[0]!.filter((line) => rows.every((r) => r.includes(line)));
  const text = [...rows.flatMap((r) => r.filter((line) => !shared.includes(line))), ...shared].join('\n');
  // Both halves' printed costs side by side, each half's symbols kept apart (CR 709.4b), never summed.
  const manaCost = pair.face.manaCost === null ? null : card.faces.flatMap((f) => f.mana_cost ? [f.mana_cost] : []).join(' // ') || null;
  return { ...pair, face: { ...pair.face, name, manaCost, text: exceptedText(text, object.copy_exceptions) } };
}

type CopyExceptions = VisibleObject['copy_exceptions'];
const SUPERTYPES = new Set(['Legendary', 'Basic', 'Snow', 'World', 'Ongoing']);
const spelled = (word: string) => word[0]!.toUpperCase() + word.slice(1).replaceAll('_', ' ');

/** CR 707.9b: the copied card's type line as its copy exceptions change it:
 * supertypes removed, card types added before the others, subtypes added
 * after them. */
function exceptedTypeLine(line: string, exceptions: CopyExceptions): string {
  const [types = '', ...rest] = line.split(' — ');
  let words = types.split(' ');
  const subtypes = rest.join(' — ').split(' ').filter(Boolean);
  for (const e of exceptions ?? []) {
    if (e.exception === 'subtypes') subtypes.push(...e.add.filter((s) => !subtypes.includes(s)));
    if (e.exception !== 'types') continue;
    const removed = new Set((e.remove_supertypes ?? []).map(spelled));
    words = words.filter((w) => !removed.has(w));
    const added = (e.add ?? []).map(spelled).filter((w) => !words.includes(w));
    const at = words.findIndex((w) => !SUPERTYPES.has(w) && w !== 'Kindred');
    words.splice(at < 0 ? words.length : at, 0, ...added);
  }
  return [words.join(' '), ...(subtypes.length ? [subtypes.join(' ')] : [])].join(' — ');
}

/** CR 707.9a: the copied card's text and the keywords its exceptions add. */
function exceptedText(text: string, exceptions: CopyExceptions): string {
  const added = (exceptions ?? []).flatMap((e) => e.exception === 'keywords' ? e.keywords.map(spelled) : []);
  return added.length ? [text, ...added].filter(Boolean).join('\n') : text;
}
