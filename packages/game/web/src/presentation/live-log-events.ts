import { DUNGEONS } from '@multiverse/game-server-sdk/dungeons';
import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import { DESIGNATED, rollLine } from '@multiverse/game-ui/badges';
import { costText, costTotal } from '../mana/cost.ts';
import { answerWords } from './live-faces.ts';
import { causer, END_WORDS, eventAt, ZONE_WORDS, type Draft, type Lines, type Offer } from './live-log-drafts.ts';
import { seatHandle, type View } from './live-printings.ts';
import { fromTop } from './library-words.ts';
import { madeBy, type Under } from './log-causes.ts';
import { amount, cardPart, changeWords, joined, list, lossWords, lower, plural, sameCard, seatOwns, seatWords, type Card, type LogPart, type VisibleObject } from './log-lines.ts';
import { revealsIn } from './reveal-feed.ts';

/** Mulligans and keeps from the opening's public tally. CR 103.5: a hand of
 * seven; CR 103.5c: a multiplayer game's first mulligan is free, so a kept hand
 * bottoms one card fewer than its mulligans; between two players it bottoms
 * them all (core: setup.rs, Bottom). */
export function opening(lines: Lines, before: View | null, view: View, events: readonly VisibleTableEvent[]): void {
  const was = new Map((before?.setup?.players ?? []).map((p) => [p.player, p]));
  // The opening ends once every player kept.
  const now = view.setup?.players ?? before?.setup?.players.map((p) => ({ ...p, kept: true })) ?? [];
  for (const p of now) {
    const prior = was.get(p.player);
    for (let m = prior?.mulligans_taken ?? 0; m < p.mulligans_taken; m++) lines.add(p.player, ['Mulliganed'], { mulligan: true });
    if (p.kept && !prior?.kept) {
      const kept = 7 - Math.max(0, p.mulligans_taken - (view.players.length > 2 ? 1 : 0));
      lines.add(p.player, [`Kept ${kept}`], { kept });
    }
  }
  // CR 103.6b: a card revealed from its owner's opening hand.
  revealed(lines, before, view, events);
  // CR 103.6a: a card begun on the battlefield from its owner's opening hand.
  const begun = new Set((before?.objects ?? []).filter((o) => o.zone.zone === 'battlefield').map((o) => o.handle));
  for (const object of view.objects) {
    if (object.zone.zone === 'battlefield' && !begun.has(object.handle)) lines.add(object.controller, ['Began with ', { object }, ' on the battlefield']);
  }
}

/** "Revealed from hand: A, B · Source" under the revealer, or "Looked at
 * Seat 2's hand: …" under this seat, for each reveal or look core sent it. */
export function revealed(lines: Lines, before: View | null, view: View, events: readonly VisibleTableEvent[]): void {
  // Each reads at its own event: a reveal precedes the trigger it explains.
  const at = events.flatMap((e, i) => (e.kind === 'revealed' ? [i] : []));
  for (const [k, { player, looked, from, cards, source }] of revealsIn(events, view, before).entries()) {
    lines.at = at[k];
    const what = looked ? `Looked at ${seatOwns(view, player)} ${from}: ` : `Revealed from ${ZONE_WORDS[from]}: `;
    lines.add(looked ? view.viewer : player, [what, ...cards.flatMap((oracle_id, i): LogPart[] => [...(i ? [', '] : []), { oracle_id, shows: 'front' }]), ...(source ? ['\u00a0· ', { object: source }] : [])], { did: { what: 'revealed',
      phrase: looked ? [`looked at ${seatOwns(view, player)} ${from}`] : ['revealed ', cards.length === 1 ? { oracle_id: cards[0]!, shows: 'front' } : plural(cards.length, 'card')] } });
  }
}

/** Counters put on or taken off a permanent, at core's event for them
 * (CR 122.1); a player's read in players. Like counters on copies of one
 * card in one resolution read as one line at the first ("Spike
 * Feeder ×2 got 2 +1/+1 counters each"). */
export function counted(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  const said: { readonly key: string; readonly words: string; readonly objects: VisibleObject[]; readonly draft: Draft }[] = [];
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'counters_changed' || e.holder.entity !== 'object') continue;
    const id = e.holder.object, delta = amount(e.current) - amount(e.previous);
    // One that transforms later in these events had its old face when they changed.
    const turns = events.some((x, k) => k > i && x.kind === 'face_changed' && x.change === 'transformed' && x.object === id);
    const object = (turns ? was.get(id) : undefined) ?? now.get(id) ?? was.get(id);
    if (!object || !delta) continue;
    const words = ` ${delta > 0 ? 'got' : 'lost'} ${plural(Math.abs(delta), `${e.counter} counter`)}`;
    const key = JSON.stringify([object.controller, words, lines.part(i)]);
    const on = (objects: readonly VisibleObject[]) => ({ on: objects.map((o) => o.handle), did: { what: 'counters' as const, cards: objects, words: [words], counter: e.counter, n: delta * objects.length } });
    const like = said.find((s) => s.key === key && sameCard(s.objects[0]!, object) && !s.objects.some((o) => o.handle === object.handle));
    if (like) { like.objects.push(object); like.draft.parts = [...list(like.objects), `${like.words} each`]; like.draft.extra = on(like.objects); continue; }
    lines.at = i;
    said.push({ key, words, objects: [object], draft: lines.add(object.controller, [{ object }, words], on([object])) });
  }
}

/** Each hit of damage dealt (CR 120.4b), at its event: before the life it
 * costs. One source's like hits to copies of one card in one resolution
 * read as one line at the first ("dealt 2 damage each to Thopter Token ×6"). */
