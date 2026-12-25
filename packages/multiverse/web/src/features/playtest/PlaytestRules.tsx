import { inDeck } from "@mtg-ecosystem/deck-builder/formats";
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { PlayManaText, TableActionStepper } from "@multiverse/game-ui";
import { ApiError, api, errorWords, type PlaytestAction, type PlaytestView, type RulesChoices, type TableObject, type TokenPrinting } from "../../api/client.ts";
import { useGameServers } from "../../api/useGameServers.ts";
import { gameBrowserHost, preloadLiveGameModule } from "../../app/game-host.ts";
import { href } from "../../app/routes.ts";
import { Button, ErrorLine, Icon, IconButton, MultiSelect, Select } from "../../ui/index.ts";
import { admissionMessage, OpenGame, opened, openGame } from "../play/index.ts";
import { commanderless, faceDownSaid, fixAll, tableRow, settled, type Fix, type FixRow } from "./boardFixes.ts";
import { boardStart, dealtCards, dealtHandle, liveSeats, opponentModes, seatMode, type BoardChoices, type Deal, type DealtCard } from "./boardStart.ts";
import type { NameFilter } from "./cardNames.ts";
import { ByOwner } from "./ByOwner.tsx";
import { FixAllList } from "./FixAll.tsx";
import { ownedIds, playerState, seatName } from "./playModel.ts";
import { recalled, toRemember } from "./rulesMemory.ts";
import { SeatDeckDialog } from "./SeatDeckDialog.tsx";
import { useBoardCheck, useBoardTokens } from "./useBoardCheck.ts";
import styles from "./PlaytestRules.module.css";

const OPENING_HAND = 7;
/** Past this many answers, such as every creature type, the list finds by name. */
const LONG_LIST = 20;
type Unavailable = Parameters<typeof admissionMessage>[0] & { state: "unavailable" };

/** A deck dealt to a seat for this game: shuffled, seven drawn, commanders apart. */
async function deal(deckId: number, seat: number, round: number): Promise<Deal> {
  const { state } = await api.getDeck(deckId);
  let n = 0;
  const cards = (role: TableObject["role"]): DealtCard[] => state.cards.filter((card) => card.role === role && inDeck(card))
    .flatMap((card) => {
      const picks = card.printings?.flatMap(p => Array<string | undefined>(p.quantity).fill(p.printing?.id));
      return Array.from({ length: card.quantity }, (_, i) => ({
        handle: dealtHandle(seat, deckId, round, n++), oracle_id: card.oracle_id, name: card.name, printing: picks?.[i],
      }));
    });
  const library = cards("card");
  for (let i = library.length - 1; i > 0; i--) {
    const j = Math.floor(crypto.getRandomValues(new Uint32Array(1))[0]! / 2 ** 32 * (i + 1));
    [library[i], library[j]] = [library[j]!, library[i]!];
  }
  return { deck: { id: deckId, name: state.deck.name }, commanders: cards("commander"), companion: cards("companion")[0]?.name, hand: library.splice(0, OPENING_HAND), library };
}

