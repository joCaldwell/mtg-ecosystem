import type { Observation } from '@multiverse/game-server-sdk';
import type { PlayLogCard, PlayLogCounts, PlayLogLine, PlayLogPart, PlayLogRun, PlayLogTurn } from '@multiverse/game-ui';
import type { PresentationArtifact } from '../../../generated/presentation.d.ts';
import { faceOf, publicZoneImages, seatTones, type CardImages, type View } from './live-play.ts';

/* The live table's log, read from the committed views this page saw. The wire
 * carries no event log (PermittedView), so each line is the difference between
 * two consecutive permitted views: only what this seat may see, and only since
 * the page opened the table. A card that changes zones is a new object with a
 * new handle (CR 400.7), so a move pairs the card that left with the one that
 * arrived by Oracle identity and owner. Another player's hidden hand and
 * library are counts only: their draws are a number, never a card. */

type VisibleObject = View['objects'][number];
type ZoneName = VisibleObject['zone']['zone'];

/** A committed view and the stream cursor it was published at. */
export interface LogStep { readonly cursor: string; readonly observation: Observation }

/** Words, or a card as the line's view showed it. */
export type LogPart = string | { readonly object: VisibleObject };
export interface LogEntry {
  /** Unique and stable: the view's cursor and the line's place in it. */
  readonly key: string;
  /** The turn it happened in; 0 is the opening. */
  readonly turn: number;
  readonly player: number;
  readonly parts: readonly LogPart[];
  readonly counts?: Partial<PlayLogCounts>;
  /** The land or spell it put on the table. */
  readonly played?: VisibleObject;
  /** Cards another player drew, unnamed. */
  readonly hidden?: number;
  readonly mulligan?: true;
  readonly kept?: number;
}
export interface LiveLog {
  /** The match and seat the log belongs to. */
  readonly scope: string;
  readonly cursor: string | null;
  readonly view: View | null;
  /** The turn the log starts in when the table opened after the opening. */
  readonly since: number | null;
  /** The newest coin or die result logged (ids are game-monotonic). */
  readonly rolled: number;
  /** Spells still being cast, by object handle: the zone each came from. */
  readonly casting: Readonly<Record<string, ZoneName | null>>;
  readonly entries: readonly LogEntry[];
}

/** The newest lines a long game keeps. */
const MAX_ENTRIES = 3000;
/** Cards a line names before "and N more". */
const MAX_NAMES = 5;

/** Adds every committed view after the log's cursor. A view at or before it
 * (a reconnect's resume, a page already read) adds nothing; another match or
 * seat starts a new log. */
export function observeLog(log: LiveLog | null, scope: string, steps: readonly LogStep[]): LiveLog {
  let next: LiveLog = log?.scope === scope ? log : { scope, cursor: null, view: null, since: null, rolled: -1, casting: {}, entries: [] };
  for (const { cursor, observation } of steps) {
    if (next.cursor !== null && BigInt(cursor) <= BigInt(next.cursor)) continue;
    next = advance(next, cursor, observation.view);
  }
  return next;
}

/** One view's lines, as drafts: a grouped line gains cards until it is built. */
interface Draft {
  readonly player: number;
  parts: LogPart[];
  readonly extra: Omit<LogEntry, 'key' | 'turn' | 'player' | 'parts'>;
  readonly group?: { readonly verb: string; readonly after: string; readonly objects: VisibleObject[]; readonly drawn?: true };
}
class Lines {
  readonly drafts: Draft[] = [];
  readonly #groups = new Map<string, Draft>();
  add(player: number, parts: LogPart[], extra: Draft['extra'] = {}): void {
    this.drafts.push({ player, parts, extra });
  }
  /** "Milled A", then "Milled 3: A, B, C" as more arrive in the same view. */
  group(player: number, verb: string, object: VisibleObject, after = '', drawn = false): void {
    const key = `${player}|${verb}|${after}`;
    const found = this.#groups.get(key);
    if (found) { found.group!.objects.push(object); return; }
    const draft: Draft = { player, parts: [], extra: {}, group: { verb, after, objects: [object], ...(drawn ? { drawn: true as const } : {}) } };
    this.#groups.set(key, draft);
    this.drafts.push(draft);
  }
  build(cursor: string, turn: number): LogEntry[] {
    return this.drafts.map((draft, i) => {
      const group = draft.group;
      let parts = draft.parts, extra = draft.extra;
      if (group) {
        const n = group.objects.length;
        const first = group.objects[0]!, alike = group.objects.every((o) => sameCard(o, first));
        parts = n === 1 || alike ? [`${group.verb} ${n === 1 ? '' : `${n} `}`, { object: first }, ...(group.after ? [group.after] : [])]
          : [`${group.verb} ${n}${group.after}: `, ...list(group.objects)];
        if (group.drawn) extra = { counts: { drawn: n } };
      }
      // The opening's lines stay in it, even from the view after it ended.
      const opening = extra.mulligan || extra.kept !== undefined;
      return { key: `${cursor}.${i}`, turn: opening ? 0 : turn, player: draft.player, parts, ...extra };
    });
  }
}
/** Copies a line can name once: "Created 3 [Treasure]". */
const sameCard = (a: VisibleObject, b: VisibleObject) => !a.face_down && !b.face_down && a.oracle_id === b.oracle_id && a.token?.name === b.token?.name;
const list = (objects: readonly VisibleObject[]): LogPart[] => {
  const shown = objects.slice(0, MAX_NAMES), more = objects.length - shown.length;
  return [...shown.flatMap((object, i): LogPart[] => (i ? [', ', { object }] : [{ object }])), ...(more > 0 ? [` and ${more} more`] : [])];
};