export function damaged(lines: Lines, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  const object = (h: string) => now.get(h) ?? was.get(h);
  const hits: { readonly key: string; readonly by: LogPart[]; readonly objects: VisibleObject[]; readonly draft: Draft }[] = [];
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'damage_dealt') continue;
    const r = e.recipient, hit = r.entity === 'object' ? object(r.object) : undefined;
    const to: LogPart | undefined = r.entity === 'player' ? seatWords(view, r.player) : hit && { object: hit };
    if (!to) continue;
    const source = e.source ? object(e.source) : undefined;
    const by: LogPart[] = source ? [{ object: source }, ' dealt'] : e.oracle_id ? [{ oracle_id: e.oracle_id }, ' dealt'] : ['Dealt'];
    const key = JSON.stringify([e.controller, e.source ?? e.oracle_id ?? null, e.amount, e.combat, lines.part(i)]);
    const did = (to: readonly (number | VisibleObject)[]) => ({ did: { what: 'damage' as const, by, hits: to.map((to) => ({ n: amount(e.amount), to })) } });
    const like = hit && hits.find((h) => h.key === key && sameCard(h.objects[0]!, hit) && !h.objects.some((o) => o.handle === hit.handle));
    if (like) { like.objects.push(hit); like.draft.parts = [...like.by, ` ${amount(e.amount)} ${e.combat ? 'combat ' : ''}damage each to `, ...list(like.objects)]; like.draft.extra = { on: like.objects.map((o) => o.handle), ...did(like.objects) }; continue; }
    lines.at = i;
    const draft = lines.add(e.controller, [...by, ` ${amount(e.amount)} ${e.combat ? 'combat ' : ''}damage to `, to], { on: [r.entity === 'object' ? r.object : seatHandle(r.player)], ...did([hit ?? (r as { player: number }).player]) });
    if (hit) hits.push({ key, by, objects: [hit], draft });
  }
}

/** Each hit a prevention applied to (CR 615.1a), at its event, named as its
 * damage would be and under who it would have hit. Combat's fold into one
 * line (`combatDamage`). */
export function prevented(lines: Lines, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'damage_prevented') continue;
    const r = e.recipient, hit = r.entity === 'object' ? now.get(r.object) ?? was.get(r.object) : undefined;
    const to: LogPart | undefined = r.entity === 'player' ? seatWords(view, r.player) : hit && { object: hit };
    if (!to) continue;
    const source = e.source ? now.get(e.source) ?? was.get(e.source) : undefined;
    const by: LogPart[] = source ? [{ object: source }] : e.oracle_id ? [{ oracle_id: e.oracle_id }] : [], n = amount(e.amount);
    lines.at = i;
    lines.add(hit?.controller ?? (r as { player: number }).player, [`Prevented ${n} ${e.combat ? 'combat ' : ''}damage`, ...(by.length ? [' from ', ...by] : []), ' to ', to],
      { on: [r.entity === 'object' ? r.object : seatHandle(r.player)], did: { what: 'prevented', n, by, cards: hit ? [hit] : [] } });
  }
}

/** Mana a triggered mana ability or a resolution added (CR 605.1b, 608.2),
 * at its event, under who controls its source: "Utopia Sprawl added {U}".
 * A long amount is a number before its symbol; without a source to name, the player leads. */
export function manaAdded(lines: Lines, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'mana_added') continue;
    const object = e.source ? now.get(e.source) ?? was.get(e.source) : undefined;
    const by: LogPart | null = object ? { object } : e.oracle_id ? { oracle_id: e.oracle_id } : null;
    const mana = e.mana.map(({ color, amount: n }) => (amount(n) > 5 ? `${n} {${color}}` : `{${color}}`.repeat(amount(n)))).join(e.mana.some((m) => amount(m.amount) > 5) ? ' ' : '');
    const words = `added ${mana}${e.player === e.controller ? '' : ` for ${seatWords(view, e.player)}`}`;
    lines.at = i;
    lines.add(e.controller, by ? [by, ` ${words}`] : [`A${words.slice(1)}`], { did: { what: 'mana', phrase: [words] } });
  }
}

const KEPT_WORDS = { regenerated: ' regenerated', shield_counter: ' wasn\'t destroyed (shield counter)', indestructible: ' survived: indestructible', effect: ' wasn\'t destroyed' } as const;

/** Each permanent that stayed when it would have been destroyed (CR 701.8,
 * 614.8), at its event: "Troll regenerated", its regeneration's own tap in
 * the line (CR 701.19a); an effect whose source is destroyed instead, as an
 * Aura's is (CR 702.89a), says so in place of that move. */
export function kept(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'destruction_replaced') continue;
    const object = now.get(e.object) ?? was.get(e.object), by = e.by;
    // Only a source core moved to its graveyard was destroyed; one exiled instead keeps its own move line.
    const instead = by.kind === 'effect' ? by.source ?? undefined : undefined;
    const buried = instead ? events.findIndex((m) => m.kind === 'moved' && m.previous === instead && m.from.zone === 'battlefield' && m.to.zone === 'graveyard') : -1;
    const source = instead && buried >= 0 ? was.get(instead) ?? now.get(instead) : undefined;
    lines.at = i;
    if (source) {
      lines.take(new Set([buried]));
      lines.add(source.controller, [{ object: source }, ' was destroyed instead'], { did: { what: 'kept', cards: [source], words: [' was destroyed instead'] } });
      continue;
    }
    if (!object) continue;
    if (by.kind === 'regenerated') {
      // It ends up tapped, so its next change is this tap or a later untap.
      const tap = events.findIndex((t, j) => j > i && t.kind === 'tap_changed' && t.objects.includes(e.object)), change = events[tap];
      if (change?.kind === 'tap_changed' && change.tapped && change.objects.length === 1) lines.take(new Set([tap]));
    }
    const words = [KEPT_WORDS[by.kind]];
    lines.add(object.controller, [{ object }, ...words], { did: { what: 'kept', cards: [object], words } });
  }
}

