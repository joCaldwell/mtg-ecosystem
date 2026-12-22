import type { PlayLogCard, PlayLogCounts, PlayLogLine, PlayLogPart, PlayLogRun, PlayLogTurn } from '@multiverse/game-ui';
import { facePair } from '@multiverse/game-ui/badges';
import type { PresentationArtifact } from '../../../generated/presentation.d.ts';
import { facesOf } from './live-faces.ts';
import { lit } from './live-log-details.ts';
import { turnOf } from './live-log-drafts.ts';
import type { LiveLog } from './live-log.ts';
import { printedCards, printedFaces, seatHandle, seatTones, textOnlyImages, type CardImages, type TokenPrintings, type View } from './live-printings.ts';
import { cardKey, plural, type LogEntry, type LogPart, type VisibleObject } from './log-lines.ts';

const ZERO: PlayLogCounts = { drawn: 0, lands: 0, spells: 0 };
const addCounts = (a: PlayLogCounts, b: Partial<PlayLogCounts> | undefined): PlayLogCounts => (b ? { drawn: a.drawn + (b.drawn ?? 0), lands: a.lands + (b.lands ?? 0), spells: a.spells + (b.spells ?? 0) } : a);
const lineText = (parts: readonly PlayLogPart[]): string => parts.map((part) => (typeof part === 'string' ? part : 'word' in part ? part.word : 'more' in part ? lineText(part.more) : part.name)).join('');

/** While a vote is open its record is last, even on a fresh resume. */
export function voteProgress(view: View, names: ReadonlyMap<string, string>): string | null {
  const vote = view.votes?.at(-1);
  if (!vote?.ballots?.length) return null;
  return vote.ballots.flatMap(({ voter, choice }) => {
    const option = vote.options[choice];
    const name = names.get(seatHandle(voter)) ?? `Seat ${voter + 1}`;
    return option === undefined ? [] : [`${name} → ${option}`];
  }).join(' · ') || null;
}

/** The log as the shared panel (PlayLog) shows it: turns, runs by player,
 * your seat unnamed and each other seat on its colour. */
export interface LiveLogPanel {
  readonly turns: readonly PlayLogTurn[];
  /** Other players' names in the lines, with their colours. */
  readonly seats: readonly (readonly [name: string, tone: number])[];
  readonly follow: string | null;
  readonly empty: string;
  readonly totals: { readonly label: string; readonly 'aria-label': string; readonly counts: PlayLogCounts };
  /** The current turn's round, as the log groups it; null before turn 1 or
   * with one player, where a round is a turn. */
  readonly round: number | null;
}

/** A card named by Oracle identity alone (a revealed card): it has no
 * object, so its zone is unknown and the image follows the private-zone rule,
 * as printedSources does. A several-faced card shows its first face, named by
 * all of them, and turns to the second in the preview. */
export function oracleCard(printed: ReturnType<typeof printedCards>, images: CardImages, oracle_id: string): PlayLogCard {
  const faces = printedFaces(printed, images, oracle_id);
  const pair = faces.length ? facePair(faces, 0) : { face: { name: 'Unidentified card' } };
  const face = faces.length > 1 ? { ...pair.face, name: faces.map((f) => f.name).join(' // ') } : pair.face;
  return { key: oracle_id, name: face.name, image: face.image ?? null, preview: () => ({ id: `log:${oracle_id}`, face, otherFace: pair.otherFace ?? null }) };
}

