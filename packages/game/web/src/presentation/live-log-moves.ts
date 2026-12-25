import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import { fromTop } from './library-words.ts';
import { drew, END_WORDS, ended, eventAt, ZONE_WORDS, type Lines, type ZoneName } from './live-log-drafts.ts';
import { cast, copying } from './live-log-stack.ts';
import { backUp, cardPart, frontOf, isType, seatOwns, seatWords, type Card, type Did, type LogPart, type VisibleObject } from './log-lines.ts';
import type { View } from './live-printings.ts';

const sameZone = (a: VisibleObject, b: VisibleObject) => a.zone.zone === b.zone.zone && ('owner' in a.zone ? a.zone.owner : -1) === ('owner' in b.zone ? b.zone.owner : -1);
type Moved = Extract<VisibleTableEvent, { kind: 'moved' }>;
type Replaced = NonNullable<Moved['replaced']>;
const REASON_WORDS = { finality: 'finality counter', commander: 'commander' } as const;

/** CR 614.1a, 616.1: " instead of going to …" and what the host says sent
 * the card elsewhere; an effect's source only when the host named one this
 * viewer sees. */
function instead(replaced: Replaced | undefined, views: readonly View[]): LogPart[] {
  if (!replaced) return [];
  const by = replaced.by.flatMap((r): LogPart[] => {
    if (r.reason !== 'effect') return [REASON_WORDS[r.reason]];
    const object = r.source ? views.flatMap((v) => v.objects).find((o) => o.handle === r.source) : undefined;
    return object ? [{ object }] : [];
  });
  return [` instead of going to ${ZONE_WORDS[replaced.proposed.zone]}`, ...(by.length ? [' (', ...by.flatMap((part, i) => (i ? [', ', part] : [part])), ')'] : [])];
}

/** A card that left `from` and the one that arrived in its place, or either alone. */
export interface Move {
  readonly from: VisibleObject | null;
  readonly to: VisibleObject | null;
  source: ZoneName | null;
  /** The source was read from another player's counts: it picks the verb, never shown as "from". */
  guessed?: true;
  /** One card of a merged permanent: core's move for it, and whether another card covered it. */
  readonly part?: { readonly move: Moved; readonly covered: boolean };
}

/** Core's move for the card a merged permanent showed: the one naming it or, where this viewer had no name for it,
 * one that names no card beneath: a face-down card's is named as it leaves (CR 708.9), a token's need not be. */
function shownMove([top, ...under]: NonNullable<VisibleObject['merged']>, moves: readonly Moved[]): Moved | undefined {
  if (top!.oracle_id) return moves.find((m) => m.oracle_id === top!.oracle_id);
  const rest = moves.filter((m) => !m.oracle_id || !under.some((card) => card.oracle_id === m.oracle_id));
  return rest.find((m) => !!m.oracle_id === !!top!.face_down) ?? rest[0];
}

/** A card that left one zone and one that arrived in another, with no
 * handle in common, are the same card when both show the same Oracle
 * identity. A token is new each time it is made, so it pairs only by handle.
 * A face-down spell shows no identity; it resolves onto the battlefield face
 * down under its controller (CR 708.4). */
function pairs(from: VisibleObject, to: VisibleObject): boolean {
  if (sameZone(from, to) || from.token || to.token || from.owner !== to.owner) return false;
  if (from.oracle_id || to.oracle_id) return from.oracle_id === to.oracle_id;
  return !!from.face_down && !!to.face_down && from.zone.zone === 'stack' && to.zone.zone === 'battlefield' && from.controller === to.controller;
}

const FROM_LIBRARY = ' into hand from the library';

/** Pairs objects that left one zone with those that arrived in another,
 * preferring host move links before matching by Oracle identity. */