/** Each permanent core phased out or in (CR 702.26b-c), at its event. A
 * phase-in happens in its controller's untap step (CR 502.1). */
export function phased(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'phased_out' && e.kind !== 'phased_in') continue;
    lines.at = i;
    for (const object of e.objects.flatMap((h) => now.get(h) ?? was.get(h) ?? [])) {
      const words = [e.kind === 'phased_out' ? ' phased out' : ' phased in'];
      lines.add(object.controller, [{ object }, ...words], { did: { what: 'phased', cards: [object], words } });
    }
  }
}

const SKIPPED = {
  extra_turn: 'an extra turn', turn: 'a turn', combat: 'a combat phase',
  untap: 'the untap step', upkeep: 'the upkeep step', draw: 'the draw step',
} as const;

/** Each extra turn or phase and each skip an effect gave (CR 500.7-8, 614.10), each extra turn in that
 * turn, each part skipped, and each change to day or night, in the turn it came in: a permanent that did it is named, unless it has no name (CR 708.2a). */
export function scheduled(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    lines.at = i;
    // CR 732.1: the game's own, so it reads under whose turn it is.
    if (e.kind === 'day_night_changed') lines.add(lines.owner(), [`It became ${e.to}`], { did: { what: 'day_night', phrase: [`it became ${e.to}`] } });
    else if (e.kind === 'turn_began' && e.extra) lines.add(e.player, ['Started an extra turn']);
    else if (e.kind === 'skipped') {
      const object = e.source ? now.get(e.source) ?? was.get(e.source) : undefined;
      const by: LogPart | null = !e.oracle_id ? null : object ? { object } : { oracle_id: e.oracle_id };
      lines.add(e.player, by ? [`Skipped ${SKIPPED[e.what]} because of `, by] : [`Skipped ${SKIPPED[e.what]}`]);
    } else if (e.kind === 'schedule_changed') {
      const { change } = e, n = change.kind === 'extra_turns' ? change.count : change.kind === 'skip' && change.times.kind === 'next' ? change.times.count : undefined;
      const said = changeWords(change, n);
      lines.add(e.player, [`${said[0]!.toUpperCase()}${said.slice(1)}`], { did: { what: 'scheduled', change, ...(n === undefined ? {} : { n }) } });
    }
  }
}

/** Each permanent an effect made a copy (CR 707.2), at its event, by the
 * card it was before: its own when it already showed another's. A copied token
 * has no printed card: the name the view shows for its only copy says it,
 * unless that is the name it had, as when the copy has ended. */
export function copied(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    const object = e.kind === 'became_copy' ? was.get(e.object) ?? now.get(e.object) : undefined;
    if (e.kind !== 'became_copy' || !object) continue;
    lines.at = i;
    const subject: Card = object.copied_oracle_id && object.oracle_id && !object.face_down ? { oracle_id: object.oracle_id, shows: 'front' } : object;
    const shown = now.get(e.object), once = events.filter((x) => x.kind === 'became_copy' && x.object === e.object).length === 1;
    const name = once && shown && !shown.face_down && shown.names?.[0] !== was.get(e.object)?.names?.[0] ? shown.names?.[0] : undefined;
    lines.group(object.controller, ' became a copy of ', subject, { after: [e.copied_oracle_id ? { oracle_id: e.copied_oracle_id, ...(once && shown?.copied_oracle_id === e.copied_oracle_id && shown.names ? { shows: shown.names } : {}) } : name ?? 'another permanent'], subject: true, what: 'copied' });
  }
}

/** Each permanent turned face up (CR 702.37e) or transformed (CR 701.27a), at
 * its event, by the face the view shows now; one that has since left reads as
 * it was last seen, and one transformed by the face it had. */
export function turned(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'face_changed') continue;
    const object = now.get(e.object) ?? was.get(e.object);
    if (!object) continue;
    lines.at = i;
    // Transformed once since the view before, that view shows the face it had.
    const from = was.get(e.object), seen = now.get(e.object), name = seen?.names?.[0], up = seen?.token ? name?.replace(/ Token$/, '') : name;
    const both = e.change === 'transformed' && from && !from.face_down && up && from.names?.[0] !== name && events.filter((x) => x.kind === 'face_changed' && x.object === e.object).length === 1;
    const words = [e.change === 'turned_face_up' ? ' was turned face up' : e.change === 'turned_face_down' ? ' was turned face down' : both ? ` transformed into ${up}` : ' transformed'], card = both ? from : object;
    lines.add(object.controller, [{ object: card }, ...words], { did: { what: 'turned', cards: [card], words } });
  }
}

/** Each keyword action core says was completed (CR 701), at its event, holding
 * the moves it made: "Milled 4 cards: …", "Bears explored, got 1 +1/+1 counter".
 * Surveil and manifest dread say no more than the moves this seat saw. */