function advance(log: LiveLog, cursor: string, view: View): LiveLog {
  const before = log.view;
  const lines = new Lines();
  let { since, rolled, casting } = log;
  if (!before) {
    // The opening is cumulative, so a view in it replays it whole; a view
    // after it starts the log at its turn.
    since = view.setup ? null : view.turn.number;
    rolled = Math.max(-1, ...(view.random_outcomes ?? []).map((outcome) => outcome.id));
    casting = Object.fromEntries(view.stack.flatMap((entry) => entry.spell && !entry.cast_complete ? [[entry.spell, null]] : []));
    if (view.setup) opening(lines, null, view);
  } else {
    if (before.setup || view.setup) opening(lines, before, view);
    // Hands are reshuffled and redrawn during the opening: only its result counts.
    if (!before.setup && !view.setup) casting = table(lines, before, view, casting);
    rolled = rolls(lines, view, rolled);
  }
  const added = lines.build(cursor, view.setup ? 0 : view.turn.number);
  const entries = added.length ? [...log.entries, ...added].slice(-MAX_ENTRIES) : log.entries;
  return { scope: log.scope, cursor, view, since, rolled, casting, entries };
}

/** Mulligans and keeps from the opening's public tally. CR 103.5: a hand of
 * seven; CR 103.5c: a Commander game's first mulligan is free, so a kept hand
 * bottoms one card fewer than its mulligans (core: setup.rs, Bottom). */
function opening(lines: Lines, before: View | null, view: View): void {
  const was = new Map((before?.setup?.players ?? []).map((p) => [p.player, p]));
  // The opening ends once every player kept.
  const now = view.setup?.players ?? before?.setup?.players.map((p) => ({ ...p, kept: true })) ?? [];
  for (const p of now) {
    const prior = was.get(p.player);
    for (let m = prior?.mulligans_taken ?? 0; m < p.mulligans_taken; m++) lines.add(p.player, ['Mulliganed'], { mulligan: true });
    if (p.kept && !prior?.kept) {
      const kept = 7 - Math.max(0, p.mulligans_taken - 1);
      lines.add(p.player, [`Kept ${kept}`], { kept });
    }
  }
}

const sameZone = (a: VisibleObject, b: VisibleObject) => a.zone.zone === b.zone.zone && ('owner' in a.zone ? a.zone.owner : -1) === ('owner' in b.zone ? b.zone.owner : -1);
const isType = (object: VisibleObject, type: string) => object.characteristics?.kind === type || (object.characteristics?.additional_types ?? []).some((t) => t === type);
const ZONE_WORDS: Record<ZoneName, string> = {
  battlefield: 'the battlefield', graveyard: 'the graveyard', exile: 'exile', library: 'the library', hand: 'hand', command: 'the command zone', stack: 'the stack',
};
/** A card that left `from` and the one that arrived in its place, or either alone. */
interface Move {
  readonly from: VisibleObject | null;
  readonly to: VisibleObject | null;
  source: ZoneName | null;
  /** The source was read from another player's counts: it picks the verb, never shown as "from". */
  guessed?: true;
}

