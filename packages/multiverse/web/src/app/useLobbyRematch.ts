import { useEffect, useRef, useState } from "react";
import { lobbies } from "../api/lobbies.ts";
import { ApiError, errorWords } from "../api/transport.ts";
import { useQuery } from "../api/useQuery.ts";
import { useToast } from "../ui/index.ts";
import { navigate } from "./routes.ts";

/** Follow the finished game's lobby while it can still take a rematch. Only a click opts in. */
export function useLobbyRematch(lobby: string | undefined, game: string | undefined, action: "table" | "recap", beforeRematch?: () => Promise<void>) {
  const { toast } = useToast();
  const joining = useRef<AbortController | null>(null);
  const [busy, setBusy] = useState(false);
  const { data, error, reload } = useQuery(async () => {
    if (!lobby || !game) return null;
    try {
      const { rematch } = await lobbies.rematch(lobby, { game_id: game, action }, AbortSignal.timeout(10000));
      return rematch && { game, ...rematch };
    } catch (e) {
      if (e instanceof ApiError && [403, 404].includes(e.status)) { errorWords(e); return null; }
      throw e;
    }
  }, [lobby, game, action], "lobbies");
  useEffect(() => {
    if (!game || !lobby || (!data && !error)) return;
    const timer = setInterval(reload, 10000);
    return () => clearInterval(timer);
  }, [game, lobby, !!data, error, reload]);
  useEffect(() => {
    setBusy(false);
    return () => { joining.current?.abort(); joining.current = null; };
  }, [game, lobby]);
  if (!game || !lobby || data?.game !== game || error) return;
  const { players } = data;
  const [first, second] = players;
  const names = players.length > 2 ? `${first!.handle} and ${players.length - 1} others`
    : second ? `${first!.handle} and ${second.handle}` : first?.handle;
  const note = !names ? "" : action === "table" ? `${names} ${second ? "want" : "wants"} a rematch`
    : `${names} ${second ? "are" : "is"} in`;
  return { players, note, busy, async join() {
    if (joining.current) return;
    const controller = joining.current = new AbortController();
    setBusy(true);
    try {
      await beforeRematch?.();
      if (controller.signal.aborted) return;
      const { rematch } = await lobbies.rematch(lobby, { game_id: game, action: "join" },
        AbortSignal.any([controller.signal, AbortSignal.timeout(10000)]));
      if (controller.signal.aborted) return;
      if (rematch) navigate({ page: "play", lobby }, { hash: "back" });
      else { toast("This table is no longer open for a rematch."); reload(); }
    } catch (e) {
      if (!controller.signal.aborted) { toast(errorWords(e)); reload(); }
    } finally {
      if (!controller.signal.aborted) { joining.current = null; setBusy(false); }
    }
  } };
}