export function keyworded(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'keyword_action') continue;
    const { player, action } = e, cards = e.objects.flatMap((h) => now.get(h) ?? was.get(h) ?? []), [object] = cards;
    lines.at = i;
    if (action.keyword === 'mill') {
      // CR 701.17c: the count is core's; a card that moved on since has no name here, and one a replacement exiled has its own line.
      const { count } = action, named = cards.filter((c) => c.zone.zone === 'graveyard');
      lines.add(player, count === 1 && named[0] ? ['Milled ', { object: named[0] }] : [`Milled ${plural(count, 'card')}`, ...(named.length ? [': ', ...list(named, Math.max(0, count - cards.length))] : [])], { did: { what: 'milled', cards: named, n: count } });
      continue;
    }
    // A spell copy shows no payment of its own (CR 707.10). The original
    // can still name a departed participant by this seat's receipt handle.
    const departed = !object && e.objects.length && (action.keyword === 'connive' || action.keyword === 'explore')
      ? [...view.stack, ...before.stack].flatMap((entry) => entry.paid_costs?.objects ?? []).find((row) => row.handle === e.objects[0])?.name : null;
    const head: LogPart[] | null = action.keyword === 'surveil' ? ['Surveiled'] : action.keyword === 'win_clash' ? ['Won the clash'] : action.keyword === 'manifest_dread' ? ['Manifested dread']
      // CR 701.22a: the count is public; the cards stay with their placement line.
      : action.keyword === 'scry' ? [`Scried ${action.looked}`]
      : action.keyword === 'tempt' ? (object ? ['Chose ', { object }, ` as ${player === view.viewer ? 'your' : 'their'} Ring-bearer`] : ['Got tempted by the Ring'])
      : action.keyword === 'exert' ? ['Exerted ', object ? { object } : 'a permanent']
      : action.keyword === 'explore' || action.keyword === 'connive' ? [object ? { object } : departed ?? 'A permanent', action.keyword === 'explore' ? ' explored' : ' connived']
      : null;
    if (!head) continue;
    const made = madeBy(events, lines.causes, i);
    // CR 701.22a: the headline says how many went to the bottom, which is public.
    const bottomed = action.keyword === 'scry' ? [...made].reduce((n, k) => { const x = events[k]!; return n + (x.kind === 'library_placed' ? x.count : 0); }, 0) : 0;
    const held = lines.take(made).flatMap(([first, ...rest]): LogPart[] => {
      const own = typeof first === 'object' && 'object' in first && first.object.handle === object?.handle, [lead, ...more] = own ? rest : [first!, ...rest];
      const brief = more.map((p) => (typeof p === 'string' ? p.replace(' from the library', '') : p));
      return typeof lead === 'string' ? [`, ${lower(lead.trimStart().replace(' from the library', ''))}`, ...brief] : [', ', lead!, ...brief];
    });
    const said = !departed && typeof head[0] === 'string' ? [lower(head[0]), ...head.slice(1)] : head;
    lines.add(player, [...head, ...held], { did: { what: 'keyword', cards, phrase: bottomed ? [...said, ` (${bottomed} to the bottom)`] : said } });
  }
}

/** What permanents and players became, at core's events: a goad (CR 701.15a), a
 * monstrosity (CR 701.37a), a Room's door by its printed half (CR 709.5e), renown, suspicion and a saddle, the
 * monarch (CR 726.1), and a card in exile that became plotted (CR 702.170c).
 * A Ring-bearer, an exerted or a prepared permanent and a Class level are named by the
 * tempt, exert, prepare-copy and ability lines. */
export function marked(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    lines.at = i;
    if (e.kind === 'plotted') {
      const object = now.get(e.object) ?? was.get(e.object);
      if (object) lines.group(e.player, DESIGNATED.plotted, object, { subject: true });
    }
    if (e.kind === 'ventured') {
      const card = DUNGEONS[e.destination.name];
      lines.add(e.player, [`Entered ${card.rooms[e.destination.room]!.name} in ${card.name}`]);
    }
    if (e.kind === 'completed_dungeon') lines.add(e.player, [`Completed ${DUNGEONS[e.dungeon].name}`]);
    if (e.kind !== 'marked') continue;
    const { holder, mark } = e;
    if (holder.entity === 'player') {
      if (mark.name === 'speed') lines.add(holder.player, [`Speed is now ${mark.number}`]);
      else if (PLAYER_LINES[mark.name]) lines.add(holder.player, [PLAYER_LINES[mark.name]!]);
      continue;
    }
    const object = now.get(holder.object) ?? was.get(holder.object);
    if (!object) continue;
    if (e.lost && mark.name === 'suspected') lines.group(e.player, ' is no longer suspected', object, { subject: true });
    else if (mark.name === 'goaded') lines.group(e.player, DESIGNATED.goaded, object);
    else if (mark.name === 'monstrous' || mark.name === 'solved' || mark.name === 'renowned' || mark.name === 'suspected' || mark.name === 'saddled') lines.group(e.player, DESIGNATED[mark.name], object, { subject: true });
    else if (mark.name === 'unlocked') lines.add(e.player, [e.lost ? 'Locked ' : 'Unlocked ', { object, half: mark.half! }]);
  }
  lines.at = undefined;
}
const PLAYER_LINES: Readonly<Record<string, string>> = { monarch: 'Became the monarch', initiative: 'Took the initiative', citys_blessing: "Got the city's blessing", enduring_story: 'Got an enduring story' };

/** Cards separated into piles and the pile chosen (CR 700.3), at core's
 * events: each pile by name to a seat shown it, else by its size. */
export function piled(lines: Lines, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    lines.at = i;
    if (e.kind === 'pile_chosen') lines.add(e.player, [`Chose Pile ${e.pile + 1}`], { did: { what: 'piles' } });
    if (e.kind !== 'piles_separated') continue;
    const said = `Separated ${plural(e.piles.reduce((n, p) => n + p.count, 0), 'card')} into piles of `;
    lines.add(e.player, e.piles.flatMap(({ count, cards }, k): LogPart[] => [`${k ? ' and ' : said}${count}`,
      ...(cards.length ? [' (', ...list(cards.map((oracle_id) => ({ oracle_id }))), ')'] : [])]), { did: { what: 'piles', phrase: [`${lower(said)}${e.piles.map((p) => p.count).join(' and ')}`] } });
  }
  lines.at = undefined;
}