/** What changed on the table between two views of the game. */
function table(lines: Lines, before: View, view: View, wasCasting: LiveLog['casting']): LiveLog['casting'] {
  const casting = { ...wasCasting };
  const viewer = view.viewer;
  // Library objects are known cards in a hidden pile, not moves anyone saw.
  const tracked = (v: View) => new Map(v.objects.filter((o) => o.zone.zone !== 'library').map((o) => [o.handle, o]));
  const was = tracked(before), now = tracked(view);
  const spellEntry = (v: View, handle: string) => v.stack.find((entry) => entry.spell === handle);
  const gone = [...was.values()].filter((o) => { const n = now.get(o.handle); return !n || !sameZone(n, o); });
  const free = new Set(gone);
  const moves: Move[] = [];
  for (const o of view.objects) {
    if (o.zone.zone === 'library') continue;
    const prior = was.get(o.handle);
    if (prior && sameZone(prior, o)) continue;
    const from = prior && free.has(prior) ? prior
      : o.face_down ? undefined
      : [...free].find((g) => !g.face_down && g.oracle_id === o.oracle_id && g.owner === o.owner && !!g.token === !!o.token);
    if (from) free.delete(from);
    moves.push({ from: from ?? null, to: o, source: from?.zone.zone ?? null });
  }
  for (const g of free) moves.push({ from: g, to: null, source: g.zone.zone });

  const copy = (o: VisibleObject, v: View) => o.zone.zone === 'stack' && !!spellEntry(v, o.handle)?.spell_copy;
  // A land played this turn: the active player's land count went up.
  const landDrop = (o: VisibleObject) => o.zone.zone === 'battlefield' && isType(o, 'land') && o.controller === view.active
    && view.turn.number === before.turn.number && view.turn.lands_played > before.turn.lands_played;
  const destination = new Map<VisibleObject, ZoneName>();
  const draws: VisibleObject[] = [];
  for (const player of view.players) {
    const prior = before.players.find((p) => p.player === player.player);
    if (!prior) continue;
    const handGain = player.hand_count - prior.hand_count, libraryLoss = prior.library_count - player.library_count;
    const arrivals = moves.filter((m) => !m.from && m.to && m.to.owner === player.player && !m.to.token && !copy(m.to, view) && m.to.zone.zone !== 'library');
    const departures = moves.filter((m) => m.from && !m.to && m.from.owner === player.player && !m.from.token && !copy(m.from, before));
    if (player.player === viewer) {
      // Your hand is seen, so a card that arrives from nowhere left your library.
      let fromLibrary = 0;
      for (const m of arrivals) {
        if (m.to!.zone.zone === 'hand') draws.push(m.to!);
        else if (!m.to!.face_down) { m.source = 'library'; fromLibrary++; }
      }
      let intoLibrary = Math.max(0, fromLibrary + draws.length - libraryLoss);
      for (const m of departures) if (intoLibrary > 0 && m.from!.zone.zone !== 'stack') { destination.set(m.from!, 'library'); intoLibrary--; }
      for (const o of draws) lines.group(viewer, 'Drew', o, '', true);
      continue;
    }
    // Another player's hand and library are counts. A spell or a land drop
    // left their hand; other arrivals left it while it shrank, else the library.
    let fromHand = 0, fromLibrary = 0;
    for (const m of arrivals) if (m.to!.zone.zone === 'stack' || landDrop(m.to!)) { m.source = 'hand'; m.guessed = true; fromHand++; }
    let handLeft = Math.max(0, -handGain) - fromHand;
    for (const m of arrivals) {
      if (m.source || m.to!.zone.zone === 'hand') continue;
      m.guessed = true;
      if (handLeft > 0) { m.source = 'hand'; handLeft--; fromHand++; } else { m.source = 'library'; fromLibrary++; }
    }
    const drawn = Math.max(0, Math.min(libraryLoss - fromLibrary, handGain + fromHand));
    let intoHand = handGain + fromHand - drawn, intoLibrary = Math.max(0, fromLibrary + drawn - libraryLoss);
    for (const m of departures) {
      if (m.from!.zone.zone === 'stack') continue;
      if (intoHand > 0) { destination.set(m.from!, 'hand'); intoHand--; }
      else if (intoLibrary > 0) { destination.set(m.from!, 'library'); intoLibrary--; }
    }
    if (drawn) lines.add(player.player, [drawn === 1 ? 'Drew a card' : `Drew ${drawn} cards`], { counts: { drawn }, hidden: drawn });
  }

  const tokens: VisibleObject[] = [];
  for (const m of moves) {
    const { from, to } = m, source = m.source;
    const words = source && !m.guessed ? ` from ${ZONE_WORDS[source]}` : '';
    if (from && source === 'stack' && from.handle in casting) { delete casting[from.handle]; continue; }
    if (!to) {
      const where = destination.get(from!);
      if (source === 'stack' && copy(from!, before)) continue;
      if (where === 'hand') lines.add(from!.owner, [{ object: from! }, ' returned to hand']);
      else if (where === 'library') lines.add(from!.owner, [{ object: from! }, ' was put into the library']);
      else lines.add(source === 'battlefield' ? from!.controller : from!.owner, [{ object: from! }, ` left ${ZONE_WORDS[source!]}`]);
      continue;
    }
    switch (to.zone.zone) {
      case 'stack': {
        const entry = spellEntry(view, to.handle);
        if (!entry) break;
        if (entry.spell_copy) lines.add(entry.controller, ['Copied ', { object: to }]);
        else if (!entry.cast_complete) casting[to.handle] = source;
        else cast(lines, entry.controller, to, source);
        break;
      }
      case 'battlefield':
        if (source === 'stack') lines.add(to.controller, ['Resolved ', { object: to }]);
        else if (to.token && !from) tokens.push(to);
        else if (source === 'hand' && landDrop(to)) lines.add(to.controller, ['Played ', { object: to }], { counts: { lands: 1 }, played: to });
        else lines.add(to.controller, ['Put ', { object: to }, ` onto the battlefield${words}`]);
        break;
      case 'graveyard':
        if (source === 'battlefield') lines.add(from!.controller, [{ object: to }, isType(from!, 'creature') ? ' died' : ' went to the graveyard']);
        else if (source === 'stack') lines.add(spellEntry(before, from!.handle)?.controller ?? to.owner, ['Resolved ', { object: to }]);
        else if (source === 'hand') lines.group(to.owner, 'Discarded', to);
        else if (source === 'library') lines.group(to.owner, 'Milled', to);
        else lines.add(to.owner, [{ object: to }, ` went to the graveyard${words}`]);
        break;
      case 'exile':
        if (source === 'library') lines.group(to.owner, 'Exiled', to, ' from the library');
        else lines.add(to.owner, [{ object: to }, ` was exiled${source && source !== 'battlefield' ? words : ''}`]);
        break;
      case 'hand':
        // A card that arrives from nowhere in your hand was drawn (above).
        if (from) lines.add(to.owner, ['Returned ', { object: to }, ` to hand${source !== 'battlefield' ? words : ''}`]);
        break;
      case 'command':
        lines.add(to.owner, [{ object: to }, ' went to the command zone']);
        break;
      case 'library': break;
    }
  }
  for (const token of tokens) lines.group(token.controller, 'Created', token);

  // A spell whose casting finished in this view.
  for (const entry of view.stack) {
    if (!entry.spell || entry.spell_copy || !entry.cast_complete || !(entry.spell in casting)) continue;
    const object = now.get(entry.spell);
    if (object) cast(lines, entry.controller, object, casting[entry.spell] ?? null);
    delete casting[entry.spell];
  }
  abilities(lines, before, view, was, now);
  combat(lines, before, view, was, now);
  players(lines, before, view);
  return casting;
}