/** `winner`: the player core's published outcome names, whose line ends the log. */
export function liveLogPanel(log: LiveLog | null, view: View, metadata: PresentationArtifact | null, images: CardImages = textOnlyImages, tokens?: TokenPrintings, winner?: number): LiveLogPanel {
  const printed = printedCards(metadata, tokens);
  const tones = seatTones(view);
  const seat = (player: number) => (player === view.viewer ? 0 : tones.get(player) ?? 0);
  const card = (object: VisibleObject, first = new Map<string, string>(), half?: 'left' | 'right'): PlayLogCard => {
    // Only a player who may look at a face-down card has its name (CR 708.5): core sends the rest none.
    const { face, hiddenFace } = facesOf(object, printed, images), room = object.copied_oracle_id ?? object.oracle_id;
    const door = half && room ? printedFaces(printed, images, room)[half === 'left' ? 0 : 1]?.name : undefined;
    // A token's size and types, as `first` logged it, tell it from its namesakes.
    const key = object.token && !object.face_down ? first.get(object.handle) ?? JSON.stringify([cardKey(object), face.stats, face.typeLine]) : cardKey(object);
    first.set(object.handle, key);
    return {
      key,
      name: door ?? (hiddenFace ? `${hiddenFace.name} (face down)` : face.name), image: (hiddenFace ?? face).image,
      preview: () => ({ id: `log:${object.handle}`, face, ...(hiddenFace ? { faceDown: true, hiddenFace } : {}) }),
    };
  };
  const named = (oracle_id: string) => oracleCard(printed, images, oracle_id);
  const part = (p: LogPart, first?: Map<string, string>): PlayLogPart => (typeof p === 'string' ? p : 'object' in p ? card(p.object, first, p.half) : 'word' in p ? { word: p.word, seat: seat(p.player) }
    : 'more' in p ? ` and ${p.count + p.rest} more` : named(p.oracle_id));
  /** A line under another opens its long list in place. */
  const openPart = (p: LogPart, first: Map<string, string>): PlayLogPart[] => (typeof p === 'object' && 'more' in p
    ? [', ', { more: p.more.map((m) => part(m, first)), count: p.count }, ...(p.rest ? [` and ${p.rest} more`] : [])] : [part(p, first)]);
  const here = new Set(view.objects.flatMap((o) => (o.zone.zone === 'battlefield' ? [o.handle] : [])));
  const marks = (e: LogEntry) => ({ ...(e.adds ? { adds: e.adds } : {}), ...(e.on ? { on: [...e.on].sort() } : {}) });
  const line = (e: LogEntry, first: Map<string, string>): PlayLogLine => ({
    key: e.key, parts: e.parts.map((p) => part(p, first)), ...marks(e), ...(e.details ? { lights: lit(e, here) } : e.lights ? { lights: { cards: e.lights } } : {}),
    ...(e.digest ? { digest: lineText(e.digest.map((p) => part(p, first))) } : {}),
    ...(e.details ? { details: e.details.map((d) => ({ key: d.key, parts: d.parts.flatMap((p) => openPart(p, first)), lights: lit(d, here), ...marks(d) })) } : {}),
  });
  const entries = winner === undefined ? log?.entries ?? [] : [...log?.entries ?? [], { key: 'won', turn: turnOf(view), player: winner, parts: ['Won the game'] }];
  const groups: { turn: number; entries: LogEntry[] }[] = [];
  for (const entry of entries) {
    const last = groups.at(-1);
    if (last && last.turn === entry.turn) last.entries.push(entry);
    else groups.push({ turn: entry.turn, entries: [entry] });
  }
  let totals = ZERO;
  const owners = log?.owners ?? {};
  const owner = (turn: number) => owners[turn];
  const rows = groups.map(({ turn, entries: lines }): PlayLogTurn => {
    const every = lines.flatMap((e) => [e, ...e.details ?? []]);
    const counts = every.reduce((c, e) => addCounts(c, e.counts), ZERO);
    totals = addCounts(totals, counts);
    const yours = lines.filter((e) => e.player === view.viewer);
    const mulligans = yours.filter((e) => e.mulligan).length, kept = [...yours].reverse().find((e) => e.kept !== undefined)?.kept;
    const m = mulligans ? plural(mulligans, 'mulligan') : '';
    const summary = kept !== undefined ? (m ? `Kept ${kept}, ${m}` : `Kept ${kept}`) : m || lineText(lines.at(-1)!.parts.map((p) => part(p)));
    return {
      key: `${turn}-${lines[0]!.key}`,
      label: !turn ? 'Opening' : view.players.length < 2 || owner(turn) === undefined ? `Turn ${turn}` : owner(turn) === view.viewer ? 'You' : `Seat ${owner(turn)! + 1}`,
      ...(turn ? {} : { summary }),
      counts,
      played: every.flatMap((e) => (e.played ? [{ card: card(e.played), seat: seat(e.player) }] : [])),
      runs: () => {
        const runs: { player: number; seat: number; name: string; lines: PlayLogLine[]; hidden: number }[] = [], first = new Map<string, string>();
        for (const e of lines) {
          let run = runs.at(-1);
          // A player's lines read unnamed only as the first run of their own
          // turn, under its label; any later run is named.
          const own = !runs.length && (owner(turn) ?? view.viewer) === e.player;
          const name = own ? '' : e.player !== view.viewer ? `Seat ${e.player + 1}` : 'You';
          if (!run || run.player !== e.player) runs.push(run = { player: e.player, seat: seat(e.player), name, lines: [], hidden: 0 });
          // Consecutive unnamed draws read as one line ("Drew 3 cards").
          if (e.hidden && run.hidden) {
            const n = run.hidden + e.hidden, prev = run.lines.at(-1)!;
            run.lines[run.lines.length - 1] = { key: prev.key, parts: [`Drew ${n} cards`] };
            run.hidden = n;
            continue;
          }
          run.hidden = e.hidden ?? 0;
          run.lines.push(line(e, first));
        }
        return runs.map(({ seat: s, name, lines: l }): PlayLogRun => ({ seat: s, name, lines: l }));
      },
    };
  });
  // Named as the bar and the rows name it: "Round" at a table, whose engine turns count every seat's.
  const since = log?.since ?? null, from = since === null ? null : view.players.length < 2 ? `turn ${since}` : `round ${roundNumbers([since], owners, view)[0]}`;
  return {
    turns: view.players.length < 2 ? rows : rounds(groups.map((g) => g.turn), rows, owners, view),
    round: currentRound(groups.map((g) => g.turn), owners, view),
    seats: view.players.filter((p) => p.player !== view.viewer).map((p) => [`Seat ${p.player + 1}`, tones.get(p.player) ?? 0] as const),
    follow: entries.at(-1)?.key ?? null,
    empty: from !== null ? `Since ${from}` : 'Nothing yet',
    totals: from !== null
      ? { label: `Since ${from}`, 'aria-label': `Game totals since ${from}`, counts: totals }
      : { label: 'Game', 'aria-label': 'Game totals', counts: totals },
  };
}