export function pairMoves(lines: Lines, before: View, view: View, events: readonly VisibleTableEvent[]) {
  // Library objects are known cards in a hidden pile, not moves anyone saw.
  const tracked = (v: View) => new Map(v.objects.filter((o) => o.zone.zone !== 'library').map((o) => [o.handle, o]));
  const was = tracked(before), now = tracked(view);
  const spellEntry = (v: View, handle: string) => v.stack.find((entry) => entry.spell === handle);
  const gone = [...was.values()].filter((o) => { const n = now.get(o.handle); return !n || !sameZone(n, o); });
  const free = new Set(gone);
  // CR 723.3c: the copy starts in exile. Exclude it before pairing moves
  // so it can't take a matching card's departure or get a second line.
  const prepareCopies = new Set<string>();
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'prepare_copy_created') continue;
    prepareCopies.add(e.object);
    // Name the copy in exile when this viewer sees it, else the permanent.
    const named = now.get(e.object) ?? now.get(e.source) ?? was.get(e.source) ?? ended(events, e.source, now);
    lines.at = i;
    lines.add(e.creator, ['Created a prepare copy of ', named ? { object: named } : 'a permanent']);
  }
  lines.at = undefined;
  const arrived = view.objects.filter((o) => {
    const prior = was.get(o.handle);
    return o.zone.zone !== 'library' && !prepareCopies.has(o.handle) && !(prior && sameZone(prior, o));
  });
  const source = new Map<VisibleObject, VisibleObject>();
  for (const o of arrived) { const prior = was.get(o.handle); if (prior && free.delete(prior)) source.set(o, prior); }
  // Core names which card went where; like cards pair by guess only without it.
  for (const e of events) {
    if (e.kind !== 'moved' || !e.successor || !e.previous) continue;
    const o = arrived.find((a) => a.handle === e.successor), prior = was.get(e.previous);
    if (o && prior && !source.has(o) && free.delete(prior)) source.set(o, prior);
  }
  // A cancelled cast's card goes back face down with nothing naming it to the
  // other seats (CR 734.1): the spell that left says which card it was.
  for (const e of events) {
    if (e.kind !== 'departed' || e.outcome.result !== 'withdrawn') continue;
    const prior = was.get(before.stack.find((entry) => entry.handle === e.handle)?.spell ?? '');
    const o = prior && arrived.find((a) => a.face_down && !source.has(a) && a.owner === prior.owner && a.zone.zone === e.destination?.zone
      && !events.some((m) => m.kind === 'moved' && m.successor === a.handle));
    if (o && free.delete(prior)) source.set(o, prior);
  }
  // A merged permanent leaves as one move per card (CR 731.3), all from its one handle.
  const parts = new Map<VisibleObject, NonNullable<Move['part']>>(), apart: Move[] = [];
  for (const prior of gone) {
    if (!prior.merged?.length) continue;
    const left = events.filter((e): e is Moved => e.kind === 'moved' && e.previous === prior.handle), shown = shownMove(prior.merged, left);
    if (left.length) free.delete(prior);
    for (const move of left) {
      const part = { move, covered: move !== shown }, o = arrived.find((a) => a.handle === move.successor);
      const back = move.to.zone === 'exile' && !!move.successor ? events.find((e): e is Moved => e.kind === 'moved' && e.previous === move.successor && e.to.zone === 'battlefield') : undefined;
      const again = back && arrived.find((a) => a.handle === back.successor);
      if (o) { source.set(o, prior); parts.set(o, part); }
      // Exiled and put back at once: `through` says both.
      else if (again) source.set(again, prior);
      // A token beneath ceases to exist where it went, unnamed (CR 704.5d).
      else if (move.oracle_id || !part.covered) apart.push({ from: prior, to: null, source: 'battlefield', part });
    }
  }
  // A card exiled and put back within this view: the move that exiled it reads too.
  const through = new Map<VisibleObject, { readonly at: number; readonly from: ZoneName }>();
  for (const o of arrived) {
    const back = events.find((e): e is Moved => e.kind === 'moved' && e.successor === o.handle && e.from.zone === 'exile');
    const at = back?.previous ? events.findIndex((e) => e.kind === 'moved' && e.to.zone === 'exile' && e.successor === back.previous) : -1, out = events[at];
    if (o.zone.zone !== 'battlefield' || out?.kind !== 'moved') continue;
    through.set(o, { at, from: out.from.zone });
    const prior = out.previous ? was.get(out.previous) : undefined;
    if (prior && !source.has(o) && free.delete(prior)) source.set(o, prior);
  }
  const copy = (o: VisibleObject, v: View) => o.zone.zone === 'stack' && !!spellEntry(v, o.handle)?.copy;
  // Without a shared handle, the arrival with the fewest possible sources
  // pairs first, so a land drop beside an identical land dying keeps both.
  // A copy of a spell names its original's card but is never that card: it
  // is made on the stack and ceases to exist there (CR 707.10, 707.10a).
  // A card core names as going into a library is a new object if it shows again (CR 400.7).
  const shelved = new Set(events.flatMap((e) => (e.kind === 'moved' && e.to.zone === 'library' && e.previous ? [e.previous] : [])));
  const options = new Map(arrived.filter((o) => !source.has(o) && !copy(o, view))
    .map((o) => [o, [...free].filter((g) => !copy(g, before) && !shelved.has(g.handle) && pairs(g, o))] as const));
  for (const [o, list] of [...options].sort(([, a], [, b]) => a.length - b.length)) {
    const from = list.find((g) => free.has(g));
    if (from) { free.delete(from); source.set(o, from); }
  }
  // What left reads before what arrived: "left the battlefield", then "Put … onto".
  const moves: Move[] = [...[...free].map((g) => ({ from: g, to: null, source: g.zone.zone })), ...apart];
  for (const o of arrived) { const from = source.get(o) ?? null, part = parts.get(o); moves.push({ from, to: o, source: from?.zone.zone ?? null, ...(part ? { part } : {}) }); }
  return { was, now, moves, through, source, spellEntry, copy };
}

