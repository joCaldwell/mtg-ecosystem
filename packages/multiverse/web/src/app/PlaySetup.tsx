import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from "react";
import { DEFAULT_FORMAT, findFormat, formatOf, FORMATS, type Format } from "@mtg-ecosystem/deck-builder/formats";
import { botSeats, DECK_KEY, savedBots, type BotSeat, type Strength } from "../domain/lineup.ts";
import { useSession } from "./Session.tsx";

interface Setup {
  format: Format;
  /** Another format brings back its own deck and opponents. */
  setFormat(id: string): void;
  player: string;
  setPlayer(key: string): void;
  editing: number | null;
  setEditing(seat: number | null): void;
  bots: BotSeat[];
  setBots(choices: BotSeat[]): void;
  /** The most games of a match: 1 for a single game. */
  length: number;
  setLength(length: number): void;
  /** Seats as many players; locked opponents who lose their seat return with it. */
  setPlayers(players: number): void;
  title: string;
  setTitle: React.Dispatch<React.SetStateAction<string>>;
  strength: Strength;
  setStrength(strength: Strength): void;
  /** Fresh opponents in the format, for as many players as before or as `players` says. */
  resetLineup(format: string, players?: number): void;
  fallback?: string;
  setFallback(server: string): void;
}

const Context = createContext<Setup | null>(null);
/** Each format keeps its own deck, opponents and match length. */
interface Lineup { player: string; bots: BotSeat[]; length: number }
interface Saved extends Pick<Setup, "strength" | "title" | "fallback"> { format: string; lineups: Partial<Record<string, Lineup>> }

const lineupOf = ({ format, lineups }: Pick<Saved, "format" | "lineups">): Lineup => lineups[format] ?? { player: "", bots: savedBots(null, formatOf(format)), length: 1 };

function restore(key: string): Saved {
  const initial: Saved = { format: DEFAULT_FORMAT.id, lineups: {}, title: "", strength: "balanced" };
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null");
    if (!saved) return initial;
    initial.format = (findFormat(saved.format) ?? DEFAULT_FORMAT).id;
    for (const format of FORMATS) {
      const lineup = saved.lineups?.[format.id];
      if (lineup) initial.lineups[format.id] = { player: typeof lineup.player === "string" && DECK_KEY.test(lineup.player) ? lineup.player : "", bots: savedBots(lineup.bots, format), length: format.matches.includes(lineup.length) ? lineup.length : 1 };
    }
    if (typeof saved.title === "string") initial.title = saved.title.slice(0, 100);
    if (saved.strength === "relaxed" || saved.strength === "challenging") initial.strength = saved.strength;
    if (typeof saved.fallback === "string" && /^(site|[a-f0-9]{32})$/.test(saved.fallback)) initial.fallback = saved.fallback;
  } catch { /* Storage is unavailable or malformed. */ }
  return initial;
}

/** The signed-in tree remounts on account changes. Only choices persist, never deck data. */
export function PlaySetup({ children }: { children: ReactNode }) {
  const { session } = useSession();
  const key = `play.setup.${session.user?.id ?? "local"}`;
  const [saved] = useState(() => restore(key));
  const [{ format, lineups }, setChosen] = useState<Pick<Saved, "format" | "lineups">>(saved);
  const { player, bots, length } = lineupOf({ format, lineups });
  const change = (next: Partial<Lineup>, id?: string) => setChosen(was => {
    const now = { ...was, format: id ?? was.format };
    return { format: now.format, lineups: { ...was.lineups, [now.format]: { ...lineupOf(now), ...next } } };
  });
  const setPlayer = useCallback((key: string) => change({ player: key }), []);
  const setBots = useCallback((seats: BotSeat[]) => change({ bots: seats }), []);
  const setLength = useCallback((length: number) => change({ length }), []);
  const [editing, setEditing] = useState<number | null>(null);
  const [away, setAway] = useState<BotSeat[]>([]);
  const [title, setTitle] = useState(saved.title);
  const [strength, setStrength] = useState(saved.strength);
  const [fallback, setFallback] = useState(saved.fallback);
  useEffect(() => {
    try { localStorage.setItem(key, JSON.stringify({ format, lineups, title, strength, fallback })); }
    catch { /* Keep the in-memory choices if the browser blocks storage. */ }
  }, [key, format, lineups, title, strength, fallback]);
  function setPlayers(players: number) {
    const back = away.filter(bot => !bots.some(seated => seated.key === bot.key));
    const next = botSeats(players, [...bots, ...back.slice(0, Math.max(0, players - 1 - bots.length))]);
    setBots(next);
    setAway([...bots, ...back].filter(bot => bot.locked && !next.includes(bot)));
  }
  function setFormat(id: string) { setAway([]); setEditing(null); change({}, id); }
  function resetLineup(id: string, players = lineupOf({ format: id, lineups }).bots.length + 1) {
    setAway([]); change({ bots: botSeats(players) }, id); setTitle(""); setStrength("balanced"); setEditing(null);
  }
  return <Context.Provider value={{ format: formatOf(format), setFormat, player, setPlayer, editing, setEditing, bots, setBots, length, setLength, setPlayers, title, setTitle, strength, setStrength, resetLineup, fallback, setFallback }}>{children}</Context.Provider>;
}

export function usePlaySetup() { return useContext(Context)!; }