/** Turns as rounds (CR 101.4, 500.1); the opening stays its own row. Turn
 * numbers stay the engine's. */
function rounds(turns: readonly number[], rows: readonly PlayLogTurn[], owners: Readonly<Record<number, number>>, view: View): PlayLogTurn[] {
  const numbers = roundNumbers(turns, owners, view);
  const out: PlayLogTurn[] = [];
  let members: PlayLogTurn[] = [], round = 0;
  const close = () => {
    if (!members.length) return;
    const inner = members;
    out.push({
      key: `round-${inner[0]!.key}`, label: `Round ${round}`, counts: inner.reduce((c, t) => addCounts(c, t.counts), ZERO),
      played: inner.flatMap((t) => t.played), runs: () => [], turns: inner,
    });
    members = [];
  };
  turns.forEach((turn, i) => {
    const row = rows[i]!;
    if (!turn) { close(); out.push(row); return; }
    if (numbers[i] !== round) { close(); round = numbers[i]!; }
    members.push(row);
  });
  close();
  return out;
}

/** The round of the view's own turn, numbered as the log's rows are. */
function currentRound(turns: readonly number[], owners: Readonly<Record<number, number>>, view: View): number | null {
  if (view.setup || view.players.length < 2) return null;
  const now = view.turn.number, all = turns.filter((t) => t > 0 && t < now);
  return roundNumbers([...all, now], { ...owners, [now]: view.turn_owner }, view).at(-1) ?? null;
}

/** Each turn's round (0 for the opening): one pass around the table from the
 * first player in the seating order, which is player order and keeps players
 * who left (core's original_seating). An extra turn stays in its round; a pass
 * back to an earlier seat starts the next. A turn whose owner no view showed
 * is placed by its number. */
function roundNumbers(turns: readonly number[], owners: Readonly<Record<number, number>>, view: View): number[] {
  const order = view.players.map((p) => p.player).sort((a, b) => a - b), n = order.length;
  const start = order.indexOf(owners[1] ?? order[0]!);
  const place = (turn: number) => {
    const i = owners[turn] === undefined || start < 0 ? -1 : order.indexOf(owners[turn]!);
    return i < 0 ? null : (i - start + order.length) % order.length;
  };
  const byNumber = (turn: number) => Math.floor((turn - 1) / n) + 1;
  let round = 0, prev: number | null = null;
  return turns.map((turn) => {
    if (!turn) return 0;
    if (prev === null) round = byNumber(turn);
    else if (turn !== prev) {
      const a = place(prev), b = place(turn), gap = turn - prev;
      round = a !== null && b !== null && gap > 0 && gap < order.length ? round + ((gap === 1 ? b < a : b <= a) ? 1 : 0) : Math.max(round, byNumber(turn));
    }
    prev = turn;
    return round;
  });
}