/** Cards to tick; closing the list with any ticked answers the row. */
function CardPick({ row, pick, disabled, onFix }: { row: FixRow; pick: NonNullable<FixRow["pick"]>; disabled: boolean; onFix: (fix: Fix) => void }) {
  const [picked, setTicked] = useState<string[]>([]);
  // The list may have changed since: another permanent's answer takes its cards off it.
  const ticked = picked.filter((id) => pick.cards.some((card) => card.id === id));
  return <MultiSelect compact label={`${row.title}: ${row.reason}`} placeholder={row.ask} disabled={disabled} find={pick.cards.length > LONG_LIST}
    options={pick.cards.map(({ id, name }) => ({ value: id, label: name }))} value={ticked} onChange={setTicked}
    actions={row.fixes.map((fix) => ({ label: fix.label, onSelect: () => onFix(fix) }))} onClose={() => { if (ticked.length) onFix(pick.choose(ticked)); }} />;
}
/** The number once chosen, then what else settles the row. */
function NumberPick({ row, number, disabled, onFix, children }: { row: FixRow; number: NonNullable<FixRow["number"]>; disabled: boolean; onFix: (fix: Fix) => void; children: ReactNode }) {
  const [value, setValue] = useState(number.minimum);
  return <div className={styles.typed}>
    <TableActionStepper label={`${row.title}: ${row.reason}`} value={value} min={number.minimum} max={number.maximum} disabled={disabled} onChange={setValue} />
    <Button size="sm" disabled={disabled} onClick={() => onFix(number.choose(value))}>Choose {value}</Button>
    {children}
  </div>;
}
/** One thing to settle, and what settles it. */
function Row({ row, n, disabled, onShow, onFix, onName }: { row: FixRow; n?: number; disabled: boolean; onShow?: () => void; onFix: (fix: Fix) => void; onName: () => void }) {
  const text = <>
    {n !== undefined && <span className={styles.number}>{n}</span>}
    <span className={styles.words}><b>{row.title}</b><span>{row.reason}</span></span>
  </>;
  const list = (ask: string) => <Select fitLabel find={row.fixes.length > LONG_LIST} aria-label={`${row.title}: ${ask}`} placeholder={ask} value="" disabled={disabled}
    options={[...row.name ? [{ value: "name", label: "Name a card…" }] : [], ...row.fixes.map((fix, i) => ({ value: String(i), label: fix.label }))]}
    onChange={(i) => i === "name" ? onName() : onFix(row.fixes[Number(i)]!)} />;
  return <li className={styles.row}>
    {onShow ? <button type="button" className={styles.about} onClick={onShow}>{text}</button> : <div className={styles.about}>{text}</div>}
    {row.fixes.length > 0 && <div className={styles.fix}>
      {row.pick ? <CardPick row={row} pick={row.pick} disabled={disabled} onFix={onFix} />
        : row.number ? <NumberPick row={row} number={row.number} disabled={disabled} onFix={onFix}>{list("Or something else")}</NumberPick>
        : row.ask ? list(row.ask)
        : <Button size="sm" disabled={disabled} onClick={() => onFix(row.fixes[0]!)}>{row.fixes[0]!.label}</Button>}
    </div>}
  </li>;
}
/** A card's name to find for a card of the table. */
export interface NameAsked { row: string; of: string; filter: NameFilter; give: (name: string) => void }