/** Each answer to a "you may" at core's event for it (CR 608.2d): this seat's
 * by its button if no public words are given, others then as yes or no. An answer core does not
 * publish has no event, and no line says it is missing. */
export function answered(lines: Lines, view: View, events: readonly VisibleTableEvent[], offer: Offer): void {
  let asked: Offer = offer;
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'optional_answered') continue;
    lines.at = i;
    const chose = e.answer ?? (e.player === view.viewer ? asked[e.accepted ? 'accept' : 'decline'] : undefined);
    // An X is a number named, not a button's words.
    const said = chose && (chose === `X = ${e.number}` ? chose : `“${chose}”`);
    lines.add(e.player, [said ? `Chose ${said}` : e.accepted ? 'Said yes' : 'Declined'], { did: { what: e.accepted ? 'accepted' : 'declined', ...(said ? { phrase: [`chose ${said}`] } : {}) } });
    if (e.player === view.viewer) asked = {};
  }
  lines.at = undefined;
}

/** What was chosen as a permanent entered (CR 614.12a), at the event that put
 * it there. */
export function chosen(lines: Lines, view: View, was: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const object of view.objects) {
    if (JSON.stringify(was.get(object.handle)?.choices) === JSON.stringify(object.choices)) continue;
    lines.at = eventAt(events, (e) => ((e.kind === 'moved' || e.kind === 'departed') && e.successor === object.handle) || (e.kind === 'token_created' && e.object === object.handle));
    // One made or shown while something resolved has a line of its own.
    if (lines.at === undefined && events.some((e) => e.kind === 'choices_made')) continue;
    for (const { by, value } of object.choices ?? []) {
      const said = value.chosen === 'hidden' ? 'Chose in secret for ' : `Chose ${answerWords(value, (player) => seatWords(view, player))} for `;
      lines.add(by ?? object.controller, [said, { object }]);
    }
  }
}

/** What players chose as something resolved (CR 608.2d), and what they had chosen in secret, as everyone is shown it. */
export function choices(lines: Lines, view: View, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'choices_made') continue;
    lines.at = i;
    const said = new Map<number, string[]>();
    for (const { player, answer } of e.choices) said.set(player, [...said.get(player) ?? [], answerWords(answer, (seat) => seatWords(view, seat))]);
    for (const [player, words] of said) lines.add(player, [`${e.secretly ? 'Revealed their choice:' : 'Chose'} ${words.join(' and ')}`]);
  }
  lines.at = undefined;
}

/** Each declaration at core's event for it (CR 508.1, 509.1); creatures put
 * onto the battlefield attacking log only their entry (CR 508.4). A step
 * with no events (a resume) reads attackers and blockers new to view.combat. */
export function combat(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  const object = (h: string) => now.get(h) ?? was.get(h);
  const declare = (attacks: readonly { attacker: string; defender: number; planeswalker?: string | null }[], blocks: readonly { blocker: string; attacker: string }[]) => {
    const groups = new Map<string, { player: number; head: LogPart[]; objects: VisibleObject[] }>();
    const add = (key: string, player: number, head: LogPart[], o: VisibleObject) => {
      const group = groups.get(key) ?? { player, head, objects: [] };
      group.objects.push(o);
      groups.set(key, group);
    };
    for (const a of attacks) {
      const o = object(a.attacker), walker = a.planeswalker ? object(a.planeswalker) : undefined;
      if (o) add(`a|${o.controller}|${a.defender}|${a.planeswalker ?? ''}`, o.controller, ['Attacked ', walker ? { object: walker } : seatWords(view, a.defender)], o);
    }
    for (const b of blocks) {
      const o = object(b.blocker), attacker = object(b.attacker);
      if (o && attacker) add(`b|${b.attacker}|${o.controller}`, o.controller, ['Blocked ', { object: attacker }], o);
    }
    for (const { player, head, objects } of groups.values()) lines.add(player, [...head, ' with ', ...list(objects)], {}, lines.latest());
  };
  // CR 508.1h-j, 509.1d-f: what core says its player paid for a declaration.
  const paid = (cost: Extract<VisibleTableEvent, { kind: 'attackers_declared' }>['paid'], by: string | undefined, to: string) => {
    const payer = by ? object(by)?.controller : undefined;
    const said = cost ? [...costTotal(cost.mana) ? [costText(cost.mana)] : [], ...cost.life ? [`${cost.life} life`] : []].join(' and ') : '';
    if (said && payer !== undefined) lines.add(payer, [`Paid ${said} ${to}`], {}, lines.latest());
  };
  if (!events.length) {
    const prior = new Map(before.combat.map((attack) => [attack.attacker, attack]));
    declare(view.combat.filter((a) => !prior.has(a.attacker)),
      view.combat.flatMap((a) => a.blockers.filter((h) => !prior.get(a.attacker)?.blockers.includes(h)).map((blocker) => ({ blocker, attacker: a.attacker }))));
    return;
  }
  for (const [i, e] of events.entries()) {
    lines.at = i;
    if (e.kind === 'attackers_declared') { declare(e.attacks, []); paid(e.paid, e.attacks[0]?.attacker, 'to attack'); }
    if (e.kind === 'blockers_declared') { declare([], e.blocks); paid(e.paid, e.blocks[0]?.blocker, 'to block'); }
  }
  lines.at = undefined;
}

