import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import type { BotSeat, Strength } from "../domain/lineup.ts";
import { useSession } from "./Session.tsx";

interface Setup {
  player: string;
  setPlayer(key: string): void;
  editing: number | null;
  setEditing(seat: number | null): void;
  bots: BotSeat[];
  setBots(choices: BotSeat[]): void;
  title: string;
  setTitle: React.Dispatch<React.SetStateAction<string>>;
  strength: Strength;
  setStrength(strength: Strength): void;
  resetLineup(): void;
  fallback?: string;
  setFallback(server: string): void;
}

const Context = createContext<Setup | null>(null);
const empty = () => Array.from({ length: 3 }, () => ({ key: "", locked: false }));

type Saved = Pick<Setup, "player" | "bots" | "strength" | "title" | "fallback">;
const deckKey = /^(deck|precon):[1-9]\d*$/;

function restore(key: string): Saved {
  const initial: Saved = { player: "", bots: empty(), title: "", strength: "balanced" };
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null");
    if (!saved) return initial;
    if (typeof saved.player === "string" && deckKey.test(saved.player)) initial.player = saved.player;
    if (Array.isArray(saved.bots)) initial.bots = initial.bots.map((seat, i) => {
      const bot = saved.bots[i];
      return typeof bot?.key === "string" && (bot.key === "self" || deckKey.test(bot.key))
        ? { key: bot.key, locked: bot.locked === true } : seat;
    });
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
  const [title, setTitle] = useState(saved.title);
  const [strength, setStrength] = useState(saved.strength);
  const [fallback, setFallback] = useState(saved.fallback);
  useEffect(() => {
    try { localStorage.setItem(key, JSON.stringify({ player, bots, title, strength, fallback })); }
    catch { /* Keep the in-memory choices if the browser blocks storage. */ }
  }, [key, player, bots, title, strength, fallback]);
  function resetLineup() { setBots(empty()); setTitle(""); setStrength("balanced"); setEditing(null); }
  return <Context.Provider value={{ player, setPlayer, editing, setEditing, bots, setBots, title, setTitle, strength, setStrength, resetLineup, fallback, setFallback }}>{children}</Context.Provider>;
}

export function usePlaySetup() { return useContext(Context)!; }
