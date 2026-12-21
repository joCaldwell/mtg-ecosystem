import type { Observation, PaidAction, SeatResume, VisibleTableEvent } from '@multiverse/game-server-sdk';
import { attachedKind, attackedShort, blockingBadge, citysBlessingBadge, commanderDamageBadge, commanderTaxMark, counterBadge, damageBadge, EXILED_FACE_DOWN, facePair, foretoldMark, handBadge, playerKeywordBadge, PREPARED, RING_BEARER, classLevelMark, temptationsBadge, withPlayerAttachments } from '@multiverse/game-ui/badges';
import type { PlayBadge, PlayCard, PlayEffect, PlayFace, PlayLane, PlayPile, PlaySeat, PlayStackInfo, PlayStackTarget, PlayTableModel, PlayZone } from '@multiverse/game-ui';
import type { PresentationArtifact } from '../../../generated/presentation.d.ts';
import { counterName } from './counter-name.ts';
import { byOther, liveEffects, protectionText, type EffectNames } from './live-effects.ts';
import { livePool } from './live-mana.ts';

/** A player's handle on the table: their seat, as PlaySeat.id. The decision
 * layer keeps a copy (decisions/table-choice.ts); a test pins them equal. */
export function seatHandle(player: number): string {
  return `seat:${player}`;
}

/** The permitted view a live table renders. */
export type View = Observation['view'];
type VisibleObject = View['objects'][number];
type ZoneName = VisibleObject['zone']['zone'];
type CostChoiceAction = NonNullable<NonNullable<View['stack'][number]['bound']>['action']>;
type Printed = Pick<PresentationArtifact['cards'][number], 'oracle_id' | 'faces'>;

/** A token printing the deck-builder's `/api/token-printings` returns:
 * Scryfall Related Card Objects of a card, resolved by printing id
 * (deck-builder `token-catalog.ts`). */
export interface TokenPrinting {
  readonly oracle_id: string;
  readonly name: string;
  readonly type_line: string;
  readonly oracle_text: string;
  readonly power: string | null;
  readonly toughness: string | null;
  readonly colors: string;
  readonly keywords?: readonly string[];
  readonly image_normal: string | null;
}
/** Each creator card's token printings, by its oracle id. */
export type TokenPrintings = ReadonlyMap<string, readonly TokenPrinting[]>;
const NO_TOKENS: TokenPrintings = new Map();
interface Printings {
  readonly cards: ReadonlyMap<string, Printed>;
  readonly tokens: TokenPrintings;
}

export function printedCards(metadata: PresentationArtifact | null, tokens: TokenPrintings = NO_TOKENS): Printings {
  return { cards: new Map(metadata?.cards.map((card) => [card.oracle_id, card])), tokens };
}