/** Life, counters, emblems, shuffles, leaving the game and what that revealed, by player. */
export function players(lines: Lines, before: View, view: View, events: readonly VisibleTableEvent[]): void {
  shuffles(lines, before, view, events);
  for (const player of view.players) {
    const prior = before.players.find((p) => p.player === player.player);
    if (!prior) continue;
    const id = player.player;
    lines.at = undefined;
    // A line for each of core's life changes, at its event; a view no event
    // explains (a resume, a reload, a gap) says the net change once.
    const said = (change: number, total: string) => change && lines.add(id, [`${change > 0 ? 'Gained' : 'Lost'} ${Math.abs(change)} life (${total})`], { did: { what: 'life', n: change } });
    const changes = events.flatMap((e, i) => (e.kind === 'life_changed' && e.player === id ? [{ i, e }] : []));
    for (const { i, e } of changes) {
      const change = amount(e.current) - amount(e.previous), became = `ent to ${e.current} life`;
      lines.at = i;
      // CR 119.5, 701.12a: a total that was set or exchanged reads as what it became, though the rules make it a gain or a loss.
      if (e.set) lines.add(id, [`W${became} (was ${e.previous})`], { did: { what: 'life', n: change, phrase: [`w${became}`] } });
      else said(change, e.current);
    }
    lines.at = undefined;
    if (!changes.length) said(amount(player.life) - amount(prior.life), player.life);
    // Like life, each kind of counter a player got or lost (CR 122.1): one line
    // at core's first event for it, else the net change of the kinds a view states.
    const counts = new Map<string, { at?: number; delta: number; name: string }>();
    for (const [i, e] of events.entries()) {
      if (e.kind !== 'counters_changed' || e.holder.entity !== 'player' || e.holder.player !== id) continue;
      const delta = amount(e.current) - amount(e.previous), name = e.counter, key = `${name} ${delta > 0} ${lines.part(i)}`, prior = counts.get(key);
      counts.set(key, { at: prior?.at ?? i, name, delta: (prior?.delta ?? 0) + delta });
    }
    if (!counts.size) for (const name of ['poison', 'energy', 'experience', 'rad'] as const) counts.set(name, { name, delta: amount(player.counters?.[name]) - amount(prior.counters?.[name]) });
    for (const { at, delta, name } of counts.values()) {
      lines.at = at;
      if (delta) lines.add(id, [`${delta > 0 ? 'Got' : 'Lost'} ${plural(Math.abs(delta), `${name} counter`)}`], { on: [seatHandle(id)], did: { what: 'counters', n: delta, counter: name } });
    }
    lines.at = undefined;
    // A player's emblems come in creation order and go only when they leave the game (CR 800.4a).
    const emblems = ({ emblems = [] }: View) => emblems.filter((e) => e.owner === id);
    for (const { creator, name } of emblems(view).slice(emblems(before).length)) {
      // Only The Ring has no creator: the rules make it (CR 701.54c).
      lines.add(id, creator ? ['Got an emblem from ', { oracle_id: creator }] : [`Got an emblem named ${name}`]);
    }
    const left = events.findIndex((e) => e.kind === 'player_left' && e.player === id), gone = events[left];
    const removed = gone?.kind === 'player_left' && gone.permanents ? `\u00a0· ${gone.permanents} permanent${gone.permanents === 1 ? '' : 's'} removed` : '';
    lines.at = left < 0 ? undefined : left;
    if (player.status === 'left' && prior.status !== 'left') lines.add(id, [...lossWords(view, player).flatMap((p) => p ?? []), ...(removed ? [removed] : [])]);
    // CR 708.9: its face-down cards were revealed as they left; a face-down token has no printed card to name.
    const revealed = ({ revealed_face_down = [] }: View) => revealed_face_down.filter((r) => r.owner === id);
    const rows = revealed(view).slice(revealed(before).length), cards = rows.flatMap(({ oracle_id }) => (oracle_id.startsWith('token:') ? [] : [{ oracle_id, shows: 'front' as const }]));
    if (cards.length) lines.add(id, [`Revealed ${rows.length === 1 ? 'a face-down card' : 'face-down cards'}: `, ...list(cards, rows.length - cards.length)], { did: { what: 'revealed', cards } });
  }
}

const SHUFFLED = { did: { what: 'shuffled' as const } };

/** A look at another player's hand or library that this seat did not see (CR 402.3, 701.20e):
 * who looked and where, never a card or a count. Once, and not beside a reveal of what was looked at. */
export function looked(lines: Lines, view: View, events: readonly VisibleTableEvent[]): void {
  const said = new Set<string>();
  for (const [i, e] of events.entries()) {
    // CR 701.23a: which zones someone searched is no secret; what they saw is.
    if (e.kind === 'searched') for (const owner of new Set(e.zones.flatMap((z) => 'owner' in z ? [z.owner] : []))) {
      const zones = e.zones.flatMap((z) => 'owner' in z && z.owner === owner ? [z.zone] : []);
      const what = `searched ${owner === e.player ? 'the' : seatOwns(view, owner)} ${zones.length > 1 ? `${zones.slice(0, -1).join(', ')} and ${zones.at(-1)}` : zones[0]}`;
      lines.at = i;
      lines.add(e.player, [`S${what.slice(1)}`], { did: { what: 'revealed', phrase: [what] } });
    }
    if (e.kind !== 'looked_at') continue;
    const cause = lines.causes[i], key = `${e.viewer} ${e.player} ${e.from.zone} ${cause}`;
    if (said.has(key) || events.some((x, k) => x.kind === 'revealed' && x.player === e.player && x.from.zone === e.from.zone && lines.causes[k] === cause)) continue;
    said.add(key);
    const what = `looked at ${seatOwns(view, e.player)} ${e.from.zone === 'hand' ? 'hand' : 'library'}`;
    lines.at = i;
    lines.add(e.viewer, [`L${what.slice(1)}`], { did: { what: 'revealed', phrase: [what] } });
  }
}

