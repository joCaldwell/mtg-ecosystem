import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { botSeats, DECK_KEY, savedBots, type BotSeat, type Strength } from "../domain/lineup.ts";
import { useSession } from "./Session.tsx";

interface Setup {
  player: string;
  setPlayer(key: string): void;
  editing: number | null;
  setEditing(seat: number | null): void;
  bots: BotSeat[];
  setBots(choices: BotSeat[]): void;
  /** Seats as many players; locked opponents who lose their seat return with it. */
  setPlayers(players: number): void;
  title: string;
  setTitle: React.Dispatch<React.SetStateAction<string>>;
  strength: Strength;
  setStrength(strength: Strength): void;
  /** Fresh opponents, for as many players as now or as `players` says. */
  resetLineup(players?: number): void;
  fallback?: string;
  setFallback(server: string): void;
}

const Context = createContext<Setup | null>(null);
type Saved = Pick<Setup, "player" | "bots" | "strength" | "title" | "fallback">;

function restore(key: string): Saved {
  const initial: Saved = { player: "", bots: savedBots(null), title: "", strength: "balanced" };
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null");
    if (!saved) return initial;
    if (typeof saved.player === "string" && DECK_KEY.test(saved.player)) initial.player = saved.player;
    initial.bots = savedBots(saved.bots);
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
  const [player, setPlayer] = useState(saved.player);
  const [editing, setEditing] = useState<number | null>(null);
  const [bots, setBots] = useState(saved.bots);
  const [away, setAway] = useState<BotSeat[]>([]);
  const [title, setTitle] = useState(saved.title);
  const [strength, setStrength] = useState(saved.strength);
  const [fallback, setFallback] = useState(saved.fallback);
  useEffect(() => {
    try { localStorage.setItem(key, JSON.stringify({ player, bots, title, strength, fallback })); }
    catch { /* Keep the in-memory choices if the browser blocks storage. */ }
  }, [key, player, bots, title, strength, fallback]);
  function setPlayers(players: number) {
    const back = away.filter(bot => !bots.some(seated => seated.key === bot.key));
    const next = botSeats(players, [...bots, ...back.slice(0, Math.max(0, players - 1 - bots.length))]);
    setBots(next);
    setAway([...bots, ...back].filter(bot => bot.locked && !next.includes(bot)));
  }
  function resetLineup(players = bots.length + 1) { setAway([]); setBots(botSeats(players)); setTitle(""); setStrength("balanced"); setEditing(null); }
  return <Context.Provider value={{ player, setPlayer, editing, setEditing, bots, setBots, setPlayers, title, setTitle, strength, setStrength, resetLineup, fallback, setFallback }}>{children}</Context.Provider>;
}

export function usePlaySetup() { return useContext(Context)!; }