/** Printed faces without a current object, using the private-zone image rule. */
export function printedFaces(printed: Printings, images: CardImages, oracle: string): PlayFace[] {
  return (printed.cards.get(oracle)?.faces ?? []).map((f): PlayFace => ({
    name: f.name, image: f.image_url ? images(f.image_url, 'hand') : null,
    manaCost: f.mana_cost ?? null, typeLine: f.type_line ?? null, text: f.oracle_text ?? null, stats: null,
  }));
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

const keywordKey = (keywords: readonly string[]) => keywords.map((k) => k.toLowerCase().replaceAll('_', ' ')).sort().join(',');

const subtypeName = (t: TokenPrinting) => t.type_line.endsWith(` — ${t.name}`);
/** A creator's token printings by the token's name: TokenRecipe::token_name
 * keeps explicit names or joins the subtypes and "Token". */
const namedPrintings = (related: readonly TokenPrinting[], name: string) =>
  related.filter((t) => t.name === name || (subtypeName(t) && `${t.name} Token` === name));

/** A unique exact printing survives changes to live characteristics. */
function tokenPrinting(object: VisibleObject, tokens: TokenPrintings): TokenPrinting | undefined {
  const { token, characteristics: c } = object;
  if (!token?.creator_oracle_id) return;
  const related = tokens.get(token.creator_oracle_id);
  if (!related) return;
  let candidates = namedPrintings(related, token.name);
  if (candidates.length === 1) return candidates[0];

  // Some printings predate a subtype addition ("Wurm" for "Phyrexian
  // Wurm Token"). Only consider whole trailing subtypes of a derived name.
  if (!c || !token.keywords.length) return;
  const subtypes = c.subtypes ?? [];
  if (!candidates.length && token.name === `${subtypes.join(' ')} Token`) {
    const names = subtypes.slice(1).map((_, i) => subtypes.slice(i + 1).join(' '));
    candidates = related.filter((t) => subtypeName(t) && names.includes(t.name));
  }
  // Only recipe keywords can break a tie. When all printings share the
  // same stats and colours, counters and continuous effects must not hide
  // the art. Otherwise require corroboration from the visible object.
  if (candidates.some((t) => !t.keywords)) return;
  const key = keywordKey(token.keywords);
  const matches = candidates.filter((t) => keywordKey(t.keywords!) === key);
  const t = matches[0];
  if (!t || matches.length !== 1) return;
  if (candidates.length > 1 && candidates.every((other) => other.type_line === t.type_line
      && other.power === t.power && other.toughness === t.toughness && other.colors === t.colors)) return t;
  if (t.power === c.power && t.toughness === c.toughness && [...t.colors].sort().join('') === [...c.colors].sort().join('')) return t;
}

/** Standalone inspection has no product session or image route. */
export type CardImages = (url: string, zone: ZoneName) => string | null;
export const textOnlyImages: CardImages = () => null;
const UUID = '[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}';
const SCRYFALL_IMAGE = new RegExp(`^https://cards\\.scryfall\\.io/(?:normal|small|large)/(front|back)/([a-f0-9])/([a-f0-9])/(${UUID})\\.jpg\\?(\\d{1,12})$`);
const PRIVATE_GRID = new RegExp(`^/api/card-images/private/grid/(?:front|back)/${UUID}@\\d{1,12}$`);
// A same-origin, root-relative path: `/segment/segment`. Absolute URLs,
// protocol-relative `//host` and `/\host` (browsers read both as a host),
// queries, fragments and dot segments are refused.
const OWN_ORIGIN_ROUTE = /^(?:\/(?!\.{1,2}(?:\/|$))[A-Za-z0-9._~-]+)+$/;
export const isOwnOriginRoute = (route: string): boolean => OWN_ORIGIN_ROUTE.test(route);
/** A routed face's art crop: the image store keeps one beside every grid image. */
export const artOf = (image: string | null | undefined): string | null =>
  image && PRIVATE_GRID.test(image) ? image.replace('/private/grid/', '/private/art/') : null;
/** Every zone, log, effect and stack source shares the private namespace.
 * Native artifacts carry source facts, product token printings are already routed. */
export function ownOriginImages(route: string): CardImages {
  if (route !== '/api/card-images') return textOnlyImages;
  return url => {
    if (PRIVATE_GRID.test(url)) return url;
    const m = SCRYFALL_IMAGE.exec(url);
    if (!m || m[4]![0] !== m[2] || m[4]![1] !== m[3]) return null;
    return route + '/private/grid/' + m[1] + '/' + m[4] + '@' + m[5];
  };
}

/** Each other player's colour on the table, by player: the seats in view
 * order after the viewer's, five colours round. */
export function seatTones(view: Pick<View, 'players' | 'viewer'>): ReadonlyMap<number, number> {
  return new Map(view.players.filter((player) => player.player !== view.viewer).map((player, i) => [player.player, (i % 5) + 1]));
}

const ENTERED = 'Entered this turn';

/** The permitted observation on the shared table, as this viewer sees it.
 * Core owns visibility, characteristics, combat and every legal choice; this
 * only places what it supplies. Seats are `seat:N`; cards are core handles. */
/** The live table plus the public piles behind each pile chip. */
export interface LiveTableModel extends PlayTableModel {
  /** Every card in a graveyard or exile pile, by pile id, newest first where
   * core gives an order (graveyards); exile comes in core's handle order.
   * A moved card gets a newly issued handle (CR 400.7), so the exile pile
   * shows its last-issued card face up, as the playtester's does. */
  readonly pileCards: ReadonlyMap<string, readonly PlayCard[]>;
  /** Every visible object's card by handle off the stack, wherever it is: a
   * decision option naming a card in a pile or a library still has its name
   * and art. A spell's object finds its stack card through `stackAliases`. */
  readonly objects: ReadonlyMap<string, PlayCard>;
}

export function livePlayModel(read: SeatResume, metadata: PresentationArtifact | null, images: CardImages = textOnlyImages, tokens: TokenPrintings = NO_TOKENS): LiveTableModel | null {
  if (read.state.status !== 'available') return null;
  if (metadata && metadata.catalog_sha256 !== read.catalog_sha256) throw new Error('Presentation catalog mismatch');
  const { view } = read.state.observation;
  const printed = printedCards(metadata, tokens);
  const others = view.players.filter((player) => player.player !== view.viewer);
  const tones = seatTones(view);
  // The band after the viewer's chip: the engine's live turn order from the
  // viewer on, then seats that have left the game, which stay as pills.
  const live = view.live_turn_order, at = live.indexOf(view.viewer);
  const turns = at < 0 ? live : [...live.slice(at + 1), ...live.slice(0, at)];
  const rank = (player: number) => { const i = turns.indexOf(player); return i < 0 ? turns.length : i; };
  const ordered = others.map((player, i) => ({ player, i })).sort((a, b) => rank(a.player.player) - rank(b.player.player) || a.i - b.i)
    .map(({ player }) => player);
  const name = (player: number) => player === view.viewer ? 'You' : `Seat ${player + 1}`;
  // Each player's commanders by their printed front face; the wire names no player.
  const commanderName = (c: View['commanders'][number]) => printed.cards.get(c.oracle_id)?.faces[0]?.name;
  const commander = (player: number) => {
    const names = view.commanders.filter((c) => c.history.owner === player).map(commanderName).filter((n): n is string => Boolean(n));
    return names.length ? { commander: names.join(' & ') } : {};
  };
  // Commander damage on a player, each commander on its own (CR 903.10a): the
  // viewer's always show on other players; any other once it has dealt some.
  const damage = (player: number): PlayBadge[] => view.commanders.flatMap((c) => {
    const value = c.history.combat_damage[String(player)] ?? '0';
    if (c.history.owner === player || (value === '0' && c.history.owner !== view.viewer)) return [];
    return [commanderDamageBadge(`damage:${c.history.owner}:${c.oracle_id}`, commanderName(c) ?? 'Commander', value)];
  });
  // A commander card, by Oracle identity and owner (CR 903.3), in any zone.
  const commanderOf = (object: VisibleObject) => object.token || object.copied_oracle_id ? undefined
    : view.commanders.find((c) => c.oracle_id === object.oracle_id && c.history.owner === object.owner);
  const byHandle = new Map(view.objects.map((object) => [object.handle, object]));
  // CR 607.2a, 406.3: follow only links in this view. Even if the viewer
  // can inspect a face-down card, its link shows the same back as the pile.
  const exiles = new Map<string, string[]>();
  for (const object of view.objects) if (object.exiled_by && byHandle.has(object.exiled_by)) {
    const names = exiles.get(object.exiled_by) ?? [];
    names.push(faceOf(object, printed, images).name);
    exiles.set(object.exiled_by, names);
  }
  const unlistedGraveyard = new Set(view.objects.filter((object) => object.zone.zone === 'graveyard').map((object) => object.handle));
  const graveyardJoinError = 'Graveyard handles do not match the visible objects in their owners’ piles';
  const graveyards = new Map(view.players.map((player) => [
    player.player,
    player.graveyard.map((handle) => {
      const object = byHandle.get(handle);
      if (!object || object.zone.zone !== 'graveyard' || object.zone.owner !== player.player || !unlistedGraveyard.delete(handle)) {
        throw new Error(graveyardJoinError);
      }
      return object;
    }),
  ]));
  if (unlistedGraveyard.size > 0) throw new Error(graveyardJoinError);
  const attacks = new Map(view.combat.map((attack) => [attack.attacker, attack]));
  // Each blocker by the attackers it blocks (CR 509.1).
  const blocking = new Map<string, string[]>();
  for (const attack of view.combat) for (const blocker of attack.blockers) blocking.set(blocker, [...blocking.get(blocker) ?? [], attack.attacker]);
  // A planeswalker attacked is named; once it has left, core drops it and
  // the creature attacks nothing (CR 506.4).
  const walkerShort = (attack: View['combat'][number]) => attack.defender_removed || !attack.planeswalker ? undefined
    : attackedShort(faceOf(byHandle.get(attack.planeswalker), printed, images).typeLine);
  const attackShort = (attack: View['combat'][number]) => attack.defender_removed ? 'none'
    : walkerShort(attack) ?? (attack.defender === view.viewer ? 'You' : attack.defender + 1);
  const attackLabel = (attack: View['combat'][number]) => attack.defender_removed ? `Attacking ${name(attack.defender)}'s planeswalker, which has left`
    : attack.planeswalker ? `Attacking ${faceOf(byHandle.get(attack.planeswalker), printed, images).name} (${name(attack.defender)})`
      : `Attacking ${name(attack.defender)}`;
  const card = (object: VisibleObject): PlayCard => {
    const attack = attacks.get(object.handle);
    const tone = attack ? tones.get(attack.defender) ?? 0 : 0;
    const attached = (object.attachments ?? []).map((handle) => byHandle.get(handle)).filter((o): o is VisibleObject => !!o && o.zone.zone === 'battlefield');
    const c = object.characteristics;
    const faces = object.faces;
    const commander = commanderOf(object);
    const tax = commander && object.zone.zone !== 'stack' ? commanderTaxMark(commander.next_tax) : null;
    // A foretold card may be cast from the turn after (CR 702.143a); every seat sees the mark.
    const foretold = object.exile_permission?.designation === 'foretold' ? object.exile_permission.after_turn ?? null : null;
    const exiler = object.exiled_by ? byHandle.get(object.exiled_by) : undefined;
    const linked = exiles.get(object.handle);
    const goaders = object.designations?.goaders.map(name) ?? [];
    const shown = facesOf(object, printed, images);
    // The current types, only where they differ from the face's type line
    // (less its supertypes, of which only a lost Legendary is said). Art prints
    // the copied card's own line, without what a copy's exceptions changed.
    const types = c && (object.zone.zone === 'battlefield' || object.zone.zone === 'stack')
      ? `${cardTypes(c).join(' ')}${c.subtypes.length ? ` — ${c.subtypes.join(' ')}` : ''}` : null;
    const line = shown.face.image && object.copy_exceptions?.length ? faceOf({ ...object, copy_exceptions: [] }, printed, images).typeLine : shown.face.typeLine;
    const unlegendary = !c?.legendary && /\bLegendary\b/.test(line ?? '');
    const now = types && (unlegendary || types.toLowerCase() !== line?.replace(/\b(Legendary|Basic|Snow|World) /g, '').toLowerCase())
      ? `Now: ${unlegendary ? 'nonlegendary ' : ''}${types}` : null;
    const level = object.designations?.class_level ?? null;
    // Another seat's card this seat controls, as core says (CR 108.3).
    const owned = object.zone.zone === 'battlefield' && object.owner !== object.controller;
    const lostQualities = object.keyword_changes?.lost_qualities ?? [];
    const facts = [
      object.designations?.monstrous ? 'Monstrous' : null,
      object.designations?.ring_bearer ? RING_BEARER.label : null,
      goaders.length ? `Goaded by ${goaders.join(', ')}` : null,
      commander ? 'Commander' : null,
      owned ? `Owned by ${object.owner === view.viewer ? 'you' : name(object.owner)}` : null,
      faces?.active_face === 'back' ? `Active face: Back, ${faces.back_name}` : null,
      object.exile_permission?.designation === 'adventure' ? 'On an adventure' : null,
      exiler ? `Exiled by ${faceOf(exiler, printed, images).name}` : null,
      linked ? `Exiled: ${linked.join(', ')}` : null,
      // CR 707.9a: show the engine's quote. A retained printed activation has only its source.
      ...(object.gained_abilities ?? []).map(({ oracle_id, face, location, text }) => {
        if (location.kind === 'exception') return text ?? 'Gained an ability';
        const source = printed.cards.get(oracle_id)?.faces.find((f) => f.face_index === (face === 'back' ? 1 : 0));
        return source ? `Gained an activated ability from ${source.name}` : 'Gained an activated ability';
      }),
      now,
      c?.all_creature_types ? 'All creature types' : null,
      object.attached_to ? `Attached to ${faceOf(byHandle.get(object.attached_to), printed, images).name}` : null,
      object.attached_player != null ? `Attached to ${name(object.attached_player)}` : null,
      attack?.blocked ? `Blocked${attack.blockers.length ? ` by ${attack.blockers.map((h) => faceOf(byHandle.get(h), printed, images).name).join(', ')}` : ''}` : null,
      object.phased_out ? 'Phased out' : null,
      ...objectState(object, name),
      object.loyalty_used_this_turn ? 'Loyalty ability used this turn' : null,
      object.entered_this_turn ? ENTERED : null,
    ].filter((fact): fact is string => fact !== null);
    const stats = c && c.power !== null && c.toughness !== null ? `${c.power}/${c.toughness}` : null;
    // Identical permanents group as in the playtester (game-ui groupCards,
    // tappedParts): every visible field but the handle, tapping and summoning
    // sickness must match, and anything attached or face down stays on its
    // own. A ready copy the engine offers (attack, {T} ability) still parts
    // through game-ui candidateSplit.
    const { handle: _, tapped: _t, mana_ability_used: _m, entered_this_turn: _e, attack_ready: _a, zone: _z, ...rest } = object;
    // A basic land moves optimistically from hand before its new handle
    // arrives. Its type line is already in rest.characteristics, even in hand.
    const previewLand = object.zone.zone === 'hand' && c?.basic && c.kind === 'land';
    const stackKey = (object.zone.zone === 'battlefield' || previewLand) && !object.attached_to && object.attached_player == null && !attached.length && !object.face_down
      ? JSON.stringify([rest, attack ? attackLabel(attack) : null, blocking.get(object.handle) ?? null, facts.filter((fact) => fact !== ENTERED && fact !== now)]) : null;
    return {
      id: object.handle,
      ...(stackKey ? { stackKey } : {}),
      ...shown,
      ...(object.zone.zone === 'battlefield' ? { tapped: object.tapped } : {}),
      ...(object.token ? { token: true } : {}),
      ...(object.face_down ? { faceDown: true } : {}),
      ...(object.phased_out ? { phasedOut: true } : {}),
      counters: counters(object),
      marks: [
        ...(object.designations?.monstrous ? [{ key: 'monstrous', short: 'Monstrous', label: 'Monstrous' }] : []),
        ...(object.designations?.ring_bearer ? [RING_BEARER] : []),
        // CR 717.2b: absent is level 1, which the printed card already shows.
        ...(level !== null ? [classLevelMark(level)] : []),
        ...(object.designations?.prepared ? [PREPARED] : []),
        ...(goaders.length ? [{ key: 'goaded', short: 'Goaded', label: `Goaded by ${goaders.join(', ')}` }] : []),
        ...(foretold !== null ? [foretoldMark(foretold, view.turn.number > foretold)] : []),
        ...(object.marked_damage !== '0' ? [damageBadge(object.marked_damage)] : []),
        // Keywords core says it lost (CR 613.1f), struck through over its printed face.
        ...(object.keyword_changes?.lost ?? []).map((keyword) => lostKeywordMark(keyword)),
        // Protection qualities core says it lost (CR 702.16a), as one struck mark.
        ...(lostQualities.length ? [{ key: 'lost:protection', short: 'Protection', label: `Lost ${protectionText(lostQualities)}`, struck: true }] : []),
        ...(blocking.has(object.handle) ? [blockingBadge(blocking.get(object.handle)!.map((h) => faceOf(byHandle.get(h), printed, images).name))] : []),
        ...(tax ? [tax] : []),
      ],
      ...(stats && object.zone.zone === 'battlefield' ? { liveStats: stats } : {}),
      ...(facts.length ? { facts } : {}), ...(object.granted_abilities?.length ? { rules: grantLines(object) ?? [] } : {}),
      ...(now && shown.face.image && object.copy_exceptions?.length ? { imageFact: now } : {}),
      seat: seatHandle(object.controller),
      ...(owned ? { owner: { seat: seatHandle(object.owner), tone: object.owner === view.viewer ? 0 : tones.get(object.owner) ?? 0 } } : {}),
      ...(attached.length ? { attachments: attached.map(card) } : {}),
      ...(attack ? { attack: { seat: seatHandle(attack.defender), short: `→ ${attackShort(attack)}`,
        label: attackLabel(attack), tone, ...walkerShort(attack) ? { planeswalker: true } : {} } } : {}),
      ...(object.attached_player != null ? { enchanting: { seat: seatHandle(object.attached_player),
        short: object.attached_player === view.viewer ? 'You' : String(object.attached_player + 1),
        label: `Attached to ${name(object.attached_player)}`, tone: tones.get(object.attached_player) ?? 0, ...attachedKind(object.characteristics?.subtypes ?? []) } } : {}),
    };
  };
  const field = view.objects.filter((object) => object.zone.zone === 'battlefield' && !object.attached_to);
  const lanes = (controller: number): PlayLane[][] => {
    const mine = field.filter((object) => object.controller === controller);
    const kind = (object: VisibleObject) => object.characteristics?.kind;
    const creature = (object: VisibleObject) => kind(object) === 'creature' || !!object.characteristics?.additional_types?.includes('creature');
    return [
      [{ id: 'creatures', label: 'Creatures', cards: mine.filter(creature).map(card) }],
      [{ id: 'permanents', label: 'Other permanents', cards: mine.filter((o) => !creature(o) && kind(o) !== 'land').map(card) }],
      [{ id: 'lands', label: 'Lands', cards: mine.filter((o) => !creature(o) && kind(o) === 'land').map(card) }],
    ];
  };
  const inZone = (zone: ZoneName, owner: number) => view.objects.filter((object) => object.zone.zone === zone && object.owner === owner);
  const zone = (id: string, label: string, objects: readonly VisibleObject[]): PlayZone => ({ id, label, cards: objects.map(card) });
  const command = (id: string, owner: number): PlayZone => {
    const emblems = (view.emblems ?? []).filter((e) => e.owner === owner).map((e, index) => ({
      id: `emblem:${owner}:${index}`, name: e.name ?? printed.cards.get(e.creator)?.faces[0]?.name ?? 'Unknown creator', text: e.abilities.join('\n'),
    }));
    return { ...zone(id, 'Command', inZone('command', owner)), ...(emblems.length ? { emblems } : {}) };
  };
  const viewer = view.players.find((player) => player.player === view.viewer);
  const badges = (player: View['players'][number]): PlayBadge[] => [
    ...(player.poison_counters && player.poison_counters !== '0' ? [{ key: 'poison', short: 'Poison', label: 'Poison counters', value: player.poison_counters, icon: 'poison' as const, tone: 'bad' as const }] : []),
    ...(player.energy_counters && player.energy_counters !== '0' ? [{ key: 'energy', short: 'Energy', label: 'Energy counters', value: player.energy_counters, icon: 'energy' as const }] : []),
    ...(player.temptations && player.temptations !== '0' ? [temptationsBadge(player.temptations)] : []),
    handBadge(player.hand_count),
  ];
  const designations = (player: View['players'][number]) => [
    ...(player.monarch ? [{ key: 'monarch', short: 'Monarch', label: 'The monarch', icon: 'monarch' as const, active: true }] : []),
    ...(player.citys_blessing ? [citysBlessingBadge(true)] : []),
  ];
  // A seat that left the game, the viewer's own included, shrinks to a pill.
  const out = (player: View['players'][number]) => player.status === 'left'
    ? { out: { label: `${name(player.player)} left the game`, short: `${player.player === view.viewer ? 'You' : `Seat ${player.player + 1}`}, out` } } : {};
  const seats: PlaySeat[] = ordered.map((player, i) => {
    const rows = lanes(player.player);
    return {
      id: seatHandle(player.player), name: name(player.player), ...commander(player.player), life: player.life, counters: badges(player), damage: damage(player.player),
      keywords: player.keywords?.map(playerKeywordBadge) ?? [],
      designations: designations(player), cards: rows.flat().flatMap((lane) => lane.cards), battlefield: rows,
      // A command zone is public (CR 408.2): shown in the rail with this seat's board.
      zones: [{ ...command(`command:${seatHandle(player.player)}`, player.player), seat: seatHandle(player.player) }],
      tone: tones.get(player.player)!, active: view.active === player.player, ...(i < 5 ? { hint: String(i + 1) } : {}),
      attackers: view.combat.filter((attack) => attack.defender === player.player).length,
      // Cards in another player's hand the view shows, such as one revealed while its ability is on the stack.
      ...(player.player !== view.viewer && inZone('hand', player.player).length ? { revealed: inZone('hand', player.player).map(card) } : {}),
      ...out(player),
    };
  });
  const named = (handle: string) => faceOf(byHandle.get(handle), printed, images).name;
  // A stack target as its stack card names it.
  const stackName = (handle: string) => {
    const entry = view.stack.find((e) => e.handle === handle);
    if (!entry) return 'A stack entry';
    if (entry.spell) return named(entry.spell);
    const label = triggerLabel(entry);
    if (label) return label;
    const source = sourceFace(entry, byHandle, printed, images);
    const kind = entry.ability ? 'ability' : 'trigger';
    return source ? `${source.name}: ${kind}` : entry.ability ? 'An ability' : 'A trigger';
  };
  // A present illegal target keeps its handle, seat and name.
  type Target = View['stack'][number]['targets'][number];
  const targetInfo = (t: Target, label: string): PlayStackTarget => ({
    label: t.current && t.legal === false ? `${label} (illegal)` : label,
    ...(t.legal == null ? {} : { legal: t.legal }),
    ...(!t.current ? { gone: true } : {}),
  });
  const objectTarget = (t: Target): PlayStackTarget => {
    if (!t.current) return targetInfo(t, 'a target that is gone');
    const object = byHandle.get(t.current);
    // A card in a graveyard or exile pile: the arrow can end on its owner's pile.
    const zone = object?.zone.zone;
    const pile = object && (zone === 'graveyard' || zone === 'exile') ? `${object.owner === view.viewer ? '' : `${seatHandle(object.owner)}:`}${zone}` : null;
    return { ...targetInfo(t, named(t.current)), card: t.current, ...(object ? { seat: seatHandle(object.controller) } : {}), ...(pile ? { pile } : {}) };
  };
  const playerTarget = (player: number): PlayStackTarget => ({ label: name(player), seat: seatHandle(player) });
  // CR 601.2d: a divided amount's shares follow the targets in order.
  const targetsOf = (entry: View['stack'][number]): PlayStackTarget[] => [
    ...entry.targets.map(objectTarget),
    ...(entry.player_targets ?? []).map(playerTarget),
    ...(entry.stack_targets ?? []).map((t) => t.current ? { ...targetInfo(t, stackName(t.current)), stack: t.current } : targetInfo(t, 'a stack target that is gone')),
    ...(entry.entity_targets ?? []).map((t) => t.entity === 'player' ? playerTarget(t.player) : objectTarget(t.object)),
  ].map((target, i) => entry.divided?.[i] ? { ...target, share: entry.divided[i] } : target);
  const stackInfo = (entry: View['stack'][number]): Omit<PlayStackInfo, 'lines' | 'run'> => ({
    ability: !entry.spell, tone: entry.controller === view.viewer ? 0 : tones.get(entry.controller) ?? 1, controller: name(entry.controller),
    targets: targetsOf(entry), casting: announcing(entry), copy: Boolean(entry.copy),
    source: entry.ability?.source.current ?? entry.triggered?.source?.current ?? null,
  });
  const stack: PlayZone = { id: 'stack', label: 'Stack', cards: view.stack.map((entry, index) => stackCard(entry, index, read.next, byHandle, printed, images, card, stackInfo(entry), name,
    (handle) => byHandle.get(view.stack.find((e) => e.handle === handle)?.spell ?? ''))) };
  // Core supplies each graveyard bottom to top. Graveyards and exile are public (CR 404.2, 406.3): every seat's piles.
  const pileCards = new Map<string, readonly PlayCard[]>();
  // A library card is shown only where core says this viewer knows it (a
  // public tuck or reveal, or this seat's look); nothing else is inferred.
  const knownAt = (owner: number, position: number): PlayCard | null => {
    const row = view.known_library_positions?.find((known) => known.library_owner === owner && known.position === position);
    // The top core sends as an object (one this seat may cast, as with
    // Mystic Forge) is that object, so it acts like any card; never a guess
    // among copies.
    const tops = row && position === 1 ? inZone('library', owner).filter((o) => o.oracle_id === row.oracle_id) : [];
    if (tops.length === 1) return card(tops[0]!);
    const face = row ? printed.cards.get(row.oracle_id)?.faces[0] : undefined;
    return face ? { id: `known:${owner}:${position}`, face: { name: face.name, image: face.image_url ? images(face.image_url, 'library') : null,
      manaCost: face.mana_cost ?? null, typeLine: face.type_line ?? null, text: face.oracle_text ?? null, stats: null } } : null;
  };
  const pilesOf = (player: View['players'][number], prefix: string, seat?: string): PlayPile[] => {
    const yard = graveyards.get(player.player) ?? [];
    const exiled = inZone('exile', player.player);
    const top = yard.at(-1), known = knownAt(player.player, 1);
    // Core lists handles in lexical decimal order (o10 before o9); a viewer's
    // handles share one prefix, so the longest, then greatest, was issued last.
    const newest = exiled.reduce<VisibleObject | undefined>((a, o) => !a || o.handle.length > a.handle.length
      || (o.handle.length === a.handle.length && o.handle > a.handle) ? o : a, undefined);
    // A library with any known card opens in library order, top first: the
    // known cards face up where they lie, the rest backs.
    if (view.known_library_positions?.some((row) => row.library_owner === player.player)) {
      pileCards.set(`${prefix}library`, Array.from({ length: player.library_count }, (_, i) =>
        knownAt(player.player, i + 1) ?? { id: `library:${player.player}:${i + 1}`, face: { name: '' }, faceDown: true }));
    }
    pileCards.set(`${prefix}graveyard`, yard.map(card).reverse());
    pileCards.set(`${prefix}exile`, exiled.map(card));
    const own = seat ? { seat } : {};
    return [
      { id: `${prefix}library`, label: 'Library', count: player.library_count, ...(known ? { top: known, revealed: true } : {}),
        ...(known && byHandle.has(known.id) ? { ids: [known.id] } : {}), ...own },
      { id: `${prefix}graveyard`, label: 'Graveyard', count: yard.length, top: top ? card(top) : null, ids: yard.map((o) => o.handle), ...own },
      { id: `${prefix}exile`, label: 'Exile', count: exiled.length, top: newest ? card(newest) : null, ids: exiled.map((o) => o.handle), ...own },
    ];
  };
  const aliases = stackAliases(view);
  const names: EffectNames = {
    viewer: view.viewer, turn: view.turn.number, active: view.active, players: view.players.flatMap((p) => p.status === 'left' ? [] : [p.player]), player: name,
    object: (handle) => byHandle.has(handle) ? named(handle) : null,
    zone: (handle) => byHandle.get(handle)?.zone.zone ?? null,
    hidden: (handle) => { const object = byHandle.get(handle); return !object || object.face_down === true || !object.oracle_id; },
    qualities: (handle) => {
      const object = byHandle.get(handle);
      return object?.zone.zone === 'battlefield' && !object.phased_out && !object.face_down ? object.protection_qualities ?? [] : null;
    },
    keywords: (handle) => {
      const object = byHandle.get(handle);
      return object?.zone.zone === 'battlefield' && !object.phased_out ? object.keywords ?? [] : null;
    },
    oracle: (oracleId) => printed.cards.get(oracleId)?.faces.map((f) => f.name).join(' // ') ?? null,
    source: (origin) => {
      const object = origin.source.current ? byHandle.get(origin.source.current) : undefined;
      const print = origin.oracle_id ? printed.cards.get(origin.oracle_id) : undefined;
      const single = print?.faces.length === 1 ? print.faces[0] : undefined;
      const face = object && !namedApart(object, origin.oracle_id) ? faceOf(object, printed, images) : null;
      // Public zones only: the table or a pile lights it.
      const shown = object && ['battlefield', 'stack', 'graveyard', 'exile', 'command'].includes(object.zone.zone);
      return {
        name: face?.name ?? print?.faces.map((f) => f.name).join(' // ') ?? 'Unidentified card',
        image: face ? face.image ?? null : single?.image_url ? images(single.image_url, 'hand') : null,
        ...(shown ? { id: aliases.get(object.handle) ?? object.handle } : {}),
      };
    },
    card: (handle) => aliases.get(handle) ?? handle,
  };
  // Each permanent's printed static lines (CR 604.1), listed after the
  // effects in force; a row never claims its condition holds.
  const statics: PlayEffect[] = view.objects.flatMap((object) => (object.statics ?? []).map((line) => {
    const face = faceOf(object, printed, images);
    return { id: `${object.handle}:static:${line.index}`, text: line.text, ends: 'ongoing' as const, endsLabel: 'Static abilities', duration: 'printed',
      by: byOther(object.controller, names),
      source: { name: face.name, image: face.image ?? null, id: aliases.get(object.handle) ?? object.handle } };
  }));
  const effects = [...liveEffects(view.effects ?? [], names), ...statics];
  return withPlayerAttachments({
    player: {
      id: seatHandle(view.viewer), name: name(view.viewer), ...commander(view.viewer), life: viewer?.life ?? '0', counters: viewer ? badges(viewer) : [],
      keywords: viewer?.keywords?.map(playerKeywordBadge) ?? [],
      designations: viewer ? designations(viewer) : [], zones: [command('command', view.viewer)], damage: damage(view.viewer),
      attackers: view.combat.filter((attack) => attack.defender === view.viewer).length, active: view.active === view.viewer, hint: '0',
      ...(viewer ? { pool: livePool(viewer, names), ...out(viewer) } : {}),
    },
    // Pools are public (CR 106.4): each seat's chip shows what it holds.
    opponents: seats.map((seat, i) => ({ ...seat, pool: livePool(ordered[i]!, names), piles: pilesOf(ordered[i]!, `${seat.id}:`, seat.id) })),
    battlefield: lanes(view.viewer),
    hand: zone('hand', 'Hand', inZone('hand', view.viewer)),
    piles: viewer ? pilesOf(viewer, '') : [],
    pileCards,
    objects: new Map(view.objects.filter((object) => object.zone.zone !== 'stack').map((object) => [object.handle, card(object)])),
    stack,
    passed: (view.passed ?? []).map(seatHandle),
    // The whole mulligan process (CR 103.5) and opening-hand actions (CR
    // 103.6) keep the opening layout, so answering or waiting on another
    // seat never shows the table between two opening choices.
    ...(view.setup ? { handReveal: 'full' as const } : {}),
    ...(effects.length ? { effects } : {}),
  });
}

const words = (value: string) => value[0]!.toUpperCase() + value.slice(1).replaceAll('_', ' ');
/** A keyword core says a permanent lost, as a struck mark on the card. */
function lostKeywordMark(keyword: string): PlayBadge {
  const name = words(keyword);
  return { key: `lost:${keyword}`, short: name, label: `Lost ${name.toLowerCase()}`, struck: true };
}
/** Keyword abilities as rules text: "Flying, first strike". */
export const keywordText = (keywords: readonly string[]) => keywords.length ? words(keywords.map((k) => k.replaceAll('_', ' ')).join(', ')) : null;
/** Card types in the order type lines print them: "Artifact Creature". */
const TYPE_ORDER = ['kindred', 'enchantment', 'artifact', 'land', 'creature', 'planeswalker', 'instant', 'sorcery'];
const cardTypes = (c: NonNullable<VisibleObject['characteristics']>) =>
  [c.kind, ...(c.additional_types ?? [])].sort((a, b) => TYPE_ORDER.indexOf(a) - TYPE_ORDER.indexOf(b));
export const COLOR_WORDS: Record<string, string> = { W: 'White', U: 'Blue', B: 'Black', R: 'Red', G: 'Green', C: 'Colorless' };
const RESTRICTION_WORDS: Record<string, string> = {
  cant_attack: "Can't attack", cant_block: "Can't block", cant_be_blocked: "Can't be blocked", cant_attack_or_block: "Can't attack or block",
};

/** Core's lines for the abilities an object was granted (CR 113.10a); null
 * while any lacks one. Identical lines (two grantors of one name) show once, counted. */
function grantLines({ granted_abilities: grants = [] }: VisibleObject): string[] | null {
  const said = new Map<string, number>();
  for (const { text } of grants) { if (!text) return null; said.set(text, (said.get(text) ?? 0) + 1); }
  return [...said].map(([text, n]) => n > 1 ? `${text} (×${n})` : text);
}

/** What core states about a permanent now and its printed card cannot show:
 * gained keywords and protections (CR 613.1f, 707.2; lost ones are struck marks), granted
 * abilities (CR 113.10a), combat restrictions, an activation ban and a choice made as it entered. */
function objectState(object: VisibleObject, name: (player: number) => string): string[] {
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
function counters(object: VisibleObject): PlayBadge[] {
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
    // characteristics are the face-down 2/2's, so the real face shows only
    // printed facts; in exile it has none (CR 406.3a).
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

/** A printed card a decision source names by `oracle_id` alone. */
export interface PrintedSource {
  readonly oracle_id: string;
  readonly name: string;
  readonly image: string | null;
}

/** Single-face printed cards from producer metadata, for a decision source
 * the viewer is permitted by `oracle_id` without an object handle. A
 * multi-face card is left out: which face applies is unknown without its
 * object. With no object the zone is unknown too, so the image follows the
 * private-zone rule. */
export function printedSources(metadata: PresentationArtifact | null, images: CardImages = textOnlyImages, zone: ZoneName = 'hand'): ReadonlyMap<string, PrintedSource> {
  return new Map((metadata?.cards ?? []).flatMap((card) => {
    const face = card.faces.length === 1 ? card.faces[0] : undefined;
    return face ? [[card.oracle_id, { oracle_id: card.oracle_id, name: face.name, image: face.image_url ? images(face.image_url, zone) : null }] as const] : [];
  }));
}

/** A decision option's image. An object the table shows keeps its own
 * face's image decision, even none (face-down, token, private zone); the
 * printed card stands in only when no object resolves. */
export function decisionImage(card: Pick<PlayCard, 'face'> | undefined, printed: Pick<PlayFace, 'image'> | null | undefined): string | null {
  return card ? card.face.image ?? null : printed?.image ?? null;
}

/** The table card that stands for an object on the stack: a spell's object
 * handle maps to its stack entry's card when the entry has its own handle,
 * so a decision naming the spell's object (an X announcement's source)
 * finds the card the table shows. */
export function stackAliases(view: Pick<View, 'stack'>): ReadonlyMap<string, string> {
  return new Map(view.stack.flatMap((entry) => entry.handle && entry.spell && entry.handle !== entry.spell ? [[entry.spell, entry.handle] as const] : []));
}

function triggerLabel(entry: View['stack'][number]) {
  const ability = entry.triggered?.ability;
  if (ability?.origin === 'emblem') return `Emblem — ${ability.label}`;
  return ability?.origin === 'rule' ? ability.label : null;
}

/** Group repeated payments by their public name at payment, including departed tokens. */
function paidLine(verb: string, names: readonly (string | null)[], unnamed: string, after = ''): string {
  const counts = new Map<string, number>();
  for (const name of names) {
    const label = name ?? unnamed;
    counts.set(label, (counts.get(label) ?? 0) + 1);
  }
  const labels = [...counts].map(([label, n]) => {
    if (n === 1) return label;
    if (label === unnamed) return `${n} ${unnamed}s`;
    // Shorten regular token plurals and keep printed card names intact.
    const token = label.match(/^(.+[bdgklmnprt]) Token$/u);
    return token ? `${n} ${token[1]}s` : `${label} ×${n}`;
  });
  return `${verb} ${labels.join(', ')}${after}`;
}

const paidVerb: Record<Exclude<PaidAction, { exile: unknown }>, [string, string]> = {
  convoke: ['Convoked by', ''], improvise: ['Improvised with', ''], discard: ['Discarded', ''], reveal: ['Revealed', ''],
  return_to_hand: ['Returned', ' to hand'], sacrifice: ['Sacrificed', ''], tap: ['Tapped', ''],
};

/** CR 601.2h, 602.2b: what an entry's costs did, mana excluded: one line per
 * action with each object once, then counters moved, loyalty and life. */
function paidLines(paid: View['stack'][number]['paid_costs'], source: string | null): string[] {
  if (!paid) return [];
  const groups = new Map<string, { verb: string; after: string; hidden: boolean; names: (string | null)[] }>();
  for (const row of paid.objects ?? []) {
    const from = typeof row.action === 'string' ? null : row.action.exile.from;
    const [verb, after] = from == null ? paidVerb[row.action as keyof typeof paidVerb] : ['Exiled', from === 'battlefield' ? '' : ` from ${from}`];
    const group = groups.get(verb + after) ?? { verb, after, hidden: from === 'hand' || row.action === 'discard' || row.action === 'reveal', names: [] };
    group.names.push(row.source ? source ?? 'this' : row.name ?? null);
    groups.set(verb + after, group);
  }
  const lines = [...groups.values()].map((g) => paidLine(g.verb, g.names, g.hidden ? 'hidden card' : 'unnamed permanent', g.after));
  for (const row of paid.counters ?? []) {
    const n = `${row.count} ${row.on === 'payer' ? row.counter : counterName(row.counter)} counter${row.count === '1' ? '' : 's'}`;
    const removed = row.on === 'payer' || row.removed;
    const on = row.on === 'object' ? ` ${removed ? 'from' : 'on'} ${row.name ?? 'a permanent'}` : '';
    lines.push(`${removed ? 'Removed' : 'Put'} ${n}${on}`);
  }
  if (paid.loyalty != null) lines.push(`Loyalty: ${/^[-0]/u.test(paid.loyalty) ? paid.loyalty : `+${paid.loyalty}`}`);
  if (paid.life != null) lines.push(`Paid ${paid.life} life`);
  return lines;
}

/** How a cost's chosen objects were paid (CR 601.2h), in core's action. */
function boundLine(action: CostChoiceAction | null | undefined, names: string): string {
  if (!action) return `Paid with ${names}`;
  if (typeof action === 'string') {
    switch (action) {
      case 'discard': return `Discarded ${names}`;
      case 'reveal': return `Revealed ${names}`;
      case 'return_to_hand': return `Returned ${names} to hand`;
      case 'sacrifice': return `Sacrificed ${names}`;
      case 'tap': return `Tapped ${names}`;
      default: return action satisfies never;
    }
  }
  const counters = (amount: string, name: string) => `${amount} ${name}counter${amount === '1' ? '' : 's'}`;
  if ('exile' in action) return `Exiled ${names} from ${action.exile.from}`;
  if ('place_counters' in action) return `Put ${counters(action.place_counters.amount, `${counterName(action.place_counters.counter)} `)} on ${names}`;
  const { amount, counter } = action.remove_counters;
  return `Removed ${counters(amount, counter ? `${counterName(counter)} ` : '')} from ${names}`;
}

/** "{1}{G}", as the decision bar writes an offer's mana (decisions/payment.ts
 * `costText`; presentation may not import decisions). */
function manaText(cost: { readonly generic: string; readonly colored: readonly string[] }): string {
  return `${cost.generic !== '0' || !cost.colored.length ? `{${cost.generic}}` : ''}${cost.colored.map((color) => `{${color}}`).join('')}`;
}

const eventRole = {
  caster: 'Caster', activating_player: 'Activating player', damaged_player: 'Damaged player',
  drawing_player: 'Drawing player', defending_player: 'Defending player', attacking_player: 'Attacking player',
  attacking_opponent: 'Attacking player', active_player: 'Active player', targeting_player: 'Targeting player',
  controller_of_event_object: 'Its controller',
};
type EventObjectRole = Extract<NonNullable<View['stack'][number]['event_reads']>[number], { kind: 'object' }>['role'];
const eventObjectRole: Record<EventObjectRole, string> = {
  entered: 'Entered', died: 'Died', dealt_damage: 'Dealt damage', damaged: 'Damaged', cast_spell: 'Cast',
  attacked: 'Attacked', sacrificed: 'Sacrificed', left_battlefield: 'Left the battlefield', mana_producer: 'Tapped for mana',
  ability_source: 'Ability source', combat_counterpart: 'Fought or blocked', chosen: 'Chosen', zone_change_successor: 'Became',
};

/** CR 603.2, 603.3b: what a trigger's event named, as core permits this seat. */
function eventLines(entry: View['stack'][number], objectName: (handle: string) => string | null,
  spell: (stack: string) => string | null, name: (seat: number) => string): string[] {
  return (entry.event_reads ?? []).map((read) => {
    switch (read.kind) {
      case 'object': return `${eventObjectRole[read.role]}: ${read.gone ? 'a card that left its zone' : objectName(read.object) ?? 'a card'}`;
      case 'player': return `${eventRole[read.role]}: ${name(read.player)}`;
      case 'amount': return `Amount: ${read.amount}`;
      case 'stack': return `Spell: ${read.gone ? 'a spell that left the stack' : spell(read.stack) ?? 'a spell'}`;
      default: return read satisfies never;
    }
  });
}

function stackCard(entry: View['stack'][number], index: number, cursor: string, byHandle: ReadonlyMap<string, VisibleObject>,
  printed: Printings, images: CardImages, card: (object: VisibleObject) => PlayCard, info: Omit<PlayStackInfo, 'lines' | 'run'>, name: (seat: number) => string,
  spellOf: (stack: string) => VisibleObject | undefined): PlayCard {
  const object = entry.spell ? byHandle.get(entry.spell) : undefined;
  const id = entry.handle ?? entry.spell ?? `stack:${cursor}:${index}`;
  // The earlier qualified client schema supplied only distinct-mode masks.
  const mask = entry.mode_mask;
  const modes = entry.chosen_modes ?? (mask == null ? null : [...Array(8).keys()].filter((bit) => mask & (1 << bit)));
  // CR 601.2b: announced choices, including alternative costs, in core's
  // order and words; a cost announced again in a row shows once, "×2".
  const runs: { line: string; n: number }[] = [];
  for (const cost of entry.selected_additional_costs ?? []) {
    const line = cost.mana ? `${cost.text} ${manaText(cost.mana)}` : cost.text, last = runs.at(-1);
    if (last?.line === line) last.n++;
    else runs.push({ line, n: 1 });
  }
  const costs = runs.map(({ line, n }) => n > 1 ? `${line} ×${n}` : line);
  // Life paid for a Phyrexian symbol is in the paid life line already.
  const payments = entry.hybrid_colors?.filter((choice) => choice !== 'pay_two_life' || entry.paid_costs?.life == null)
    .map((choice) => choice === 'pay_two_life' ? '2 life' : choice === 'pay_two_generic' ? '2 generic mana' : COLOR_WORDS[choice]);
  const targetNames = (info.targets ?? []).map((t) => t.share ? `${t.label} (${t.share})` : t.label);
  const grantor = entry.permission_oracle_id ? printed.cards.get(entry.permission_oracle_id)?.faces.map((f) => f.name).join(' // ') : null;
  const bound = entry.bound?.objects.map(({ current }) =>
    current ? faceOf(byHandle.get(current), printed, images).name : entry.bound?.action ? 'a card' : 'a card that left its zone').join(', ');
  const amount = entry.bound?.amount;
  const paidBound = entry.paid_costs?.objects?.some((row) => !row.source && row.action !== 'convoke' && row.action !== 'improvise');
  const named = (object: VisibleObject | undefined) => object ? faceOf(object, printed, images).name : null;
  const events = eventLines(entry, (handle) => named(byHandle.get(handle)), (stack) => named(spellOf(stack)), name);
  // Who an ability's Curse enchants, unless its event already names that player.
  const sourceHandle = entry.ability?.source.current ?? entry.triggered?.source?.current;
  const enchanted = sourceHandle ? byHandle.get(sourceHandle)?.attached_player : undefined;
  // Modes, X and costs, as the stack section shows them.
  const lines = [
    // A copy cast from exile (prepare, CR 723.3a) is no `copy` entry, but its object names the copied card.
    entry.copy || object?.copied_oracle_id ? 'Copy' : null,
    entry.chosen_mode_labels?.length ? `Modes: ${entry.chosen_mode_labels.join('; ')}`
      : modes ? `Chosen modes: ${modes.length ? modes.map((mode) => `Mode ${mode + 1}`).join(', ') : 'None'}` : null,
    entry.x != null ? `X = ${entry.x}` : null,
    ...paidLines(entry.paid_costs, entry.ability ? sourceFace(entry, byHandle, printed, images)?.name ?? null : null),
    // Only a paid object binds here, a copy's being the original's (CR 707.10);
    // the paid line already names it.
    bound && !paidBound ? `${entry.copy ? 'Original ' : ''}${((line: string) => entry.copy ? line[0]!.toLowerCase() + line.slice(1) : line)(boundLine(entry.bound?.action, bound))}${amount != null ? ` · Amount: ${amount}` : ''}`
      : amount != null ? `Amount: ${amount}` : null,
    ...events,
    enchanted != null && !entry.event_reads?.some((read) => read.kind === 'player' && read.player === enchanted) ? `Enchanted player: ${name(enchanted)}` : null,
    ...costs,
    payments?.length ? `Payment choices: ${payments.join(', ')}` : null,
    grantor ? (entry.flashback ? `Flashback (${grantor})` : `Cast with permission from ${grantor}`) : entry.flashback ? 'Cast for its flashback cost' : null,
    entry.cant_be_countered ? "Can't be countered" : null,
  ].filter((line): line is string => line !== null);
  const facts = [
    ...lines,
    entry.mana_value != null ? `Mana value: ${entry.mana_value}` : null,
    targetNames.length ? `Target${targetNames.length > 1 ? 's' : ''}: ${targetNames.join(', ')}` : null,
    announcing(entry) ?? null,
  ].filter((fact): fact is string => fact !== null);
  // Copies and triggers that read alike, with the same targets, fold into one row.
  const run = (face: PlayFace) => entry.copy || entry.triggered
    ? JSON.stringify([entry.controller, face.name, face.text ?? null, targetNames, lines]) : null;
  if (object) {
    const shown = card(object);
    // The commander tax core locked into this cast (CR 903.8); never counted here.
    const tax = entry.tax != null ? commanderTaxMark(entry.tax) : null;
    return { ...shown, id, face: { ...shown.face, art: artOf(shown.face.image) }, ...(tax ? { marks: [...shown.marks ?? [], tax] } : {}),
      facts: [...facts, ...(shown.facts ?? [])], onStack: { ...info, lines, run: run(shown.face) } };
  }
  const source = sourceFace(entry, byHandle, printed, images);
  const rule = triggerLabel(entry), kind = entry.ability ? 'ability' : 'trigger';
  const face: PlayFace = {
    name: rule ?? (source ? `${source.name}: ${kind}` : entry.ability ? 'Ability' : 'Trigger'),
    image: source?.image ?? null,
    art: artOf(source?.image),
    typeLine: entry.ability ? 'Activated ability' : 'Triggered ability',
    // Core's line for the ability as it was put on the stack; else its source's text.
    text: entry.ability?.text ?? entry.triggered?.text ?? source?.text ?? null,
  };
  return { id, seat: seatHandle(entry.controller), face, ...(facts.length ? { facts } : {}),
    onStack: { ...info, ...(source && !rule ? { name: source.name, kind } : {}), lines, run: run(face) } };
}

/** The abilities and triggers a step's stack held or took. */
export const steppedAbilities = ({ observation, events }: { readonly observation: Observation; readonly events?: readonly VisibleTableEvent[] }) =>
  [...observation.view.stack, ...(events ?? []).filter((e) => e.kind === 'pushed')].flatMap((entry) => entry.ability ?? entry.triggered ?? []);

/** What names an ability's token source: a stack row and the host's passes keep it. */
export type TokenNamed = Pick<ReturnType<typeof steppedAbilities>[number], 'source_name' | 'creator_oracle_id'>;

/** The face of a token source that may have left: the name its ability kept
 * (CR 111.4), with the one printing its creator and that name give. */
export function departedToken(source: TokenNamed, tokens: TokenPrintings, images: CardImages): PlayFace | null {
  if (!source.source_name) return null;
  const prints = namedPrintings(tokens.get(source.creator_oracle_id ?? '') ?? [], source.source_name);
  const print = prints.length === 1 ? prints[0] : undefined;
  return { name: source.source_name, image: print?.image_normal ? images(print.image_normal, 'stack') : null, text: print?.oracle_text ?? null };
}

/** An entry core has not finished announcing, in words for its kind: a
 * spell is being cast (CR 601.2), an activated ability activated (CR 602.2),
 * a trigger put on the stack (CR 603.3). A copy is never cast (CR 707.10). */
function announcing(entry: View['stack'][number]): string | undefined {
  return entry.cast_complete ? undefined : entry.spell ? 'Being cast' : entry.ability ? 'Being activated' : 'Being put on the stack';
}

/** Whether core names an ability's or effect's source as a card other than
 * the one `object` shows: the source has become a copy of something else
 * since (CR 113.7a, 707.2), or is face down. Otherwise the object's own face
 * says it better, as a double-faced card's active one does. */
export const namedApart = (object: VisibleObject, oracleId: string | null | undefined): boolean =>
  !!oracleId && (object.face_down || (object.copied_oracle_id ?? object.oracle_id) !== oracleId);

/** The face of an ability's source, with art as the stack shows it: the
 * object's face while the source is still visible, so a double-faced source
 * names its active face; once it has gone or become a copy of another card
 * (`namedApart`), its printed card by Oracle identity (all names of a several-faced card, with no text, since which
 * face it had is unknown), or a token by the name and creator the entry kept. */
function sourceFace(entry: View['stack'][number], byHandle: ReadonlyMap<string, VisibleObject>, printed: Printings, images: CardImages): PlayFace | null {
  const source = entry.ability ?? entry.triggered;
  const handle = entry.ability?.source.current ?? entry.triggered?.source?.current;
  const object = handle ? byHandle.get(handle) : undefined;
  if (object && !namedApart(object, source?.oracle_id)) return faceOf(object, printed, (url) => images(url, 'stack'));
  const faces = source?.oracle_id ? printed.cards.get(source.oracle_id)?.faces : undefined;
  const first = faces?.[0];
  if (!faces || !first) return source ? departedToken(source, printed.tokens, images) : null;
  return { name: faces.map((f) => f.name).join(' // '), image: first.image_url ? images(first.image_url, 'stack') : null, text: faces.length === 1 ? first.oracle_text : null };
}