/** Reconciles hidden-zone counts (hands and libraries) for each seat,
 * logging draws and library-to-hand puts while inferring missing sources/destinations. */
export function accountHidden(lines: Lines, before: View, view: View, moves: readonly Move[], departed: ReadonlySet<string>,
  copy: (o: VisibleObject, v: View) => boolean, events: readonly VisibleTableEvent[], was: ReadonlyMap<string, VisibleObject>) {
  const viewer = view.viewer;
  // A land played this turn: the active player's land count went up.
  const landDrop = (o: VisibleObject) => o.zone.zone === 'battlefield' && isType(o, 'land') && o.controller === view.active
    && view.turn.number === before.turn.number && view.turn.lands_played > before.turn.lands_played;
  // A move core names says which hidden zone the card left, face down
  // included (CR 400.1, 406.3); only the card stays hidden.
  for (const m of moves) {
    // A spell cast and gone within this view left its caster's hand: core moves it to the stack itself from anywhere public.
    if (m.to && departed.has(m.to.handle)) { m.source = 'hand'; m.guessed = true; continue; }
    const e = m.to && !m.from ? events.find((e): e is Moved => e.kind === 'moved' && e.successor === m.to!.handle) : undefined;
    if (e?.from.zone === 'hand' || e?.from.zone === 'library') m.source = e.from.zone;
  }
  /** Land plays the turn's count leaves for other zones (CR 305.2a): any land
   * that left hand, or arrived from nowhere this viewer saw and core doesn't
   * name as leaving the library, may be the play. */
  const elsewhere = (view.turn.number === before.turn.number ? view.turn.lands_played - before.turn.lands_played : 0)
    - moves.filter(({ from, to, source }) => to?.zone.zone !== 'stack' && (from ? source === 'hand' && isType(from, 'land') : !!to && source !== 'library' && landDrop(to))).length;
  const destination = new Map<VisibleObject, ZoneName>();
  /** A card that stopped showing in a hidden zone (another player's hand)
   * with nothing seen arriving: it may not have moved at all. */
  const unseen = new Set<VisibleObject>();
  for (const player of view.players) {
    const prior = before.players.find((p) => p.player === player.player);
    if (!prior) continue;
    const handGain = player.hand_count - prior.hand_count, libraryLoss = prior.library_count - player.library_count;
    // Core's drawn events are the only draws; any other card from the
    // library to hand may be a search, so it reads as neutral.
    const draws = events.flatMap((e, at) => (e.kind === 'drawn' && e.player === player.player ? [{ at, n: Number(e.count) }] : []));
    const drawing = draws.reduce((n, d) => n + d.n, 0), apart = new Set(draws.map((d) => lines.whole(d.at))).size > 1;
    const unnamed = () => {
      for (const whole of new Set(draws.map((d) => lines.whole(d.at)))) {
        const some = draws.filter((d) => lines.whole(d.at) === whole);
        lines.at = some[0]!.at;
        drew(lines, player.player, some.reduce((n, d) => n + d.n, 0));
      }
    };
    lines.at = draws[0]?.at;
    const arrivals = moves.filter((m) => !m.from && m.to && m.to.owner === player.player && !m.to.token && !copy(m.to, view) && m.to.zone.zone !== 'library');
    const departures = moves.filter((m) => m.from && !m.to && m.from.owner === player.player && !m.from.token && !copy(m.from, before));
    if (player.player === viewer) {
      // Your hand is seen, so a card that arrives there from nowhere left your
      // library; one arriving elsewhere did while your library shrank.
      const toHand = arrivals.flatMap((m) => (m.to!.zone.zone === 'hand' && !departed.has(m.to!.handle) ? [m.to!] : []));
      // Drawn cards no longer in hand left it in this view (drawn, then discarded).
      const fromDraws = Math.max(drawing, toHand.length);
      let fromLibrary = 0, drawnGone = fromDraws - toHand.length;
      for (const m of arrivals) {
        if (m.source) { if (m.source === 'library') fromLibrary++; continue; }
        if (m.to!.zone.zone === 'hand' || m.to!.face_down) continue;
        if (fromLibrary < libraryLoss - fromDraws) { m.source = 'library'; fromLibrary++; } else if (drawnGone > 0) { m.source = 'hand'; drawnGone--; }
      }
      let intoLibrary = Math.max(0, fromLibrary + fromDraws - libraryLoss);
      for (const m of departures) if (intoLibrary > 0 && m.from!.zone.zone !== 'stack') { destination.set(m.from!, 'library'); intoLibrary--; }
      // One that left it for a zone you see is named by where it went: it was in no view of your hand, and no move put it there.
      const passed = arrivals.flatMap((m) => {
        const left = events.find((e): e is Moved => e.kind === 'moved' && e.successor === m.to!.handle && e.from.zone === 'hand');
        return left?.previous && !m.to!.face_down && !was.has(left.previous) && !events.some((e) => e.kind === 'moved' && e.successor === left.previous) ? [m.to!] : [];
      }).slice(0, Math.max(0, drawing - toHand.length));
      const drawnAt = lines.at, crosses = new Set(draws.map((d) => lines.turn(d.at))).size > 1;
      // Core names no move for a draw, so a card it names moving was put there.
      const put = new Map(toHand.map((o) => [o, eventAt(events, (e) => e.kind === 'moved' && e.successor === o.handle)]));
      toHand.sort((a, b) => Number(put.get(a) !== undefined) - Number(put.get(b) !== undefined)).forEach((o, i) => {
        // Core never says which of your cards came with which of several draws, so draws in two turns name none.
        if (i < drawing) { if (!crosses) lines.group(viewer, 'Drew', o, { turn: lines.latest(), what: 'drew', flat: apart }); return; }
        lines.at = put.get(o) ?? drawnAt;
        lines.group(viewer, 'Put', o, { after: [FROM_LIBRARY], turn: lines.latest(), what: 'hand' });
      });
      if (crosses) { unnamed(); continue; }
      lines.at = drawnAt;
      // Draws no longer in hand (drawn, then put back or cast) still count.
      for (const o of passed) lines.group(viewer, 'Drew', o, { turn: lines.latest(), what: 'drew', flat: apart });
      drew(lines, viewer, drawing - passed.length - Math.min(drawing, toHand.length));
      continue;
    }
    // Another player's hand and library are counts. A spell or a land drop
    // left their hand; other arrivals left it while it shrank, else the library.
    // A spell cast while their hand held steady and their library lost a card
    // no draw or named move explains was cast from the library (a permission
    // such as Future Sight's, CR 601.2a), never drawn first.
    let fromHand = 0, fromLibrary = 0;
    // A card shown to this viewer as it went there reads as its owner's line
    // does, by name alone (CR 701.20a): nothing links it to a card in that hand.
    const named = events.flatMap((e, at) => e.kind === 'moved' && e.oracle_id && e.from.zone === 'library' && e.to.zone === 'hand' && e.to.owner === player.player
      ? [{ at, oracle_id: e.oracle_id, shows: 'front' as const }] : []);
    let unexplained = handGain < 0 ? 0 : libraryLoss - drawing - arrivals.filter((m) => m.source === 'library').length - named.length;
    for (const m of arrivals) {
      if (m.source === 'hand') fromHand++;
      else if (m.source === 'library') fromLibrary++;
      else if (m.to!.zone.zone === 'stack' && unexplained-- > 0) { m.source = 'library'; m.guessed = true; fromLibrary++; }
      else if (m.to!.zone.zone === 'stack' || landDrop(m.to!)) { m.source = 'hand'; m.guessed = true; fromHand++; }
    }
    let handLeft = Math.max(0, -handGain) - fromHand;
    // Once draws account for the library's loss, the rest left the hand they were drawn into.
    for (const m of arrivals) {
      if (m.source || m.to!.zone.zone === 'hand') continue;
      m.guessed = true;
      if (handLeft > 0 || (drawing > 0 && fromLibrary >= libraryLoss - drawing)) { m.source = 'hand'; handLeft--; fromHand++; } else { m.source = 'library'; fromLibrary++; }
    }
    // A guess that a card left the library never cancels a draw the counts show.
    // Nor does a card core names going to that hand from anywhere else.
    const returns = events.filter((e) => e.kind === 'moved' ? e.from.zone !== 'library' && e.to.zone === 'hand' && e.to.owner === player.player
      : e.kind === 'departed' && e.destination?.zone === 'hand' && e.destination.owner === player.player).length;
    const toHand = Math.max(0, Math.min(libraryLoss, handGain + fromHand - returns));
    let intoHand = handGain + fromHand - toHand, intoLibrary = Math.max(0, fromLibrary + toHand - libraryLoss);
    for (const m of departures) {
      const zone = m.from!.zone.zone;
      if (zone === 'stack') continue;
      if (zone === 'hand') { unseen.add(m.from!); continue; }
      if (intoHand > 0) { destination.set(m.from!, 'hand'); intoHand--; }
      else if (intoLibrary > 0) { destination.set(m.from!, 'library'); intoLibrary--; }
    }
    const put = toHand - Math.min(drawing, toHand);
    unnamed();
    named.forEach(({ at, ...card }, i) => {
      lines.at = at;
      lines.group(player.player, 'Put', card, { after: [FROM_LIBRARY], turn: lines.latest(), rest: i ? 0 : Math.max(0, put - named.length), what: 'hand' });
    });
    // The rest went to hand unseen; core names a shown one on its move (`named`).
    if (put && !named.length) {
      const shuffle = events.findLastIndex((e) => e.kind === 'shuffled' && e.player === player.player);
      if (shuffle >= 0) lines.at = shuffle - .5;
      lines.add(player.player, [`Put ${put === 1 ? 'a card' : `${put} cards`}${FROM_LIBRARY}`], { did: { what: 'hand', n: put } }, lines.latest());
    }
  }
  lines.at = undefined;
  return { destination, unseen, landDrop, elsewhere };
}