function Group({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  const id = useId();
  return <section className={styles.group} aria-labelledby={id}><div className={styles.title}><h3 id={id}>{title}</h3>{action}</div>{children}</section>;
}

/** "Play on with rules…": what keeps this table from a rules game, one fix a
 * row, who plays the opponents, and Start. Fixes are the playtest's own edits;
 * every other choice is kept beside the table until its next game. */
export function PlaytestRules({ view, rules, onRules, busy, act, printings, onMarks, onShow, naming, onName, onClose }: {
  view: PlaytestView;
  /** What was settled here before. */
  rules: RulesChoices | undefined;
  onRules: (rules: RulesChoices) => void;
  busy: boolean;
  act: (action: PlaytestAction) => void;
  /** Each card's own tokens, by the card (`useTokenPrintings`). */
  printings: ReadonlyMap<string, readonly TokenPrinting[]>;
  /** The number each card to fix wears on the table. */
  onMarks: (marks: ReadonlyMap<string, number>) => void;
  /** Shows a card, or a seat's side. */
  onShow: (at: { card: string } | { seat: number }) => void;
  /** The row whose card's name is asked for on the table. */
  naming: string | undefined;
  /** Asks for a card's name on the table, or stops asking. */
  onName: (asked: NameAsked | null) => void;
  onClose: () => void;
}) {
  const s = view.session, f = s.frame;
  const [deals, setDeals] = useState<BoardChoices["deals"]>({}), [noEffect, setNoEffect] = useState<BoardChoices["noEffect"]>({});
  const held = useMemo<BoardChoices>(() => ({ ...recalled(f, rules, deals), noEffect }), [f, rules, deals, noEffect]);
  // A deck is dealt after a wait: what it changes is the choices of that moment.
  const latest = useRef({ f, held, rules });
  latest.current = { f, held, rules };
  const setHeld = (change: (choices: BoardChoices) => BoardChoices) => {
    const next = change(latest.current.held);
    setNoEffect(next.noEffect);
    onRules(toRemember(latest.current.f, next, latest.current.rules));
  };
  // How many lands were played holds for the turn it was set in.
  const turn = `${f.turn}:${f.active}`, [landsSet, setLands] = useState<{ turn: string; n: number } | null>(null);
  const choices = useMemo<BoardChoices>(() => landsSet?.turn === turn ? { ...held, lands: landsSet.n } : held, [held, landsSet, turn]);
  const lands = choices.lands ?? f.lands_played ?? 0;

  const servers = useGameServers(), online = servers.data?.servers.find((server) => server.status === "online");
  // The site's own host, else the first of the owner's servers that can play; null when none can.
  const server = servers.data?.site_host ? undefined : online?.id ?? null;
  const noServer: Unavailable["reason"] | null = !servers.data || server !== null ? null
    : servers.data.servers.some((x) => x.status === "update_required") ? "update_required" : servers.data.servers.length ? "server_offline" : "native_unconfigured";
  const unsettled = useMemo(() => tableRow(view), [view]);
  const facts = useBoardTokens(view, printings);
  const rounds = useRef(0), [redealFailed, setRedealFailed] = useState<string | null>(null), [redeals, setRedeals] = useState(0);
  // A bot's remembered deck is dealt again before anything is asked.
  const undealt = liveSeats(f).slice(1).filter((seat) => seatMode(f, seat, held) === "bot" && !f.opponents[seat - 1]!.deck && !deals[seat]);
  const board = useMemo(() => facts.tokens && !unsettled && !undealt.length ? boardStart(s, facts.tokens, choices) : null, [f, s.cards, facts.tokens, choices, unsettled, undealt.length]); // eslint-disable-line react-hooks/exhaustive-deps
  const check = useBoardCheck(board, servers.data ? server : null, view, choices);
  // One list until it changes: the marks made from it redraw the table, which redraws this.
  const rows = useMemo(() => unsettled ? [unsettled] : check.rows, [unsettled, check.rows]);
  const checking = !unsettled && (check.checking || !board && !facts.failed && !redealFailed || !servers.data && !servers.error);

  // Cards to fix are numbered in the list's order, those the table shows.
  const marks = useMemo(() => {
    const shown = new Set([...f.zones.battlefield, ...f.zones.hand]), numbers = new Map<string, number>();
    for (const { card } of rows) if (card && shown.has(card) && !numbers.has(card)) numbers.set(card, numbers.size + 1);
    return numbers;
  }, [rows, f.zones]);
  const mark = useRef(onMarks);
  mark.current = onMarks;
  useEffect(() => { mark.current(marks); }, [marks]);
  useEffect(() => () => mark.current(new Map()), []);

  // A fix pressed once waits for the answer to it.
  const [pressed, setPressed] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => { if (!checking) setPressed(new Set()); }, [checking]);
  const fix = (row: FixRow, { act: edit, choose }: Fix) => {
    setPressed((keys) => new Set([...keys, row.key]));
    if (row.key === naming) onName(null);
    if (choose) setHeld(choose);
    if (edit) act(edit);
  };
  // The name asked for answers its row as it now stands, and is asked for no longer than that row and this panel are here.
  const giving = useRef({ rows, fix, onName });
  giving.current = { rows, fix, onName };
  const askName = ({ key, title, name }: FixRow) => onName({ row: key, of: title, filter: name!.filter, give: (given) => {
    const { rows: now, fix: settle } = giving.current, row = now.find((x) => x.key === key);
    if (row?.name) settle(row, row.name.choose(given));
  } });
  const unasked = naming !== undefined && !checking && !rows.some((row) => row.key === naming && row.name);
  useEffect(() => { if (unasked) giving.current.onName(null); }, [unasked]);
  useEffect(() => () => giving.current.onName(null), []);
  // "Fix all": its changes are listed first, and one press of Apply makes them.
  const plan = useMemo(() => fixAll(view, rows), [view, rows]);
  const [listing, setListing] = useState(false), fixAllButton = useRef<HTMLButtonElement>(null), body = useRef<HTMLDivElement>(null);
  const planned = plan.rows > 1, listed = listing && planned, fixAllLabel = plan.rows < rows.length ? `Fix ${plan.rows} of ${rows.length}` : "Fix all";
  useEffect(() => { if (!planned) setListing(false); }, [planned]);
  const cancelled = useRef(false);
  useEffect(() => { if (!listing && cancelled.current) { cancelled.current = false; fixAllButton.current?.focus(); } }, [listing]);
  const applyAll = () => {
    setPressed(new Set(rows.map((row) => row.key)));
    setListing(false);
    onName(null);
    setHeld(plan.choose);
    if (plan.act) act(plan.act);
    body.current?.focus({ preventScroll: true });
  };

  // Launching: one request id per board, kept while its outcome is unknown.
  const modes = useMemo(() => opponentModes(f, choices), [f, choices]);
  const request = useRef<string | null>(null), mounted = useRef(true);
  const [launching, setLaunching] = useState(false), [problem, setProblem] = useState<{ text: string; retry: boolean } | null>(null);
  const [blocked, setBlocked] = useState(false);
  const selected = useMemo(() => {
    const ids: Record<string, string> = {};
    for (const object of Object.values(f.objects)) {
      const id = object.printing?.image_normal.match(/\/front\/([a-f0-9-]{36})@/)?.[1];
      if (id && !object.token) ids[object.id] = id;
    }
    for (const card of Object.values(choices.deals).flatMap(dealtCards)) {
      if (card.printing) ids[card.handle] = card.printing;
    }
    return Object.keys(ids).length ? ids : undefined;
  }, [f.objects, choices.deals]);
  const launch = JSON.stringify([check.key, modes, selected]);
  useEffect(() => { request.current = null; setProblem(null); }, [launch]);
  useEffect(() => {
    mounted.current = true;
    void preloadLiveGameModule();
    return () => { mounted.current = false; };
  }, []);
  const games = gameBrowserHost.useSavedGames(), open = games.data ? openGame(games.data.games) : undefined;
  useEffect(() => { if (!open) setBlocked(false); }, [open]);
  async function start() {
    if (launching || !board || server === null) return;
    request.current ??= crypto.randomUUID();
    setLaunching(true);
    setProblem(null);
    try {
      const result = await api.launchBoard(board, modes, liveSeats(f), s.deck_id, request.current, server, selected), { admission, game } = result, started = opened(result);
      if (!mounted.current) return;
      // The rules game opens with the hand in the order it has here.
      const hand = ownedIds(view, "hand", 0).map((id) => s.cards[f.objects[id]!.oracle_id]!.name);
      if (started) return gameBrowserHost.navigateGame(started.id, result.opening, started, hand);
      request.current = null;
      check.answer(check.key, admission);
      if (game) games.reload();
    } catch (error) {
      if (!mounted.current) return;
      const words = errorWords(error);
      if (error instanceof ApiError && error.status >= 400 && error.status < 500) {
        request.current = null;
        if (error.status === 409) { setBlocked(true); games.reload(); }
        setProblem({ text: words, retry: false });
      } else setProblem({ text: "We couldn't tell whether your game started.", retry: true });
    } finally {
      if (mounted.current) setLaunching(false);
    }
  }

  // Opponents: the deck a seat plays here, or none.
  const missing = undealt.join();
  useEffect(() => {
    setRedealFailed(null);
    if (!missing) return;
    let gone = false;
    const failed: string[] = [];
    void Promise.all(missing.split(",").map(async (n) => {
      const seat = Number(n), { id, name } = latest.current.rules!.seats[n]!.deck!;
      try {
        return [seat, await deal(id, seat, ++rounds.current)] as const;
      } catch (error) {
        failed.push(`Couldn't deal ${name} to ${seatName(view, seat)}. ${errorWords(error)}`);
        return null;
      }
    })).then((dealt) => {
      if (gone) return;
      setDeals((held) => ({ ...held, ...Object.fromEntries(dealt.filter((x) => x !== null)) }));
      setRedealFailed(failed[0] ?? null);
    });
    return () => { gone = true; };
  }, [missing, redeals]); // eslint-disable-line react-hooks/exhaustive-deps
  const [picking, setPicking] = useState<number | null>(null), [dealing, setDealing] = useState(false), [dealError, setDealError] = useState<string | null>(null);
  async function dealTo(seat: number, deckId: number) {
    setDealing(true);
    setDealError(null);
    try {
      const dealt = await deal(deckId, seat, ++rounds.current);
      if (!mounted.current) return;
      // The same deck again: a new shuffle, its left-out cards still out.
      const { f: now, held: c, rules: was } = latest.current, before = was?.seats[seat], out = before?.deck?.id === deckId ? before.out : [];
      const next = toRemember(now, { ...c, modes: { ...c.modes, [seat]: "bot" } }, was);
      setDeals((held) => ({ ...held, [seat]: dealt }));
      onRules({ ...next, seats: { ...next.seats, [seat]: { mode: "bot", deck: dealt.deck, out } } });
      setPicking(null);
    } catch (error) {
      if (mounted.current) setDealError(`Couldn't deal that deck. ${errorWords(error)}`);
    } finally {
      if (mounted.current) setDealing(false);
    }
  }
  const opponent = (seat: number) => {
    const own = f.opponents[seat - 1]!.deck, dealt = choices.deals[seat], given = dealt?.deck ?? rules?.seats[seat]?.deck, mode = seatMode(f, seat, choices), life = playerState(view, seat).life;
    const options = [
      ...(own ? [{ value: "own", label: own.name }] : given ? [{ value: "dealt", label: given.name }] : []),
      { value: "passive", label: "Does nothing" },
      ...(own ? [] : [{ value: "choose", label: "Choose a deck…" }]),
    ];
    return <li key={seat} className={styles.seat}>
      <span className={styles.words}><b>{seatName(view, seat)}</b><span>{mode === "bot" ? own ? "Bot, plays on" : `Bot, keeps ${life} life and board` : "Never acts"}</span></span>
      <Select fitLabel className={styles.pick} aria-label={`${seatName(view, seat)} plays`} disabled={launching} options={options}
        value={mode === "passive" ? "passive" : own ? "own" : "dealt"}
        onChange={(value) => value === "choose" ? setPicking(seat) : setHeld((c) => ({ ...c, modes: { ...c.modes, [seat]: value === "passive" ? "passive" : "bot" } }))} />
      {mode === "bot" && !own && dealt?.companion && <span className={styles.note}>Plays without its companion, {dealt.companion}</span>}
    </li>;
  };
  const mana = liveSeats(f).flatMap((seat) => {
    const pool = Object.entries(playerState(view, seat).mana ?? {}).filter(([, n]) => n);
    return pool.length ? [{ seat, text: pool.map(([color, n]) => n! > 5 ? `${n} {${color}}` : `{${color}}`.repeat(n!)).join("") }] : [];
  });
  const kept = settled(view, choices), down = faceDownSaid(view, choices);
  const unavailable = noServer ?? (check.admission?.state === "unavailable" ? check.admission.reason : null);
  const failed = facts.failed ?? redealFailed ?? check.failed ?? (servers.error && !servers.data ? "Couldn't load your servers." : null);
  const retry = () => { if (facts.failed) facts.retry(); else if (redealFailed) setRedeals((n) => n + 1); else if (check.failed || unavailable) check.retry(); else servers.reload(); };
  const ready = !checking && !busy && !rows.length && !failed && !unavailable && check.admission?.state === "supported" && check.admission.launch_ready;
  const active = f.active ? `${seatName(view, f.active)}'s` : "your", conflict = open && (blocked || !rows.length);
  // The host records an ended game a few seconds late: look again, so the panel offers Start by itself.
  const inTheWay = !!conflict, { reload } = games;
  useEffect(() => {
    if (!inTheWay) return;
    const timer = setInterval(reload, 2_000);
    return () => clearInterval(timer);
  }, [inTheWay, reload]);

  return <div className={styles.panel}>
    <header className={styles.head}>
      <h2>Play on with rules</h2>
      <IconButton label="Close" onClick={onClose}><Icon name="close" size={16} /></IconButton>
      <p>Starts from {active} {f.phase === "main2" ? "second main phase" : "main phase"}, turn {Math.max(1, f.turn)}.</p>
    </header>
    <div ref={body} className={styles.body} tabIndex={-1}>
      {listed ? <Group title={fixAllLabel}>
        <FixAllList plan={plan} disabled={busy || launching || checking} onApply={applyAll} onCancel={() => { cancelled.current = true; setListing(false); }} />
      </Group> : rows.length > 0 && <Group title="Fix first" action={planned &&
        <Button ref={fixAllButton} size="sm" disabled={busy || launching || checking} onClick={() => setListing(true)}>{fixAllLabel}</Button>}><ByOwner all={rows}>
        {(row) => <Row key={row.key} row={row} n={row.card ? marks.get(row.card) : undefined} disabled={busy || launching || checking && pressed.has(row.key)}
          onShow={row.card ? () => onShow({ card: row.card! }) : row.seat !== undefined ? () => onShow({ seat: row.seat! }) : undefined} onFix={(chosen) => fix(row, chosen)}
          onName={() => askName(row)} />}
      </ByOwner></Group>}
      {kept.length > 0 && <Group title="For this game only"><ByOwner all={kept}>
        {({ id, name, what, undo }) => <li key={`${what} ${id}`} className={styles.seat}>
          <span className={styles.words}><b>{name}</b><span>{what}</span></span>
          <Button size="sm" aria-label={`Undo: ${name}, ${what.toLowerCase()}`} disabled={launching} onClick={() => setHeld(undo)}>Undo</Button>
        </li>}
      </ByOwner>{commanderless(view, choices) && <div className={styles.seat}><span className={styles.note}>Without your commander, cards that use its colors, such as Command Tower, make no mana.</span></div>}</Group>}
      {down.length > 0 && <Group title="Turned face down"><ByOwner all={down}>
        {({ id, name, now, fixes }) => <li key={id} className={styles.seat}>
          <span className={styles.words}><b>{name}</b></span>
          <Select fitLabel className={styles.pick} aria-label={`${name}: how it was turned face down`} disabled={busy || launching} value={String(now)}
            options={fixes.map((fix, i) => ({ value: String(i), label: fix.label }))} onChange={(i) => act(fixes[Number(i)]!.act!)} />
        </li>}
      </ByOwner></Group>}
      {f.opponents.length > 0 && <Group title="Opponents"><ul className={styles.list}>{liveSeats(f).slice(1).map(opponent)}</ul></Group>}
      <Group title="This turn">
        <div className={styles.seat}>
          <span className={styles.words}><b>{f.active ? `Lands ${seatName(view, f.active)} has played` : "Lands you have played"}</b></span>
          <Select aria-label="Lands played this turn" disabled={launching} value={String(lands)}
            options={Array.from({ length: Math.max(5, lands) + 1 }, (_, n) => ({ value: String(n), label: String(n) }))} onChange={(n) => setLands({ turn, n: Number(n) })} />
        </div>
        {mana.map(({ seat, text }) => <div key={seat} className={styles.seat}>
          <span className={styles.words}><b>{seat ? `${seatName(view, seat)}'s floating mana` : "Your floating mana"}</b></span><PlayManaText text={text} />
        </div>)}
      </Group>
    </div>
    <footer className={styles.foot}>
      {conflict ? <OpenGame game={open} onChanged={games.reload} /> : <>
        {problem ? <ErrorLine {...(problem.retry ? { action: { label: "Try again", onAction: () => void start() } } : {})}>{problem.text}</ErrorLine>
          : failed ? <ErrorLine action={{ label: "Try again", onAction: retry }}>{failed}</ErrorLine>
          : unavailable ? <ErrorLine action={noServer ? { label: "Manage servers", href: href({ page: "servers", deckId: s.deck_id }) } : { label: "Try again", onAction: retry }}>
              {admissionMessage({ state: "unavailable", reason: unavailable })}</ErrorLine>
          : check.admission?.state === "supported" && !check.admission.launch_ready ? <ErrorLine>Live games are unavailable.</ErrorLine> : null}
        <button type="button" className={styles.go} disabled={!ready || launching} onClick={() => void start()}>
          {launching ? "Starting…" : rows.length ? `${rows.length} to fix` : !check.admission && checking ? "Checking…" : "Start game"}
        </button>
      </>}
    </footer>
    {picking !== null && <SeatDeckDialog seatName={seatName(view, picking)} current={{ id: s.deck_id, name: s.deck_name }} chosen={rules?.seats[picking]?.deck?.id ?? null}
      busy={dealing} error={dealError} onPlay={(deckId) => void dealTo(picking, deckId)} onClose={() => { setPicking(null); setDealError(null); }} />}
  </div>;
}
