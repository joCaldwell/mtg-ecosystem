import { createContext, useContext, useState, type ReactNode } from "react";

interface Setup {
  bots: string[];
  setBots(choices: string[]): void;
  fallback?: string;
  setFallback(server: string): void;
}

const Context = createContext<Setup | null>(null);

/** Keep choices across desktop/phone shell changes, while on Play or managing servers. */
export function PlaySetup({ children }: { children: ReactNode }) {
  const [bots, setBots] = useState(["self", "self", "self"]);
  const [fallback, setFallback] = useState<string>();
  return <Context.Provider value={{ bots, setBots, fallback, setFallback }}>{children}</Context.Provider>;
}

export function usePlaySetup() { return useContext(Context)!; }