/** Cards another player's hand gave to a library (Lost Hours, CR 401.7), at core's moves: each named only when
 * this seat held it, as a revealed or looked-at hand shows it, the rest a count. Your own read as their moves. */
export function handed(lines: Lines, view: View, was: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  const groups = new Map<string, { at: number; player: number; where: string; cards: VisibleObject[]; n: number }>();
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'moved' || e.from.zone !== 'hand' || e.to.zone !== 'library' || e.from.owner === view.viewer) continue;
    const where = e.depth ? ` ${fromTop(e.depth)} of the library` : e.position ? END_WORDS[e.position] : ' into the library';
    const key = `${e.from.owner} ${where} ${lines.causes[i]}`, group = groups.get(key) ?? { at: i, player: e.from.owner, where, cards: [], n: 0 };
    const held = e.previous ? was.get(e.previous) : undefined;
    if (held?.oracle_id) group.cards.push(held);
    group.n++;
    groups.set(key, group);
  }
  for (const { at, player, where, cards, n } of groups.values()) {
    const what: LogPart[] = cards.length ? list(cards, n - cards.length) : [n === 1 ? 'a card' : `${n} cards`];
    lines.at = at;
    lines.add(player, ['Put ', ...what, where], { did: { what: 'keyword', cards, n, phrase: ['put ', ...what, where] } });
  }
}

/** Cards already in a library put on one end (CR 401.4), each named only when
 * core says this seat was shown it, the rest a count. The owner who chose their order reads them top first. */
export function placed(lines: Lines, view: View, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'library_placed') continue;
    const cards = e.cards.map((oracle_id) => ({ oracle_id })), rest = e.count - cards.length;
    // One card has no order; equal cards apart in an order are each said.
    const ordered = e.ordered && cards.length > 1;
    const what: LogPart[] = ordered ? cards.flatMap((card, k): LogPart[] => [...(k ? [', '] : []), cardPart(card)]) : cards.length ? list(cards, rest) : [plural(e.count, 'card')];
    // Another player may have chosen (core's `actor`): their line, then whose library it is.
    const by = e.actor ?? e.owner, end = by === e.owner ? END_WORDS[e.end] : END_WORDS[e.end].replace('the library', `${seatOwns(view, e.owner)} library`);
    const where = `${end}${ordered ? ', in this order' : ''}`;
    lines.at = i;
    lines.add(by, ['Put ', ...what, where], { did: { what: 'keyword', cards, n: e.count, phrase: ['put ', ...what, where] } });
  }
}

/** A card revealed and then put on top of the library its search shuffled (Personal
 * Tutor), which no event says: core now knows that library's top card, and it is the card revealed.
 * One that left the library instead tells nothing of its top, which another copy may be. */
export function topped(lines: Lines, view: View, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'shuffled' || events.some((x, k) => k > i && ((x.kind === 'shuffled' && x.player === e.player) || (x.kind === 'library_placed' && x.owner === e.player)
      || x.kind === 'drawn' && x.player === e.player || (x.kind === 'moved' && [x.from, x.to].some((z) => z.zone === 'library' && z.owner === e.player))))) continue;
    const top = view.known_library_positions?.find((k) => k.library_owner === e.player && k.position === 1)?.oracle_id, cause = lines.causes[i];
    if (!top || !cause || !events.some((x, k) => k < i && x.kind === 'revealed' && !x.looked && x.player === e.player && x.cards.includes(top) && lines.causes[k] === cause)) continue;
    if (events.some((x, k) => k < i && x.kind === 'moved' && x.from.zone === 'library' && x.from.owner === e.player && lines.causes[k] === cause)) continue;
    const card = { oracle_id: top };
    lines.at = i;
    lines.add(e.player, ['Put ', ...list([card]), END_WORDS.top], { did: { what: 'keyword', cards: [card], phrase: ['put ', ...list([card]), END_WORDS.top] } });
  }
}

/** This seat's search that found nothing, before the shuffle that ends it: core sends no event for it.
 * Shown cards it may leave, the seat chose none if none left the library or was revealed, nor one it
 * offered from a graveyard or hand searched with it. What a graveyard gave up counts too: core finds a card
 * that must be found without asking, and may ask for the rest one at a time. */
export function searched(lines: Lines, view: View, events: readonly VisibleTableEvent[], offer: Offer): void {
  const own = view.viewer, shuffle = eventAt(events, (e) => e.kind === 'shuffled' && e.player === own);
  const at = offer.search === 'empty' ? shuffle ?? eventAt(events, (e) => e.kind === 'departed') : offer.search === 'open' ? shuffle : undefined;
  if (at === undefined) return;
  const outside = offer.outside ?? [];
  if (events.some((e) => e.kind === 'library_placed' ? e.owner === own : (e.kind === 'moved' || e.kind === 'revealed') && e.from.zone === 'library' && e.from.owner === own
    || (e.kind === 'moved' ? outside.includes(e.previous ?? '') || e.from.zone === 'graveyard' && e.from.owner === own : e.kind === 'revealed' && (!!outside.length || e.from.zone === 'graveyard') && e.player === own && e.from.zone !== 'library'))) return;
  const [said, phrase] = offer.search === 'empty' ? ['Found no matching cards', 'found no matching cards'] : ['Chose to find nothing', 'chose to find nothing'];
  lines.at = at - .5;
  lines.add(own, [said], { did: { what: 'keyword', cards: [], phrase: [phrase] } });
}

/** A permanent that became attached (CR 701.3a), at core's event for it. One that resolved as a spell onto
 * what it now enchants says so already: its cast named the target. */
