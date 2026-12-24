import type { PlayLogCard, PlayLogCounts, PlayLogLine, PlayLogPart, PlayLogRun, PlayLogTurn } from '@multiverse/game-ui';
import { facePair } from '@multiverse/game-ui/badges';
import type { PresentationArtifact } from '../../../generated/presentation.d.ts';
import { facesOf } from './live-faces.ts';
import { lit } from './live-log-details.ts';
import { turnOf } from './live-log-drafts.ts';
import type { LiveLog, ShownTurns } from './live-log.ts';
import { faceSaying, isRoom, printedCards, printedFaces, seatHandle, seatTones, textOnlyImages, type CardImages, type Printings, type TokenPrintings, type View } from './live-printings.ts';
import { cardKey, plural, type LogEntry, type LogPart, type Shows, type VisibleObject } from './log-lines.ts';

const ZERO: PlayLogCounts = { drawn: 0, lands: 0, spells: 0 };
const addCounts = (a: PlayLogCounts, b: Partial<PlayLogCounts> | undefined): PlayLogCounts => (b ? { drawn: a.drawn + (b.drawn ?? 0), lands: a.lands + (b.lands ?? 0), spells: a.spells + (b.spells ?? 0) } : a);
export const lineText = (parts: readonly PlayLogPart[]): string => parts.map((part) => (typeof part === 'string' ? part : 'word' in part ? part.word : 'more' in part ? lineText(part.more) : part.name)).join('');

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
}

/** A card named by Oracle identity alone (a revealed card): it has no
 * object, so its zone is unknown and the image follows the private-zone rule,
 * as printedSources does. A several-faced card shows its first face, named by
 * all of them, and turns to the second in the preview; `shows` picks one side. */
export function oracleCard(printed: ReturnType<typeof printedCards>, images: CardImages, oracle_id: string, shows?: Shows): PlayLogCard {
  const faces = printedFaces(printed, images, oracle_id), urls = printed.cards.get(oracle_id)?.faces.map((f) => f.image_url) ?? [];
  // Only a card with a picture on each side has a front: a split card or an adventurer is one side.
  const at = shows === 'front' ? (urls.length > 1 && urls[0] && urls[1] && urls[0] !== urls[1] ? 0 : -1)
    : !shows ? -1 : 'says' in shows ? faces.indexOf(faceSaying(faces, shows.says, (f) => f.text)!)
    : faces.filter((f) => shows.includes(f.name)).length === 1 ? faces.findIndex((f) => shows.includes(f.name)) : -1;
  const pair = faces.length ? facePair(faces, Math.max(0, at)) : { face: { name: 'Unidentified card' } };
  const face = at < 0 && faces.length > 1 ? { ...pair.face, name: faces.map((f) => f.name).join(' // ') } : pair.face;
  return { key: oracle_id, name: face.name, image: face.image ?? null, preview: () => ({ id: `log:${oracle_id}`, face, otherFace: pair.otherFace ?? null }) };
}

