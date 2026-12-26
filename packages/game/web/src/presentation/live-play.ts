import { allByName, byName, lowLife, seatAim, seatDeck, seatName } from './seat-names.ts';
import type { PrintedCard, SeatResume } from '@multiverse/game-server-sdk';
import { attachedKind, attackedBadge, attackedShort, blockedBadge, blockingBadge, commanderDamageBadge, commanderShort, commanderTaxMark, damageBadge, EXILED_FACE_DOWN, exiledMark, faceDownAbilityMarks, handBadge, markBadges, PLAYER_MARKS, playerKeywordBadge, temptationsBadge, withPlayerAttachments } from '@multiverse/game-ui/badges';
import type { PlayBadge, PlayCard, PlayCovered, PlayEffect, PlayIconName, PlayLane, PlayLink, PlayLinkGroup, PlayPile, PlaySeat, PlayTableModel, PlayZone } from '@multiverse/game-ui';
import { byOther, isRegeneration, liveEffects, protectionText, type EffectNames } from './live-effects.ts';
import { COLOR_WORDS, cardTypes, counters, faceOf, facesOf, grantLines, landTypeMark, limitedAbilities, LOST_ABILITIES, lostKeywordMark, objectState, roomDoors } from './live-faces.ts';
import { manaPool, unasked } from '../mana/cost.ts';
import { emblemMaker, namedApart, NO_TOKENS, printedCards, seatHandle, seatTones, sourceOracle, textOnlyImages, tokenPrinting, type CardImages, type Printings, type TokenPrintings, type View, type VisibleObject, type ZoneName } from './live-printings.ts';
import { buildStack, stackAliases } from './live-stack.ts';
import { lossWords, lower, seatWords, skipWords } from './log-lines.ts';

const ENTERED = 'Entered this turn';

/** The live table plus the public piles behind each pile chip. */
export interface LiveTableModel extends PlayTableModel {
  /** Every card in a graveyard or exile pile, by pile id, newest first where
   * core gives an order (graveyards); exile comes in core's handle order,
   * oldest first.
   * A moved card gets a newly issued handle (CR 400.7), so the exile pile
   * shows its last-issued card face up, as the playtester's does. */
  readonly pileCards: ReadonlyMap<string, readonly PlayCard[]>;
  /** Every visible object's card by handle off the stack, wherever it is: a
   * decision option naming a card in a pile or a library still has its name
   * and art. A spell's object finds its stack card through `stackAliases`. */
  readonly objects: ReadonlyMap<string, PlayCard>;
  /** The name each commander's damage goes by on a seat, by designation. */
  readonly commanders: ReadonlyMap<string, string>;
}

/** The permitted observation on the shared table, as this viewer sees it.
 * Core owns visibility, characteristics, combat and every legal choice; this
 * only places what it supplies. Seats are `seat:N`; cards are core handles. */