/** Emits log lines for zone moves, exile-and-return flickers, control changes,
 * newly created tokens and spells that completed announcement. */
export function emitMoves(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>,
  moves: readonly Move[], through: ReadonlyMap<VisibleObject, { readonly at: number; readonly from: ZoneName }>,
  sourceMap: ReadonlyMap<VisibleObject, VisibleObject>, departed: ReadonlySet<string>, destination: ReadonlyMap<VisibleObject, ZoneName>,
  unseen: ReadonlySet<VisibleObject>, casting: Record<string, ZoneName | null>, events: readonly VisibleTableEvent[],
  spellEntry: (v: View, handle: string) => View['stack'][number] | undefined, copy: (o: VisibleObject, v: View) => boolean,
  landDrop: (o: VisibleObject) => boolean, elsewhereCount: number): void {
  let elsewhere = elsewhereCount;
  // A removal core reports itself (a stack departure, a player leaving the
  // game, CR 800.4a) is never derived again from the views.
  const reported = new Set([...departed, ...events.flatMap((e) => (e.kind === 'player_left' ? e.objects : []))]);
  const replaced = events.filter((e): e is Moved => e.kind === 'moved' && !!e.replaced), shown = new Set(view.objects.map((o) => o.handle));
  const movedFrom = new Map(events.flatMap((e) => (e.kind === 'moved' ? [[e.previous, e] as const] : [])));
  // The move that made the arrival from where it left, or for a departure whose arrival this viewer can't see, the move it left by.
  const hop = ({ from, to }: Move) => replaced.find((e) => to
    ? e.successor === to.handle && (!from || e.from.zone === from.zone.zone)
    : e.previous === from!.handle && !(e.successor && shown.has(e.successor)))?.replaced ?? undefined;
  // Where this step's chain of host moves left an object this viewer no longer sees.
  const went = (handle: string) => {
    let last: Moved | undefined;
    for (let e = movedFrom.get(handle), hops = 0; e && hops < events.length; e = e.successor ? movedFrom.get(e.successor) : undefined, hops++) last = e;
    return last && !(last.successor && shown.has(last.successor)) ? last : undefined;
  };
  // One that enters as a copy reads by its own card, then what it copied.
  const entering = (to: VisibleObject): LogPart[] => { const copy = copying(to, events); return copy.length ? [{ oracle_id: to.oracle_id!, shows: 'front' }, ...copy] : [{ object: to }]; };
  // CR 401.4, 701.20e: who chose a card that moved into or out of a library, where core says it wasn't its owner.
  const chosenBy = ({ from, to }: Move) => {
    const e = events.find((x): x is Moved => x.kind === 'moved' && (to ? x.successor === to.handle : x.previous === from!.handle));
    const owner = e?.from.zone === 'library' ? e.from.owner : e?.to.zone === 'library' ? e.to.owner : undefined;
    return e?.actor != null && owner !== undefined && e.actor !== owner ? { by: e.actor, owner } : undefined;
  };
  const tokens: VisibleObject[] = [];
  const milled = new Set(events.flatMap((e) => (e.kind === 'keyword_action' && e.action.keyword === 'mill' ? e.objects : [])));
  /** A line its card leads ("Bears died"). */
  const leads = (player: number, what: Did['what'], card: Card, ...said: LogPart[]) => lines.add(player, [cardPart(card), ...said], { did: { what, cards: [card], words: said } });
  // CR 701.21a: core marks the move that left the battlefield, found by its battlefield handle even for a token
  // that ceased to exist. A replaced move keeps its own words.
  // Of a merged creature's cards only the one it showed says it died or was sacrificed: one creature did (CR 700.4).
  const buried = (from: VisibleObject, o: Card, why: LogPart[], covered = false, sacrificed = !!movedFrom.get(from.handle)?.sacrificed) => (sacrificed && !why.length && !covered ? lines.group(from.controller, 'Sacrificed', o, { what: 'sacrificed' })
    : isType(from, 'creature') && !why.length && !covered ? leads(from.controller, 'died', o, ' died') : leads(from.controller, 'graveyard', o, ' went to the graveyard', ...why));
  // A spell that resolved and whose permanent was gone again by this view: its own line is above, this is its end.
  // One that merged left with its host, a move of its own (below).
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'moved' || e.from.zone !== 'battlefield' || e.to.zone !== 'graveyard' || was.has(e.previous!) || !events.some((d) => d.kind === 'departed' && d.successor && d.successor === e.previous)) continue;
    const object = ended(events, e.successor, now);
    lines.at = i;
    if (object) buried(object, object, instead(e.replaced ?? undefined, [view, before]), false, !!e.sacrificed);
  }
  for (const [o, exiled] of through) {
    const prior = sourceMap.get(o);
    lines.at = exiled.at;
    lines.group(prior?.zone.zone === 'battlefield' ? prior.controller : o.owner, ` was exiled${exiled.from === 'battlefield' ? '' : ` from ${ZONE_WORDS[exiled.from]}`}`, frontOf(o), { subject: true, what: 'exiled' });
  }
  for (const m of moves) {
    const { from, to, part } = m, source = m.source;
    if (to && departed.has(to.handle)) continue;
    const pushed = to?.zone.zone === 'stack' ? spellEntry(view, to.handle)?.handle : undefined;
    // A cast from a hand or library has no moved event; one from a public zone has both.
    lines.at = eventAt(events, (e) => e.kind === 'moved' && !!to && e.successor === to.handle)
      ?? eventAt(events, (e) => e.kind === 'pushed' && !!pushed && e.handle === pushed)
      ?? eventAt(events, (e) => (part ? e === part.move : e.kind === 'moved' && !!from && e.previous === from.handle));
    const chose = chosenBy(m), library = chose ? `${seatOwns(view, chose.owner)} library` : ZONE_WORDS.library;
    const words = source && !m.guessed ? ` from ${source === 'library' ? library : ZONE_WORDS[source]}` : '';
    const why = instead(part ? part.move.replaced ?? undefined : hop(m), [view, before]);
    // Every move to a hand reads one way, a token's (gone at once, CR 704.5d) too.
    const returned = (card: Card) => lines.group((to ?? from!).owner, 'Returned', card, { after: [` to hand${source !== 'battlefield' ? words : ''}`, ...why], what: 'returned' });
    if (from && source === 'stack' && from.handle in casting) { delete casting[from.handle]; continue; }
    if (from && reported.has(from.handle)) continue;
    if (!to) {
      // A token that left the battlefield ceases to exist where it went (CR 704.5d), so only the host's moves say where.
      const host = part?.move ?? went(from!.handle), where = host?.to.zone ?? destination.get(from!);
      // CR 708.9: a face-down card is shown to every player as it leaves; core names each card of a merged permanent.
      const left: Card = (from!.face_down || part) && host?.oracle_id ? { oracle_id: host.oracle_id, shows: 'front' } : frontOf(from!);
      // A token outside the battlefield ceases to exist (CR 704.5d, 111.7): no line.
      if ((source === 'stack' && copy(from!, before)) || unseen.has(from!) || (source !== 'battlefield' && from!.token)) continue;
      if (where === 'exile') lines.group(source === 'battlefield' ? from!.controller : from!.owner, ' was exiled', part ? left : frontOf(from!), { after: why, subject: true, what: 'exiled' });
      else if (where === 'graveyard' && source === 'battlefield') buried(from!, part ? left : frontOf(from!), why, part?.covered);
      else if (where === 'hand') returned(left);
      // CR 401.7: cards that went in together share a depth, in no order, so they read as one line.
      else if (where === 'library' && host?.depth) lines.group(from!.owner, ` was put ${fromTop(host.depth)}`, left, { after: [...(chose ? [` by ${seatWords(view, chose.by)}`] : []), ...why], subject: true, what: 'library' });
      else if (where === 'library') leads(from!.owner, 'library', left, host?.position ? ` was put${END_WORDS[host.position]}` : ' was put into the library', ...(chose ? [` by ${seatWords(view, chose.by)}`] : []), ...why);
      else leads(source === 'battlefield' ? from!.controller : from!.owner, 'left', from!, ` left ${ZONE_WORDS[source!]}`, ...why);
      continue;
    }
    switch (to.zone.zone) {
      case 'stack': {
        const entry = spellEntry(view, to.handle);
        if (!entry) break;
        if (entry.copy) lines.add(entry.controller, ['Copied ', { object: to }]);
        else if (!entry.cast_complete) casting[to.handle] = source;
        else cast(lines, entry, to, source);
        break;
      }
      case 'battlefield':
        if (source === 'stack') {
          const entry = from && spellEntry(before, from.handle);
          lines.add(to.controller, ['Resolved ', ...entering(to)], { resolved: entry?.handle ?? from?.handle });
        }
        else if (to.token && !from) tokens.push(to);
        // CR 305.1: a land played from hand, or from another zone a permission names (CR 305.2a).
        else if (source && landDrop(to) && (source === 'hand' || elsewhere-- > 0)) {
          lines.add(to.controller, ['Played ', ...entering(to), ...(source !== 'hand' && words ? [words] : [])]);
        }
        else {
          const exiled = through.has(to);
          // Cards one player gets from several players' graveyards read by whose each left.
          const whose: LogPart[] = !exiled && source === 'graveyard' && to.owner !== to.controller ? [' onto the battlefield from ', { word: seatOwns(view, to.owner), player: to.owner }, ' graveyard'] : [` onto the battlefield${exiled ? ' from exile' : words}`];
          // CR 712.8a: a two-faced card comes back by its front, then as the side it turned to.
          const copy = backUp(to) ? [' as ', { object: to }] : copying(to, events), card: Card = { oracle_id: to.oracle_id!, shows: 'front' };
          if (copy.length) lines.add(to.controller, ['Put ', card, ...whose, ...copy, ...why], { adds: true, did: { what: 'battlefield', cards: [to], n: 1, words: copy } });
          else lines.group(to.controller, 'Put', to, { after: [...whose, ...why], what: 'battlefield' });
        }
        break;
      case 'graveyard':
        if (source === 'battlefield') buried(from!, to, why, part?.covered);
        // Resolved, countered or with every target gone (CR 608.2b): the
        // view does not say which, so the line names only the move.
        else if (source === 'stack') lines.add(spellEntry(before, from!.handle)?.controller ?? to.owner, [{ object: to }, ' left the stack for the graveyard']);
        else if (source === 'hand') lines.group(to.owner, 'Discarded', to, { what: 'discarded' });
        // A mill's own line names its cards (`keyworded`).
        else if (source === 'library') { if (!milled.has(to.handle)) lines.group(chose?.by ?? to.owner, 'Put', to, { after: [` into the graveyard from ${library}`], what: 'binned' }); }
        else leads(to.owner, 'graveyard', to, ` went to the graveyard${words}`, ...why);
        break;
      case 'exile':
        // CR 702.170a: plotting is a special action, so only this move says it; an effect that plots is `designated`'s.
        if (source === 'hand' && to.exile_permission?.designation === 'plotted' && !events.some((e) => e.kind === 'object_designated' && e.object === to.handle)) {
          lines.add(to.owner, ['Plotted ', { object: to }], { did: { what: 'keyword', cards: [to], phrase: ['plotted ', { object: to }] } });
          break;
        }
        // CR 406.3: a face-down card reads by its name to a seat core lets look at it.
        if (source === 'library' && !why.length) lines.group(chose?.by ?? to.owner, 'Exiled', to.face_down && to.oracle_id ? { oracle_id: to.oracle_id, shows: 'front' } : to, { after: [` from ${library}`], what: 'exiled' });
        else lines.group(to.owner, ` was exiled${source && source !== 'battlefield' ? words : ''}`, to, { after: why, subject: true, what: 'exiled' });
        break;
      case 'hand':
        // A card that arrives from nowhere in your hand was drawn (above).
        if (from) returned(to);
        break;
      case 'command':
        leads(to.owner, 'command', to, ' went to the command zone', ...why);
        break;
      case 'library': break;
    }
  }
  // CR 110.2: each change of controller at core's event for it, in the batch that
  // caused it; one back to its owner (a steal ending) reads as regained.
  for (const [i, e] of events.entries()) {
    const o = e.kind === 'control_changed' ? now.get(e.object) ?? was.get(e.object) : undefined;
    if (e.kind !== 'control_changed' || !o) continue;
    lines.at = i;
    lines.group(e.controller, e.controller === o.owner ? 'Regained control of' : 'Gained control of', o, { after: [` from ${seatWords(view, e.previous)}`], what: 'control' });
  }
  for (const token of tokens) {
    lines.at = eventAt(events, (e) => e.kind === 'token_created' && e.object === token.handle);
    lines.group(token.controller, 'Created', token, { what: 'created' });
  }
  // One made and gone again between two views was never shown, so core's events alone say what became of it.
  const brief = new Map<string, { readonly at: number; readonly player: number; readonly name: string | null; readonly gone?: Moved; n: number }>();
  const count = (at: number, player: number, name: string | null, gone?: Moved) => {
    const key = [player, lines.part(at), name, gone && [gone.to.zone, !!gone.sacrificed]].join('|'), found = brief.get(key);
    if (found) found.n++; else brief.set(key, { at, player, name, ...(gone ? { gone } : {}), n: 1 });
  };
  for (const [i, e] of events.entries()) {
    if (e.kind !== 'token_created' || was.has(e.object) || now.has(e.object)) continue;
    count(i, e.creator, e.name ?? null);
    const at = events.findIndex((m) => m.kind === 'moved' && m.previous === e.object && m.from.zone === 'battlefield');
    if (at >= 0) count(at, e.creator, e.name ?? null, events[at] as Moved);
  }
  for (const { at, player, name, gone, n } of brief.values()) {
    const some = name ? `${name}${n > 1 ? ` ×${n}` : ''}` : n === 1 ? 'a token' : `${n} tokens`;
    lines.at = at;
    if (!gone) lines.add(player, [`Created ${some}`], { did: { what: 'created', n } });
    else if (gone.sacrificed) lines.add(player, [`Sacrificed ${some}`]);
    // Its player acts here: a digest and another player's detail put their name before it.
    else lines.add(player, [`Lost ${some} to ${ZONE_WORDS[gone.to.zone]}`]);
  }
  // A spell whose casting finished in this view; one pushed in an earlier view comes before this one's events.
  for (const entry of view.stack) {
    if (!entry.spell || entry.copy || !entry.cast_complete || !(entry.spell in casting)) continue;
    const object = now.get(entry.spell);
    lines.at = eventAt(events, (e) => e.kind === 'pushed' && e.handle === entry.handle) ?? -1;
    if (object) cast(lines, entry, object, casting[entry.spell] ?? null);
    delete casting[entry.spell];
  }
}