function cast(lines: Lines, player: number, object: VisibleObject, source: ZoneName | null): void {
  lines.add(player, ['Cast ', { object }, ...(source && source !== 'hand' ? [` from ${ZONE_WORDS[source]}`] : [])], { counts: { spells: 1 }, played: object });
}

/** Activated and triggered abilities once they are on the stack (CR 602.2, 603.3). */
function abilities(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>): void {
  const prior = new Map(before.stack.flatMap((entry) => entry.handle ? [[entry.handle, entry] as const] : []));
  const source = (handle: string | null | undefined) => (handle ? now.get(handle) ?? was.get(handle) : undefined);
  for (const entry of view.stack) {
    if (!entry.handle || entry.spell || !entry.cast_complete || prior.get(entry.handle)?.cast_complete) continue;
    if (entry.ability) {
      const object = source(entry.ability.source.current ?? entry.ability.source.announced);
      lines.add(entry.controller, object ? ['Activated ', { object }] : ['Activated an ability']);
    } else if (entry.triggered && entry.triggered.ability.origin !== 'rule') {
      const object = source(entry.triggered.source?.current ?? entry.triggered.source?.announced);
      lines.add(entry.controller, object ? [{ object }, ' triggered'] : ['An ability triggered']);
    }
  }
}

const seatWords = (view: View, player: number) => (player === view.viewer ? 'you' : `Seat ${player + 1}`);
/** Attackers as they are declared and blockers as they block (CR 508, 509). */
function combat(lines: Lines, before: View, view: View, was: ReadonlyMap<string, VisibleObject>, now: ReadonlyMap<string, VisibleObject>): void {
  const prior = new Map(before.combat.map((attack) => [attack.attacker, attack]));
  const attacks = new Map<string, { player: number; target: LogPart; objects: VisibleObject[] }>();
  for (const attack of view.combat) {
    const object = now.get(attack.attacker);
    if (!object || prior.has(attack.attacker)) continue;
    const walker = attack.planeswalker ? now.get(attack.planeswalker) : undefined;
    const key = `${object.controller}|${attack.defender}|${attack.planeswalker ?? ''}`;
    const group = attacks.get(key) ?? { player: object.controller, target: walker ? { object: walker } : seatWords(view, attack.defender), objects: [] };
    group.objects.push(object);
    attacks.set(key, group);
  }
  for (const { player, target, objects } of attacks.values()) lines.add(player, ['Attacked ', target, ' with ', ...list(objects)]);
  for (const attack of view.combat) {
    const attacker = now.get(attack.attacker);
    const had = new Set(prior.get(attack.attacker)?.blockers ?? []);
    const blockers = attack.blockers.filter((h) => !had.has(h)).map((h) => now.get(h) ?? was.get(h)).filter((o): o is VisibleObject => !!o);
    if (!attacker || !blockers.length) continue;
    const by = new Map<number, VisibleObject[]>();
    for (const b of blockers) by.set(b.controller, [...by.get(b.controller) ?? [], b]);
    for (const [player, objects] of by) lines.add(player, ['Blocked ', { object: attacker }, ' with ', ...list(objects)]);
  }
}