export function livePlayModel(read: SeatResume, cards: readonly PrintedCard[], images: CardImages = textOnlyImages, tokens: TokenPrintings = NO_TOKENS): LiveTableModel | null {
  if (read.state.status !== 'available') return null;
  const { view } = read.state.observation;
  const printed = printedCards(cards, tokens, read.state.observation.card_looks);
  const tones = seatTones(view);
  const ordered = orderOpponents(view);
  const name = (player: number) => playerName(view, player);
  const commanderName = (c: { readonly oracle_id: string }) => printed.cards.get(c.oracle_id)?.faces[0]?.name;
  const commander = (player: number) => {
    const names = view.commanders.filter((c) => c.history.owner === player).map(commanderName).filter((n): n is string => Boolean(n));
    const shown = names.join(' & ') || seatDeck(player);
    return { ...(shown ? { commander: shown } : {}), ...lowLife() };
  };
  // Commander damage on a player, each commander on its own (CR 903.10a): the
  // viewer's always show on other players; any other once it has dealt some.
  const damageBy = (c: View['commanders'][number], value: string) => commanderDamageBadge(`damage:${c.history.owner}:${c.oracle_id}`, commanderName(c) ?? 'Commander', value);
  const damage = (player: number): PlayBadge[] => view.commanders.flatMap((c) => {
    const value = c.history.combat_damage[String(player)] ?? '0';
    if (c.history.owner === player || (value === '0' && c.history.owner !== view.viewer)) return [];
    return [damageBy(c, value)];
  });
  const byHandle = new Map(view.objects.map((object) => [object.handle, object]));
  const graveyards = buildGraveyards(view, byHandle);
  // The viewer's blocks have begun once core asks for them, and stay begun until combat ends; core's forecast says who has declared.
  const blocksBegun = view.turn.step === 'declare_blockers'
    ? view.priority === null && view.choosing?.chooser === view.viewer || !!read.state.observation.combat_forecast?.some((row) => row.player === view.viewer && row.blocks)
    : ['first_strike_damage', 'combat_damage', 'end_combat'].includes(view.turn.step);
  const card = createCardBuilder({ view, byHandle, printed, images, tones, name, blocksBegun });
  const field = view.objects.filter((object) => object.zone.zone === 'battlefield' && !object.attached_to);
  const lanes = (controller: number): PlayLane[][] => {
    const mine = field.filter((object) => object.controller === controller);
    const kind = (object: VisibleObject) => object.characteristics?.kind;
    const creature = (object: VisibleObject) => kind(object) === 'creature' || !!object.characteristics?.additional_types?.includes('creature');
    return [
      [{ id: 'creatures', label: 'Creatures', cards: apartLast(mine.filter(creature).map(card), seatHandle(view.viewer)) }],
      [{ id: 'permanents', label: 'Other permanents', cards: mine.filter((o) => !creature(o) && kind(o) !== 'land').map(card) }],
      [{ id: 'lands', label: 'Lands', cards: mine.filter((o) => !creature(o) && kind(o) === 'land').map(card) }],
    ];
  };
  const inZone = (zone: ZoneName, owner: number) => view.objects.filter((object) => object.zone.zone === zone && object.owner === owner);
  const zone = (id: string, label: string, objects: readonly VisibleObject[]): PlayZone => ({ id, label, cards: objects.map(card) });
  /** The command zone, or none in a game without commanders while it is empty. */
  const command = (id: string, owner: number): PlayZone[] => {
    const emblems = (view.emblems ?? []).filter((e) => e.owner === owner).map((e, index) => ({
      id: `emblem:${owner}:${index}`, name: emblemMaker(e, printed) ?? 'Unknown creator', text: e.abilities.join('\n'),
    }));
    const cards = inZone('command', owner);
    if (!view.commanders.length && !cards.length && !emblems.length) return [];
    return [{ ...zone(id, 'Command', cards), ...(emblems.length ? { emblems } : {}) }];
  };
  const viewer = view.players.find((player) => player.player === view.viewer);
  // Why a player is out, after their name, as the log words it.
  const loss = (player: View['players'][number]) => {
    const [words, by] = lossWords(view, player), named = by && commanderName(by);
    return `${name(player.player)} ${lower(words)}${named ? `${by.lead}${commanderShort(named)}` : ''}`;
  };
  // A seat that left the game, the viewer's own included, shrinks to a pill.
  const out = (player: View['players'][number]) => player.status === 'left'
    ? { out: { label: loss(player), short: `${player.player === view.viewer ? 'You' : seatName(player.player)}, out` } } : {};
  const skips = (player: number) => {
    // Whole turns lead: a narrow seat folds the last tags.
    const words = (view.turn.skips ?? []).filter((skip) => skip.player === player)
      .sort((a, b) => skipRank(a) - skipRank(b)).map((skip) => `Skips ${skipWords(skip)}`);
    return words.length ? { skips: words } : {};
  };
  const seats: PlaySeat[] = ordered.map((player, i) => {
    const rows = lanes(player.player);
    return {
      id: seatHandle(player.player), name: name(player.player), ...commander(player.player), life: player.life, counters: playerBadges(player), damage: damage(player.player),
      keywords: player.keywords?.map(playerKeywordBadge) ?? [],
      designations: playerDesignations(player), cards: rows.flat().flatMap((lane) => lane.cards), battlefield: rows,
      // A command zone is public (CR 408.2): shown in the rail with this seat's board.
      zones: command(`command:${seatHandle(player.player)}`, player.player).map((shown) => ({ ...shown, seat: seatHandle(player.player) })),
      tone: tones.get(player.player)!, active: view.active === player.player, ...(i < 5 ? { hint: String(i + 1) } : {}),
      attackers: view.combat.filter((attack) => attack.defender === player.player).length,
      // Cards in another player's hand the view shows, such as one revealed while its ability is on the stack.
      ...(player.player !== view.viewer && inZone('hand', player.player).length ? { revealed: inZone('hand', player.player).map(card) } : {}),
      ...skips(player.player), ...out(player),
    };
  });
  const stack = buildStack({ view, cursor: read.next, byHandle, printed, images, tones, name, card });
  const pileCards = new Map<string, readonly PlayCard[]>();
  const pilesOf = createPileBuilder({ view, byHandle, graveyards, printed, images, inZone, card, pileCards });
  const effects = allByName(buildEffects({ view, byHandle, printed, images, name }).effects);
  // A seat that has left, or any seat once the game is over, holds no pool.
  const pool = (player: View['players'][number]) => read.outcome || player.status === 'left' ? {} : { pool: manaPool(player.mana.map(unasked)) };
  return withPlayerAttachments({
    player: {
      id: seatHandle(view.viewer), name: name(view.viewer), ...commander(view.viewer), life: viewer?.life ?? '0', counters: viewer ? playerBadges(viewer) : [],
      keywords: viewer?.keywords?.map(playerKeywordBadge) ?? [],
      designations: viewer ? playerDesignations(viewer) : [], zones: command('command', view.viewer), damage: damage(view.viewer),
      attackers: view.combat.filter((attack) => attack.defender === view.viewer).length, active: view.active === view.viewer, hint: '0',
      ...skips(view.viewer), ...(viewer ? { ...pool(viewer), ...out(viewer) } : {}),
    },
    // Pools are public (CR 106.4): each seat's chip shows what it holds.
    opponents: seats.map((seat, i) => ({ ...seat, ...pool(ordered[i]!), piles: pilesOf(ordered[i]!, `${seat.id}:`, seat.id) })),
    battlefield: lanes(view.viewer),
    hand: zone('hand', 'Hand', inZone('hand', view.viewer)),
    piles: viewer ? pilesOf(viewer, '') : [],
    pileCards,
    objects: new Map(view.objects.filter((object) => object.zone.zone !== 'stack').map((object) => [object.handle, card(object)])),
    commanders: new Map(view.commanders.map((c) => [c.designation, damageBy(c, '0').short])),
    stack,
    passed: (view.passed ?? []).map(seatHandle),
    // The whole mulligan process (CR 103.5) and opening-hand actions (CR
    // 103.6) keep the opening layout, so answering or waiting on another
    // seat never shows the table between two opening choices.
    ...(view.setup ? { handReveal: 'full' as const } : {}),
    ...(card.linkedCards.length ? { linkedCards: card.linkedCards } : {}),
    ...(effects.length ? { effects } : {}),
    ...(damageToCome(read.state.observation) ? { blocks: view.combat.flatMap(({ attacker, blockers }) => blockers.map((blocker) => ({ blocker, attacker }))) } : {}),
  });
}