export function attached(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  const object = (h: string) => now.get(h) ?? was.get(h);
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'attached' || events.some((d) => d.kind === 'departed' && d.successor === e.object)) continue;
    const o = object(e.object), host = e.to.entity === 'object' ? object(e.to.object) : undefined;
    if (!o || (e.to.entity === 'object' && !host)) continue;
    const on: LogPart = e.to.entity === 'player' ? seatWords(view, e.to.player) : { object: host! };
    // Its own ability's digest names it already.
    const row = before.stack.find((r) => lines.causes[i] === `r:${r.handle}`), own = (row?.ability?.source.announced ?? row?.triggered?.source?.announced) === o.handle;
    lines.at = i;
    lines.add(o.controller, ['Attached ', { object: o }, ' to ', on], { did: { what: 'keyword', cards: [o], phrase: ['attached ', ...(own ? [] : [{ object: o }, ' ']), 'to ', on] } });
  }
  lines.at = undefined;
}

/** A counter that did nothing, its target one that can't be countered (CR 101.2, 701.6a). */
export function uncountered(lines: Lines, before: View, view: View, events: readonly VisibleTableEvent[], name: (row: View['stack'][number], at: View) => LogPart | null | undefined): void {
  const said = (handle: string) => {
    const now = view.stack.find((r) => r.handle === handle), row = before.stack.find((r) => r.handle === handle) ?? now;
    return row && { player: row.controller, name: name(row, now === row ? view : before) };
  };
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'counter_failed') continue;
    const target = said(e.handle), by = said(e.by);
    if (!target?.name) continue;
    lines.at = i;
    const what: LogPart[] = ["couldn't counter ", target.name];
    lines.add((by ?? target).player, by?.name ? [by.name, ' ', ...what] : [target.name, " couldn't be countered"], { did: { what: 'keyword', cards: [], phrase: what } });
  }
  lines.at = undefined;
}

/** Permanents an effect or a cost tapped or untapped (CR 701.26a-b), under the
 * controller of what caused it, else of the first permanent. Core sends one event
 * for each target: what one cause did to several reads as one line. */
export function tapped(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  const groups: { readonly at: number; readonly cause: Under | null; readonly verb: 'tapped ' | 'untapped '; readonly cards: VisibleObject[] }[] = [];
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'tap_changed') continue;
    const cards = e.objects.flatMap((h) => now.get(h) ?? was.get(h) ?? []), cause = lines.causes[i] ?? null, verb = e.tapped ? 'tapped ' : 'untapped ';
    if (!cards.length) continue;
    // A card already turned since then starts a new line, so the lines keep their order.
    const same = cause ? groups.filter((g) => g.cause === cause) : [], turned = same.findLastIndex((g) => g.cards.some((c) => cards.some((d) => d.handle === c.handle)));
    const group = same.slice(turned + 1).find((g) => g.verb === verb);
    if (group) group.cards.push(...cards);
    else groups.push({ at: i, cause, verb, cards: [...cards] });
  }
  for (const { at, verb, cards } of groups) {
    lines.at = at;
    lines.add(causer(lines, before, view, at) ?? cards[0]!.controller, [`${verb[0]!.toUpperCase()}${verb.slice(1)}`, ...list(cards)], { did: { what: 'keyword', cards, phrase: [verb, ...joined(cards)] } });
  }
}

/** Permanents a player chose not to untap in their untap step (CR 502.3). */
export function stayed(lines: Lines, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>, events: readonly VisibleTableEvent[]): void {
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'kept_tapped') continue;
    const cards = e.objects.flatMap((h) => now.get(h) ?? was.get(h) ?? []);
    if (!cards.length) continue;
    lines.at = i;
    lines.add(e.player, ['Kept ', ...list(cards), ' tapped']);
  }
}

/** "Shuffled the library" at core's shuffle (CR 701.24a), or one line when several
 * players shuffled for one cause ("Each player shuffled their library"), under
 * the controller of the object resolving, else the active player. */
function shuffles(lines: Lines, before: View, view: View, events: readonly VisibleTableEvent[]): void {
  const groups = new Map<Under | number, { at: number; players: number[] }>();
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'shuffled') continue;
    const key = lines.causes[i] ?? i, group = groups.get(key) ?? { at: i, players: [] };
    groups.set(key, { ...group, players: [...group.players, e.player] });
  }
  for (const { at, players: shuffled } of groups.values()) {
    lines.at = at;
    if (shuffled.length === 1) { lines.add(shuffled[0]!, ['Shuffled the library'], SHUFFLED); continue; }
    const place = lines.place(lines.turn()), names = [...shuffled].sort((a, b) => place(a) - place(b)).map((p) => seatWords(view, p));
    const all = shuffled.length === view.players.filter((p) => p.status !== 'left').length;
    const who = `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;
    const said = all ? 'each player shuffled their library' : `${who} shuffled their libraries`;
    lines.add(causer(lines, before, view, at) ?? view.active ?? shuffled[0]!, [`${said[0]!.toUpperCase()}${said.slice(1)}`], { did: { ...SHUFFLED.did, phrase: [said] } });
  }
}

/** Coins and dice once each, by their game-monotonic ids (CR 705, 706). */
export function rolls(lines: Lines, view: View, rolled: number): number {
  let high = rolled;
  for (const outcome of view.random_outcomes ?? []) {
    if (outcome.id <= rolled) continue;
    high = Math.max(high, outcome.id);
    const roll = outcome.kind === 'coin' ? { kind: 'coin' as const, coins: outcome.coins }
      : { kind: 'dice' as const, dice: outcome.dice.map((d) => ({ sides: d.sides, value: d.natural })) };
    if (roll.kind === 'coin' ? roll.coins.length : roll.dice.length) lines.add(outcome.player, [rollLine(roll)], {}, outcome.turn);
  }
  return high;
}