const amount = (value: string | undefined) => { const n = Number(value ?? 0); return Number.isFinite(n) ? n : 0; };
/** Life, poison, the monarch, shuffles and leaving the game, by player. */
function players(lines: Lines, before: View, view: View): void {
  for (const player of view.players) {
    const prior = before.players.find((p) => p.player === player.player);
    if (!prior) continue;
    const id = player.player;
    if ((player.library_shuffles ?? 0) > (prior.library_shuffles ?? 0)) lines.add(id, ['Shuffled the library']);
    const life = amount(player.life) - amount(prior.life);
    if (life) lines.add(id, [`${life > 0 ? 'Gained' : 'Lost'} ${Math.abs(life)} life (${player.life})`]);
    const poison = amount(player.poison_counters) - amount(prior.poison_counters);
    if (poison) lines.add(id, [`${poison > 0 ? 'Got' : 'Lost'} ${Math.abs(poison)} poison counter${Math.abs(poison) === 1 ? '' : 's'}`]);
    if (player.monarch && !prior.monarch) lines.add(id, ['Became the monarch']);
    if (player.status === 'left' && prior.status !== 'left') lines.add(id, ['Left the game']);
  }
}

/** Coins and dice once each, by their game-monotonic ids (CR 705, 706). */
function rolls(lines: Lines, view: View, rolled: number): number {
  let high = rolled;
  for (const outcome of view.random_outcomes ?? []) {
    if (outcome.id <= rolled) continue;
    high = Math.max(high, outcome.id);
    if (outcome.kind === 'coin') {
      const n = outcome.coins.length;
      if (!n) continue;
      const faces = outcome.coins.map((c) => `${c.heads ? 'heads' : 'tails'}${c.won == null ? '' : c.won ? ' (won)' : ' (lost)'}`).join(', ');
      lines.add(outcome.player, [`Flipped ${n === 1 ? 'a coin' : `${n} coins`}: ${faces}`]);
    } else {
      const n = outcome.dice.length;
      if (!n) continue;
      const sides = new Set(outcome.dice.map((d) => d.sides));
      const dice = sides.size === 1 ? `${n === 1 ? 'a ' : n}d${outcome.dice[0]!.sides}` : outcome.dice.map((d) => `d${d.sides}`).join(', ');
      lines.add(outcome.player, [`Rolled ${dice}: ${outcome.dice.map((d) => d.natural).join(', ')}`]);
    }
  }
  return high;
}

const ZERO: PlayLogCounts = { drawn: 0, lands: 0, spells: 0 };
const addCounts = (a: PlayLogCounts, b: Partial<PlayLogCounts> | undefined): PlayLogCounts => (b ? { drawn: a.drawn + (b.drawn ?? 0), lands: a.lands + (b.lands ?? 0), spells: a.spells + (b.spells ?? 0) } : a);
const plural = (n: number, one: string) => `${n} ${n === 1 ? one : `${one}s`}`;
const lineText = (parts: readonly PlayLogPart[]) => parts.map((part) => (typeof part === 'string' ? part : part.name)).join('');