/** Whether blocks stand and combat damage is still to be dealt (CR 509, 510):
 * in its own step, only while a player assigns it. */
const damageToCome = ({ view, decision }: { readonly view: View; readonly decision?: { readonly reason: { readonly reason: string } } | null }) =>
  view.turn.step === 'declare_blockers' || view.turn.step === 'first_strike_damage' || (view.turn.step === 'combat_damage' && decision?.reason.reason === 'combat_damage');

/** Only the stack's cards of one committed view, as `livePlayModel` shows
 * them: a page can bring dozens of views, and the beats need no more. */
export function liveStackCards(view: View, cursor: string, printed: Printings, images: CardImages): readonly PlayCard[] {
  if (!view.stack.length) return [];
  const byHandle = new Map(view.objects.map((object) => [object.handle, object]));
  const shared = { view, byHandle, printed, images, tones: seatTones(view), name: (player: number) => playerName(view, player) };
  return buildStack({ ...shared, cursor, card: createCardBuilder(shared) }).cards;
}

/** What attackers of several players share while they lie in one stack. */
const TOGETHER = 'attacking';

/** The cards with those that left a stack of attackers after its others: the
 * blocked and targeted ones, then the ones attacking `viewer`. */
function apartLast(cards: readonly PlayCard[], viewer: string): PlayCard[] {
  const alike = new Map<string, PlayCard[]>(), rank = (card: PlayCard) => !card.attack || card.stackPart === TOGETHER ? 0 : card.attack.seat === viewer ? 2 : 1;
  for (const card of cards) if (card.stackKey) alike.set(card.stackKey, [...alike.get(card.stackKey) ?? [], card]);
  for (const copies of alike.values()) copies.sort((a, b) => rank(a) - rank(b));
  return cards.map((card) => card.stackKey ? alike.get(card.stackKey)!.shift()! : card);
}

const playerName = (view: View, player: number) => player === view.viewer ? 'You' : seatName(player);

/** The band after the viewer's chip: the engine's live turn order from the
 * viewer on, then seats that have left the game, which stay as pills. */
function orderOpponents(view: View): View['players'][number][] {
  const others = view.players.filter((player) => player.player !== view.viewer);
  const live = view.live_turn_order, at = live.indexOf(view.viewer);
  const turns = at < 0 ? live : [...live.slice(at + 1), ...live.slice(0, at)];
  const rank = (player: number) => { const i = turns.indexOf(player); return i < 0 ? turns.length : i; };
  return others.map((player, i) => ({ player, i })).sort((a, b) => rank(a.player.player) - rank(b.player.player) || a.i - b.i)
    .map(({ player }) => player);
}

const PLAYER_COUNTERS: { key: keyof NonNullable<View['players'][number]['counters']> & PlayIconName; short: string; tone?: 'bad' }[] = [
  { key: 'poison', short: 'Poison', tone: 'bad' },
  { key: 'rad', short: 'Rad', tone: 'bad' },
  { key: 'energy', short: 'Energy' },
  { key: 'experience', short: 'Experience' },
];

