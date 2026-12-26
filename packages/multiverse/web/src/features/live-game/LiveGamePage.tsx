import { TableAppearance } from "../../app/TableAppearance.tsx";
import { api, type GameHistoryItem, type GameRound, type StoredReplay } from "../../api/client.ts";
import { Recap, RenameGame, Sideboarding, trackUpload } from "../play/index.ts";
import { useToast } from "../../ui/index.ts";
import { useEffect, useMemo, useState } from "react";
import { briefly, REPLAY_LIMITS, LiveGamePage as GameLiveGamePage, LiveGameStarting as GameLiveGameStarting } from "@multiverse/game/live-page";
import { beginGameRequestBudget, productFetch, waitForGameRequestCooldown } from "../../api/request-budget.ts";
import { cancelStartingLaunch, clearPendingLaunches, finishStartingLaunchOnConflict, gameBrowserHost, type ReplayLink } from "../../app/game-host.ts";
import { useSession } from "../../app/Session.tsx";

export { forgetRecording } from "@multiverse/game/live-page";

function useHostedGameHost() {
  const { session } = useSession();
  const policy = session.mode === "hosted" && session.user ? session.ui_request_budget : undefined;
  const count = policy?.count;
  const windowMs = policy?.window_ms;
  const account = session.user ? String(session.user.id) : undefined;
  const host = useMemo<typeof gameBrowserHost>(() => {
    const base = account ? { ...gameBrowserHost, account } : gameBrowserHost;
    if (count === undefined || windowMs === undefined) return base;
    return {
      ...base,
      requestFetch: productFetch,
      startRequestBudget: () => beginGameRequestBudget({ count, window_ms: windowMs }),
      api: {
        ...gameBrowserHost.api,
        async getGame(id, signal) {
          await waitForGameRequestCooldown(signal);
          return gameBrowserHost.api.getGame(id, signal);
        },
        async recap(id, signal) {
          await waitForGameRequestCooldown(signal);
          return api.recap(id, signal);
        },
        async getReplay(id, signal) {
          await waitForGameRequestCooldown(signal);
          return api.getReplay(id, signal);
        },
      },
    };
  }, [account, count, windowMs]);
  return { userId: session.user?.id, host };
}

export function LiveGamePage({ gameId, replay }: { gameId: string; replay?: string | number }) {
  const { userId, host } = useHostedGameHost();
  useEffect(() => () => clearPendingLaunches(), [userId]);
  const { toast } = useToast();
  const [naming, setNaming] = useState<{ id: string; title?: string | null }>();
  const [recap, setRecap] = useState<{ board: GameHistoryItem["outcome"]; replay?: ReplayLink; beforeRematch?: () => Promise<void> }>();
  const [sideboarding, setSideboarding] = useState<string>();
  const flush = useMemo(() => {
    const pending: GameRound[] = [];
    let writing = Promise.resolve();
    // Keep the head of the queue until acknowledged. Cursor ordering on
    // the server makes retries safe even when only the reply was lost.
    return (rounds: GameRound[] = []) => {
      writing = writing.then(async () => {
        pending.push(...rounds);
        while (pending.length) {
          const batch = pending.slice(0, 32);
          try { await api.recordRounds(gameId, batch); }
          catch {
            if (!rounds.length) toast("Some rounds couldn’t be saved.", { tone: "error" });
            return;
          }
          pending.splice(0, batch.length);
        }
      });
      return writing;
    };
  }, [gameId, userId, toast]);
  // The recap and the next game wait for the rounds only a moment.
  const settle = useMemo(() => () => briefly(flush()), [flush]);
  const saveReplay = useMemo(() => {
    type Packer = (startIndex?: number) => StoredReplay | null;
    let latest: { pack: Packer; final: boolean } | null = null;
    let inflight: Promise<boolean> | null = null;
    const take = () => { const cur = latest; latest = null; return cur; };
    const drain = async (): Promise<boolean> => {
      let ok = false;
      for (let current = take(); current; current = take()) {
        let res = await api.saveReplay(gameId, current.pack, REPLAY_LIMITS);
        // Retry once on final saves if the host still needs to confirm the result or the upload was interrupted.
        // Mid-game checkpoints skip retrying and simply try again at the next moment.
        if (current.final && (res.status === 409 || res.status === 0 || res.status >= 500)) {
          await new Promise(resolve => setTimeout(resolve, 2500));
          const retry = take()?.pack ?? current.pack;
          res = await api.saveReplay(gameId, retry, REPLAY_LIMITS);
        }
        if (res.status === 200 && (res.data?.saved || res.data?.kept)) ok = true;
      }
      // Recap can open while a slow upload is still underway.
      if (ok) setRecap(current => current?.replay ? { ...current, replay: { ...current.replay, saved: true } } : current);
      return ok;
    };
    return (pack: Packer, options?: { final?: boolean }): Promise<boolean> => {
      const final = options?.final !== false;
      latest = { pack, final: final || Boolean(latest?.final) };
      if (!inflight) {
        inflight = drain().finally(() => { inflight = null; });
        trackUpload(gameId, Promise.allSettled([inflight, flush()]));
      }
      return inflight;
    };
  }, [gameId, userId, flush]);
  const recapHost = useMemo(() => ({ ...host, onRename: async () => {
    try { setNaming((await api.getGame(gameId)).game); }
    catch { toast("Couldn’t load the game name.", { tone: "error" }); }
  }, onRecap: (board: GameHistoryItem["outcome"], link?: ReplayLink, beforeRematch?: () => Promise<void>) => setRecap({ board, replay: link, beforeRematch }), navigateRecap: (id: string, opts?: { replace?: boolean; noReplay?: boolean }) => { void flush(); host.navigateRecap(id, opts); }, onSideboard: setSideboarding, recordRounds: flush, saveReplay }), [host, flush, saveReplay, gameId, toast]);
  return <>
    <GameLiveGamePage key={userId} host={recapHost} gameId={gameId} initialReplay={replay} TableAppearance={TableAppearance} />
    {naming && <RenameGame item={naming} onClose={() => setNaming(undefined)} />}
    {recap && <Recap gameId={gameId} onClose={() => setRecap(undefined)} finalBoard={recap.board} replay={recap.replay} beforeLoad={settle} beforeRematch={recap.beforeRematch} />}
    {sideboarding && <Sideboarding matchId={sideboarding} after={gameId} back="Final board" beforeStart={settle} onClose={() => setSideboarding(undefined)} />}
  </>;
}

export function LiveGameStarting({ launch }: { launch: Parameters<typeof GameLiveGameStarting>[0]["launch"] }) {
  const { userId, host } = useHostedGameHost();
  return <TableAppearance><GameLiveGameStarting key={`${userId ?? ""}:${launch.id}`} launch={launch} host={host}
    onBack={cancelStartingLaunch} onConflict={finishStartingLaunchOnConflict} /></TableAppearance>;
}