/** `winner`: the player core's published outcome names, whose line ends the log. */
export function liveLogPanel(log: LiveLog | null, view: View, metadata: PresentationArtifact | null, images: CardImages = textOnlyImages, tokens?: TokenPrintings, winner?: number, looks?: Printings['looks']): LiveLogPanel {
  const printed = printedCards(metadata, tokens, looks);
  const tones = seatTones(view);
  const seat = (player: number) => (player === view.viewer ? 0 : tones.get(player) ?? 0);
  const card = (object: VisibleObject, first = new Map<string, string>(), half?: 'left' | 'right'): PlayLogCard => {
    // Only a player who may look at a face-down card has its name (CR 708.5): core sends the rest none.
    const { face, hiddenFace } = facesOf(object, printed, images), top = object.copied_oracle_id ?? object.oracle_id;
    // CR 709.5: a Room keeps its doors under a card merged over it. A copy of that pile names only its top card.
    const under = half && [top, ...object.merged?.map((c) => c.oracle_id) ?? []].find((id) => id && isRoom(printed.cards.get(id)?.faces ?? []));
    const door = half && (under ? printedFaces(printed, images, under)[half === 'left' ? 0 : 1]!.name : `${face.name} (${half} door)`);
    const covered = under && under !== top ? named(under) : null;
    // A token's size and types, as `first` logged it, tell it from its namesakes.
    const key = object.token && !object.face_down ? first.get(object.handle) ?? JSON.stringify([cardKey(object), face.stats, face.typeLine]) : cardKey(object);
    first.set(object.handle, key);
    return {
      key,
      name: door ?? (hiddenFace ? `${hiddenFace.name} (face down)` : face.name), image: (covered ?? hiddenFace ?? face).image,
      preview: covered?.preview ?? (() => ({ id: `log:${object.handle}`, face, ...(hiddenFace ? { faceDown: true, hiddenFace } : {}) })),
    };
  };
  const named = (oracle_id: string, shows?: Shows) => oracleCard(printed, images, oracle_id, shows);
  const part = (p: LogPart, first?: Map<string, string>): PlayLogPart => (typeof p === 'string' ? p : 'object' in p ? card(p.object, first, p.half) : 'word' in p ? { word: p.word, seat: seat(p.player) }
    : 'more' in p ? ` and ${p.count + p.rest} more` : named(p.oracle_id, p.shows));
  const parts = (ps: readonly LogPart[], first?: Map<string, string>) => ps.flatMap((p): PlayLogPart[] => {
    if (typeof p !== 'object' || !('oracle_id' in p) || !p.lead) return [part(p, first)];
    return printed.cards.has(p.oracle_id) ? [p.lead, named(p.oracle_id, p.shows)] : [];
  });
  /** A line under another opens its long list in place. */
  const openPart = (p: LogPart, first: Map<string, string>): PlayLogPart[] => (typeof p === 'object' && 'more' in p
    ? [', ', { more: p.more.map((m) => part(m, first)), count: p.count }, ...(p.rest ? [` and ${p.rest} more`] : [])] : parts([p], first));
  const here = new Set(view.objects.flatMap((o) => (o.zone.zone === 'battlefield' ? [o.handle] : [])));
  const marks = (e: LogEntry) => ({ ...(e.adds ? { adds: e.adds } : {}), ...(e.on ? { on: [...e.on].sort() } : {}) });
  const line = (e: LogEntry, first: Map<string, string>): PlayLogLine => ({
    key: e.key, parts: parts(e.parts, first), ...marks(e), ...(e.details ? { lights: lit(e, here) } : e.lights ? { lights: { cards: e.lights } } : {}),
    ...(e.digest ? { digest: lineText(parts(e.digest, first)) } : {}),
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
  const shown: ShownTurns = { ...log?.turns, ...(view.setup ? {} : { [view.turn.number]: { owner: view.turn_owner, round: view.turn.round } }) };
  const owner = (turn: number) => shown[turn]?.owner;
  // A turn nothing showed (a vote or roll in a gap) reads as the next one shown; keys run in turn order.
  const roundOf = (turn: number) => Object.entries(shown).find(([number]) => Number(number) >= turn)?.[1].round ?? view.turn.round;
  const rows = groups.map(({ turn, entries: lines }): PlayLogTurn => {
    const every = lines.flatMap((e) => [e, ...e.details ?? []]);
    const counts = every.reduce((c, e) => addCounts(c, e.counts), ZERO);
    totals = addCounts(totals, counts);
    const yours = lines.filter((e) => e.player === view.viewer);
    const mulligans = yours.filter((e) => e.mulligan).length, kept = [...yours].reverse().find((e) => e.kept !== undefined)?.kept;
    const m = mulligans ? plural(mulligans, 'mulligan') : '';
    const summary = kept !== undefined ? (m ? `Kept ${kept}, ${m}` : `Kept ${kept}`) : m || lineText(parts(lines.at(-1)!.parts));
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
  const since = log?.since ?? null, from = since === null ? null : view.players.length < 2 ? `turn ${since}` : `round ${roundOf(since)}`;
  return {
    turns: view.players.length < 2 ? rows : rounds(groups.map((g) => g.turn), rows, roundOf),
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
function rounds(turns: readonly number[], rows: readonly PlayLogTurn[], roundOf: (turn: number) => number): PlayLogTurn[] {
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
    if (roundOf(turn) !== round) { close(); round = roundOf(turn); }
    members.push(row);
  });
  close();
  return out;
}