function playerBadges(player: View['players'][number]): PlayBadge[] {
  return [
    ...PLAYER_COUNTERS.flatMap(({ key, short, tone }) => {
      const value = player.counters?.[key];
      return value ? [{ key, short, label: `${short} counters`, value, icon: key, ...(tone && { tone }) }] : [];
    }),
    ...(player.temptations && player.temptations !== '0' ? [temptationsBadge(player.temptations)] : []),
    handBadge(player.hand_count),
  ];
}

function playerDesignations(player: View['players'][number]) {
  return (player.marks ?? []).flatMap(({ name, number }) => PLAYER_MARKS[name] ? [{ ...PLAYER_MARKS[name], active: true, ...(number == null ? {} : { value: number }) }] : []);
}

type Skip = NonNullable<View['turn']['skips']>[number];
const skipRank = ({ what }: Skip) => (what === 'turn' ? 0 : what === 'extra_turn' ? 1 : 2);

/** Core supplies each graveyard bottom to top; validate against visible objects. */
function buildGraveyards(view: View, byHandle: ReadonlyMap<string, VisibleObject>): Map<number, VisibleObject[]> {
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
  return graveyards;
}

/** CR 406.3, 708.5. Use only public faces, even for a player allowed a private look.
 * Both previews and Effects read this one index, never a neighbour's links. */
function publicLinks(view: View, byHandle: ReadonlyMap<string, VisibleObject>, printed: Printings,
  images: CardImages, tones: ReadonlyMap<number, number>, name: (player: number) => string) {
  const links = new Map<string, PlayLink[]>(), groups = new Map<string, PlayLinkGroup>();
  const describe = (to: VisibleObject, kind: PlayLink['kind']): PlayLink => {
    const pile = to.zone.zone === 'exile', seat = pile ? to.owner : to.controller, mine = seat === view.viewer;
    const shown = to.face_down ? null : faceOf(to, printed, images);
    const face = { name: shown?.name ?? 'Face-down card', ...(shown?.image ? { image: shown.image } : {}), ...(shown?.fallbackImage ? { fallbackImage: shown.fallbackImage } : {}) };
    return {
      id: to.handle, kind, face, faceDown: !!to.face_down,
      ...(!mine ? { player: { id: seatHandle(seat), name: name(seat), tone: tones.get(seat) ?? 0 } } : {}),
      ...(!pile && to.owner !== seat ? { owner: to.owner === view.viewer ? 'You own it' : name(to.owner) + ' owns it' } : {}),
      place: pile ? mine ? 'Your exile pile' : 'Exile' : mine ? 'Your battlefield' : 'Battlefield',
    };
  };
  const add = (id: string, link: PlayLink) => {
    const rows = links.get(id) ?? [];
    rows.push(link);
    links.set(id, rows);
  };
  for (const row of view.links ?? []) {
    const from = byHandle.get(row.from), to = byHandle.get(row.to);
    const pair = row.kind === 'paired', encoded = row.kind === 'encoded', until = row.kind === 'exiled_until_it_leaves';
    if (!from || !to || to.zone.zone !== 'battlefield' || from.zone.zone !== (pair ? 'battlefield' : 'exile')) continue;
    const host = describe(to, pair ? 'Paired with' : encoded ? 'Encoded on' : 'Exiled by');
    const other = describe(from, pair ? 'Paired with' : encoded ? 'Encoded' : 'Exiled');
    const safe = !from.face_down && !to.face_down;
    const lines = safe ? row.gives.map(line => {
      const giver = line.by === row.from ? other : host;
      return pair ? giver.face.name + ' — ' + line.text : line.text;
    }).join(' ') : '';
    const returnText = until && safe ? 'When this ' + (to.characteristics?.kind ?? 'permanent') + ' leaves the battlefield, ' + other.face.name + ' returns.' : '';
    const reverse = { ...host, ...(lines || returnText ? { consequence: lines || returnText } : {}) };
    const forward = { ...other, ...(until ? { duration: 'until this leaves the battlefield' } : {}), ...(lines ? { consequence: lines } : {}) };
    add(row.from, reverse);
    add(row.to, forward);
    const key = JSON.stringify([to.handle, row.kind, from.owner, lines]);
    const group = groups.get(key) ?? { host, others: [] };
    group.others.push(forward);
    groups.set(key, group);
  }
  return { links, linkedCards: [...groups.values()] };
}