/** The log as the shared panel (PlayLog) shows it: turns, runs by player,
 * your seat unnamed and each other seat on its colour. */
export interface LiveLogPanel {
  readonly turns: readonly PlayLogTurn[];
  /** Other players' names in the lines, with their colours. */
  readonly seats: readonly (readonly [name: string, tone: number])[];
  readonly follow: string | null;
  readonly empty: string;
  readonly totals: { readonly label: string; readonly 'aria-label': string; readonly counts: PlayLogCounts };
}
export function liveLogPanel(log: LiveLog | null, view: View, metadata: PresentationArtifact | null, images: CardImages = publicZoneImages): LiveLogPanel {
  const printed = new Map(metadata?.cards.map((card) => [card.oracle_id, card]));
  const tones = seatTones(view);
  const seat = (player: number) => (player === view.viewer ? 0 : tones.get(player) ?? 0);
  const card = (object: VisibleObject): PlayLogCard => {
    const face = faceOf(object, printed, images);
    return {
      key: object.face_down ? `handle:${object.handle}` : object.token ? `token:${face.name}` : object.oracle_id,
      name: face.name, image: face.image, whole: true, preview: () => ({ id: `log:${object.handle}`, face }),
    };
  };
  const part = (p: LogPart): PlayLogPart => (typeof p === 'string' ? p : card(p.object));
  const entries = log?.entries ?? [];
  const groups: { turn: number; entries: LogEntry[] }[] = [];
  for (const entry of entries) {
    const last = groups.at(-1);
    if (last && last.turn === entry.turn) last.entries.push(entry);
    else groups.push({ turn: entry.turn, entries: [entry] });
  }
  let totals = ZERO;
  const turns = groups.map(({ turn, entries: lines }): PlayLogTurn => {
    const counts = lines.reduce((c, e) => addCounts(c, e.counts), ZERO);
    totals = addCounts(totals, counts);
    const yours = lines.filter((e) => e.player === view.viewer);
    const mulligans = yours.filter((e) => e.mulligan).length, kept = yours.findLast((e) => e.kept !== undefined)?.kept;
    const m = mulligans ? plural(mulligans, 'mulligan') : '';
    const summary = kept !== undefined ? (m ? `Kept ${kept} · ${m}` : `Kept ${kept}`) : m || lineText(lines.at(-1)!.parts.map(part));
    return {
      key: `${turn}-${lines[0]!.key}`,
      label: turn ? `Turn ${turn}` : 'Opening',
      ...(turn ? {} : { summary }),
      counts,
      played: lines.flatMap((e) => (e.played ? [{ card: card(e.played), seat: seat(e.player) }] : [])),
      runs: () => {
        const runs: { seat: number; name: string; lines: PlayLogLine[]; hidden: number }[] = [];
        for (const e of lines) {
          let run = runs.at(-1);
          if (!run || run.seat !== seat(e.player) || run.name !== `Seat ${e.player + 1}`) runs.push(run = { seat: seat(e.player), name: `Seat ${e.player + 1}`, lines: [], hidden: 0 });
          // Consecutive unnamed draws read as one line ("Drew 3 cards").
          if (e.hidden && run.hidden) {
            const n = run.hidden + e.hidden, prev = run.lines.at(-1)!;
            run.lines[run.lines.length - 1] = { key: prev.key, parts: [`Drew ${n} cards`] };
            run.hidden = n;
            continue;
          }
          run.hidden = e.hidden ?? 0;
          run.lines.push({ key: e.key, parts: e.parts.map(part) });
        }
        return runs.map(({ seat: s, name, lines: l }): PlayLogRun => ({ seat: s, name, lines: l }));
      },
    };
  });
  const since = log?.since ?? null;
  return {
    turns,
    seats: view.players.filter((p) => p.player !== view.viewer).map((p) => [`Seat ${p.player + 1}`, tones.get(p.player) ?? 0] as const),
    follow: entries.at(-1)?.key ?? null,
    empty: since !== null ? `Since turn ${since}` : 'Nothing yet',
    totals: since !== null
      ? { label: `Since T${since}`, 'aria-label': `Game totals since turn ${since}`, counts: totals }
      : { label: 'Game', 'aria-label': 'Game totals', counts: totals },
  };
}
