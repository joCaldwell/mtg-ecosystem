import { createContext, useContext, useState, type ReactNode } from "react";
import type { BotSeat, Strength } from "../domain/lineup.ts";

interface Setup {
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

/** Keep choices across desktop/phone shell changes, while on Play or managing servers. */
export function PlaySetup({ children }: { children: ReactNode }) {
  const [editing, setEditing] = useState<number | null>(null);
  const [bots, setBots] = useState(empty);
  const [title, setTitle] = useState("");
  const [strength, setStrength] = useState<Strength>("balanced");
  const [fallback, setFallback] = useState<string>();
  function resetLineup() { setBots(empty()); setTitle(""); setStrength("balanced"); setEditing(null); }
  return <Context.Provider value={{ editing, setEditing, bots, setBots, title, setTitle, strength, setStrength, resetLineup, fallback, setFallback }}>{children}</Context.Provider>;
}

export function usePlaySetup() { return useContext(Context)!; }