function createCardBuilder({ view, byHandle, printed, images, tones, name, blocksBegun = false }: {
  view: View;
  byHandle: ReadonlyMap<string, VisibleObject>;
  printed: Printings;
  images: CardImages;
  tones: ReadonlyMap<number, number>;
  name: (player: number) => string;
  blocksBegun?: boolean;
}) {
  // A commander card, by Oracle identity and owner (CR 903.3), in any zone.
  // A merged permanent is each commander that is one of its cards (CR 903.3c).
  const commanderOf = (object: VisibleObject) => {
    const cards = object.merged?.length ? object.merged.map((part) => part.oracle_id) : object.token || object.copied_oracle_id ? [] : [object.oracle_id];
    return view.commanders.find((c) => cards.includes(c.oracle_id) && c.history.owner === object.owner);
  };
  const { links, linkedCards } = publicLinks(view, byHandle, printed, images, tones, name);
  const attacks = new Map(view.combat.map((attack) => [attack.attacker, attack]));
  // Each blocker by the attackers it blocks (CR 509.1).
  const blocking = new Map<string, string[]>();
  for (const attack of view.combat) for (const blocker of attack.blockers) blocking.set(blocker, [...blocking.get(blocker) ?? [], attack.attacker]);
  const attackers = new Map<string, string[]>();
  for (const { attacker, planeswalker, defender_removed } of view.combat) if (planeswalker && !defender_removed)
    attackers.set(planeswalker, [...attackers.get(planeswalker) ?? [], faceOf(byHandle.get(attacker), printed, images).name]);
  // A planeswalker attacked is named; once it has left, core drops it and
  // the creature attacks nothing (CR 506.4).
  const walkerShort = (attack: View['combat'][number]) => attack.defender_removed || !attack.planeswalker ? undefined
    : attackedShort(faceOf(byHandle.get(attack.planeswalker), printed, images).typeLine);
  const attackShort = (attack: View['combat'][number]) => {
    const word = attack.defender_removed ? 'none' : walkerShort(attack) ?? (attack.defender === view.viewer ? 'You' : null);
    return word ? { short: `→ ${word}` } : seatAim(attack.defender);
  };
  const targeted = new Set(view.stack.flatMap((entry) => entry.targets.flatMap((t) => t.entity === 'object' && t.object.current ? [t.object.current] : [])));
  /** Whether it lies in one stack with its like, whichever player each attacks: another seat's, while nothing tells it
   * apart from them. One attacking the viewer leaves as their blocks begin, so that it is seen before it is picked. */
  const together = (object: VisibleObject, attack: View['combat'][number]) => object.controller !== view.viewer && !attack.planeswalker && !attack.defender_removed
    && !attack.blocked && !targeted.has(object.handle) && !(blocksBegun && attack.defender === view.viewer);
  const rivals = view.live_turn_order.length - 1;
  const attackLabel = (attack: View['combat'][number]) => attack.defender_removed ? `Attacking ${name(attack.defender)}'s planeswalker, which has left`
    : attack.planeswalker ? `Attacking ${faceOf(byHandle.get(attack.planeswalker), printed, images).name} (${name(attack.defender)})`
      : `Attacking ${name(attack.defender)}`;
  /** A card beneath the one a merged permanent shows, with the abilities it adds (CR 702.140e);
   * core leaves out what this viewer may not see of it. */
  const under = (object: VisibleObject, { oracle_id, name: called, face_down, text }: NonNullable<VisibleObject['merged']>[number]): PlayCovered => {
    const card = printed.cards.get(oracle_id)?.faces.find((f) => f.name === called);
    const face = { name: called ?? 'Token', image: card?.image_url ? images(card.image_url, 'battlefield') : null, manaCost: card?.mana_cost ?? null, typeLine: card?.type_line ?? null, text: card?.oracle_text ?? text ?? null };
    const tag = oracle_id && view.commanders.some((c) => c.oracle_id === oracle_id && c.history.owner === object.owner) ? { tag: 'Commander' } : {};
    if (face_down) return { face: EXILED_FACE_DOWN, faceDown: true, sleeved: object.owner === view.viewer, ...(called ? { hiddenFace: face, ...tag } : {}) };
    return { face, ...tag, ...(text ? { rules: text.split('\n') } : {}) };
  };
  const card = (object: VisibleObject): PlayCard => {
    const attack = attacks.get(object.handle);
    const tone = attack ? tones.get(attack.defender) ?? 0 : 0;
    const attached = (object.attachments ?? []).map((handle) => byHandle.get(handle)).filter((o): o is VisibleObject => !!o && o.zone.zone === 'battlefield');
    const c = object.characteristics;
    const faces = object.faces;
    const commander = commanderOf(object);
    const tax = commander && object.zone.zone !== 'stack' ? commanderTaxMark(commander.next_tax) : null;
    // A foretold, plotted or warped card may be cast from the turn after (CR 702.143a, 702.170d, 702.185b); every seat sees the mark.
    const set = object.exile_permission, aside = set && set.designation !== 'adventure' && set.after_turn != null ? exiledMark(set.designation, set.after_turn, view.turn.number > set.after_turn) : null;
    const related = links.get(object.handle);
    const by = (player: number) => byName(seatWords(view, player));
    const marks = markBadges(object.marks, by);
    const shown = facesOf(object, printed, images);
    const doors = roomDoors(object, printed);
    // A card that plays as another says which it is, so two alike can be told apart (CR 707.2).
    const own = object.zone.zone === 'battlefield' && object.copied_oracle_id && object.copied_oracle_id !== object.oracle_id && !object.token && !object.face_down
      ? printed.cards.get(object.oracle_id)?.faces[0]?.name : undefined, copy = own ? `${own}, as a copy` : null;
    const covered = object.merged?.slice(1).map((part) => under(object, part)) ?? [];
    // Abilities a copy's exceptions added go with the rest of its copiable text.
    const lost = object.printed_abilities_lost, copyAbilities = lost ? [] : object.gained_abilities ?? [];
    // The engine's quotes of abilities granted, or gained with a copy, are rules text: their costs draw as symbols.
    const rules = [...object.granted_abilities?.length ? grantLines(object) ?? [] : [],
      ...copyAbilities.flatMap(({ location, text }) => location.kind === 'exception' && text ? [text] : []),
      ...lost ? [] : object.copy_exceptions?.added_abilities ?? []];
    // The current types, only where they differ from the face's type line
    // (less its supertypes, of which only a lost Legendary is said), with the
    // colours it has now. Art prints the copied card's own line, without what
    // a copy's exceptions changed.
    const types = c && (object.zone.zone === 'battlefield' || object.zone.zone === 'stack')
      ? `${cardTypes(c).join(' ')}${c.subtypes.length ? ` — ${c.subtypes.join(' ')}` : ''}` : null;
    const line = shown.face.image && object.copy_exceptions ? faceOf({ ...object, copy_exceptions: null }, printed, images).typeLine : shown.face.typeLine;
    const colors = (c?.colors ?? []).map((color) => (COLOR_WORDS[color] ?? color).toLowerCase()).join(', ').replace(/, (?=[^,]*$)/, ' and ');
    const unlegendary = !c?.legendary && /\bLegendary\b/.test(line ?? '');
    const now = types && (unlegendary || types.toLowerCase() !== line?.replace(/\b(Legendary|Basic|Snow|World) /g, '').toLowerCase())
      ? `Now: ${unlegendary ? 'nonlegendary ' : ''}${colors ? `${colors} ` : ''}${types}` : null;
    // A token's art prints its own type line, not the current one its face carries.
    const land = landTypeMark(object, object.token && !object.copied_oracle_id && shown.face.image ? tokenPrinting(object, printed.tokens)?.type_line : line);
    // Another seat's card this seat controls, as core says (CR 108.3).
    const owned = object.zone.zone === 'battlefield' && object.owner !== object.controller;
    const lostQualities = object.keyword_changes?.lost_qualities ?? [];
    const blocked = attack?.blocked ? blockedBadge(attack.blockers.map((h) => faceOf(byHandle.get(h), printed, images).name)) : null;
    const regenerates = view.effects?.find((e) => isRegeneration(e) && e.cards?.includes(object.handle))?.handle;
    const facts = [
      copy,
      lost ? LOST_ABILITIES.label : null,
      ...marks.map((mark) => mark.label),
      commander && !covered.some((part) => part.tag) ? 'Commander' : null,
      owned ? `Owned by ${object.owner === view.viewer ? 'you' : name(object.owner)}` : null,
      faces?.active_face === 'back' && shown.face.name === faces.back_name ? `Active face: Back, ${faces.back_name}` : null,
      object.exile_permission?.designation === 'adventure' ? 'On an adventure' : null,
      // CR 707.9a: show the engine's quote. A retained printed ability has only its source.
      ...copyAbilities.map(({ oracle_id, face, location, text }) => {
        if (location.kind === 'exception') return text ?? 'Gained an ability';
        const source = printed.cards.get(oracle_id)?.faces[face === 'back' ? 1 : 0];
        const kind = location.kind === 'triggered' ? 'a triggered' : 'an activated';
        return `Gained ${kind} ability${source ? ` from ${source.name}` : ''}`;
      }),
      now,
      c?.all_creature_types ? 'All creature types' : null,
      object.attached_to ? `Attached to ${faceOf(byHandle.get(object.attached_to), printed, images).name}` : null,
      object.attached_player != null ? `Attached to ${name(object.attached_player)}` : null,
      blocked ? blocked.label : null,
      object.phased_out ? 'Phased out' : null,
      ...objectState(object, name),
      object.loyalty_used_this_turn ? 'Loyalty ability used this turn' : null,
      object.permission_used_this_turn ? 'Permission to play a card used this turn' : null,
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
    const stackKey = (object.zone.zone === 'battlefield' || previewLand) && !object.attached_to && object.attached_player == null && !attached.length && !covered.length && !object.face_down
      ? JSON.stringify([rest, shown.face.image, related?.map((row) => [row.face.name, row.duration]), attackers.get(object.handle) ?? null, !!regenerates, facts.filter((fact) => fact !== ENTERED && fact !== now && fact !== blocked?.label)]) : null;
    // Whom it attacks or blocks stands it beside its like; each blocked attacker stands alone, as its blockers are its own.
    // Another seat's stays there until combat ends, its blockers gone or not. A targeted one stands alone, so its arrow ends on it.
    const stackPart = attack && together(object, attack) ? TOGETHER : attack || blocking.has(object.handle) ? JSON.stringify([attack ? attackLabel(attack) : null,
      blocked && (attack!.blockers.length || object.controller !== view.viewer ? object.handle : 'blocked'), blocking.get(object.handle) ?? null, attack && targeted.has(object.handle) ? object.handle : null]) : null;
    return {
      id: object.handle,
      ...(related ? { links: related } : {}),
      ...(stackKey ? { stackKey, stackPart } : {}),
      ...shown,
      ...(object.zone.zone === 'battlefield' ? { tapped: object.tapped } : {}),
      ...(object.token ? { token: true } : {}),
      ...(object.face_down ? { faceDown: true, sleeved: object.owner === view.viewer } : {}),
      ...(object.phased_out ? { phasedOut: true } : {}),
      ...(doors ? { doors } : {}),
      counters: counters(object),
      marks: [
        ...(blocked ? [blocked] : []),
        ...(attackers.has(object.handle) ? [attackedBadge(attackers.get(object.handle)!)] : []),
        ...(copy ? [{ key: 'copy', short: 'Copy', label: copy }] : []),
        ...faceDownAbilityMarks(object.face_down_abilities),
        ...marks,
        ...(object.choices ?? []).flatMap(({ label, value }) => value.chosen === 'card_name' ? [{ key: `named:${value.name}`, short: value.name, label: `${label}: ${value.name}`, wraps: true }] : []),
        ...(regenerates ? [{ key: 'regenerates', short: 'Regenerates', label: 'Regenerates this turn', effect: regenerates }] : []),
        ...(aside ? [aside] : []),
        ...(object.marked_damage !== '0' ? [damageBadge(object.marked_damage)] : []),
        ...(land ? [land.mark] : []),
        // Keywords core says it lost (CR 613.1f), struck through over its printed face. A replaced land type says it too (CR 305.7).
        ...(lost ? land?.replaced ? [] : [LOST_ABILITIES] : (object.keyword_changes?.lost ?? []).map(lostKeywordMark)),
        // Protection qualities core says it lost (CR 702.16a), as one struck mark.
        ...(!lost && lostQualities.length ? [{ key: 'lost:protection', short: 'Protection', label: `Lost ${protectionText(lostQualities)}`, struck: true }] : []),
        ...(blocking.has(object.handle) ? [blockingBadge(blocking.get(object.handle)!.map((h) => faceOf(byHandle.get(h), printed, images).name))] : []),
        ...(tax ? [tax] : []),
      ],
      ...(object.limited_abilities?.length ? { limited: limitedAbilities(object.limited_abilities, shown.face.text) } : {}),
      ...(stats && object.zone.zone === 'battlefield' ? { liveStats: stats } : {}),
      ...(object.activation_bans?.length ? { off: true } : {}),
      ...(facts.length ? { facts } : {}), ...(rules.length || object.granted_abilities?.length ? { rules } : {}),
      ...(now && shown.face.image && object.copy_exceptions ? { imageFact: now } : {}),
      seat: seatHandle(object.controller),
      ...(owned ? { owner: { seat: seatHandle(object.owner), tone: object.owner === view.viewer ? 0 : tones.get(object.owner) ?? 0 } } : {}),
      ...(attached.length ? { attachments: attached.map(card) } : {}),
      ...(covered.length ? { covered } : {}),
      ...(attack ? { attack: { seat: seatHandle(attack.defender), ...attackShort(attack),
        label: attackLabel(attack), tone, rivals, ...walkerShort(attack) ? { planeswalker: true } : {} } } : {}),
      ...(object.attached_player != null ? { enchanting: { seat: seatHandle(object.attached_player),
        short: object.attached_player === view.viewer ? 'You' : String(object.attached_player + 1),
        label: `Attached to ${name(object.attached_player)}`, tone: tones.get(object.attached_player) ?? 0, ...attachedKind(object.characteristics?.subtypes ?? []) } } : {}),
    };
  };
  return Object.assign(card, { linkedCards });
}

/** Graveyards and exile are public (CR 404.2, 406.3); library cards show only
 * where core says this viewer knows them. */
function createPileBuilder({ view, byHandle, graveyards, printed, images, inZone, card, pileCards }: {
  view: View;
  byHandle: ReadonlyMap<string, VisibleObject>;
  graveyards: ReadonlyMap<number, VisibleObject[]>;
  printed: Printings;
  images: CardImages;
  inZone: (zone: ZoneName, owner: number) => VisibleObject[];
  card: (object: VisibleObject) => PlayCard;
  pileCards: Map<string, readonly PlayCard[]>;
}) {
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
  return (player: View['players'][number], prefix: string, seat?: string): PlayPile[] => {
    const yard = graveyards.get(player.player) ?? [];
    const exiled = inZone('exile', player.player);
    const top = yard.at(-1), known = knownAt(player.player, 1);
    // Core lists handles in the order it issued them, so the newest is last.
    const newest = exiled.at(-1);
    // A library with any known card opens in library order, top first: the
    // known cards face up where they lie, the rest backs.
    if (view.known_library_positions?.some((row) => row.library_owner === player.player)) {
      pileCards.set(`${prefix}library`, Array.from({ length: player.library_count }, (_, i) =>
        knownAt(player.player, i + 1) ?? { id: `library:${player.player}:${i + 1}`, face: { name: '' }, faceDown: true, sleeved: player.player === view.viewer }));
    }
    pileCards.set(`${prefix}graveyard`, yard.map(card).reverse());
    pileCards.set(`${prefix}exile`, exiled.map(card));
    const own = seat ? { seat } : {};
    return [
      { id: `${prefix}library`, label: 'Library', sleeved: !seat, count: player.library_count, ...(known ? { top: known, revealed: true } : {}),
        ...(known && byHandle.has(known.id) ? { ids: [known.id] } : {}), ...own },
      { id: `${prefix}graveyard`, label: 'Graveyard', count: yard.length, top: top ? card(top) : null, ids: yard.map((o) => o.handle), ...own },
      { id: `${prefix}exile`, label: 'Exile', count: exiled.length, top: newest ? card(newest) : null, ids: exiled.map((o) => o.handle), ...own },
    ];
  };
}

function buildEffects({ view, byHandle, printed, images, name }: {
  view: View;
  byHandle: ReadonlyMap<string, VisibleObject>;
  printed: Printings;
  images: CardImages;
  name: (player: number) => string;
}): { names: EffectNames; effects: PlayEffect[] } {
  const aliases = stackAliases(view);
  const named = (handle: string) => faceOf(byHandle.get(handle), printed, images).name;
  const names: EffectNames = {
    viewer: view.viewer, turn: view.turn.number, active: view.active, players: view.players.flatMap((p) => p.status === 'left' ? [] : [p.player]), player: name,
    object: (handle) => byHandle.has(handle) ? named(handle) : null,
    twoFaced: (handle) => { const object = byHandle.get(handle); return object?.faces && object.token?.name || null; },
    zone: (handle) => byHandle.get(handle)?.zone.zone ?? null,
    hidden: (handle) => { const object = byHandle.get(handle); return !object || object.face_down === true || !object.oracle_id; },
    qualities: (handle) => {
      const object = byHandle.get(handle);
      return object?.zone.zone === 'battlefield' && !object.phased_out && !object.face_down ? object.protection_qualities ?? [] : null;
    },
    oracle: (oracleId) => printed.cards.get(oracleId)?.faces.map((f) => f.name).join(' // ') ?? null,
    source: (origin) => {
      const object = origin.source?.current ? byHandle.get(origin.source.current) : undefined;
      const oracle = sourceOracle(origin), print = oracle ? printed.cards.get(oracle) : undefined;
      const single = print?.faces.length === 1 ? print.faces[0] : undefined;
      const face = object && !namedApart(object, oracle) ? faceOf(object, printed, images) : null;
      // Public zones only: the table or a pile lights it.
      const shown = object && ['battlefield', 'stack', 'graveyard', 'exile', 'command'].includes(object.zone.zone);
      return {
        name: face?.name ?? print?.faces.map((f) => f.name).join(' // ') ?? origin.source_name ?? 'Unidentified card',
        image: face ? face.image ?? null : single?.image_url ? images(single.image_url, 'hand') : null,
        ...(shown ? { id: aliases.get(object.handle) ?? object.handle } : {}),
      };
    },
    card: (handle) => aliases.get(handle) ?? handle,
  };
  // Each permanent's printed static lines (CR 604.1), listed after the
  // effects in force; `holds` is only what core reports for this viewer.
  const statics: PlayEffect[] = view.objects.flatMap((object) => (object.statics ?? []).map((line) => {
    const face = faceOf(object, printed, images);
    return { id: `${object.handle}:static:${line.index}`, text: line.text, ends: 'ongoing' as const, endsLabel: 'Static abilities', duration: 'printed',
      ...(typeof line.holds === 'boolean' ? { holds: line.holds } : {}),
      by: byOther(object.controller, names),
      source: { name: face.name, image: face.image ?? null, id: aliases.get(object.handle) ?? object.handle } };
  }));
  return { names, effects: [...liveEffects(view.effects ?? [], names), ...statics] };
}
